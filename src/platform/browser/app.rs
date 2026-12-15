use std::{convert::Infallible, sync::Arc};

use super::capture::CaptureHost;
use super::editor_host::{EditExit, EditorHost};
use super::session::{AppSession, PinHost};
use super::window::{ImageTransfer, PinWindow, pin_builder, pin_id};
use eframe::egui::{self, Pos2, Rect, ViewportCommand, ViewportId};
use snip2pin::{
    i18n::{Locale, Text},
    pin,
    settings::Preferences,
    ui::{launcher, pin as pin_view, shortcut, tooltip},
};
mod capture;
mod editor;

use capture::CapturePhase;

type Pin = PinWindow<Rect>;

const CLIPBOARD_TEXT_CHANGED: &str = "pin-clipboard-text-changed";

impl PinWindow<Rect> {
    fn bounds(&self, ctx: &egui::Context, id: u64) -> Rect {
        ctx.input(|input| {
            input
                .raw
                .viewports
                .get(&pin_id(id))
                .and_then(|info| info.inner_rect)
        })
        .unwrap_or(self.window)
    }

    fn apply_zoom(&self, ctx: &egui::Context, id: u64, commands: &[pin::Zoom]) {
        if let Some(bounds) = pin::zoom_rect(
            self.bounds(ctx, id),
            self.content.bitmap().pixels.resolution(),
            pin::DesktopUnits::Pixels.window_scale(ctx.pixels_per_point()),
            commands,
        ) {
            ctx.send_viewport_cmd_to(pin_id(id), ViewportCommand::InnerSize(bounds.size()));
            ctx.send_viewport_cmd_to(pin_id(id), ViewportCommand::OuterPosition(bounds.min));
        }
    }
}

enum WindowAction {
    Pin(pin_view::Action),
    Capture,
    DismissMenu,
}

#[derive(PartialEq)]
struct CanvasLayout {
    bounds: Rect,
    pixels_per_point: f32,
}

pub(crate) struct BrowserHost {
    session: AppSession<Rect>,
    capture_phase: CapturePhase,
    capture_focus: Option<u64>,
    desktop_layout: CanvasLayout,
    window_actions: Arc<egui::mutex::Mutex<Vec<WindowAction>>>,
    unlock_hint: Option<(u64, f64)>,
}

impl eframe::App for BrowserHost {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

impl BrowserHost {
    #[cfg(target_arch = "wasm32")]
    pub(super) fn from_context(cc: &eframe::CreationContext<'_>) -> Self {
        Self::new(&cc.egui_ctx, Locale::system())
    }

    fn new(ctx: &egui::Context, system_locale: Locale) -> Self {
        tooltip::WorkAreas::Canvas.install(ctx);
        // TextEdit can replace the clipboard from a deferred viewport.
        ctx.on_end_pass(
            "pin clipboard",
            Arc::new(|ctx| {
                let text_copied = ctx.output(|output| {
                    output
                        .commands
                        .iter()
                        .rev()
                        .find_map(|command| match command {
                            egui::OutputCommand::CopyText(_) => Some(true),
                            egui::OutputCommand::CopyImage(_) => Some(false),
                            _ => None,
                        })
                });
                if let Some(text_copied) = text_copied {
                    ctx.data_mut(|data| {
                        data.insert_temp(egui::Id::unique(CLIPBOARD_TEXT_CHANGED), text_copied);
                    });
                }
            }),
        );
        let launcher =
            super::initialize_launcher(ctx, Preferences::defaults_for(ctx.os()), system_locale);
        Self {
            session: AppSession::new(launcher, None),
            capture_phase: CapturePhase::Idle,
            capture_focus: None,
            desktop_layout: CanvasLayout {
                bounds: Rect::NOTHING,
                pixels_per_point: ctx.pixels_per_point(),
            },
            window_actions: Arc::default(),
            unlock_hint: None,
        }
    }

    fn pin_action(&mut self, action: pin_view::Action, ctx: &egui::Context) {
        self.dispatch_pin(action, (), self.capture_phase.blocks_input(), ctx);
    }
}

impl PinHost for BrowserHost {
    type Observation = ();

