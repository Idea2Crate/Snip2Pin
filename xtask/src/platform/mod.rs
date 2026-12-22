//! Target profiles and additional checks for the platform that runs xtask.

/// Keep the Mac bundle and its offline OCR models within the release budget.
pub(crate) fn cargo_profile<'a>(target: &str, profile: &'a str) -> &'a str {
    match profile {
        "release" if target.ends_with("-apple-darwin") => "compact",
        _ => profile,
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
