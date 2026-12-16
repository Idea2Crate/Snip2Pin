use crate::{Result, cargo, execute};
use std::process::Command;

pub(crate) fn test() -> Result {
    execute(cargo().args([
        "test",
        "--locked",
        "--package",
        "snip2pin",
        "--features",
        "local-dev",
    ]))
}

pub(crate) fn lint() -> Result {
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
        "packaging/macos/self-sign.sh",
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
    Ok(())
}