    fn dismiss_unlock_hint(&mut self, id: u64, _: &egui::Context) {
        self.unlock_hint.take_if(|(pin, _)| *pin == id);
    }

    fn unlock_hint(&mut self, id: u64, ctx: &egui::Context) {
        if self.session.pins.get(&id).is_some_and(Pin::locked) {
            let duration = snip2pin::ui::screen_hint::UNLOCK_DURATION;
            self.unlock_hint = Some((id, ctx.time() + duration.as_secs_f64()));
        }
    }

    fn move_pin(&self, id: u64, steps: [i32; 2], _: (), ctx: &egui::Context) {
        let scale = pin::DesktopUnits::Pixels.window_scale(ctx.pixels_per_point());
        if let Some(pin) = self.session.pins.transform_target(id)
            && let Some(target) = pin::moved_origin(pin.bounds(ctx, id).min, steps, scale)
        {
            ctx.send_viewport_cmd_to(pin_id(id), ViewportCommand::OuterPosition(target));
        }
    }

    fn zoom_pin(&mut self, id: u64, commands: &[pin::Zoom], _: (), ctx: &egui::Context) {
        if let Some(pin) = self.session.pins.transform_target(id) {
            pin.apply_zoom(ctx, id, commands);
        }
    }

    fn copy_image_text(
        &mut self,
        id: u64,
        selection: Option<&pin::ImageTextSelection>,
        ctx: &egui::Context,
    ) {
        let _ = self.session.pins.copy_text(ctx, id, selection, |text| {
            ctx.copy_text(text);
            Ok::<_, Infallible>(())
        });
    }

    fn transfer_pin_image(&mut self, id: u64, cut: bool, ctx: &egui::Context) {
        if let Ok(ImageTransfer::Cut(pin)) = self.session.pins.transfer_image(
            id,
            |pin| Some(pin.bounds(ctx, id)),
            cut,
            |pixels| {
                ctx.copy_image(Arc::unwrap_or_clone(pixels));
                Ok::<_, Infallible>(())
            },
        ) {
            self.finish_pin_close(id, pin, ctx);
        }
    }

    fn request_paste(&mut self, id: u64, ctx: &egui::Context) {
        ctx.send_viewport_cmd_to(pin_id(id), ViewportCommand::RequestPaste);
    }

    fn paste(&mut self, image: Option<Arc<egui::ColorImage>>, ctx: &egui::Context) {
        let pixels = image.ok_or_else(|| Text::InvalidClipboardImage.into());
        let max_edge = ctx.input(|input| input.max_texture_side);
        let area = pin::PasteArea {
            bounds: ctx.viewport_rect(),
            pixels_per_unit: ctx.pixels_per_point(),
            units_per_point: ctx.zoom_factor().recip(),
        };
        match self.session.pins.paste(pixels, max_edge, |id, image| {
            image
                .place(ctx, id, &[area], 0)
                .map(|placed| Pin::new(placed.content, placed.bounds))
                .ok_or_else(|| Text::NoDisplays.into())
        }) {
            Ok(id) => {
                focus_pin(ctx, id);
                self.session.message = None;
            }
            Err(error) => {
                self.session.message = Some(error);
            }
        }
    }

    fn open_menu(&mut self, id: u64, position: Pos2, _: (), ctx: &egui::Context) {
        if self.session.pins.contains_key(&id) {
            pin_view::MenuInput::open(ctx, id, Some(position));
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
        }
    }

    fn close_pin_menu(&mut self, ctx: &egui::Context) {
        pin_view::MenuInput::close(ctx);
    }

    fn release_pin(&mut self, id: u64, _: Pin, ctx: &egui::Context) {
        pin_view::forget(ctx, id);
    }
}

impl BrowserHost {
    fn record_key(&mut self, ctx: &egui::Context) {
        if let Some(binding) = self.session.launcher.recording.update(ctx) {
            self.session.launcher.confirm_binding(binding);
        }
    }

