//! Additional checks for the platform that runs xtask.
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
