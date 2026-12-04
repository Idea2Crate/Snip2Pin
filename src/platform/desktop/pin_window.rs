//! Native pin identity and window focus entry points.
#[cfg(target_os = "macos")]
#[path = "../macos/pin_window.rs"]
mod backend;
#[cfg(target_os = "windows")]
#[path = "../windows/pin_window.rs"]
mod backend;
#[cfg(target_os = "linux")]
#[path = "../linux/pin_window.rs"]
mod backend;

#[cfg(target_os = "linux")]
pub use backend::AppFocus;
// macOS integration harnesses also import this module to test window setup.
#[cfg_attr(test, allow(unused_imports))]
pub use backend::activate;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) use backend::find;
#[cfg(target_os = "linux")]
pub(super) use backend::named_x11_windows;
#[cfg(any(target_os = "windows", target_os = "linux"))]
pub(super) use backend::raise_selection;
#[cfg(target_os = "windows")]
pub(super) use backend::selection_opacity;

#[cfg(any(target_os = "windows", test))]
#[path = "../windows/taskbar.rs"]
mod taskbar;

#[cfg(target_os = "windows")]
pub(crate) use taskbar::install as prepare_pin_order;

const TITLE_PREFIX: &str = "Snip2Pin · 贴图 ";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Activation {
    Locate,
    Paste,
}

#[cfg(not(target_os = "linux"))]
#[derive(Default)]
pub struct AppFocus {}

#[cfg(not(target_os = "linux"))]
impl AppFocus {
    pub fn current(&mut self) -> Option<bool> {
        None
    }
}

#[cfg(any(target_os = "linux", test))]
fn focus_owned_by(
    mut window: u32,
    process: u32,
    mut inspect: impl FnMut(u32) -> Option<(Option<u32>, u32)>,
) -> Option<bool> {
    // None and PointerRoot are not concrete focus owners. A transient gap in
    // focus transfer must not be mistaken for another application's window.
    while window > 1 {
        let (owner, parent) = inspect(window)?;
        if let Some(owner) = owner.filter(|owner| *owner != 0) {
            return Some(owner == process);
        }
        if parent == window {
            return None;
        }
        window = parent;
    }
    None
}

pub(crate) fn title(id: u64) -> String {
    format!("{TITLE_PREFIX}{id}")
}

#[cfg(target_os = "macos")]
pub(super) fn id_from_title(title: &str) -> Option<u64> {
    title.strip_prefix(TITLE_PREFIX)?.parse().ok()
}

#[cfg(test)]
#[path = "pin_window_tests.rs"]
mod focus_tests;
