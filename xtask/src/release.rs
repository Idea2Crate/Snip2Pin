use crate::package::{self, Distribution, Format, Manifest, TARGETS};
use crate::{Result, execute, manifest, output, revision};
use semver::Version;
use serde_json::Value;
use std::path::Path;
use std::process::Command;

pub(crate) const REPOSITORY: &str = "Idea2Crate/Snip2Pin";
const CI_RUNS_PER_PAGE: usize = 100;

const UNVERIFIED_NOTICE: &str = "## 未验证发布者 / Unverified publisher

macOS 使用固定的自签名证书，未经 Apple 公证。Windows 程序未签名。系统可能要求手动允许打开，设备管理策略也可能禁止运行。从旧签名升级时可能需要重新授权录屏。请先核对下载来源和 SHA-256，再按安装盘内的说明操作。

The macOS app uses a fixed self-signed certificate and is not notarized by Apple. Windows executables are unsigned. Opening the app may require approval or be blocked by device policy. Upgrading from an older signing identity may require screen recording permission again. Check the download source and SHA-256 before following the instructions on the disk image.";

pub fn validate_inputs(version: &str, revision: &str) -> Result {
    release_version(version)?;
    if revision.len() != 40
        || !revision
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("revision must be a full lowercase commit SHA".into());
    }
    Ok(())
}

fn release_version(version: &str) -> Result<Version> {
    let version = Version::parse(version)?;
    if !version.build.is_empty()
        || [version.major, version.minor, version.patch]
            .into_iter()
            .any(|part| part > 9999)
    {
        return Err("release versions require components up to 9999 and no build metadata".into());
    }
    Ok(version)
}

fn api(path: &str) -> Result<Value> {
    Ok(serde_json::from_str(&output(
        Command::new("gh").args(["api", &format!("repos/{REPOSITORY}/{path}")]),
    )?)?)
}

pub fn release_notes(version: &str) -> Result<String> {
    let read = |path: &str, links: &[&str]| -> Result<String> {
        let text = std::fs::read_to_string(path).map_err(|err| format!("{path}: {err}"))?;
        if text.trim().is_empty() {
            return Err(format!("{path} is empty").into());
        }
        for link in links {
            if !text.contains(&format!("]({link})")) {
                return Err(format!("{path} is missing a link to {link}").into());
            }
        }
        Ok(text)
    };
    let repository = format!("https://github.com/{REPOSITORY}");
    let releases = format!("{repository}/releases");
    let stable = format!("{releases}/latest");
    let demo = "https://idea2crate.github.io/Snip2Pin/";
    for (file, other) in [("README.md", "README.en.md"), ("README.en.md", "README.md")] {
        read(file, &[other, demo, &releases, &stable])?;
    }
    // GitHub renders the draft outside docs/releases/, so link to the tagged file.
    let english = format!("docs/releases/{version}.en.md");
    read(&english, &[&format!("{version}.md"), "../../README.en.md"])?;
    let url = format!("{repository}/blob/v{version}/{english}");
    read(&format!("docs/releases/{version}.md"), &[&url])
}

pub fn preflight(version: &str, expected_revision: &str) -> Result<String> {
    validate_inputs(version, expected_revision)?;
    if revision()? != expected_revision || crate::version()? != version {
        return Err("checked-out commit/version differs from release inputs".into());
    }
    if !output(Command::new("git").args(["status", "--porcelain"]))?.is_empty() {
        return Err("release requires a clean checkout".into());
    }
    execute(Command::new("git").args([
        "merge-base",
        "--is-ancestor",
        expected_revision,
        "origin/main",
    ]))?;
    let package = manifest()?;
    let fields = &package["package"];
    if fields
        .get("license")
        .and_then(toml::Value::as_str)
        .is_none()
        && fields
            .get("license-file")
            .and_then(toml::Value::as_str)
            .is_none()
    {
        return Err("select and document the project license before release".into());
    }
    if !Path::new("LICENSE").is_file() {
        return Err("missing LICENSE".into());
    }
    let notes = release_notes(version)?;
    if !successful_main_ci(expected_revision, api)? {
        return Err("no successful main CI run for this exact commit".into());
    }
    Ok(notes)
}

