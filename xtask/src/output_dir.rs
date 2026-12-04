//! Replace generated output only after assembly and validation succeed.
use crate::Result;
use std::{ffi::OsString, fs, io::ErrorKind, path::Path};

pub fn replace(destination: &Path, assemble: impl FnOnce(&Path) -> Result) -> Result {
    let parent = destination
        .parent()
        .ok_or("output directory needs a parent")?;
    let name = destination
        .file_name()
        .ok_or("output directory needs a name")?;
    let mut state_name = OsString::from(".output-");
    state_name.push(name);
    let state = parent.join(state_name);
    if !directory_exists(&state)? {
        fs::create_dir_all(&state)?;
    }
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(state.join("lock"))?;
    lock.lock()?;

    // A stopped process may leave the old output here before installing the new one.
    let previous = state.join("previous");
    let mut had_previous = directory_exists(destination)?;
    if directory_exists(&previous)? {
        if had_previous {
            fs::remove_dir_all(&previous)?;
        } else {
            fs::rename(&previous, destination)?;
            had_previous = true;
        }
    }

    let staging_root = state.join("staging");
    if directory_exists(&staging_root)? {
        fs::remove_dir_all(&staging_root)?;
    }
    fs::create_dir_all(&staging_root)?;
    // A subprocess from an interrupted build can outlive its parent. Each
    // assembly gets a distinct path even after stale output is removed.
    let staging = tempfile::tempdir_in(&staging_root)?;
    // Keep the output name and suffix for tools that recognize bundle types.
    let assembled = staging.path().join(name);
    fs::create_dir(&assembled)?;
    assemble(&assembled)?;

    if had_previous {
        fs::rename(destination, &previous)?;
    }
    if let Err(error) = fs::rename(&assembled, destination) {
        if had_previous && let Err(restore) = fs::rename(&previous, destination) {
            return Err(format!(
                "Could not replace the output ({error}) or restore it ({restore}). Previous output saved at {}",
                previous.display()
            )
            .into());
        }
        return Err(error.into());
    }
    if had_previous {
        let _ = fs::remove_dir_all(&previous);
    }
    Ok(())
}

fn directory_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(true),
        Ok(_) => Err(format!("{} is not a directory", path.display()).into()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_rebuild_preserves_previous_output_until_retry_succeeds() {
        let work = tempfile::tempdir().unwrap();
        let destination = work.path().join("candidate");
        replace(&destination, |staging| {
            fs::write(staging.join("version"), "one")?;
            Ok(())
        })
        .unwrap();

        assert!(
            replace(&destination, |staging| {
                fs::write(staging.join("version"), "two")?;
                fs::write(staging.join("unfinished"), "")?;
                Err("assembly failed".into())
            })
            .is_err()
        );
        assert_eq!(
            fs::read_to_string(destination.join("version")).unwrap(),
            "one"
        );
        assert!(!destination.join("unfinished").exists());

        replace(&destination, |staging| {
            fs::write(staging.join("version"), "two")?;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            fs::read_to_string(destination.join("version")).unwrap(),
            "two"
        );
    }

    #[test]
    fn failed_retry_restores_the_previous_output_after_an_interrupted_replacement() {
        let work = tempfile::tempdir().unwrap();
        let destination = work.path().join("site");
        let previous = work.path().join(".output-site/previous");
        let staging_root = work.path().join(".output-site/staging");
        let abandoned = staging_root.join("abandoned/assembled");
        fs::create_dir_all(&previous).unwrap();
        fs::write(previous.join("index.html"), "last successful build").unwrap();
        fs::create_dir_all(&abandoned).unwrap();
        fs::write(abandoned.join("partial.wasm"), "partially written").unwrap();

        let result = replace(&destination, |staging| {
            assert!(
                !abandoned.exists(),
                "remove interrupted output before rebuilding"
            );
            fs::write(staging.join("partial.wasm"), "new partial build")?;
            Err("assembly failed".into())
        });
        assert_eq!(result.unwrap_err().to_string(), "assembly failed");
        assert_eq!(
            fs::read_to_string(destination.join("index.html")).unwrap(),
            "last successful build"
        );
        assert_eq!(fs::read_dir(staging_root).unwrap().count(), 0);
    }
}
