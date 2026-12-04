//! Normalize compiler source locations in distributable binaries.
use crate::Result;
use std::{
    env, fs,
    path::{self, Path, PathBuf},
    process::Command,
};

pub struct BuildPaths(Vec<(String, &'static str)>);

impl BuildPaths {
    pub fn discover() -> Result<Self> {
        let workspace = env::current_dir()?;
        let cargo_home = env::var_os("CARGO_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|home| home.join(".cargo")))
            .ok_or("could not resolve Cargo home for source path remapping")?;
        let cargo_home = path::absolute(cargo_home)?;
        let mut prefixes = Vec::new();
        for (directory, replacement) in [
            (workspace, "/snip2pin-source/"),
            (
                cargo_home.join("registry").join("src"),
                "/cargo-source/registry/src/",
            ),
            (
                cargo_home.join("git").join("checkouts"),
                "/cargo-source/git/checkouts/",
            ),
        ] {
            let canonical = directory
                .canonicalize()
                .ok()
                .filter(|path| *path != directory);
            for spelling in [Some(directory), canonical].into_iter().flatten() {
                let from = spelling.to_str().ok_or("build paths must be valid UTF-8")?;
                let from = format!(
                    "{}{}",
                    from.trim_end_matches(path::is_separator),
                    path::MAIN_SEPARATOR
                );
                if from != replacement {
                    prefixes.push((from, replacement));
                }
            }
        }
        Ok(Self(prefixes))
    }

    pub fn configure(&self, cargo: &mut Command) {
        let remaps = self
            .0
            .iter()
            .map(|(from, to)| format!("--remap-path-prefix={from}={to}"));
        let explicit_flags = env::var("CARGO_ENCODED_RUSTFLAGS")
            .ok()
            .map(|flags| {
                flags
                    .split('\u{1f}')
                    .filter(|flag| !flag.is_empty())
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .or_else(|| {
                env::var("RUSTFLAGS")
                    .ok()
                    .map(|flags| flags.split_whitespace().map(str::to_owned).collect())
            });
        if let Some(mut flags) = explicit_flags {
            flags.extend(remaps);
            cargo.env("CARGO_ENCODED_RUSTFLAGS", flags.join("\u{1f}"));
        } else {
            // Merge with target configuration, including Windows' static CRT flag.
            let flags = toml::Value::Array(remaps.map(toml::Value::String).collect());
            cargo
                .arg("--config")
                .arg(format!("target.'cfg(all())'.rustflags={flags}"));
        }
    }

    pub fn verify(&self, artifact: &Path) -> Result {
        let bytes = fs::read(artifact)?;
        for (from, _) in &self.0 {
            if bytes
                .windows(from.len())
                .any(|window| window == from.as_bytes())
            {
                return Err(format!(
                    "{} contains an unremapped build source path",
                    artifact.file_name().unwrap_or_default().to_string_lossy()
                )
                .into());
            }
        }
        Ok(())
    }
}
