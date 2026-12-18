use crate::{Result, application_build, binary_path, execute, manifest, output, revision, version};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const TARGETS: [&str; 4] = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
];

pub const LINUX_ICON_SIZE: u32 = 256;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Distribution {
    Signed,
    Unverified,
    // Only for credential-free macOS checks. Never accepted as a release input.
    AdHoc,
}

impl Distribution {
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "signed" => Ok(Self::Signed),
            "unverified" => Ok(Self::Unverified),
            _ => Err("distribution must be signed or unverified".into()),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub format: Format,
    pub file: String,
    pub sha256: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Zip,
    Dmg,
    Nsis,
    TarGz,
    Deb,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u8,
    pub version: String,
    pub revision: String,
    pub target: String,
    pub final_package: bool,
    pub distribution: Option<Distribution>,
    pub artifacts: Vec<Artifact>,
    pub candidate_sha256: Option<String>,
}

impl Manifest {
    pub fn validate(&self) -> Result {
        if self.schema != 3 || !TARGETS.contains(&self.target.as_str()) {
            return Err("unsupported package manifest".into());
        }
        crate::release::validate_inputs(&self.version, &self.revision)?;
        if self.final_package != self.distribution.is_some() {
            return Err("candidate/final distribution state mismatch".into());
        }
        if self.distribution == Some(Distribution::AdHoc) && !self.target.contains("apple") {
            return Err("ad-hoc validation requires a macOS target".into());
        }
        if self.final_package != self.candidate_sha256.is_some()
            || self
                .candidate_sha256
                .as_deref()
                .is_some_and(|hash| !valid_sha256(hash))
        {
            return Err("missing or invalid unsigned candidate provenance".into());
        }
        let formats = formats(&self.target, self.final_package);
        if self.artifacts.len() != formats.len() {
            return Err("incomplete or duplicate package formats".into());
        }
        for format in formats {
            let mut matching = self
                .artifacts
                .iter()
                .filter(|artifact| artifact.format == *format);
            let (Some(artifact), None) = (matching.next(), matching.next()) else {
                return Err("incomplete or duplicate package formats".into());
            };
            if artifact.file
                != artifact_filename(&self.version, &self.target, self.distribution, *format)
                || !valid_sha256(&artifact.sha256)
            {
                return Err("invalid package filename or checksum".into());
            }
        }
        Ok(())
    }

    pub fn artifact(&self, format: Format) -> Result<&Artifact> {
        self.artifacts
            .iter()
            .find(|a| a.format == format)
            .ok_or_else(|| "missing package format".into())
    }

    pub fn unsigned_archive(&self) -> Result<&Artifact> {
        match self.artifacts.as_slice() {
            [archive] if !self.final_package => Ok(archive),
            _ => Err("expected one unsigned candidate archive".into()),
        }
    }
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn formats(target: &str, final_package: bool) -> &'static [Format] {
    if !final_package {
        if target.contains("linux") {
            &[Format::TarGz]
        } else {
            &[Format::Zip]
        }
    } else if target.contains("apple") {
        &[Format::Dmg]
    } else if target.contains("windows") {
        &[Format::Zip, Format::Nsis]
    } else {
        &[Format::TarGz, Format::Deb]
    }
}

pub fn candidate_filename(version: &str, target: &str) -> String {
    artifact_filename(version, target, None, formats(target, false)[0])
}

pub fn artifact_filename(
    version: &str,
    target: &str,
    distribution: Option<Distribution>,
    format: Format,
) -> String {
    let suffix = match distribution {
        None => "-unsigned",
        Some(Distribution::Signed) => "",
        Some(Distribution::Unverified | Distribution::AdHoc) => "-unverified",
    };
    let extension = match format {
        Format::Zip => "zip",
        Format::Dmg => "dmg",
        Format::Nsis => "exe",
        Format::TarGz => "tar.gz",
        Format::Deb => "deb",
    };
    let installer = if format == Format::Nsis { "-Setup" } else { "" };
    format!("Snip2Pin-{version}-{target}{suffix}{installer}.{extension}")
}

pub fn digest(path: &Path) -> Result<String> {
    // Packages are small; the bound also rejects accidental large/non-package inputs.
    if fs::metadata(path)?.len() > 512 * 1024 * 1024 {
        return Err("package exceeds 512 MiB".into());
    }
    Ok(sha256(&fs::read(path)?))
}

pub(crate) fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) fn manifest_filename(target: &str) -> String {
    format!("{target}.json")
}

fn write_manifest(directory: &Path, data: &Manifest) -> Result {
    data.validate()?;
    fs::write(
        directory.join(manifest_filename(&data.target)),
        serde_json::to_vec_pretty(data)?,
    )?;
    Ok(())
}

pub fn verify(directory: &Path) -> Result<Vec<Manifest>> {
    let mut manifests = Vec::new();
    for target in TARGETS {
        let path = directory.join(manifest_filename(target));
        if !path.exists() {
            continue;
        }
        if !fs::symlink_metadata(&path)?.file_type().is_file() {
            return Err("package manifest must be a regular file".into());
        }
        let data: Manifest = serde_json::from_slice(&fs::read(path)?)?;
        data.validate()?;
        if data.target != target {
            return Err("package target mismatch".into());
        }
        for artifact in &data.artifacts {
            let path = directory.join(&artifact.file);
            let metadata = fs::symlink_metadata(&path)
                .map_err(|error| format!("could not inspect package {}: {error}", artifact.file))?;
            if !metadata.is_file() {
                return Err(format!("package must be a regular file: {}", artifact.file).into());
            }
            if digest(&path)? != artifact.sha256 {
                return Err(format!("package checksum mismatch: {}", artifact.file).into());
            }
        }
        manifests.push(data);
    }
    if manifests.is_empty() {
        return Err("no package manifests".into());
    }
    Ok(manifests)
}

