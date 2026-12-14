//! Apply anchored content bounds in one native window transaction.
use snip2pin::{i18n::Message, pin::Zoom};

#[cfg(target_os = "macos")]
#[path = "../macos/pin_zoom.rs"]
mod backend;
#[cfg(target_os = "windows")]
#[path = "../windows/pin_zoom.rs"]
mod backend;
#[cfg(target_os = "linux")]
#[path = "../linux/pin_zoom.rs"]
mod backend;

use backend::Window;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Applied,
    SizeOnly,
}

/// Own the lazy native binding for one pin, releasing it with that pin.
pub struct PinZoom {
    id: u64,
    window: Option<Window>,
}

impl PinZoom {
    pub fn new(id: u64) -> Self {
        Self { id, window: None }
    }

    pub fn apply(
        &mut self,
        pixels: [usize; 2],
        scale: f32,
        commands: &[Zoom],
        editing: bool,
    ) -> Result<Outcome, Message> {
        if !commands.iter().any(Zoom::uses_position) {
            return Ok(Outcome::SizeOnly);
        }
        if self.window.is_none() {
            self.window = Window::find(self.id)?;
        }
        if let Some(window) = &self.window {
            window.apply(pixels, scale, commands, editing)?;
            Ok(Outcome::Applied)
        } else {
            // Native Wayland has no global positioning request.
            Ok(Outcome::SizeOnly)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn size_only_zoom_does_not_acquire_a_native_window() {
        use super::{Outcome, PinZoom, Zoom};

        let mut zoom = PinZoom::new(u64::MAX);
        let commands = [Zoom::In, Zoom::Out, Zoom::Original];
        assert_eq!(
            zoom.apply([240, 160], 2.0, &commands, false)
                .expect("ordinary zoom needs no native binding"),
            Outcome::SizeOnly
        );
    }
}
