pub(crate) const RETAIN_IDLE: bool = false;

// A slow X11 display can delay another display's redraw. eframe's fallback
// drains deferred viewport input without delivering it (egui#9297). Immediate
// viewports keep the mouse events until the root actually paints the selection.
pub(crate) const GROUP_MULTI_DISPLAY_CAPTURE: bool = true;
