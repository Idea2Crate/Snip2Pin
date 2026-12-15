//! The development bundle has its own preferences, permissions and startup entry.
pub const LOCAL_DEV: bool = cfg!(all(target_os = "macos", feature = "local-dev"));
pub const APP_NAME: &str = if LOCAL_DEV {
    "Snip2Pin Dev"
} else {
    "Snip2Pin"
};
pub const APP_ID: &str = if LOCAL_DEV {
    "io.github.Snip2Pin.Snip2Pin.dev"
} else {
    "io.github.Snip2Pin.Snip2Pin"
};