fn successful_main_ci(
    revision: &str,
    mut fetch: impl FnMut(&str) -> Result<Value>,
) -> Result<bool> {
    // Filter exact source locally: the SHA search index can omit a completed run.
    let path =
        |page| format!("actions/workflows/ci.yml/runs?per_page={CI_RUNS_PER_PAGE}&page={page}");
    let mut response = fetch(&path(1))?;
    // Bound the scan to the initial history snapshot, even if new runs arrive.
    let pages = response["total_count"]
        .as_u64()
        .ok_or("missing CI run count")?
        .div_ceil(CI_RUNS_PER_PAGE as u64)
        .max(1);
    for page in 1..=pages {
        if page > 1 {
            response = fetch(&path(page))?;
        }
        let runs = response["workflow_runs"]
            .as_array()
            .ok_or("missing CI runs")?;
        if runs.iter().any(|run| valid_main_ci(run, revision)) {
            return Ok(true);
        }
        if runs.len() < CI_RUNS_PER_PAGE {
            break;
        }
    }
    Ok(false)
}

fn valid_main_ci(run: &Value, revision: &str) -> bool {
    run["head_branch"] == "main"
        && run["head_sha"] == revision
        && run["path"] == ".github/workflows/ci.yml"
        && (run["event"] == "push" || run["event"] == "workflow_dispatch")
        && run["conclusion"] == "success"
}

pub fn verify_release(
    directory: &Path,
    version: &str,
    revision: &str,
    distribution: Distribution,
) -> Result<Vec<Manifest>> {
    validate_inputs(version, revision)?;
    let data = package::verify(directory)?;
    // Package verification reads at most one manifest for each known target.
    if data.len() != TARGETS.len() {
        return Err("all four native packages are required".into());
    }
    if data.iter().any(|manifest| {
        manifest.version != version
            || manifest.revision != revision
            || !manifest.final_package
            || manifest.distribution != Some(distribution)
    }) {
        return Err(
            "release packages must match the requested version, source and distribution".into(),
        );
    }
    Ok(data)
}

fn release_downloads(data: &[Manifest], tag: &str) -> Result<String> {
    let repository = format!("https://github.com/{REPOSITORY}");
    let mut table = String::from(
        "## 下载 / Downloads\n\n| 系统 / System | 安装包 / Package |\n| --- | --- |\n",
    );
    for manifest in data {
        let system = match manifest.target.as_str() {
            "aarch64-apple-darwin" => "macOS · Apple 芯片 / Apple silicon",
            "x86_64-apple-darwin" => "macOS · Intel",
            "x86_64-pc-windows-msvc" => "Windows · x64",
            "x86_64-unknown-linux-gnu" => "Linux · x64",
            _ => return Err("unsupported download target".into()),
        };
        for &format in package::formats(&manifest.target, true) {
            let artifact = manifest.artifact(format)?;
            let label = match format {
                Format::Dmg => "DMG",
                Format::Nsis => "Setup.exe",
                Format::Zip => "便携 ZIP / Portable ZIP",
                Format::TarGz => "tar.gz",
                Format::Deb => ".deb",
            };
            table.push_str(&format!(
                "| {system} | [{label}]({repository}/releases/download/{tag}/{}) |\n",
                artifact.file,
            ));
        }
    }
    let [zh, en] = package::guide_urls(tag);
    table.push_str(&format!("\n[此版本使用指南]({zh}) · [English guide]({en})"));
    Ok(table)
}