pub fn verify_unsigned_candidate(directory: &Path) -> Result<Manifest> {
    let mut manifests = verify(directory)?.into_iter();
    let (Some(candidate), None) = (manifests.next(), manifests.next()) else {
        return Err("expected one unsigned candidate".into());
    };
    candidate.unsigned_archive()?;
    Ok(candidate)
}

/// Build and verify only the native application executable, without packaging.
pub fn build_binary(target: &str, profile: &str, revision: &str) -> Result<PathBuf> {
    let binary = binary_path(target, profile)?;
    native_host(target)?;
    let [zh, en] = guide_urls(revision);
    let mut build = application_build(target, profile);
    build
        .env("SNIP2PIN_HELP_URL", zh)
        .env("SNIP2PIN_HELP_URL_EN", en);
    let source_paths = (profile == "release")
        .then(crate::build_paths::BuildPaths::discover)
        .transpose()?;
    if let Some(paths) = &source_paths {
        paths.configure(&mut build);
    }
    execute(&mut build)?;
    if let Some(paths) = source_paths {
        paths.verify(&binary)?;
    }
    verify_version(&binary, &version()?)?;
    Ok(binary)
}

/// Construct the installed files without archiving, signing, or publishing them.
pub fn prepare_payload(binary: &Path, target: &str, payload: &Path, revision: &str) -> Result {
    if !TARGETS.contains(&target) {
        return Err("unsupported payload target".into());
    }
    fs::create_dir_all(payload)?;
    let executable = binary.file_name().ok_or("missing executable filename")?;
    if target.contains("apple") {
        macos_bundle_for(
            binary,
            &payload.join("Snip2Pin.app"),
            "line",
            false,
            revision,
        )?;
    } else {
        fs::copy(binary, payload.join(executable))?;
        crate::ocr::stage(payload)?;
        write_package_documents(payload, revision)?;
        crate::ocr::append_notice(&payload.join("THIRD_PARTY_NOTICES.txt"))?;
        if target.contains("linux") {
            linux_resources(Path::new("."), payload)?;
        }
    }
    Ok(())
}

pub fn guide_urls(revision: &str) -> [String; 2] {
    let repository = crate::release::REPOSITORY;
    ["README.md", "README.en.md"]
        .map(|file| format!("https://github.com/{repository}/blob/{revision}/{file}"))
}

fn version_core(version: &str) -> &str {
    version.split_once('-').map_or(version, |(core, _)| core)
}

fn write_package_documents(directory: &Path, revision: &str) -> Result {
    let manifest = manifest()?;
    let license = manifest["package"]
        .get("license-file")
        .and_then(|value| value.as_str())
        .unwrap_or("LICENSE");
    fs::copy(license, directory.join("LICENSE"))?;
    crate::notices::write(&directory.join("THIRD_PARTY_NOTICES.txt"))?;
    let [zh, en] = guide_urls(revision);
    let readme = include_str!("../../packaging/README.txt")
        .replace("{{GUIDE_URL}}", &zh)
        .replace("{{GUIDE_URL_EN}}", &en);
    fs::write(directory.join("README.txt"), readme)?;
    Ok(())
}

fn linux_resources(workspace: &Path, payload: &Path) -> Result {
    fs::copy(
        workspace.join("packaging/linux/io.github.Snip2Pin.Snip2Pin.desktop"),
        payload.join("io.github.Snip2Pin.Snip2Pin.desktop"),
    )?;
    // Export at a standard hicolor size; 1024x1024 is not registered by the theme.
    image::open(workspace.join("assets/icons/line.png"))?
        .resize_exact(
            LINUX_ICON_SIZE,
            LINUX_ICON_SIZE,
            image::imageops::FilterType::Lanczos3,
        )
        .save(payload.join("io.github.Snip2Pin.Snip2Pin.png"))?;
    Ok(())
}

pub fn build(target: &str, profile: &str) -> Result {
    let version = version()?;
    let revision = revision()?;
    crate::release::validate_inputs(&version, &revision)?;
    let binary = build_binary(target, profile, &revision)?;
    let destination = PathBuf::from(".build/packages").join(profile).join(target);
    crate::output_dir::replace(&destination, |staging| {
        let payload = staging.join("payload");
        prepare_payload(&binary, target, &payload, &revision)?;
        let file = candidate_filename(&version, target);
        let archive = staging.join(&file);
        if target.contains("apple") {
            execute(
                Command::new("ditto")
                    .args(["-c", "-k", "--sequesterRsrc", "--keepParent"])
                    .arg(payload.join("Snip2Pin.app"))
                    .arg(&archive),
            )?;
            execute(Command::new("unzip").arg("-tq").arg(&archive))?;
        } else if target.contains("linux") {
            execute(Command::new("ldd").arg(&binary))?;
            execute(
                Command::new("tar")
                    .arg("-czf")
                    .arg(&archive)
                    .arg("-C")
                    .arg(&payload)
                    .arg("."),
            )?;
            execute(Command::new("tar").arg("-tzf").arg(&archive))?;
        } else {
            // PowerShell receives paths as arguments, never interpolated script fragments.
            execute(
                Command::new("pwsh")
                    .args(["-NoProfile", "-File", "packaging/windows/archive.ps1"])
                    .arg(&payload)
                    .arg(&archive),
            )?;
        }
        crate::sizes::candidate(target, profile, &binary, &payload, &archive)?;
        write_manifest(
            staging,
            &Manifest {
                schema: 3,
                version,
                revision,
                target: target.into(),
                final_package: false,
                distribution: None,
                artifacts: vec![Artifact {
                    format: formats(target, false)[0],
                    file,
                    sha256: digest(&archive)?,
                }],
                candidate_sha256: None,
            },
        )?;
        verify(staging)?;
        Ok(())
    })?;
    println!("Candidate: {}", destination.display());
    Ok(())
}