    fn show(&mut self, ui: &mut egui::Ui) {
        if ui.ctx().data_mut(|data| {
            data.remove_temp::<bool>(egui::Id::unique(CLIPBOARD_TEXT_CHANGED))
                .unwrap_or(false)
        }) {
            self.session.pins.clear_clipboard();
        }
        self.capture_phase.begin_frame(ui.ctx());
        let pending = std::mem::take(&mut *self.window_actions.lock());
        for action in pending {
            match action {
                WindowAction::Pin(action) => self.pin_action(action, ui.ctx()),
                WindowAction::Capture => self.capture_command(ui.ctx()),
                WindowAction::DismissMenu => pin_view::MenuInput::close(ui.ctx()),
            }
        }
        let home_visible = ui.is_visible();
        if home_visible {
            self.session.launcher.recording.sync_input(ui.ctx());
        } else {
            self.session.launcher.dismiss(ui.ctx());
        }
        let menu_blocks_input = pin_view::MenuInput::blocks_input(ui.ctx());
        let input_was_blocked =
            self.session.launcher.recording.blocks_input(ui.ctx()) || menu_blocks_input;
        match self.session.launcher.update_icon(ui.ctx()) {
            Ok(Some((_, data))) => ui
                .ctx()
                .send_viewport_cmd(ViewportCommand::Icon(Some(data))),
            Ok(None) => {}
            Err(error) => self.session.message = Some(error),
        }
        let bounds = ui.ctx().viewport_rect();
        let layout = CanvasLayout {
            bounds,
            pixels_per_point: ui.ctx().pixels_per_point(),
        };
        // Frozen pixels and gesture anchors belong to the previous canvas layout.
        if layout != self.desktop_layout {
            self.finish_capture(ui.ctx());
            self.session.pins.forget_input(ui.ctx());
            self.desktop_layout = layout;
        }
        self.receive_capture(ui.ctx());
        if self.session.launcher.recording.active() {
            self.record_key(ui.ctx());
        } else if !input_was_blocked && !self.capture_phase.blocks_input() {
            if shortcut::take_unlock_request(ui.ctx()) {
                self.pin_action(pin_view::Action::UnlockAll, ui.ctx());
            }
            if shortcut::take_capture_request(ui.ctx(), self.session.launcher.preferences.binding) {
                self.capture_command(ui.ctx());
            }
        }
        if self.show_capture(ui.ctx()) {
            self.show_pins(ui.ctx(), false);
            self.session.update_recognition(ui.ctx(), false);
            return;
        }
        let action = if home_visible {
            let pins = self
                .session
                .pins
                .entries(self.focused_pin(ui.ctx()), |_| true);
            ui.scope(|ui| {
                if menu_blocks_input {
                    ui.disable();
                }
                launcher::show(
                    ui,
                    &self.session.launcher,
                    launcher::Model {
                        pins: &pins,
                        message: self.session.message.as_ref(),
                        global_shortcut: false,
                        capture: self.capture_phase.controls(),
                        startup: None,
                        permission_required: false,
                    },
                )
            })
            .inner
        } else {
            None
        };
        match action {
            Some(launcher::Action::Capture) => self.capture_command(ui.ctx()),
            Some(launcher::Action::Pin(action)) => self.pin_action(action, ui.ctx()),
            Some(launcher::Action::RecordShortcut) => {
                self.end_editor(EditExit::Cancel, ui.ctx());
                self.session.launcher.recording.toggle(ui.ctx());
            }
            Some(launcher::Action::ViewPreferences(preferences)) => {
                self.session
                    .launcher
                    .change_appearance(ui.ctx(), preferences);
            }
            _ => {}
        }
        let pins_interactive = !self.capture_phase.blocks_input()
            && !self.session.launcher.recording.blocks_input(ui.ctx())
            && !pin_view::MenuInput::blocks_input(ui.ctx());
        if pins_interactive {
            let actions = std::cell::RefCell::new(Vec::new());
            pin_view::route_gesture(ui, &|action| actions.borrow_mut().push(action));
            pin_view::route_clipboard(ui, None, None, &|action| actions.borrow_mut().push(action));
            for action in actions.into_inner() {
                self.pin_action(action, ui.ctx());
            }
        }
        self.show_pins(ui.ctx(), pins_interactive);
        self.show_editor(ui.ctx(), bounds);
        if let Some((id, until)) = self.unlock_hint {
            let remaining = until - ui.input(|input| input.time);
            if remaining > 0.0 && self.session.pins.get(&id).is_some_and(Pin::locked) {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(remaining));
                snip2pin::ui::screen_hint::show(
                    &ui.new_child(egui::UiBuilder::new().max_rect(bounds)),
                    bounds,
                    &snip2pin::ui::screen_hint::unlock_text(ui.ctx()),
                );
            } else {
                self.unlock_hint = None;
            }
        }
        if let Some(pin_view::MenuTarget {
            id,
            anchor: Some(position),
            ..
        }) = pin_view::MenuInput::current(ui.ctx())
        {
            if let Some(pin) = self.session.pins.get(&id) {
                let restore_focus = ui.input(|input| input.key_pressed(egui::Key::Escape));
                let recognition = self.session.recognition.status(pin.content.bitmap());
                if let Some(action) =
                    pin_view::floating_menu(ui, id, position, pin.content.locked(), &recognition)
                {
                    focus_pin(ui.ctx(), id);
                    self.pin_action(action, ui.ctx());
                } else if restore_focus && pin_view::MenuInput::current(ui.ctx()).is_none() {
                    focus_pin(ui.ctx(), id);
                }
            } else {
                pin_view::MenuInput::close(ui.ctx());
            }
        }
        self.session
            .update_recognition(ui.ctx(), !self.capture_phase.blocks_input());
    }