pub fn stage(
    version: &str,
    revision: &str,
    directory: &Path,
    distribution: Distribution,
) -> Result {
    let data = verify_release(directory, version, revision, distribution)?;
    let notes = preflight(version, revision)?;
    let tag = format!("v{version}");
    // Refuse replacement, including an existing unpublished draft/tag.
    if !output(Command::new("git").args([
        "ls-remote",
        "--tags",
        "origin",
        &format!("refs/tags/{tag}"),
    ]))?
    .is_empty()
    {
        return Err("version tag already exists; never replace a release".into());
    }
    let existing = api("releases?per_page=100")?;
    if existing
        .as_array()
        .ok_or("release list")?
        .iter()
        .any(|r| r["tag_name"] == tag)
    {
        return Err("release/draft already exists".into());
    }
    let mut body = String::new();
    if distribution == Distribution::Unverified {
        body.push_str(UNVERIFIED_NOTICE);
        body.push_str("\n\n");
    }
    body.push_str(&release_downloads(&data, &tag)?);
    body.push_str("\n\n");
    body.push_str(&notes);
    let mut notes_file = tempfile::NamedTempFile::new()?;
    std::io::Write::write_all(&mut notes_file, body.as_bytes())?;
    let mut command = Command::new("gh");
    command.args(["release", "create"]);
    if !release_version(version)?.pre.is_empty() {
        command.arg("--prerelease");
    }
    command
        .args([
            &tag,
            "--repo",
            REPOSITORY,
            "--draft",
            "--target",
            revision,
            "--title",
            &format!("Snip2Pin {version}"),
            "--notes-file",
        ])
        .arg(notes_file.path());
    for (file, _) in release_attachments(&data) {
        command.arg(directory.join(file));
    }
    execute(&mut command)
}

pub fn publish(
    version: &str,
    revision: &str,
    run_id: &str,
    directory: &Path,
    distribution: Distribution,
) -> Result {
    if std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
        || std::env::var("GITHUB_WORKFLOW").as_deref() != Ok("Manage release packages (manual)")
        || std::env::var("GITHUB_REF").as_deref() != Ok("refs/heads/main")
        || std::env::var("GITHUB_JOB").as_deref() != Ok("publish")
        || std::env::var("GITHUB_EVENT_NAME").as_deref() != Ok("workflow_dispatch")
    {
        return Err("publication is restricted to the manually approved GitHub workflow".into());
    }
    let data = verify_release(directory, version, revision, distribution)?;
    let source_notes = preflight(version, revision)?;
    check_run(run_id)?;
    let tag = format!("v{version}");
    let candidates = Path::new(".build/candidate-provenance").join(run_id);
    if candidates.exists() {
        std::fs::remove_dir_all(&candidates)?;
    }
    download_candidates(run_id, &candidates)?;
    for final_data in &data {
        let candidate = verify_candidate_for(
            &candidates.join(format!("candidate-{}", final_data.target)),
            &final_data.target,
            version,
            revision,
        )?;
        if final_data.candidate_sha256.as_deref()
            != Some(candidate.unsigned_archive()?.sha256.as_str())
        {
            return Err("final package is not linked to this candidate run".into());
        }
    }
    let refs = output(Command::new("git").args([
        "ls-remote",
        "--tags",
        "origin",
        &format!("refs/tags/{tag}"),
        &format!("refs/tags/{tag}^{{}}"),
    ]))?;
    if let Some(line) = refs.lines().last()
        && line.split_whitespace().next() != Some(revision)
    {
        return Err("existing version tag points to another commit".into());
    }
    // The REST tag endpoint returns published releases only. The CLI resolves
    // unpublished drafts too, including ones whose tag does not exist yet.
    let draft: Value = serde_json::from_str(&output(Command::new("gh").args([
        "release",
        "view",
        &tag,
        "--repo",
        REPOSITORY,
        "--json",
        "databaseId,tagName,isDraft,isPrerelease,targetCommitish,body,assets",
    ]))?)?;
    let prerelease = !release_version(version)?.pre.is_empty();
    if draft["isDraft"] != true
        || draft["isPrerelease"] != prerelease
        || draft["tagName"] != tag
        || draft["targetCommitish"] != revision
    {
        return Err("draft tag, source or publication state mismatch".into());
    }
    let notes = draft["body"]
        .as_str()
        .ok_or("missing draft release notes")?
        .replace("\r\n", "\n");
    if !notes.contains(source_notes.replace("\r\n", "\n").trim()) {
        return Err("draft is missing the reviewed release notes for this version".into());
    }
    if distribution == Distribution::Unverified && !notes.contains(UNVERIFIED_NOTICE) {
        return Err("unverified release must retain its bilingual trust/permission notice".into());
    }
    if !notes.contains(&release_downloads(&data, &tag)?) {
        return Err("draft download links differ from the verified packages".into());
    }
    verify_draft_assets(&draft, &data, directory)?;
    let id = draft["databaseId"]
        .as_u64()
        .filter(|id| *id > 0)
        .ok_or("missing draft release ID")?;
    execute(Command::new("gh").args([
        "api",
        "--silent",
        "--method",
        "PATCH",
        &format!("repos/{REPOSITORY}/releases/{id}"),
        "-F",
        "draft=false",
        "-f",
        if prerelease {
            "make_latest=false"
        } else {
            "make_latest=true"
        },
    ]))
}

