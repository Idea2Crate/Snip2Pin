//! Target profiles and additional checks for the platform that runs xtask.

/// Use the same profile for the Cargo build and its output directory.
pub(crate) fn cargo_profile<'a>(target: &str, profile: &'a str) -> &'a str {
    let compact = target.ends_with("-apple-darwin") || target.ends_with("-linux-gnu");
    if profile == "release" && compact {
        "compact"
    } else {
        profile
    }
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::{lint, test};

#[cfg(not(target_os = "macos"))]
pub(crate) fn lint() -> crate::Result {
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn test() -> crate::Result {
    Ok(())
}
