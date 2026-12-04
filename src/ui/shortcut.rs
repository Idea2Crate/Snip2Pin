//! Decode a shortcut recording once, before a host registers or saves it.
use eframe::egui::{self, Event, Key, os::OperatingSystem};

use crate::{i18n::Message, settings::Binding};

/// Consume the recovery chord once from the host's input stream.
pub fn take_unlock_request(ctx: &egui::Context) -> bool {
    take_binding(ctx, Binding::unlock_all(ctx.os()))
}

/// A local capture chord cannot reach through an active menu or focused widget.
pub fn take_capture_request(ctx: &egui::Context, binding: Binding) -> bool {
    binding.validate_capture(ctx.os()).is_ok()
        && !ctx.egui_wants_keyboard_input()
        && !super::pin::MenuInput::blocks_input(ctx)
        && take_binding(ctx, binding)
}

fn take_binding(ctx: &egui::Context, binding: Binding) -> bool {
    if ctx.current_pass_index() != 0 {
        return false;
    }
    ctx.input_mut(|input| {
        let count = input.events.len();
        input.events.retain(|event| !binding.matches(event));
        input.events.len() != count
    })
}

#[derive(Default)]
pub struct Recorder {
    active: bool,
    generation: u64,
    feedback: Option<Result<Message, Message>>,
    consumed_frame: Option<u64>,
    modifiers: egui::Modifiers,
}

/// Ownership captured when a global shortcut callback arrives.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum InputOwner {
    #[default]
    Application,
    Recording(u64),
    Consumed,
}

impl Recorder {
    pub fn active(&self) -> bool {
        self.active
    }

    pub fn start(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.active = true;
        self.feedback = None;
        self.modifiers = egui::Modifiers::NONE;
    }

    pub fn cancel(&mut self) {
        self.active = false;
        self.feedback = None;
    }

    /// Hiding the recording host ends modal ownership immediately; unlike an
    /// Escape key, there is no recording input frame left for pins to consume.
    pub fn dismiss(&mut self, ctx: &egui::Context) {
        self.cancel();
        self.consumed_frame = None;
        self.sync_input(ctx);
    }

    pub fn toggle(&mut self, ctx: &egui::Context) {
        if self.active {
            self.cancel();
        } else {
            self.start();
        }
        self.consumed_frame = Some(ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT));
        self.sync_input(ctx);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    pub fn feedback(&self) -> Option<Result<&Message, &Message>> {
        self.feedback.as_ref().map(Result::as_ref)
    }

    pub fn set_feedback(&mut self, message: Message) {
        self.feedback = Some(Err(message));
    }

    pub fn saved(&mut self, message: Message) {
        self.feedback = Some(Ok(message));
    }

    /// A completed/cancelled recording still owns the input on repeated UI passes.
    pub fn blocks_input(&self, ctx: &egui::Context) -> bool {
        self.owner(ctx) != InputOwner::Application
    }