pub fn macos_bundle(binary: &Path, destination: &Path, variant: &str) -> Result {
    macos_bundle_for(binary, destination, variant, false, "HEAD")
}

pub fn macos_dev_bundle(binary: &Path, destination: &Path, variant: &str) -> Result {
    crate::output_dir::replace(destination, |staging| {
        macos_bundle_for(binary, staging, variant, true, "HEAD")?;
        execute(
            Command::new("bash")
                .args(["packaging/macos/signing.sh", "--sign"])
                .arg(staging),
        )
    })
}

fn macos_bundle_for(
    binary: &Path,
    destination: &Path,
    variant: &str,
    local_dev: bool,
    revision: &str,
) -> Result {
    if !["line", "metal"].contains(&variant) {
        return Err("unknown icon".into());
    }
    let (name, id) = macos_identity(local_dev);
    // The executable and bundle must agree. In particular, release packaging
    // must never wrap a local development binary in the production identity.
    // Start with --version so older binaries also exit without opening a GUI.
    let binary_id = output(Command::new(binary).args(["--version", "--app-id"]))?;
    verify_macos_identity(&binary_id, local_dev)?;
    let resources = destination.join("Contents/Resources");
    fs::create_dir_all(&resources)?;
    execute(
        Command::new("xcrun")
            .args(["ibtool", "--minimum-deployment-target", "13.0", "--compile"])
            .arg(resources.join("DockMenu.nib"))
            .arg("packaging/macos/DockMenu.xib"),
    )
    .map_err(|error| format!("Dock menu compilation requires Xcode's ibtool: {error}"))?;
    fs::create_dir_all(destination.join("Contents/MacOS"))?;
    fs::copy(binary, destination.join("Contents/MacOS/snip2pin"))?;
    let plist = destination.join("Contents/Info.plist");
    fs::copy("packaging/macos/Info.plist", &plist)?;
    write_package_documents(&resources, revision)?;
    for locale in ["en", "zh-Hans"] {
        let directory = resources.join(format!("{locale}.lproj"));
        fs::create_dir_all(&directory)?;
        fs::copy(
            format!("packaging/macos/{locale}.lproj/InfoPlist.strings"),
            directory.join("InfoPlist.strings"),
        )?;
        if local_dev {
            macos_dev_localization(&directory.join("InfoPlist.strings"), locale)?;
        }
    }
    let icon = if variant == "line" {
        "AppIcon-Line"
    } else {
        "AppIcon-Metal"
    };
    let build = output(Command::new("git").args(["rev-list", "--count", "HEAD"]))?;
    let app_version = version()?;
    for (key, value) in [
        ("CFBundleName", name.into()),
        ("CFBundleDisplayName", name.into()),
        ("CFBundleIdentifier", id.into()),
        (
            "CFBundleShortVersionString",
            version_core(&app_version).into(),
        ),
        ("CFBundleVersion", build),
        ("CFBundleIconFile", icon.into()),
    ] {
        execute(
            Command::new("plutil")
                .args(["-replace", key, "-string", &value])
                .arg(&plist),
        )?;
    }
    let iconset = destination.join("AppIcon.iconset");
    fs::create_dir_all(&iconset)?;
    for size in [16_u32, 32, 128, 256, 512] {
        for (pixels, suffix) in [(size, ""), (size * 2, "@2x")] {
            execute(
                Command::new("sips")
                    .args(["-z", &pixels.to_string(), &pixels.to_string()])
                    .arg(format!("assets/icons/{variant}.png"))
                    .arg("--out")
                    .arg(iconset.join(format!("icon_{size}x{size}{suffix}.png"))),
            )?;
        }
    }
    execute(
        Command::new("iconutil")
            .args(["-c", "icns"])
            .arg(&iconset)
            .arg("-o")
            .arg(resources.join(format!("{icon}.icns"))),
    )?;
    fs::remove_dir_all(iconset)?;
    execute(Command::new("plutil").arg("-lint").arg(plist))?;
    Ok(())
}

fn macos_identity(local_dev: bool) -> (&'static str, &'static str) {
    if local_dev {
        ("Snip2Pin Dev", "io.github.Snip2Pin.Snip2Pin.dev")
    } else {
        ("Snip2Pin", "io.github.Snip2Pin.Snip2Pin")
    }
}

fn macos_dev_localization(path: &Path, locale: &str) -> Result {
    let (name, _) = macos_identity(true);
    let display_name = match locale {
        "zh-Hans" => format!("{name} · 截图置顶"),
        _ => name.into(),
    };
    // plutil cannot write the source OpenStep format. Convert the generated
    // copy to a supported bundle-resource format before changing the name.
    execute(
        Command::new("plutil")
            .args(["-convert", "binary1"])
            .arg(path),
    )?;
    execute(
        Command::new("plutil")
            .args(["-replace", "CFBundleDisplayName", "-string", &display_name])
            .arg(path),
    )
}