    fn focused_pin(&self, ctx: &egui::Context) -> Option<u64> {
        ctx.input(|input| {
            self.session.pins.keys().copied().find(|&id| {
                input
                    .raw
                    .viewports
                    .get(&pin_id(id))
                    .is_some_and(|info| info.focused == Some(true))
            })
        })
    }

    fn show_pins(&self, ctx: &egui::Context, enabled: bool) {
        let binding = self.session.launcher.preferences.binding;
        for (&id, pin) in self.session.pins.iter() {
            let read_frame = pin.frame_reader(ctx, id);
            let actions = self.window_actions.clone();
            let builder = pin_builder(format!("pin-{id}"), pin.window, pin.content.can_transform());
            ctx.show_viewport_deferred(pin_id(id), builder, move |ui, _| {
                let Some(frame) = read_frame(ui, ui.ctx().pixels_per_point()) else {
                    return;
                };
                let ctx = ui.ctx().clone();
                let origin = frame.interaction.space.origin;
                let emit = |event| {
                    actions.lock().push(event);
                    ctx.request_repaint_of(ViewportId::ROOT);
                };
                let dispatch = |action| {
                    if enabled {
                        let action = match action {
                            pin_view::Action::MenuPin(id, position) => pin_view::Action::MenuPin(
                                id,
                                origin.unwrap_or(Pos2::ZERO) + position.to_vec2(),
                            ),
                            action => action,
                        };
                        emit(WindowAction::Pin(action));
                    }
                };
                if !enabled {
                    ui.disable();
                    if pin_view::MenuInput::current(&ctx).is_some()
                        && ui.input(|input| input.pointer.any_pressed())
                    {
                        emit(WindowAction::DismissMenu);
                    }
                } else if shortcut::take_unlock_request(&ctx) {
                    dispatch(pin_view::Action::UnlockAll);
                } else if shortcut::take_capture_request(&ctx, binding) {
                    emit(WindowAction::Capture);
                }
                frame.show(ui, &dispatch, |command| ctx.send_viewport_cmd(command));
            });
        }
    }
}

fn focus_pin(ctx: &egui::Context, id: u64) {
    ctx.send_viewport_cmd_to(pin_id(id), ViewportCommand::Focus);
}

#[cfg(test)]
#[path = "../../app/tests/canvas.rs"]
mod tests;
