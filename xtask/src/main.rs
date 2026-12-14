//! Repository checks and packaging; no GUI, desktop capture, or credentials.
mod build_paths;
mod icons;
mod installers;
mod messages;
mod notices;
mod ocr;
mod output_dir;
mod package;
mod preview;
mod release;
mod sizes;
// Keep xtask's tests inside the test binary. Integration-test targets make Cargo
// rebuild the normal executable, which Windows locks while `xtask check` runs.
#[cfg(test)]
mod ci_signing_tests;
#[cfg(test)]
mod root_tests;

use std::error::Error;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const WASM_TARGET: &str = "wasm32-unknown-unknown";
const WEB_PROFILE: &str = "web";
const APPLICATION_ARGS: [&str; 4] = ["--package", "snip2pin", "--bin", "snip2pin"];

fn main() {
    if let Err(error) = run() {
        eprintln!("xtask: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result {
    std::env::set_current_dir(root()?)?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["check"] => check(),
        ["lint"] => lint(),
        ["check-release-size", target] => sizes::check_release(target),
        ["icons"] => icons::generate(),
        ["preview-package"] => preview::package(),
        ["preview-site"] => preview::site(),
        ["preview-i18n"] => preview::i18n::write(),
        ["binary-path", target, profile] => {
            println!("{}", binary_path(target, profile)?.display());
            Ok(())
        }
        ["wasm-bindgen-version"] => {
            println!("{}", preview::wasm_bindgen_version()?);
            Ok(())
        }
        ["check-messages", base, head, title] => messages::check(base, head, title),
        ["candidate-check", version, revision, run_id] => release::check_candidates(version, revision, run_id),
        ["verify-candidate", directory, target] => release::verify_candidate(Path::new(directory), target).map(|_| ()),
        ["check-msrv"] => check_msrv(MsrvTarget::Native, false),
        ["check-msrv", "--install"] => check_msrv(MsrvTarget::Native, true),
        ["check-msrv", "--web"] => check_msrv(MsrvTarget::Web, false),
        ["check-msrv", "--web", "--install"] | ["check-msrv", "--install", "--web"] => {
            check_msrv(MsrvTarget::Web, true)
        }
        ["package", target, profile] => package::build(target, profile),
        ["bundle-macos", binary, destination, variant] => {
            package::macos_bundle(Path::new(binary), Path::new(destination), variant)
        }
        ["bundle-macos-dev", binary, destination, variant] => {
            package::macos_dev_bundle(Path::new(binary), Path::new(destination), variant)
        }
        ["verify", directory] => package::verify(Path::new(directory)).map(|_| ()),
        ["verify-release", version, revision, directory, distribution] => {
            let data = release::verify_release(Path::new(directory), version, revision, package::Distribution::parse(distribution)?)?;
            let artifact_count: usize = data.iter().map(|manifest| manifest.artifacts.len()).sum();
            println!("Verified Snip2Pin {version} ({distribution}): {artifact_count} artifacts across {} targets", data.len());
            Ok(())
        }
        ["verify-native", directory, target, distribution] => package::verify_native(Path::new(directory), target, package::Distribution::parse(distribution)?),
        ["prepare-unverified", candidate, destination, target] => package::prepare_unverified(Path::new(candidate), Path::new(destination), target),
        ["finalize", candidate, destination, distribution] => package::finalize(Path::new(candidate), Path::new(destination), package::Distribution::parse(distribution)?),
        ["dmg", app, destination] => package::create_dmg(Path::new(app), Path::new(destination)),
        ["prepare-linux", candidate, destination, distribution] => package::prepare_linux(
            Path::new(candidate),
            Path::new(destination),
            package::Distribution::parse(distribution)?,
        ),
        ["aur-package", directory, destination] => release::aur_package(Path::new(directory), Path::new(destination)),
        ["release-check", version, revision] => release::preflight(version, revision),
        ["stage", version, revision, directory, notes, distribution, "--confirm"] => {
            release::stage(version, revision, Path::new(directory), Path::new(notes), package::Distribution::parse(distribution)?)
        }
        ["publish", version, revision, run_id, directory, distribution, "--confirm"] => {
            release::publish(version, revision, run_id, Path::new(directory), package::Distribution::parse(distribution)?)
        }
        _ => Err("usage: cargo xtask check | lint | icons | preview-package | preview-site | preview-i18n | binary-path TARGET debug|release|web | wasm-bindgen-version | check-release-size TARGET | check-msrv [--web] [--install] | check-messages BASE_SHA HEAD_SHA PR_TITLE | candidate-check VERSION SHA RUN | verify-candidate DIR TARGET | package TARGET debug|release | bundle-macos BINARY DEST line|metal | verify DIR | verify-release VERSION SHA DIR signed|unverified | verify-native DIR TARGET signed|unverified | prepare-unverified CANDIDATE_DIR OUTPUT_DIR TARGET | prepare-linux CANDIDATE_DIR OUTPUT_DIR signed|unverified | dmg APP OUTPUT_DMG | finalize CANDIDATE_DIR OUTPUT_DIR signed|unverified | aur-package FINAL_DIR NEW_OUTPUT_DIR | release-check VERSION SHA | stage VERSION SHA DIR NOTES signed|unverified --confirm | publish VERSION SHA BUILD_RUN DIR signed|unverified --confirm".into()),
    }
}

fn cargo() -> Command {
    Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
}

fn root() -> Result<PathBuf> {
    // Cargo supplies this at runtime, including when a shared target directory
    // reuses an executable compiled in another worktree. Direct invocations use
    // their current directory instead. Never fall back to the build directory.
    let mut command = cargo();
    command.args(["locate-project", "--workspace", "--message-format", "plain"]);
    if let Some(directory) = std::env::var_os("CARGO_MANIFEST_DIR") {
        command
            .arg("--manifest-path")
            .arg(Path::new(&directory).join("Cargo.toml"));
    }
    let manifest = PathBuf::from(output(&mut command)?);
    let data: toml::Value = toml::from_str(&std::fs::read_to_string(&manifest)?)?;
    if !data.get("workspace").is_some_and(toml::Value::is_table)
        || data
            .get("package")
            .and_then(|package| package.get("name"))
            .and_then(toml::Value::as_str)
            != Some("snip2pin")
    {
        return Err("xtask must run in the Snip2Pin Cargo workspace".into());
    }
    // Cargo already returns an absolute workspace manifest. Preserve its native
    // spelling: canonicalize adds a Windows verbatim prefix that external tools
    // such as PowerShell cannot consistently resolve as a local script path.
    Ok(manifest
        .parent()
        .ok_or("Cargo workspace manifest has no parent directory")?
        .to_owned())
}

fn output(command: &mut Command) -> Result<String> {
    let result = command.output()?;
    if !result.status.success() {
        return Err(format!(
            "{command:?} failed: {}",
            String::from_utf8_lossy(&result.stderr)
        )
        .into());
    }
    Ok(String::from_utf8(result.stdout)?.trim().into())
}

fn application_build(target: &str, profile: &str) -> Command {
    let mut command = cargo();
    let profile = if profile == "debug" { "dev" } else { profile };
    command
        .args(["build", "--locked"])
        .args(APPLICATION_ARGS)
        .args(["--target", target, "--profile", profile]);
    command
}

fn binary_path(target: &str, profile: &str) -> Result<PathBuf> {
    let name = match (target, profile) {
        (WASM_TARGET, WEB_PROFILE) => "snip2pin.wasm",
        (target, "debug" | "release") if package::TARGETS.contains(&target) => {
            if target.contains("windows") {
                "snip2pin.exe"
            } else {
                "snip2pin"
            }
        }
        _ => return Err("unsupported target/profile".into()),
    };
    let metadata =
        output(cargo().args(["metadata", "--locked", "--no-deps", "--format-version", "1"]))?;
    let metadata: serde_json::Value = serde_json::from_str(&metadata)?;
    metadata["target_directory"]
        .as_str()
        .map(|directory| Path::new(directory).join(target).join(profile).join(name))
        .ok_or_else(|| "Cargo metadata is missing its target directory".into())
}

fn execute(command: &mut Command) -> Result {
    if !command.status()?.success() {
        return Err(format!("{command:?} failed").into());
    }
    Ok(())
}

fn manifest() -> Result<toml::Value> {
    Ok(toml::from_str(&std::fs::read_to_string("Cargo.toml")?)?)
}

fn version() -> Result<String> {
    Ok(manifest()?["package"]["version"]
        .as_str()
        .ok_or("missing version")?
        .into())
}

enum MsrvTarget {
    Native,
    Web,
}

fn check_msrv(target: MsrvTarget, install: bool) -> Result {
    let manifest = manifest()?;
    let minimum = manifest["package"]["rust-version"]
        .as_str()
        .ok_or("missing rust-version")?;
    if install
        && !Command::new("rustup")
            .args(["run", minimum, "cargo", "--version"])
            .output()?
            .status
            .success()
    {
        execute(Command::new("rustup").args([
            "toolchain",
            "install",
            minimum,
            "--profile",
            "minimal",
        ]))?;
    }
    let mut check = Command::new("rustup");
    check.args(["run", minimum, "cargo", "check", "--locked"]);
    match target {
        MsrvTarget::Native => {
            check.args(["--workspace", "--all-targets"]);
        }
        MsrvTarget::Web => {
            let installed = output(Command::new("rustup").args([
                "target",
                "list",
                "--toolchain",
                minimum,
                "--installed",
            ]))?;
            if !installed.lines().any(|target| target == WASM_TARGET) {
                if !install {
                    return Err(format!(
                        "Rust {minimum} lacks the {WASM_TARGET} target. Pass --install to install it."
                    )
                    .into());
                }
                execute(Command::new("rustup").args([
                    "target",
                    "add",
                    "--toolchain",
                    minimum,
                    WASM_TARGET,
                ]))?;
            }
            check.args(APPLICATION_ARGS).args(["--target", WASM_TARGET]);
        }
    }
    execute(&mut check)
}

fn revision() -> Result<String> {
    output(Command::new("git").args(["rev-parse", "HEAD"]))
}

fn check() -> Result {
    check_lfs_checkout()?;
    lint()?;
    execute(cargo().args(["test", "--locked", "--workspace"]))?;
    if cfg!(target_os = "macos") {
        execute(cargo().args([
            "test",
            "--locked",
            "--package",
            "snip2pin",
            "--features",
            "local-dev",
        ]))?;
    }
    // Windows cannot replace the running xtask executable.
    execute(cargo().args(["build", "--locked", "--workspace", "--exclude", "xtask"]))?;
    execute(Command::new("git").args(["lfs", "fsck"]))?;
    Ok(())
}

fn check_lfs_checkout() -> Result {
    const POINTER_HEADER: &[u8] = b"version https://git-lfs.github.com/spec/v1";
    let assets = output(Command::new("git").args(["lfs", "ls-files", "--name-only"]))?;
    let mut pending = Vec::new();
    for asset in assets.lines() {
        // The ls-files status marker also flags valid files whose size changed locally.
        let mut prefix = [0; POINTER_HEADER.len()];
        match File::open(asset).and_then(|mut file| file.read_exact(&mut prefix)) {
            Ok(()) if prefix == POINTER_HEADER => pending.push(asset),
            Err(error) if error.kind() == ErrorKind::NotFound => pending.push(asset),
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => {}
            Err(error) => return Err(format!("cannot read Git LFS asset {asset}: {error}").into()),
        }
    }
    if !pending.is_empty() {
        // Git LFS can still list paths from HEAD after a staged deletion or rename.
        let deleted = output(Command::new("git").args([
            "diff",
            "--cached",
            "--diff-filter=D",
            "--no-renames",
            "--name-only",
            "-z",
        ]))?;
        pending.retain(|asset| !deleted.split_terminator('\0').any(|path| path == *asset));
    }
    if !pending.is_empty() {
        return Err(format!(
            "Git LFS assets are missing from the working tree. Run `git lfs pull`, then retry:\n{}",
            pending.join("\n"),
        )
        .into());
    }
    Ok(())
}

fn lint() -> Result {
    for args in [
        vec!["fmt", "--all", "--", "--check"],
        vec![
            "clippy",
            "--locked",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    ] {
        execute(cargo().args(args))?;
    }
    execute(Command::new("git").args(["diff", "--check"]))?;
    execute(Command::new("git").args(["diff", "--cached", "--check"]))?;
    if cfg!(target_os = "macos") {
        execute(cargo().args([
            "clippy",
            "--locked",
            "--package",
            "snip2pin",
            "--features",
            "local-dev",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ]))?;
        for script in [
            "packaging/macos/build.sh",
            "packaging/macos/signing.sh",
            "packaging/macos/distribute.sh",
            "packaging/macos/ci-sign.sh",
            "packaging/macos/test-signing.sh",
        ] {
            execute(Command::new("bash").args(["-n", script]))?;
        }
        execute(Command::new("plutil").args(["-lint", "packaging/macos/Info.plist"]))?;
        execute(Command::new("xmllint").args(["--noout", "packaging/macos/DockMenu.xib"]))?;
        for locale in ["en", "zh-Hans"] {
            execute(Command::new("plutil").args([
                "-lint",
                &format!("packaging/macos/{locale}.lproj/InfoPlist.strings"),
            ]))?;
        }
        execute(Command::new("rustfmt").args(["--check", "packaging/macos/tests/signing.rs"]))?;
    }
    Ok(())
}

#[cfg(test)]
mod desktop_features_tests {
    #[test]
    fn hyperlink_commands_have_a_native_browser_backend() {
        let graph = crate::output(
            crate::cargo()
                .current_dir(crate::root().expect("workspace"))
                .args([
                    "tree",
                    "--locked",
                    "--package",
                    "snip2pin",
                    "--edges",
                    "features",
                    "--invert",
                    "egui-winit",
                    "--prefix",
                    "none",
                ]),
        )
        .expect("resolved application features");
        for feature in ["links", "webbrowser"] {
            assert!(
                graph
                    .lines()
                    .any(|line| line == format!("egui-winit feature {feature:?}")),
                "OpenUrl output needs the native {feature} adapter enabled"
            );
        }
    }
}
