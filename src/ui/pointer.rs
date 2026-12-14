use eframe::egui::{self, Event, InputState, Modifiers, Pos2, Rect};
use std::ops::Range;

pub(super) fn point_in_layer(ui: &egui::Ui, bounds: Rect, point: Pos2) -> bool {
    bounds.contains(point)
        && ui.clip_rect().contains(point)
        && ui.ctx().layer_id_at(point) == Some(ui.layer_id())
}

/// A focus loss within this batch still interrupts input if focus was restored.
pub(super) fn focus_lost(input: &InputState) -> bool {
    input.events.contains(&Event::WindowFocused(false))
}

pub(super) fn touch_cancelled(input: &InputState) -> bool {
    input.events.iter().any(is_touch_cancel)
}

pub(super) fn drag_cancelled(input: &InputState) -> bool {
    input
        .events
        .iter()
        .any(|event| matches!(event, Event::WindowFocused(false)) || is_touch_cancel(event))
}

fn is_touch_cancel(event: &Event) -> bool {
    matches!(
        event,
        Event::Touch {
            phase: egui::TouchPhase::Cancel,
            ..
        }
    )
}

/// The latest primary press and its first release in the current input batch.
#[derive(Default)]
pub(super) struct PointerFrame {
    pub press: Option<Pos2>,
    pub release: Option<(Pos2, Modifiers)>,
    pub moved: bool,
    pub entered: bool,
    pub touch_cancelled: bool,
    motion: Range<usize>,
}

impl PointerFrame {
    pub fn read(events: &[Event], bounds: Rect, mut origin: Option<Pos2>) -> Self {
        let mut frame = Self {
            motion: 0..events.len(),
            ..Self::default()
        };
        for (index, event) in events.iter().enumerate() {
            match *event {
                Event::PointerMoved(point) => {
                    frame.entered |= bounds.contains(point);
                    if frame.release.is_none() {
                        frame.moved |= origin.is_some_and(|origin| point != origin);
                    }
                }
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers,
                } => {
                    if pressed {
                        frame.entered |= bounds.contains(pos);
                        frame.press = Some(pos);
                        // An earlier release belongs to the previous gesture.
                        frame.release = None;
                        frame.motion = index + 1..events.len();
                        frame.moved = false;
                        origin = Some(pos);
                    } else if frame.release.is_none() {
                        frame.moved |= origin.is_some_and(|origin| pos != origin);
                        frame.release = Some((pos, modifiers));
                        frame.motion.end = index;
                    }
                }
                _ => frame.touch_cancelled |= is_touch_cancel(event),
            }
        }
        frame
    }

    /// Iterate the motion between the matched edges in the original event batch.
    pub fn positions<'a>(&self, events: &'a [Event]) -> impl Iterator<Item = Pos2> + 'a {
        events[self.motion.clone()]
            .iter()
            .filter_map(|event| match event {
                Event::PointerMoved(point) => Some(*point),
                _ => None,
            })
    }
}