    fn owner(&self, ctx: &egui::Context) -> InputOwner {
        if self.active {
            InputOwner::Recording(self.generation)
        } else if self.consumed_frame == Some(ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT)) {
            InputOwner::Consumed
        } else {
            InputOwner::Application
        }
    }

    /// Deferred native callbacks must observe root UI changes immediately,
    /// including callbacks created before the user started recording.
    /// Keep ownership until the next root frame resynchronizes it: a child
    /// redraw can run after root painting without running the root logic.
    pub fn sync_input(&self, ctx: &egui::Context) {
        let owner = self.owner(ctx);
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique("shortcut-recording-input"), owner));
    }

    pub fn input_owner(ctx: &egui::Context) -> InputOwner {
        ctx.data(|data| data.get_temp(egui::Id::unique("shortcut-recording-input")))
            .unwrap_or_default()
    }

    pub fn input_blocked(ctx: &egui::Context) -> bool {
        Self::input_owner(ctx) != InputOwner::Application
    }

    pub fn update(&mut self, ctx: &egui::Context) -> Option<Binding> {
        if !self.active
            || self.consumed_frame == Some(ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT))
        {
            return None;
        }
        let os = ctx.os();
        let recording = ctx.input(|input| {
            let pressed_modifier = self.modifiers | input.modifiers != self.modifiers;
            self.modifiers = input.modifiers;
            if pressed_modifier
                || input.events.iter().any(|event| {
                    matches!(
                        event,
                        Event::Key {
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    )
                })
            {
                self.feedback = None;
            }
            record(os, &input.events)
        });
        self.apply(recording, ctx)
    }

    /// Registered global shortcuts can consume the ordinary key event.
    pub fn registered(
        &mut self,
        generation: u64,
        binding: Binding,
        ctx: &egui::Context,
    ) -> Option<Binding> {
        if self.owner(ctx) != InputOwner::Recording(generation) {
            return None;
        }
        let recording = Recording::candidate(ctx.os(), Ok(binding));
        self.apply(Some(recording), ctx)
    }

    fn apply(&mut self, recording: Option<Recording>, ctx: &egui::Context) -> Option<Binding> {
        self.consumed_frame = Some(ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT));
        let binding = match recording {
            Some(Recording::Cancel) => {
                self.cancel();
                None
            }
            Some(Recording::Binding(binding)) => {
                self.cancel();
                Some(binding)
            }
            Some(Recording::Invalid(error)) => {
                self.set_feedback(error);
                None
            }
            None => None,
        };
        self.sync_input(ctx);
        if !self.active {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        binding
    }

    pub fn live_label(&self, ctx: &egui::Context) -> String {
        let os = ctx.os();
        let is_mac = os.is_mac();
        ctx.input(|input| {
            let names = egui::ModifierNames {
                concat: " + ",
                mac_cmd: "Command",
                mac_alt: "Alt",
                ..egui::ModifierNames::NAMES
            };
            let mut modifiers = input.modifiers;
            let meta = Binding::meta_pressed(modifiers);
            modifiers.command = is_mac && meta;
            let mut parts = vec![names.format(&modifiers, is_mac)];
            if !is_mac && meta {
                parts.push(Binding::meta_label(os).into());
            }
            let mut keys = input.keys_down.iter().copied().collect::<Vec<_>>();
            keys.sort();
            parts.extend(
                keys.into_iter()
                    .filter(|key| (!modifier(*key) || *key == Key::Fn) && *key != Key::Escape)
                    .map(|key| key.name().to_owned()),
            );
            parts.retain(|part| !part.is_empty());
            parts.join(" + ")
        })
    }
}

fn modifier(key: Key) -> bool {
    matches!(
        key,
        Key::ShiftLeft
            | Key::ShiftRight
            | Key::ControlLeft
            | Key::ControlRight
            | Key::AltLeft
            | Key::AltRight
            | Key::SuperLeft
            | Key::SuperRight
            | Key::Fn
    )
}

#[derive(Debug, PartialEq)]
enum Recording {
    Cancel,
    Binding(Binding),
    Invalid(Message),
}

impl Recording {
    fn candidate(os: OperatingSystem, binding: Result<Binding, Message>) -> Self {
        match binding.and_then(|binding| binding.validate_capture(os).map(|()| binding)) {
            Ok(binding) => Self::Binding(binding),
            Err(error) => Self::Invalid(error),
        }
    }
}

