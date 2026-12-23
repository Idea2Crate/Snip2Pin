// AppKit can move a retained window when a display is disconnected.
pub(crate) const IDLE_VISIBILITY: Option<bool> = Some(true);

pub(crate) fn restore_size(_: bool) -> bool {
    true
}
