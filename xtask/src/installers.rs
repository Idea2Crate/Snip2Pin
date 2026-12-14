//! Small native format adapters; all files derive from the verified candidate.
use crate::package::{self, Distribution, Format, Manifest};
use crate::{Result, execute, ocr, output};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const DEBIAN_DOCS: &str = "usr/share/doc/snip2pin";

fn linux_icon_directory() -> String {
    let size = package::LINUX_ICON_SIZE;
    format!("usr/share/icons/hicolor/{size}x{size}/apps")
}

fn debian_files() -> impl Iterator<Item = (PathBuf, PathBuf)> {
    let docs = Path::new(DEBIAN_DOCS);
    [
        ("snip2pin", "usr/bin/snip2pin".into()),
        (
            "io.github.Snip2Pin.Snip2Pin.desktop",
            "usr/share/applications/io.github.Snip2Pin.Snip2Pin.desktop".into(),
        ),
        (
            "io.github.Snip2Pin.Snip2Pin.png",
            Path::new(&linux_icon_directory()).join("io.github.Snip2Pin.Snip2Pin.png"),
        ),
        ("LICENSE", docs.join("LICENSE")),
        ("README.txt", docs.join("README.txt")),
        (
            "THIRD_PARTY_NOTICES.txt",
            docs.join("THIRD_PARTY_NOTICES.txt"),
        ),
    ]
    .into_iter()
    .map(|(source, destination)| (PathBuf::from(source), destination))
    .chain(ocr::NAMES.map(|name| {
        (
            Path::new(ocr::DIRECTORY).join(name),
            Path::new("usr").join(ocr::SYSTEM_DIRECTORY).join(name),
        )
    }))
}

fn debian_copyright(payload: &Path, revision: &str) -> Result<String> {
    let repository = crate::release::REPOSITORY;
    let license = fs::read_to_string(payload.join("LICENSE"))?;
    let notices = fs::read_to_string(payload.join("THIRD_PARTY_NOTICES.txt"))?;
    Ok(format!(
        "Upstream source: https://github.com/{repository}/tree/{revision}\nUpstream contact: https://github.com/{repository}/issues\n\n{license}\n\n{notices}",
    ))
}

fn stage_debian_payload(payload: &Path, root: &Path, revision: &str) -> Result {
    package::verify_license_notices(payload)?;
    for (source, destination) in debian_files() {
        let installed = root.join(destination);
        fs::create_dir_all(
            installed
                .parent()
                .expect("Debian file has a parent directory"),
        )?;
        fs::copy(payload.join(source), installed)?;
    }
    fs::write(
        root.join(DEBIAN_DOCS).join("copyright"),
        debian_copyright(payload, revision)?,
    )?;
    Ok(())
}

fn debian_version(version: &str) -> String {
    version.replacen('-', "~", 1)
}

pub fn debian(
    payload: &Path,
    destination: &Path,
    data: &Manifest,
    distribution: Distribution,
) -> Result {
    let root = payload.join("deb-root");
    stage_debian_payload(payload, &root, &data.revision)?;
    fs::create_dir_all(root.join("DEBIAN"))?;
    // dpkg-shlibdeps consults this source-package description when mapping ELF
    // dependencies to the native Ubuntu 24.04 package database.
    fs::create_dir_all(payload.join("debian"))?;
    fs::write(
        payload.join("debian/control"),
        "Source: snip2pin\nSection: graphics\nPriority: optional\nMaintainer: Snip2Pin contributors <noreply@github.com>\n\nPackage: snip2pin\nArchitecture: amd64\nDescription: Capture a region and keep it floating on screen\n",
    )?;
    let dependencies = output(
        Command::new("dpkg-shlibdeps")
            .current_dir(payload)
            .arg("-O")
            .arg("-e")
            .arg(payload.join("snip2pin").canonicalize()?),
    )?;
    let dependencies = dependencies
        .strip_prefix("shlibs:Depends=")
        .ok_or("missing Debian ELF dependencies")?;
    // These libraries are loaded at runtime and cannot be inferred from ELF NEEDED.
    let depends = format!(
        "{dependencies}, libegl1, libgl1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libxcb1, libx11-6, libxcursor1, libxi6, libxrandr2, libdbus-1-3, libfontconfig1"
    );
    fs::write(
        root.join("DEBIAN/control"),
        format!(
            "Package: snip2pin\nVersion: {}\nArchitecture: amd64\nMaintainer: Snip2Pin contributors <noreply@github.com>\nSection: graphics\nPriority: optional\nDepends: {depends}\nRecommends: fonts-wqy-microhei | fonts-noto-cjk\nDescription: Capture a region and keep it floating on screen\n Built on Ubuntu 24.04; other Debian derivatives require native acceptance.\n",
            debian_version(&data.version)
        ),
    )?;
    let file = destination.join(package::artifact_filename(
        &data.version,
        &data.target,
        Some(distribution),
        Format::Deb,
    ));
    if file.exists() {
        return Err("refusing to replace a Debian package".into());
    }
    execute(
        Command::new("dpkg-deb")
            .args(["--build", "--root-owner-group"])
            .arg(root)
            .arg(file),
    )
}