/// Package digests are already verified. A manifest's digest comes from its file.
fn release_attachments(data: &[Manifest]) -> impl Iterator<Item = (String, Option<&str>)> {
    data.iter().flat_map(|manifest| {
        let packages = manifest
            .artifacts
            .iter()
            .map(|artifact| (artifact.file.clone(), Some(artifact.sha256.as_str())));
        packages.chain(std::iter::once((
            package::manifest_filename(&manifest.target),
            None,
        )))
    })
}

fn verify_draft_assets(draft: &Value, data: &[Manifest], directory: &Path) -> Result {
    let assets = draft["assets"].as_array().ok_or("draft assets")?;
    let attachments = release_attachments(data).collect::<Vec<_>>();
    if assets.len() != attachments.len() {
        return Err("unexpected draft assets".into());
    }
    for (file, package_sha256) in attachments {
        let sha256 = match package_sha256 {
            Some(sha256) => sha256.to_owned(),
            None => package::digest(&directory.join(&file))?,
        };
        let mut matching = assets.iter().filter(|asset| asset["name"] == file.as_str());
        let asset = matching
            .next()
            .ok_or_else(|| format!("draft asset missing: {file}"))?;
        if matching.next().is_some()
            || asset["state"] != "uploaded"
            || asset["digest"] != format!("sha256:{sha256}")
        {
            return Err(format!("draft asset differs from the verified file: {file}").into());
        }
    }
    Ok(())
}

fn check_run(run_id: &str) -> Result {
    if run_id.is_empty() || !run_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("invalid candidate run ID".into());
    }
    validate_candidate_run(&api(&format!("actions/runs/{run_id}"))?)
}

/// Generate local Arch packaging only after the exact assets are public.
pub fn aur_package(directory: &Path, destination: &Path) -> Result {
    let data = package::verify(directory)?
        .into_iter()
        .find(|data| data.target == "x86_64-unknown-linux-gnu")
        .ok_or("missing Linux package")?;
    if !data.final_package {
        return Err("AUR requires a final Linux package".into());
    }
    let artifact = data.artifact(package::Format::TarGz)?;
    let tag = format!("v{}", data.version);
    let release = api(&format!("releases/tags/{tag}"))?;
    let url = format!(
        "https://github.com/{REPOSITORY}/releases/download/{tag}/{}",
        artifact.file
    );
    validate_public_asset(&release, &tag, &artifact.file, &url)?;
    let refs = output(Command::new("git").args([
        "ls-remote",
        "--tags",
        "https://github.com/Idea2Crate/Snip2Pin.git",
        &format!("refs/tags/{tag}"),
        &format!("refs/tags/{tag}^{{}}"),
    ]))?;
    if refs
        .lines()
        .last()
        .and_then(|line| line.split_whitespace().next())
        != Some(data.revision.as_str())
    {
        return Err("public version tag source differs from final manifest".into());
    }
    if destination.exists() {
        return Err("AUR output directory already exists".into());
    }
    fs_download_check(&tag, &artifact.file, &artifact.sha256)?;
    crate::installers::aur(destination, &data.version, &url, &artifact.sha256)
}

fn validate_public_asset(release: &Value, tag: &str, file: &str, url: &str) -> Result {
    if release["draft"] != false || release["prerelease"] != false || release["tag_name"] != tag {
        return Err("AUR requires a public stable release".into());
    }
    let assets = release["assets"].as_array().ok_or("release assets")?;
    if assets
        .iter()
        .filter(|asset| asset["name"] == file && asset["browser_download_url"] == url)
        .count()
        != 1
    {
        return Err("public Linux asset name or URL mismatch".into());
    }
    Ok(())
}