fn verify_macos_identity(binary_id: &str, local_dev: bool) -> Result {
    let (_, expected) = macos_identity(local_dev);
    if binary_id != expected {
        return Err(format!(
            "binary identity {binary_id:?} does not match bundle identity {expected}"
        )
        .into());
    }
    Ok(())
}

pub fn finalize(candidate: &Path, destination: &Path, distribution: Distribution) -> Result {
    let mut data = verify_unsigned_candidate(candidate)?;
    let candidate_hash = data.unsigned_archive()?.sha256.clone();
    let artifacts = formats(&data.target, true)
        .iter()
        .map(|format| {
            let file = artifact_filename(&data.version, &data.target, Some(distribution), *format);
            let path = destination.join(&file);
            if !fs::symlink_metadata(&path)?.file_type().is_file() {
                return Err("final artifact must be a regular file".into());
            }
            crate::sizes::final_artifact(&data.target, &file, &path)?;
            Ok(Artifact {
                format: *format,
                sha256: digest(&path)?,
                file,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    data.final_package = true;
    data.distribution = Some(distribution);
    data.artifacts = artifacts;
    data.candidate_sha256 = Some(candidate_hash);
    write_manifest(destination, &data)
}

pub fn check_unverified(candidate: &Path, destination: &Path, target: &str) -> Result {
    let distribution = if target.contains("apple") {
        Distribution::AdHoc
    } else {
        Distribution::Unverified
    };
    prepare(candidate, destination, target, distribution)?;
    verify_native(destination, target, distribution)
}

pub fn prepare_unverified(candidate: &Path, destination: &Path, target: &str) -> Result {
    if target.contains("apple") {
        return Err("macOS releases require the independent signing step".into());
    }
    prepare(candidate, destination, target, Distribution::Unverified)
}

pub fn prepare_linux(candidate: &Path, destination: &Path, distribution: Distribution) -> Result {
    prepare(
        candidate,
        destination,
        "x86_64-unknown-linux-gnu",
        distribution,
    )
}

fn prepare(
    candidate: &Path,
    destination: &Path,
    target: &str,
    distribution: Distribution,
) -> Result {
    let data = crate::release::verify_candidate(candidate, target)?;
    native_host(target)?;
    assemble_final(&data, destination, distribution, |staging| {
        if target.contains("apple") {
            let unpacked = tempfile::tempdir()?;
            execute(
                Command::new("ditto")
                    .args(["-x", "-k"])
                    .arg(candidate.join(&data.artifact(Format::Zip)?.file))
                    .arg(unpacked.path()),
            )?;
            let app = unpacked.path().join("Snip2Pin.app");
            // A bundle seal lets macOS verify integrity without asserting publisher trust.
            execute(
                Command::new("codesign")
                    .args([
                        "--force",
                        "--sign",
                        "-",
                        "--timestamp=none",
                        "--identifier",
                        "io.github.Snip2Pin.Snip2Pin",
                    ])
                    .arg(&app),
            )?;
            create_dmg(
                &app,
                &staging.join(artifact_filename(
                    &data.version,
                    target,
                    Some(distribution),
                    Format::Dmg,
                )),
            )?;
        } else if target.contains("windows") {
            // The script finalizes and writes the manifest after verifying its installer.
            return execute(
                Command::new("pwsh")
                    .args([
                        "-NoProfile",
                        "-File",
                        "packaging/windows/distribute.ps1",
                        "-Candidate",
                    ])
                    .arg(candidate)
                    .arg("-OutputDirectory")
                    .arg(staging)
                    .args(["-Distribution", "unverified"]),
            );
        } else {
            write_linux_packages(&data, candidate, staging, distribution)?;
        }
        finalize(candidate, staging, distribution)
    })
}

fn assemble_final(
    candidate: &Manifest,
    destination: &Path,
    distribution: Distribution,
    assemble: impl FnOnce(&Path) -> Result,
) -> Result {
    let manifest = format!("{}.json", candidate.target);
    let filenames = formats(&candidate.target, true)
        .iter()
        .map(|format| {
            artifact_filename(
                &candidate.version,
                &candidate.target,
                Some(distribution),
                *format,
            )
        })
        .chain([manifest])
        .collect::<Vec<_>>();
    fs::create_dir_all(destination)?;
    if let Some(name) = filenames
        .iter()
        .find(|name| destination.join(name).exists())
    {
        return Err(format!("refusing to replace an existing package file: {name}").into());
    }
    let staging = tempfile::Builder::new()
        .prefix(".final-")
        .tempdir_in(destination)?;
    assemble(staging.path())?;
    let data = verify(staging.path())?;
    let [ready] = data.as_slice() else {
        return Err("expected one final package manifest".into());
    };
    let candidate_hash = &candidate.unsigned_archive()?.sha256;
    if ready.target != candidate.target
        || ready.version != candidate.version
        || ready.revision != candidate.revision
        || ready.distribution != Some(distribution)
        || ready.candidate_sha256.as_deref() != Some(candidate_hash.as_str())
    {
        return Err("final package does not match the candidate and distribution".into());
    }

    // Next to the staged files, moves do not cross a filesystem boundary.
    // Put the manifest in place last, once every file it refers to is available.
    let mut moved = Vec::new();
    for name in filenames {
        let path = destination.join(&name);
        let result = tempfile::TempPath::try_from_path(staging.path().join(&name))
            .and_then(|file| file.persist_noclobber(&path).map_err(|error| error.error));
        if let Err(error) = result {
            let cleanup = moved.iter().try_for_each(fs::remove_file);
            cleanup.map_err(|cleanup| {
                format!("could not move {name}: {error}; cleanup failed: {cleanup}")
            })?;
            return Err(format!("could not move {name}: {error}").into());
        }
        moved.push(path);
    }
    Ok(())
}

const DMG_GUIDE: &str = "安装说明 - Install.txt";

pub fn create_dmg(app: &Path, destination: &Path) -> Result {
    if destination.exists() {
        return Err("refusing to replace a disk image".into());
    }
    let staging = tempfile::tempdir()?;
    fs::copy(
        app.join("Contents/Resources/README.txt"),
        staging.path().join(DMG_GUIDE),
    )?;
    execute(
        Command::new("ditto")
            .arg(app)
            .arg(staging.path().join("Snip2Pin.app")),
    )?;
    #[cfg(unix)]
    std::os::unix::fs::symlink("/Applications", staging.path().join("Applications"))?;
    // A transport image must not inherit the host filesystem. APFS image
    // auto-sizing can exhaust the image while copying a real application.
    execute(
        Command::new("hdiutil")
            .args([
                "create",
                "-fs",
                "HFS+",
                "-format",
                "UDZO",
                "-volname",
                "Snip2Pin",
                "-srcfolder",
            ])
            .arg(staging.path())
            .arg(destination),
    )?;
    Ok(())
}

fn write_linux_packages(
    data: &Manifest,
    candidate: &Path,
    destination: &Path,
    distribution: Distribution,
) -> Result {
    let archive = destination.join(artifact_filename(
        &data.version,
        &data.target,
        Some(distribution),
        Format::TarGz,
    ));
    fs::copy(
        candidate.join(&data.artifact(Format::TarGz)?.file),
        &archive,
    )?;
    let unpacked = tempfile::tempdir()?;
    execute(
        Command::new("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(unpacked.path()),
    )?;
    crate::installers::debian(unpacked.path(), destination, data, distribution)
}

fn native_host(target: &str) -> Result {
    let host = output(Command::new("rustc").arg("-vV"))?;
    if !TARGETS.contains(&target) || !host.contains(target) {
        return Err("package checks require a supported native runner".into());
    }
    Ok(())
}

pub(crate) fn verify_license_notices(directory: &Path) -> Result {
    for file in ["LICENSE", "THIRD_PARTY_NOTICES.txt"] {
        let path = directory.join(file);
        let metadata = fs::symlink_metadata(&path)?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err(format!("package notice must be a nonempty regular file: {file}").into());
        }
    }
    Ok(())
}

fn verify_help_links(binary: &Path, resources: &Path, revision: &str) -> Result {
    let readme = resources.join("README.txt");
    if !fs::symlink_metadata(&readme)?.is_file() {
        return Err("expected a regular README.txt".into());
    }
    let readme = fs::read_to_string(readme)?;
    let binary = fs::read(binary)?;
    for guide in guide_urls(revision) {
        if !readme.lines().any(|line| line == guide) {
            return Err(format!("packaged README is missing {guide}").into());
        }
        if !binary
            .windows(guide.len())
            .any(|bytes| bytes == guide.as_bytes())
        {
            return Err(format!("packaged executable is missing {guide}").into());
        }
    }
    Ok(())
}

fn verify_native_payload(binary: &Path, resources: &Path, manifest: &Manifest) -> Result {
    verify_license_notices(resources)?;
    if !manifest.target.contains("apple") {
        crate::ocr::verify(&resources.join(crate::ocr::DIRECTORY))?;
    }
    verify_help_links(binary, resources, &manifest.revision)?;
    verify_version(binary, &manifest.version)
}

pub fn verify_native(directory: &Path, target: &str, distribution: Distribution) -> Result {
    let data = verify(directory)?
        .into_iter()
        .find(|d| d.target == target)
        .ok_or("missing native package")?;
    if !data.final_package || data.distribution != Some(distribution) {
        return Err("candidate or unexpected distribution mode".into());
    }
    if data.revision != revision()? || data.version != version()? {
        return Err("final package source differs from the selected commit".into());
    }
    native_host(target)?;
    let verification = tempfile::tempdir()?;
    let unpacked = verification.path().join("unpacked");
    if !target.contains("windows") {
        fs::create_dir_all(&unpacked)?;
    }
    let archive = directory
        .join(&data.artifact(formats(target, true)[0])?.file)
        .canonicalize()?;
    let mut mounted = None;
    if target.contains("apple") {
        if distribution == Distribution::Signed {
            execute(Command::new("codesign").args(["--verify", "--strict", "-R", "=anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"]).arg(&archive))?;
            execute(
                Command::new("xcrun")
                    .args(["stapler", "validate"])
                    .arg(&archive),
            )?;
            execute(
                Command::new("spctl")
                    .args([
                        "--assess",
                        "--type",
                        "open",
                        "--context",
                        "context:primary-signature",
                    ])
                    .arg(&archive),
            )?;
        }
        execute(
            Command::new("hdiutil")
                .args([
                    "attach",
                    "-readonly",
                    "-nobrowse",
                    "-noautoopen",
                    "-mountpoint",
                ])
                .arg(&unpacked)
                .arg(&archive),
        )?;
        mounted = Some(MountedImage(unpacked.clone()));
        let app = unpacked.join("Snip2Pin.app");
        if fs::read_link(unpacked.join("Applications"))? != Path::new("/Applications") {
            return Err("disk image Applications link mismatch".into());
        }
        execute(
            Command::new("codesign")
                .args(["--verify", "--strict"])
                .arg(&app),
        )?;
        if distribution == Distribution::Signed {
            execute(Command::new("codesign").args(["--verify", "--strict", "-R", "=anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"]).arg(&app))?;
            execute(
                Command::new("xcrun")
                    .args(["stapler", "validate"])
                    .arg(&app),
            )?;
            execute(
                Command::new("spctl")
                    .args(["--assess", "--type", "execute"])
                    .arg(&app),
            )?;
        } else if distribution == Distribution::Unverified {
            execute(
                Command::new("bash")
                    .args(["packaging/macos/self-sign.sh", "--verify"])
                    .arg(&app),
            )?;
        } else {
            let signature = Command::new("codesign")
                .args(["--display", "--verbose=2"])
                .arg(&app)
                .output()?;
            if !signature.status.success()
                || !String::from_utf8_lossy(&signature.stderr)
                    .lines()
                    .any(|line| line == "Signature=adhoc")
            {
                return Err("macOS validation requires an ad-hoc bundle seal".into());
            }
        }
        let plist = app.join("Contents/Info.plist");
        if !app.join("Contents/Resources/DockMenu.nib").exists() {
            return Err("macOS package is missing its native Dock menu".into());
        }
        let resources = app.join("Contents/Resources");
        if fs::read(unpacked.join(DMG_GUIDE))? != fs::read(resources.join("README.txt"))? {
            return Err("disk image guide differs from the bundled instructions".into());
        }
        for locale in ["en", "zh-Hans"] {
            let strings = app.join(format!(
                "Contents/Resources/{locale}.lproj/InfoPlist.strings"
            ));
            execute(Command::new("plutil").arg("-lint").arg(strings))?;
        }
        let id = output(
            Command::new("plutil")
                .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
                .arg(&plist),
        )?;
        let version = output(
            Command::new("plutil")
                .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
                .arg(&plist),
        )?;
        if id != "io.github.Snip2Pin.Snip2Pin" || version != version_core(&data.version) {
            return Err("bundle metadata mismatch".into());
        }
        let binary = app.join("Contents/MacOS/snip2pin");
        let architecture = if target.starts_with("aarch64") {
            "arm64"
        } else {
            "x86_64"
        };
        execute(
            Command::new("lipo")
                .arg(&binary)
                .args(["-verify_arch", architecture]),
        )?;
        verify_native_payload(&binary, &resources, &data)?;
        crate::sizes::verified_payload(target, "DMG", &binary, &app)?;
    } else if target.contains("windows") {
        execute(
            Command::new("pwsh")
                .args(["-NoProfile", "-File", "packaging/windows/verify.ps1"])
                .arg(&archive)
                .arg("-Installer")
                .arg(
                    directory
                        .join(&data.artifact(Format::Nsis)?.file)
                        .canonicalize()?,
                )
                .arg("-Destination")
                .arg(&unpacked)
                .arg("-InstallSmoke")
                .arg("-Distribution")
                .arg(if distribution == Distribution::Signed {
                    "signed"
                } else {
                    "unverified"
                }),
        )?;
        let binary = unpacked.join("snip2pin.exe");
        verify_native_payload(&binary, &unpacked, &data)?;
        crate::sizes::verified_payload(target, "ZIP", &binary, &unpacked)?;
    } else {
        execute(
            Command::new("tar")
                .arg("-xzf")
                .arg(&archive)
                .arg("-C")
                .arg(&unpacked),
        )?;
        let binary = unpacked.join("snip2pin");
        verify_native_payload(&binary, &unpacked, &data)?;
        let dependencies = output(Command::new("ldd").arg(&binary))?;
        if dependencies.contains("not found") {
            return Err("unresolved Linux runtime dependency".into());
        }
        let deb = verification.path().join("debian");
        crate::installers::verify_debian(directory, &unpacked, &deb, &data)?;
        crate::sizes::verified_payload(target, "tar.gz", &binary, &unpacked)?;
        crate::sizes::verified_payload(target, "deb", &deb.join("usr/bin/snip2pin"), &deb)?;
    }
    if let Some(image) = mounted {
        image.detach()?;
    }
    verification.close()?;
    Ok(())
}

struct MountedImage(PathBuf);

impl MountedImage {
    fn detach(mut self) -> Result {
        self.unmount()?;
        self.0.clear();
        Ok(())
    }

    fn unmount(&self) -> Result {
        execute(Command::new("hdiutil").arg("detach").arg(&self.0)).or_else(|_| {
            // Verification owns this temporary read-only volume. macOS can
            // briefly hold it open after the executable exits.
            execute(
                Command::new("hdiutil")
                    .args(["detach", "-force"])
                    .arg(&self.0),
            )
        })
    }
}

impl Drop for MountedImage {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = self.unmount();
        }
    }
}

fn verify_version(binary: &Path, version: &str) -> Result {
    if output(Command::new(binary).arg("--version"))? != format!("Snip2Pin {version}") {
        return Err("packaged executable version mismatch".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "macos")]
    #[test]
    fn development_localizations_accept_source_strings_and_preserve_permission_text() {
        let directory = tempfile::tempdir().expect("isolated localized resources");
        for (locale, name) in [
            ("en", "Snip2Pin Dev"),
            ("zh-Hans", "Snip2Pin Dev · 截图置顶"),
        ] {
            let source = crate::root()
                .unwrap()
                .join(format!("packaging/macos/{locale}.lproj/InfoPlist.strings"));
            let resource = directory.path().join(format!("{locale}.strings"));
            std::fs::copy(&source, &resource).unwrap();
            let read = |path: &std::path::Path, key: &str| {
                crate::output(
                    std::process::Command::new("plutil")
                        .args(["-extract", key, "raw", "-o", "-"])
                        .arg(path),
                )
                .unwrap()
            };
            let description = read(&source, "NSScreenCaptureUsageDescription");
            super::macos_dev_localization(&resource, locale)
                .expect("convert and name generated resource");
            assert_eq!(read(&resource, "CFBundleDisplayName"), name);
            assert_eq!(
                read(&resource, "NSScreenCaptureUsageDescription"),
                description
            );
        }
    }

    #[test]
    fn macos_packaging_rejects_crossed_development_and_production_identities() {
        assert!(super::verify_macos_identity("io.github.Snip2Pin.Snip2Pin", false).is_ok());
        assert!(super::verify_macos_identity("io.github.Snip2Pin.Snip2Pin.dev", true).is_ok());
        assert!(super::verify_macos_identity("io.github.Snip2Pin.Snip2Pin.dev", false).is_err());
        assert!(super::verify_macos_identity("io.github.Snip2Pin.Snip2Pin", true).is_err());
        assert!(super::verify_macos_identity("", false).is_err());
        assert!(super::verify_macos_identity("other.application", true).is_err());
        assert!(super::verify_macos_identity("Snip2Pin 0.9.0", false).is_err());
    }

    use super::*;

    #[test]
    fn linux_desktop_resources_export_the_icon_at_its_installed_theme_size() {
        let directory = tempfile::tempdir().expect("Linux resource fixture");
        linux_resources(&crate::root().expect("workspace"), directory.path())
            .expect("export Linux desktop resources");
        let pixels = image::open(directory.path().join("io.github.Snip2Pin.Snip2Pin.png"))
            .expect("valid PNG");
        assert_eq!(
            (pixels.width(), pixels.height()),
            (LINUX_ICON_SIZE, LINUX_ICON_SIZE)
        );
        let desktop =
            fs::read_to_string(directory.path().join("io.github.Snip2Pin.Snip2Pin.desktop"))
                .expect("desktop entry");
        assert!(
            desktop
                .lines()
                .any(|line| line == "Icon=io.github.Snip2Pin.Snip2Pin")
        );
    }

    fn final_fixture(target: &str) -> Manifest {
        Manifest {
            schema: 3,
            version: "0.2.0".into(),
            revision: "a".repeat(40),
            target: target.into(),
            final_package: true,
            distribution: Some(Distribution::Unverified),
            candidate_sha256: Some("c".repeat(64)),
            artifacts: formats(target, true)
                .iter()
                .map(|format| Artifact {
                    format: *format,
                    file: artifact_filename(
                        "0.2.0",
                        target,
                        Some(Distribution::Unverified),
                        *format,
                    ),
                    sha256: "b".repeat(64),
                })
                .collect(),
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn disk_image_contains_generated_app_and_applications_link_without_opening_finder() {
        let directory = tempfile::tempdir().expect("disk image fixture");
        let app = directory.path().join("fixture.app");
        fs::create_dir_all(app.join("Contents/Resources")).expect("fixture app");
        fs::write(app.join("Contents/Resources/README.txt"), b"install guide").expect("guide");
        fs::write(app.join("Contents/payload"), b"inert fixture").expect("payload");
        let image = directory.path().join("fixture.dmg");
        create_dmg(&app, &image).expect("create generated disk image");
        assert!(create_dmg(&app, &image).is_err());
        let mount = directory.path().join("mount");
        fs::create_dir(&mount).expect("mount directory");
        execute(
            Command::new("hdiutil")
                .args([
                    "attach",
                    "-readonly",
                    "-nobrowse",
                    "-noautoopen",
                    "-mountpoint",
                ])
                .arg(&mount)
                .arg(&image),
        )
        .expect("read-only fixture mount");
        let mounted = MountedImage(mount.clone());
        assert_eq!(
            fs::read(mount.join(DMG_GUIDE)).expect("guide"),
            b"install guide"
        );
        assert_eq!(
            fs::read(mount.join("Snip2Pin.app/Contents/payload")).expect("mounted payload"),
            b"inert fixture"
        );
        assert_eq!(
            fs::read_link(mount.join("Applications")).expect("Applications link"),
            Path::new("/Applications")
        );
        mounted.detach().expect("detach fixture image");
    }

    #[test]
    fn final_manifests_require_each_native_format_exactly_once() {
        for target in TARGETS {
            let valid = final_fixture(target);
            valid.validate().expect("complete native formats");
            let mut missing = final_fixture(target);
            missing.artifacts.pop();
            assert!(missing.validate().is_err());
            let mut extra = final_fixture(target);
            extra.artifacts.push(Artifact {
                format: Format::Dmg,
                file: "extra.dmg".into(),
                sha256: "b".repeat(64),
            });
            assert!(extra.validate().is_err());
            let mut wrong = final_fixture(target);
            wrong.artifacts[0].format = Format::Nsis;
            assert!(wrong.validate().is_err());
            let mut bad_hash = final_fixture(target);
            bad_hash.artifacts[0].sha256 = "z".repeat(64);
            assert!(bad_hash.validate().is_err());
            let mut bad_source = final_fixture(target);
            bad_source.revision = "main".into();
            assert!(bad_source.validate().is_err());
            if valid.artifacts.len() > 1 {
                let mut duplicate = final_fixture(target);
                duplicate.artifacts[1].format = duplicate.artifacts[0].format;
                assert!(duplicate.validate().is_err());
            }
        }
    }

    #[test]
    fn verification_checks_every_final_artifact() {
        let directory = tempfile::tempdir().expect("fixture");
        let mut data = final_fixture(TARGETS[2]);
        for artifact in &mut data.artifacts {
            let path = directory.path().join(&artifact.file);
            fs::write(&path, artifact.file.as_bytes()).expect("artifact");
            artifact.sha256 = digest(&path).expect("digest");
        }
        write_manifest(directory.path(), &data).expect("manifest");
        verify(directory.path()).expect("all valid");
        let installer = directory
            .path()
            .join(&data.artifact(Format::Nsis).expect("installer").file);
        fs::write(&installer, b"tampered").expect("tamper");
        assert!(verify(directory.path()).is_err());
        fs::remove_file(&installer).expect("remove installer");
        assert!(verify(directory.path()).is_err());
        #[cfg(unix)]
        {
            let target = directory.path().join("outside.exe");
            fs::write(&target, b"payload").expect("external artifact");
            std::os::unix::fs::symlink(target, installer).expect("symlink artifact");
            assert!(verify(directory.path()).is_err());
        }
    }

    #[test]
    fn sha256_matches_known_vectors_with_lowercase_and_leading_zeroes() {
        let directory = tempfile::tempdir().expect("fixture");
        let file = directory.path().join("payload");
        for (input, expected) in [
            (
                "",
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ),
            (
                "abc",
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ),
        ] {
            fs::write(&file, input).expect("payload");
            assert_eq!(digest(&file).expect("SHA-256"), expected);
        }
    }

    #[test]
    fn manifest_rejects_path_traversal_and_unknown_targets() {
        let mut data = final_fixture(TARGETS[0]);
        data.artifacts[0].file = "../secret.key".into();
        assert!(data.validate().is_err());
        let mut data = final_fixture(TARGETS[0]);
        data.target = "unknown".into();
        assert!(data.validate().is_err());
    }

    #[test]
    fn distribution_state_and_filename_cannot_be_silently_relabelled() {
        let mut data = final_fixture(TARGETS[0]);
        data.distribution = Some(Distribution::Signed);
        assert!(data.validate().is_err());
        data.distribution = None;
        assert!(data.validate().is_err());
        assert!(Distribution::parse("automatic-fallback").is_err());
        data.distribution = Some(Distribution::Unverified);
        data.schema = 1;
        assert!(data.validate().is_err());
    }

    #[test]
    fn final_packages_can_retry_without_overwriting_existing_files() {
        let directory = tempfile::tempdir().expect("fixture");
        let candidate = directory.path().join("candidate");
        let final_dir = directory.path().join("final");
        fs::create_dir_all(&candidate).expect("candidate directory");
        fs::create_dir_all(&final_dir).expect("final directory");
        let file = candidate_filename("0.2.0", TARGETS[3]);
        fs::write(candidate.join(&file), b"original").expect("payload");
        let data = Manifest {
            schema: 3,
            version: "0.2.0".into(),
            revision: "a".repeat(40),
            target: TARGETS[3].into(),
            final_package: false,
            distribution: None,
            artifacts: vec![Artifact {
                format: Format::TarGz,
                sha256: digest(&candidate.join(&file)).expect("candidate digest"),
                file,
            }],
            candidate_sha256: None,
        };
        write_manifest(&candidate, &data).expect("manifest");
        assert_eq!(verify(&candidate).expect("valid").len(), 1);
        let mode = Distribution::Signed;
        let filename = |format| artifact_filename(&data.version, &data.target, Some(mode), format);
        let portable = filename(Format::TarGz);
        let deb = filename(Format::Deb);
        let unrelated = final_dir.join("other-target.txt");
        fs::write(&unrelated, b"untouched").expect("other output");
        let assemble = |staging: &Path| -> Result {
            fs::write(staging.join(&portable), b"portable payload")?;
            fs::write(staging.join(&deb), b"installer payload")?;
            finalize(&candidate, staging, mode)
        };

        assert!(
            assemble_final(&data, &final_dir, mode, |staging| {
                fs::write(staging.join(&portable), b"portable payload")?;
                Err("Debian package build failed".into())
            })
            .is_err()
        );
        assert_eq!(fs::read_dir(&final_dir).unwrap().count(), 1);

        assert!(
            assemble_final(&data, &final_dir, mode, |staging| {
                assemble(staging)?;
                fs::write(final_dir.join(&deb), b"concurrent file")?;
                Ok(())
            })
            .is_err()
        );
        assert!(!final_dir.join(&portable).exists());
        assert_eq!(fs::read(final_dir.join(&deb)).unwrap(), b"concurrent file");
        assert!(verify(&final_dir).is_err());

        fs::remove_file(final_dir.join(&deb)).expect("remove conflict");
        assemble_final(&data, &final_dir, mode, assemble).expect("retry");
        assert_eq!(fs::read(unrelated).unwrap(), b"untouched");
        let final_data = verify(&final_dir).expect("final manifest");
        assert_eq!(
            final_data[0].candidate_sha256.as_deref(),
            Some(data.artifacts[0].sha256.as_str())
        );
        assert_ne!(final_data[0].artifacts[0].sha256, data.artifacts[0].sha256);
        assert!(verify_unsigned_candidate(&final_dir).is_err());
        fs::write(candidate.join(&data.artifacts[0].file), b"tampered").expect("tamper");
        assert!(verify(&candidate).is_err());
    }
}