pub fn verify_debian(
    directory: &Path,
    unpacked: &Path,
    extracted: &Path,
    data: &Manifest,
) -> Result {
    let deb = directory.join(&data.artifact(Format::Deb)?.file);
    let version = debian_version(&data.version);
    for (field, expected) in [
        ("Package", "snip2pin"),
        ("Version", version.as_str()),
        ("Architecture", "amd64"),
    ] {
        if output(Command::new("dpkg-deb").arg("--field").arg(&deb).arg(field))? != expected {
            return Err("Debian package metadata mismatch".into());
        }
    }
    if output(
        Command::new("dpkg-deb")
            .arg("--field")
            .arg(&deb)
            .arg("Depends"),
    )?
    .is_empty()
    {
        return Err("Debian package has no runtime dependencies".into());
    }
    execute(
        Command::new("dpkg-deb")
            .arg("--extract")
            .arg(deb)
            .arg(extracted),
    )?;
    verify_debian_payload(unpacked, extracted, &data.revision)
}

fn verify_debian_payload(unpacked: &Path, extracted: &Path, revision: &str) -> Result {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let binary = fs::symlink_metadata(extracted.join("usr/bin/snip2pin"))?;
        if !binary.is_file() || binary.permissions().mode() & 0o111 != 0o111 {
            return Err("Debian usr/bin/snip2pin must be executable by all users".into());
        }
    }
    let docs = extracted.join(DEBIAN_DOCS);
    package::verify_license_notices(&docs)?;
    let copyright = docs.join("copyright");
    if !fs::symlink_metadata(&copyright)?.is_file()
        || fs::read_to_string(copyright)? != debian_copyright(unpacked, revision)?
    {
        return Err("Debian copyright differs from the verified portable licenses".into());
    }
    for (portable, installed) in debian_files() {
        if package::digest(&unpacked.join(portable))?
            != package::digest(&extracted.join(installed))?
        {
            return Err("Debian package differs from the verified portable payload".into());
        }
    }
    Ok(())
}

pub fn aur(destination: &Path, version: &str, url: &str, checksum: &str) -> Result {
    fs::create_dir(destination)?;
    fs::write(
        destination.join("PKGBUILD"),
        aur_build(version, url, checksum),
    )?;
    let info = output(
        Command::new("makepkg")
            .arg("--printsrcinfo")
            .current_dir(destination),
    )?;
    fs::write(destination.join(".SRCINFO"), format!("{info}\n"))?;
    Ok(())
}