fn fs_download_check(tag: &str, file: &str, checksum: &str) -> Result {
    let directory = Path::new(".build/aur-public-asset");
    if directory.exists() {
        return Err("AUR verification directory already exists".into());
    }
    std::fs::create_dir_all(directory)?;
    let result: Result = (|| {
        execute(
            Command::new("gh")
                .args([
                    "release",
                    "download",
                    tag,
                    "--repo",
                    REPOSITORY,
                    "--pattern",
                    file,
                    "--dir",
                ])
                .arg(directory),
        )?;
        if package::digest(&directory.join(file))? != checksum {
            return Err("public Linux asset differs from the verified final manifest".into());
        }
        Ok(())
    })();
    let cleanup = std::fs::remove_dir_all(directory);
    result?;
    cleanup?;
    Ok(())
}

pub fn verify_candidate(directory: &Path, target: &str) -> Result<Manifest> {
    verify_candidate_for(directory, target, &crate::version()?, &crate::revision()?)
}

fn verify_candidate_for(
    directory: &Path,
    target: &str,
    version: &str,
    revision: &str,
) -> Result<Manifest> {
    let candidate = package::verify_unsigned_candidate(directory)?;
    if candidate.target != target || candidate.version != version || candidate.revision != revision
    {
        return Err("candidate target/source/version mismatch".into());
    }
    Ok(candidate)
}

pub fn check_candidates(version: &str, revision: &str, run_id: &str) -> Result {
    preflight(version, revision)?;
    check_run(run_id)?;
    let directory = Path::new(".build/signing-candidates");
    if directory.exists() {
        return Err("candidate validation directory already exists".into());
    }
    download_candidates(run_id, directory)?;
    for target in TARGETS {
        verify_candidate_for(
            &directory.join(format!("candidate-{target}")),
            target,
            version,
            revision,
        )?;
    }
    Ok(())
}

fn download_candidates(run_id: &str, directory: &Path) -> Result {
    execute(
        Command::new("gh")
            .args([
                "run",
                "download",
                run_id,
                "--repo",
                REPOSITORY,
                "--pattern",
                "candidate-*",
                "--dir",
            ])
            .arg(directory),
    )
}