fn record(os: OperatingSystem, events: &[Event]) -> Option<Recording> {
    events.iter().find_map(|event| {
        let Event::Key {
            key,
            physical_key,
            modifiers,
            pressed: true,
            repeat: false,
            ..
        } = event
        else {
            return None;
        };
        if modifier(*key) || physical_key.is_some_and(modifier) {
            return None;
        }
        Some(if *key == Key::Escape {
            Recording::Cancel
        } else {
            Recording::candidate(
                os,
                Binding::from_key(physical_key.unwrap_or(*key), *modifiers),
            )
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

    const HOST_OS: OperatingSystem = OperatingSystem::from_target_os();

    fn press(key: Key, physical_key: Option<Key>, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key,
            modifiers,
            pressed: true,
            repeat: false,
        }
    }

    #[test]
    fn recording_and_matching_use_the_same_physical_key() {
        let modifiers = Modifiers::CTRL | Modifiers::SHIFT;
        let event = press(Key::A, Some(Key::Q), modifiers);
        let expected = Binding::from_key(Key::Q, modifiers).expect("valid binding");
        assert_eq!(
            record(HOST_OS, std::slice::from_ref(&event)),
            Some(Recording::Binding(expected))
        );
        assert!(expected.matches(&event));
        assert!(!expected.matches(&press(Key::A, None, modifiers)));
        assert_eq!(
            record(HOST_OS, &[press(Key::Q, None, modifiers)]),
            Some(Recording::Binding(expected)),
            "backends without physical keys fall back to the logical key"
        );
    }

    #[test]
    fn modifier_presses_do_not_complete_or_reject_a_recording() {
        for key in [
            Key::ShiftLeft,
            Key::ShiftRight,
            Key::ControlLeft,
            Key::ControlRight,
            Key::AltLeft,
            Key::AltRight,
            Key::SuperLeft,
            Key::SuperRight,
            Key::Fn,
        ] {
            assert_eq!(
                record(HOST_OS, &[press(key, Some(key), Modifiers::CTRL)]),
                None
            );
        }
        let modifiers = Modifiers::CTRL | Modifiers::SHIFT;
        let expected = Binding::from_key(Key::Q, modifiers).expect("valid combination");
        assert_eq!(
            record(
                HOST_OS,
                &[
                    press(Key::ControlLeft, Some(Key::ControlLeft), Modifiers::CTRL),
                    press(Key::ShiftLeft, Some(Key::ShiftLeft), modifiers),
                    press(Key::A, Some(Key::Q), modifiers),
                ]
            ),
            Some(Recording::Binding(expected))
        );
    }

    #[test]
    fn live_modifiers_include_fn_and_validation_feedback_survives_idle_frames() {
        let ctx = egui::Context::default();
        let mut recorder = Recorder::default();
        let mut opening = ctx.run_ui(
            egui::RawInput {
                events: vec![press(Key::Escape, None, Modifiers::NONE)],
                ..Default::default()
            },
            |ui| {
                if ui.ctx().current_pass_index() == 0 {
                    recorder.toggle(ui.ctx());
                    ui.ctx().request_discard("recording just opened");
                }
                assert_eq!(recorder.update(ui.ctx()), None);
                assert!(recorder.active(), "opening input cannot cancel recording");
            },
        );
        opening.textures_delta.clear();
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![
                    Event::ModifiersChanged(Modifiers::CTRL),
                    press(Key::Fn, Some(Key::Fn), Modifiers::CTRL),
                ],
                ..Default::default()
            },
            |ui| {
                assert_eq!(recorder.update(ui.ctx()), None);
                assert_eq!(recorder.live_label(ui.ctx()), "Ctrl + Fn");
                assert!(recorder.feedback().is_none());
            },
        );
        output.textures_delta.clear();
        for events in [
            vec![
                Event::ModifiersChanged(Modifiers::NONE),
                press(Key::A, None, Modifiers::NONE),
            ],
            vec![],
            vec![press(Key::A, None, Modifiers::NONE)],
        ] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    assert_eq!(recorder.update(ui.ctx()), None);
                    assert!(recorder.active());
                    assert_eq!(
                        recorder.feedback(),
                        Some(Err(&crate::i18n::Text::ShortcutModifiers.into()))
                    );
                },
            );
            output.textures_delta.clear();
        }
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![Event::ModifiersChanged(Modifiers::CTRL)],
                ..Default::default()
            },
            |ui| {
                assert_eq!(recorder.update(ui.ctx()), None);
                assert!(
                    recorder.feedback().is_none(),
                    "a new attempt clears the error"
                );
            },
        );
        output.textures_delta.clear();
    }

    #[test]
    fn recording_meta_shortcuts_preserves_aliases_and_exact_modifiers() {
        let modifiers = Modifiers::MAC_CMD | Modifiers::SHIFT;
        let expected = Binding::parse("super+shift+KeyQ").expect("old saved binding");
        let event = press(Key::A, Some(Key::Q), modifiers);
        assert_eq!(
            record(HOST_OS, std::slice::from_ref(&event)),
            Some(Recording::Binding(expected))
        );
        assert!(expected.matches(&event));
        assert!(!expected.matches(&press(Key::Q, None, Modifiers::CTRL | Modifiers::SHIFT)));
        assert!(!expected.matches(&press(Key::Q, None, modifiers | Modifiers::ALT)));
    }

    #[test]
    fn recording_cancels_or_rejects_reserved_and_unmodified_keys() {
        assert_eq!(
            record(HOST_OS, &[press(Key::Escape, None, Modifiers::CTRL)]),
            Some(Recording::Cancel)
        );
        assert_eq!(
            record(HOST_OS, &[press(Key::A, None, Modifiers::NONE)]),
            Some(Recording::Invalid(
                crate::i18n::Text::ShortcutModifiers.into()
            ))
        );
        let modifiers = if cfg!(target_os = "macos") {
            Modifiers::MAC_CMD | Modifiers::ALT | Modifiers::SHIFT
        } else {
            Modifiers::CTRL | Modifiers::ALT | Modifiers::SHIFT
        };
        let reserved = press(Key::L, None, modifiers);
        assert_eq!(
            record(HOST_OS, std::slice::from_ref(&reserved)),
            Some(Recording::Invalid(
                crate::i18n::Text::ReservedUnlockShortcut.into()
            ))
        );
        let ctx = egui::Context::default();
        ctx.set_os(HOST_OS);
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![reserved.clone()],
                ..Default::default()
            },
            |ui| {
                assert!(!take_capture_request(
                    ui.ctx(),
                    Binding::unlock_all(HOST_OS)
                ));
                assert!(take_unlock_request(ui.ctx()));
            },
        );
        output.textures_delta.clear();
        let ctx = egui::Context::default();
        ctx.set_os(HOST_OS);
        let mut recorder = Recorder::default();
        recorder.start();
        for input in [
            egui::RawInput {
                events: vec![Event::ModifiersChanged(modifiers), reserved],
                ..Default::default()
            },
            egui::RawInput {
                events: vec![Event::ModifiersChanged(Modifiers::SHIFT)],
                ..Default::default()
            },
        ] {
            let mut output = ctx.run_ui(input, |ui| {
                assert_eq!(recorder.update(ui.ctx()), None);
                assert_eq!(
                    recorder.feedback(),
                    Some(Err(&crate::i18n::Text::ReservedUnlockShortcut.into()))
                );
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn recording_ignores_release_repeat_and_non_key_events() {
        let modifiers = Modifiers::CTRL;
        let mut released = press(Key::A, None, modifiers);
        if let Event::Key { pressed, .. } = &mut released {
            *pressed = false;
        }
        let mut repeated = press(Key::B, None, modifiers);
        if let Event::Key { repeat, .. } = &mut repeated {
            *repeat = true;
        }
        let ignored = [Event::Text("a".into()), released, repeated];
        assert_eq!(record(HOST_OS, &ignored), None);
        let events = ignored
            .into_iter()
            .chain([
                press(Key::C, None, modifiers),
                press(Key::D, None, modifiers),
            ])
            .collect::<Vec<_>>();
        assert_eq!(
            record(HOST_OS, &events),
            Some(Recording::Binding(
                Binding::from_key(Key::C, modifiers).expect("valid binding")
            ))
        );
    }
}
