//! Build the redistributable demo used by Virtual Desktop and GitHub Pages.
use crate::build_paths::BuildPaths;
use crate::ocr;
use crate::{Result, WASM_TARGET, WEB_PROFILE, application_build, binary_path, execute, output};
use std::{
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) mod i18n;

pub fn wasm_bindgen_version() -> Result<String> {
    let lock: toml::Value = toml::from_str(&fs::read_to_string("Cargo.lock")?)?;
    lock["package"]
        .as_array()
        .and_then(|packages| {
            packages
                .iter()
                .find(|package| package["name"].as_str() == Some("wasm-bindgen"))
        })
        .and_then(|package| package["version"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| "wasm-bindgen missing from lock file".into())
}

fn build_web(desktop_cli: &OsStr, source_paths: &BuildPaths) -> Result<PathBuf> {
    ocr::verify(&Path::new("assets").join(ocr::DIRECTORY))?;
    let mut config = Command::new(desktop_cli);
    config.arg("cargo-config");
    if let Some(directory) = std::env::var_os("VIRTUAL_DESKTOP_SYSROOT") {
        config.arg("--sysroot").arg(directory);
    }
    let mut cargo = application_build(WASM_TARGET, WEB_PROFILE);
    cargo.arg("--config").arg(output(&mut config)?);
    source_paths.configure(&mut cargo);
    execute(&mut cargo)?;
    binary_path(WASM_TARGET, WEB_PROFILE)
}

fn desktop_cli() -> OsString {
    std::env::var_os("VIRTUAL_DESKTOP_CLI").unwrap_or_else(|| "i2app".into())
}

fn write_notices(path: &Path) -> Result {
    crate::notices::write_web(path)?;
    ocr::append_notice(path)
}

pub fn package() -> Result {
    let desktop_cli = desktop_cli();
    let wasm = build_web(&desktop_cli, &BuildPaths::discover()?)?;
    let staging = tempfile::tempdir()?;
    let notices = staging.path().join("THIRD_PARTY_NOTICES.txt");
    write_notices(&notices)?;
    pack(&desktop_cli, &wasm, &notices)?;
    Ok(())
}

fn pack(desktop_cli: &OsStr, wasm: &Path, notices: &Path) -> Result<PathBuf> {
    let package = wasm.with_extension("i2app");
    let mut notice_mount = notices.as_os_str().to_owned();
    notice_mount.push(":THIRD_PARTY_NOTICES.txt");
    execute(
        Command::new(desktop_cli)
            .arg("pack")
            .arg(wasm)
            .args([
                "--app-id",
                "io.github.snip2pin.snip2pin",
                "--name",
                "Snip2Pin",
            ])
            .args(["--app-version", &crate::version()?])
            .args(["--wasm-bindgen-version", &wasm_bindgen_version()?])
            .args(["--icon", "assets/icons/line.png"])
            .args(["--copy", &format!("assets/{0}:{0}", ocr::DIRECTORY)])
            .args(["--copy", "LICENSE:LICENSE.txt"])
            .arg("--copy")
            .arg(notice_mount)
            .arg("--output")
            .arg(&package),
    )?;
    println!("Virtual Desktop package ready at {}.", package.display());
    Ok(package)
}

pub fn site(standalone: bool) -> Result {
    let destination = if standalone {
        Path::new(".build/standalone")
    } else {
        Path::new(".build/site")
    };
    let desktop_cli = desktop_cli();
    crate::output_dir::replace(destination, |output| {
        let staging = output.parent().ok_or("missing preview staging directory")?;
        let source_paths = BuildPaths::discover()?;
        let wasm = build_web(&desktop_cli, &source_paths)?;
        let license = staging.join("LICENSE.txt");
        let notices = staging.join("THIRD_PARTY_NOTICES.txt");
        fs::copy("LICENSE", &license)?;
        write_notices(&notices)?;
        let [label, label_zh] = i18n::labels("DemoThirdPartyLicenses")?;
        let mut export = Command::new(&desktop_cli);
        export.arg("export-site");
        let releases = format!("https://github.com/{}/releases", crate::release::REPOSITORY);
        if standalone {
            export
                .arg(wasm)
                .args(["--name", "Snip2Pin", "--download", &releases])
                .args(["--wasm-bindgen-version", &wasm_bindgen_version()?])
                .args(["--copy", &format!("assets/{0}:{0}", ocr::DIRECTORY)]);
        } else {
            let bundle = pack(&desktop_cli, &wasm, &notices)?;
            export
                .args(["--desktop", "--no-system-clipboard"])
                .arg(bundle)
                .args([
                    "--link",
                    "All releases and prereleases|全部版本与预发布",
                    &releases,
                ])
                .args(["--link", "Download stable|下载稳定版"])
                .arg(format!("{releases}/latest"));
        }
        execute(
            export
                .args(["--link", "MIT"])
                .arg(license)
                .args(["--link", &format!("{label}|{label_zh}")])
                .arg(notices)
                .arg("--output")
                .arg(output),
        )?;
        verify_web_assets(&source_paths, output)
    })?;
    println!("Web demo ready in {}.", destination.display());
    Ok(())
}

fn verify_web_assets(source_paths: &BuildPaths, directory: &Path) -> Result {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path.is_dir() {
            verify_web_assets(source_paths, &path)?;
        } else if let Some(extension @ ("wasm" | "js" | "mjs")) =
            path.extension().and_then(|value| value.to_str())
        {
            source_paths.verify(&path)?;
            if extension == "wasm" {
                println!("{}: {} bytes", path.display(), fs::metadata(&path)?.len());
            }
        }
    }
    Ok(())
}