fn validate_candidate_run(run: &Value) -> Result {
    if run["head_branch"] != "main"
        || run["event"] != "workflow_dispatch"
        || run["path"] != ".github/workflows/candidates.yml"
        || run["conclusion"] != "success"
    {
        return Err("candidate run is not a successful manual main workflow".into());
    }
    // head_sha identifies the workflow definition, not necessarily its selected
    // source revision. Each original artifact's revision and digest are checked
    // against the final manifest below; main may have advanced in the meantime.
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ci_run(sha: &str) -> Value {
        serde_json::json!({"head_branch":"main", "head_sha":sha,
            "path":".github/workflows/ci.yml", "event":"push", "conclusion":"success"})
    }

    fn ci_page(runs: Vec<Value>, total: u64) -> Value {
        serde_json::json!({"workflow_runs": runs, "total_count": total})
    }

    #[test]
    fn main_ci_search_uses_history_when_the_sha_search_index_omits_a_completed_run() {
        let sha = "a".repeat(40);
        let found = successful_main_ci(&sha, |path| {
            // Reproduce the API discrepancy: the ordinary history includes the
            // successful run while a head_sha search returns an empty result.
            Ok(if path.contains("head_sha=") {
                ci_page(vec![], 0)
            } else {
                ci_page(vec![ci_run(&sha)], 1)
            })
        })
        .expect("CI API response");
        assert!(
            found,
            "an indexed SHA search must not hide the successful CI history"
        );
    }

    fn ci_page_number(path: &str) -> u64 {
        path.split(['?', '&'])
            .find_map(|field| field.strip_prefix("page="))
            .expect("page parameter")
            .parse()
            .expect("numeric page")
    }

    #[test]
    fn main_ci_search_finds_an_exact_manual_run_after_a_full_page_of_other_commits() {
        let sha = "a".repeat(40);
        let mut calls = Vec::new();
        let found = successful_main_ci(&sha, |path| {
            let page = ci_page_number(path);
            calls.push(page);
            Ok(match page {
                1 => ci_page(vec![ci_run(&"b".repeat(40)); CI_RUNS_PER_PAGE], 101),
                2 => {
                    let mut run = ci_run(&sha);
                    run["event"] = "workflow_dispatch".into();
                    ci_page(vec![run], 101)
                }
                _ => panic!("unexpected history page"),
            })
        })
        .expect("history");
        assert!(found);
        assert_eq!(calls, [1, 2]);
    }

    #[test]
    fn main_ci_search_stops_at_the_first_match_or_the_initial_history_boundary() {
        let sha = "a".repeat(40);
        for has_match in [false, true] {
            let mut calls = 0;
            let found = successful_main_ci(&sha, |_| {
                calls += 1;
                assert!(
                    calls <= 2,
                    "history growth must not make the scan unbounded"
                );
                let mut runs = vec![ci_run(&"b".repeat(40)); CI_RUNS_PER_PAGE];
                if has_match {
                    runs[0] = ci_run(&sha);
                }
                // Later responses report growth; keep the initial two-page bound.
                Ok(ci_page(runs, if calls == 1 { 200 } else { 10_000 }))
            })
            .expect("history");
            assert_eq!(found, has_match);
            assert_eq!(calls, if has_match { 1 } else { 2 });
        }
    }

    #[test]
    fn main_ci_search_rejects_other_sources_workflows_events_and_unsuccessful_runs() {
        let sha = "a".repeat(40);
        for (key, value) in [
            ("head_sha", "b".repeat(40)),
            ("head_branch", "feature".into()),
            ("path", ".github/workflows/other.yml".into()),
            ("event", "pull_request".into()),
            ("conclusion", "failure".into()),
            ("conclusion", "in_progress".into()),
        ] {
            let mut run = ci_run(&sha);
            run[key] = value.into();
            assert!(
                !successful_main_ci(&sha, |_| Ok(ci_page(vec![run.clone()], 1)))
                    .expect("nonmatching history")
            );
        }
        assert!(!successful_main_ci(&sha, |_| Ok(ci_page(vec![], 0))).expect("empty history"));
    }

    #[test]
    fn main_ci_search_fails_closed_on_malformed_responses_and_api_errors() {
        let sha = "a".repeat(40);
        for response in [
            serde_json::json!({"total_count": 1}),
            serde_json::json!({"workflow_runs": [ci_run(&sha)]}),
        ] {
            assert!(successful_main_ci(&sha, |_| Ok(response.clone())).is_err());
        }
        assert!(successful_main_ci(&sha, |_| Err("API unavailable".into())).is_err());
    }

    #[test]
    fn aur_requires_the_exact_public_stable_asset() {
        let url = "https://github.com/Idea2Crate/Snip2Pin/releases/download/v0.2.0/linux.tar.gz";
        let release = serde_json::json!({ "tag_name": "v0.2.0", "draft": false,
            "prerelease": false, "assets": [{ "name": "linux.tar.gz", "browser_download_url": url }] });
        validate_public_asset(&release, "v0.2.0", "linux.tar.gz", url).expect("public asset");
        for key in ["draft", "prerelease"] {
            let mut invalid = release.clone();
            invalid[key] = true.into();
            assert!(validate_public_asset(&invalid, "v0.2.0", "linux.tar.gz", url).is_err());
        }
        assert!(validate_public_asset(&release, "v0.2.1", "linux.tar.gz", url).is_err());
        assert!(validate_public_asset(&release, "v0.2.0", "other.tar.gz", url).is_err());
        assert!(
            validate_public_asset(
                &release,
                "v0.2.0",
                "linux.tar.gz",
                "https://example.com/other"
            )
            .is_err()
        );
        let mut duplicate = release.clone();
        duplicate["assets"]
            .as_array_mut()
            .expect("assets")
            .push(release["assets"][0].clone());
        assert!(validate_public_asset(&duplicate, "v0.2.0", "linux.tar.gz", url).is_err());
    }

    fn final_manifest(target: &str, revision: &str, distribution: Distribution) -> Manifest {
        Manifest {
            schema: 3,
            version: "0.2.0".into(),
            revision: revision.into(),
            target: target.into(),
            final_package: true,
            distribution: Some(distribution),
            artifacts: package::formats(target, true)
                .iter()
                .map(|&format| package::Artifact {
                    format,
                    file: package::artifact_filename("0.2.0", target, Some(distribution), format),
                    sha256: "b".repeat(64),
                })
                .collect(),
            candidate_sha256: Some("c".repeat(64)),
        }
    }

    fn write_final_fixture(directory: &Path, mut manifest: Manifest) -> Manifest {
        for artifact in &mut manifest.artifacts {
            let path = directory.join(&artifact.file);
            std::fs::write(&path, &artifact.file).expect("frozen package");
            artifact.sha256 = package::digest(&path).expect("package checksum");
        }
        std::fs::write(
            directory.join(format!("{}.json", manifest.target)),
            serde_json::to_vec(&manifest).expect("encode manifest"),
        )
        .expect("frozen manifest");
        manifest
    }

    #[test]
    fn download_index_links_every_package_for_the_exact_release_version() {
        let sha = "a".repeat(40);
        let data = TARGETS.map(|target| final_manifest(target, &sha, Distribution::Unverified));
        let table = release_downloads(&data, "v0.2.0").expect("download index");
        assert_eq!(table.matches("/releases/download/v0.2.0/").count(), 6);
        assert!(table.contains("| macOS · Apple 芯片 / Apple silicon | [DMG](https://github.com/Idea2Crate/Snip2Pin/releases/download/v0.2.0/Snip2Pin-0.2.0-aarch64-apple-darwin-unverified.dmg) |"));
        assert!(table.contains("/Snip2Pin/blob/v0.2.0/README.md)"));
        assert!(table.contains("/Snip2Pin/blob/v0.2.0/README.en.md)"));
        for manifest in &data {
            for artifact in &manifest.artifacts {
                assert!(table.contains(&format!("/releases/download/v0.2.0/{})", artifact.file)));
            }
        }
    }

    #[test]
    fn verified_candidate_rejects_wrong_source_and_tampered_archives() {
        let directory = tempfile::tempdir().expect("candidate fixture");
        let version = crate::version().expect("workspace version");
        let revision = crate::revision().expect("source revision");
        let target = TARGETS[0];
        let file = package::candidate_filename(&version, target);
        let payload = directory.path().join(&file);
        std::fs::write(&payload, b"candidate bytes").expect("candidate payload");
        let checksum = package::digest(&payload).expect("candidate checksum");
        let data = Manifest {
            schema: 3,
            version: version.clone(),
            revision: revision.clone(),
            target: target.into(),
            final_package: false,
            distribution: None,
            artifacts: vec![package::Artifact {
                format: package::Format::Zip,
                file: file.clone(),
                sha256: checksum.clone(),
            }],
            candidate_sha256: None,
        };
        std::fs::write(
            directory.path().join(format!("{target}.json")),
            serde_json::to_vec(&data).expect("manifest JSON"),
        )
        .expect("candidate manifest");

        let verified = verify_candidate(directory.path(), target).expect("valid candidate");
        let artifact = verified.unsigned_archive().expect("unsigned archive");
        assert_eq!(artifact.file, file);
        assert_eq!(artifact.sha256, checksum);
        assert!(verify_candidate(directory.path(), TARGETS[1]).is_err());
        assert!(verify_candidate_for(directory.path(), target, "0.0.0", &revision).is_err());
        assert!(verify_candidate_for(directory.path(), target, &version, &"0".repeat(40)).is_err());

        std::fs::write(payload, b"changed bytes").expect("tampered payload");
        assert!(verify_candidate(directory.path(), target).is_err());
    }

    #[test]
    fn draft_assets_must_match_the_native_verified_package_and_manifest_bytes() {
        let directory = tempfile::tempdir().expect("frozen files");
        let target = "x86_64-unknown-linux-gnu";
        let manifest = write_final_fixture(
            directory.path(),
            final_manifest(target, &"a".repeat(40), Distribution::Unverified),
        );
        let mut assets = Vec::new();
        for artifact in &manifest.artifacts {
            assets.push(serde_json::json!({
                "name": artifact.file, "state": "uploaded",
                "digest": format!("sha256:{}", artifact.sha256),
            }));
        }
        let file = format!("{target}.json");
        let path = directory.path().join(&file);
        let manifest_index = assets.len();
        assets.push(serde_json::json!({
            "name": file, "state": "uploaded",
            "digest": format!("sha256:{}", package::digest(&path).expect("manifest checksum")),
        }));
        let data = package::verify(directory.path()).expect("verified local files");
        let draft = serde_json::json!({ "assets": assets });
        verify_draft_assets(&draft, &data, directory.path()).expect("unchanged draft");

        let mut changed = draft.clone();
        changed["assets"][0]["digest"] = format!("sha256:{}", "d".repeat(64)).into();
        assert!(verify_draft_assets(&changed, &data, directory.path()).is_err());

        let mut no_manifest_hash = draft.clone();
        no_manifest_hash["assets"][manifest_index]["digest"] = Value::Null;
        assert!(verify_draft_assets(&no_manifest_hash, &data, directory.path()).is_err());

        let mut duplicate = draft;
        duplicate["assets"][1] = duplicate["assets"][0].clone();
        assert!(verify_draft_assets(&duplicate, &data, directory.path()).is_err());
    }

    #[test]
    fn candidate_run_can_build_a_main_ancestor_but_cannot_come_from_a_pr() {
        let mut run = serde_json::json!({"head_branch": "main", "event": "workflow_dispatch", "path": ".github/workflows/candidates.yml", "conclusion": "success", "head_sha": "b".repeat(40)});
        assert!(validate_candidate_run(&run).is_ok());
        run["event"] = "pull_request".into();
        assert!(validate_candidate_run(&run).is_err());
        run["event"] = "workflow_dispatch".into();
        run["head_branch"] = "feature".into();
        assert!(validate_candidate_run(&run).is_err());
    }

    #[test]
    fn release_inputs_reject_shell_and_ref_injection() {
        let sha = "a".repeat(40);
        assert!(validate_inputs("0.2.0", &sha).is_ok());
        assert!(validate_inputs("1.0.0-alpha.1", &sha).is_ok());
        for version in [
            "v0.2.0",
            "0.2.0-rc.01",
            "0.2.0+build",
            "01.2.3",
            "1.2.3;touch x",
            "../1.2.3",
        ] {
            assert!(validate_inputs(version, &sha).is_err());
        }
        assert!(validate_inputs("0.2.0", "main").is_err());
        assert!(validate_inputs("0.2.0", &"A".repeat(40)).is_err());
    }

    #[test]
    fn publication_requires_every_target_and_one_source_and_distribution() {
        let directory = tempfile::tempdir().expect("release files");
        let directory = directory.path();
        let sha = "a".repeat(40);
        for distribution in [Distribution::Signed, Distribution::Unverified] {
            for target in TARGETS {
                write_final_fixture(directory, final_manifest(target, &sha, distribution));
            }
            verify_release(directory, "0.2.0", &sha, distribution).expect("complete release");
        }
        let verify = || verify_release(directory, "0.2.0", &sha, Distribution::Unverified);
        let target = TARGETS[0];
        // Validation images and release images share a filename, but not a signing policy.
        write_final_fixture(directory, final_manifest(target, &sha, Distribution::AdHoc));
        assert!(verify().is_err());
        assert!(Distribution::parse("adhoc").is_err());
        write_final_fixture(
            directory,
            final_manifest(target, &"b".repeat(40), Distribution::Unverified),
        );
        assert!(verify().is_err());

        write_final_fixture(
            directory,
            final_manifest(target, &sha, Distribution::Signed),
        );
        assert!(verify().is_err());

        std::fs::remove_file(directory.join(format!("{target}.json"))).expect("remove manifest");
        assert!(verify().is_err());
    }
}