fn aur_build(version: &str, url: &str, checksum: &str) -> String {
    let icon_directory = linux_icon_directory();
    let model_files = ocr::NAMES.join(" ");
    let model_directory = ocr::DIRECTORY;
    let installed_models = ocr::SYSTEM_DIRECTORY;
    format!(
        r#"# Maintainer: Snip2Pin contributors
pkgname=snip2pin-bin
pkgver={version}
pkgrel=1
pkgdesc='Capture a region and keep it floating on screen'
arch=('x86_64')
url='https://github.com/Idea2Crate/Snip2Pin'
license=('MIT')
depends=('glibc' 'gcc-libs' 'libxcb' 'libx11' 'libxcursor' 'libxi' 'libxrandr' 'dbus' 'fontconfig' 'libxkbcommon' 'libxkbcommon-x11' 'wayland' 'libglvnd' 'mesa')
optdepends=('xdg-desktop-portal: screen capture under Wayland; install a portal backend for your desktop'
            'wqy-microhei: Chinese UI font when no Noto CJK font is installed')
provides=('snip2pin')
conflicts=('snip2pin')
source=('snip2pin.tar.gz::{url}')
sha256sums=('{checksum}')

package() {{
  install -Dm755 "$srcdir/snip2pin" "$pkgdir/usr/bin/snip2pin"
  install -Dm644 "$srcdir/io.github.Snip2Pin.Snip2Pin.desktop" "$pkgdir/usr/share/applications/io.github.Snip2Pin.Snip2Pin.desktop"
  install -Dm644 "$srcdir/io.github.Snip2Pin.Snip2Pin.png" "$pkgdir/{icon_directory}/io.github.Snip2Pin.Snip2Pin.png"
  install -Dm644 "$srcdir/LICENSE" "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
  install -Dm644 "$srcdir/THIRD_PARTY_NOTICES.txt" "$pkgdir/usr/share/doc/$pkgname/THIRD_PARTY_NOTICES.txt"
  for file in {model_files}; do
    install -Dm644 "$srcdir/{model_directory}/$file" "$pkgdir/usr/{installed_models}/$file"
  done
}}
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debian_copyright_carries_the_verbatim_notices_and_source_revision() {
        let directory = tempfile::tempdir().expect("license fixture");
        let license = include_str!("../../LICENSE");
        let notices = "Third-party notices fixture.\nText preserved verbatim.\n";
        fs::write(directory.path().join("LICENSE"), license).expect("project license");
        fs::write(directory.path().join("THIRD_PARTY_NOTICES.txt"), notices).expect("notices");
        let revision = "a".repeat(40);
        let document = debian_copyright(directory.path(), &revision).expect("copyright document");
        assert!(document.contains(&format!(
            "https://github.com/Idea2Crate/Snip2Pin/tree/{revision}"
        )));
        assert!(document.contains("https://github.com/Idea2Crate/Snip2Pin/issues"));
        assert!(document.ends_with(&format!("{license}\n\n{notices}")));
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires native Debian packaging tools; run explicitly in Ubuntu CI"]
    fn debian_fixture_preserves_payload_and_rejects_content_changes() {
        let directory = tempfile::tempdir().expect("Debian fixture");
        let payload = directory.path().join("payload");
        let destination = directory.path().join("final");
        fs::create_dir(&payload).expect("payload directory");
        fs::create_dir(&destination).expect("final directory");
        fs::copy("/bin/true", payload.join("snip2pin")).expect("inert native ELF fixture");
        let models = payload.join(ocr::DIRECTORY);
        fs::create_dir(&models).expect("OCR directory fixture");
        for name in ocr::NAMES {
            fs::write(models.join(name), name).expect("OCR fixture file");
        }
        for name in [
            "LICENSE",
            "README.txt",
            "THIRD_PARTY_NOTICES.txt",
            "io.github.Snip2Pin.Snip2Pin.desktop",
            "io.github.Snip2Pin.Snip2Pin.png",
        ] {
            fs::write(payload.join(name), format!("fixture {name}")).expect("fixture resource");
        }
        let data = Manifest {
            schema: 3,
            version: "0.2.0".into(),
            revision: "a".repeat(40),
            target: "x86_64-unknown-linux-gnu".into(),
            final_package: true,
            distribution: Some(Distribution::Unverified),
            candidate_sha256: Some("b".repeat(64)),
            artifacts: vec![package::Artifact {
                format: Format::Deb,
                file: package::artifact_filename(
                    "0.2.0",
                    "x86_64-unknown-linux-gnu",
                    Some(Distribution::Unverified),
                    Format::Deb,
                ),
                sha256: String::new(),
            }],
        };
        debian(&payload, &destination, &data, Distribution::Unverified)
            .expect("build fixture Debian package");
        let extracted = directory.path().join("extracted");
        verify_debian(&destination, &payload, &extracted, &data)
            .expect("verify fixture metadata and content");
        fs::remove_dir_all(&extracted).expect("clear extraction");
        fs::write(payload.join("LICENSE"), b"changed").expect("mutate comparison payload");
        assert!(verify_debian(&destination, &payload, &extracted, &data).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn debian_payload_requires_execute_permission_for_installed_users() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().expect("extracted package fixture");
        let portable = directory.path().join("portable");
        let extracted = directory.path().join("debian");
        fs::create_dir_all(portable.join(ocr::DIRECTORY)).unwrap();
        for (name, _) in debian_files() {
            fs::write(portable.join(&name), name.to_string_lossy().as_bytes()).unwrap();
        }
        let revision = "a".repeat(40);
        stage_debian_payload(&portable, &extracted, &revision).unwrap();
        let binary = extracted.join("usr/bin/snip2pin");
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
        verify_debian_payload(&portable, &extracted, &revision).unwrap();

        fs::set_permissions(&binary, fs::Permissions::from_mode(0o744)).unwrap();
        assert!(verify_debian_payload(&portable, &extracted, &revision).is_err());
    }

    #[test]
    fn arch_recipe_binds_version_url_and_checksum_without_install_hooks() {
        let recipe = aur_build(
            "0.2.0",
            "https://github.com/Idea2Crate/Snip2Pin/releases/download/v0.2.0/package.tar.gz",
            &"a".repeat(64),
        );
        assert!(recipe.contains("pkgver=0.2.0"));
        assert!(recipe.contains("/releases/download/v0.2.0/package.tar.gz"));
        assert!(recipe.contains(&format!("sha256sums=('{}')", "a".repeat(64))));
        assert!(!recipe.contains("SKIP"));
        assert!(!recipe.contains("install="));
        assert!(recipe.contains("provides=('snip2pin')"));
    }
}
