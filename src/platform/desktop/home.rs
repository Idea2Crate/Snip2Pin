//! Home visibility, quit confirmation and launcher preferences.
use super::*;

impl Snip2Pin {
    pub(super) fn show_home(&mut self, ctx: &egui::Context) {
        self.home_visible = true;
        let level = if self.quit_confirmation.is_some() {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        };
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::WindowLevel(level));
        home_window::prepare(ctx);
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(true));
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
        if !self.uses_test_fixtures()
            && let Err(error) = Native::activate()
        {
            self.session.message = Some(error);
        }
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
    }

    pub(super) fn show_error(&mut self, error: Message, ctx: &egui::Context) {
        self.show_home(ctx);
        self.session.message = Some(error);
    }

    pub(super) fn prepare_home(&mut self, ctx: &egui::Context) -> bool {
        let booting = std::mem::take(&mut self.booting);
        if !self.home_visible {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(false));
            if booting {
                ctx.request_repaint();
            }
        } else if booting {
            home_window::prepare(ctx);
        }
        self.home_visible
    }

    pub(super) fn restart(&mut self, ctx: &egui::Context) {
        if self.uses_test_fixtures() {
            return;
        }
        match platform::relaunch_command() {
            Ok(command) => {
                if let Ok(mut relaunch) = self.relaunch.lock() {
                    *relaunch = Some(command);
                } else {
                    self.session.message = Some(Text::RestartError.into());
                    return;
                }
                self.request_quit(ctx);
            }
            Err(error) => self.session.message = Some(error),
        }
    }

    pub(super) fn request_quit(&mut self, ctx: &egui::Context) {
        if self.exiting {
            self.services.resolve_quit(true);
            return;
        }
        if self.quit_confirmation.is_some() {
            return;
        }
        self.session.launcher.recording.cancel();
        self.reset_capture(ctx);
        if !self.session.pins.values().any(Pin::locked) {
            self.quit(ctx);
            return;
        }
        self.next_quit_request = self.next_quit_request.wrapping_add(1);
        self.quit_confirmation = Some(QuitConfirmation {
            id: self.next_quit_request,
            presentation: if self.uses_test_fixtures() {
                QuitPresentation::Fallback
            } else {
                QuitPresentation::AwaitingHost
            },
        });
        self.show_home(ctx);
    }

    pub(super) fn show_quit_modal(&mut self, ctx: &egui::Context, locale: Locale) {
        if !matches!(
            self.quit_confirmation
                .as_ref()
                .map(|request| &request.presentation),
            Some(QuitPresentation::Fallback)
        ) {
            return;
        }
        let response = egui::Modal::new(egui::Id::unique("quit-locked-pins")).show(ctx, |ui| {
            ui.heading(locale.text(Text::QuitLockedTitle));
            ui.label(locale.text(Text::QuitLockedHelp));
            ui.horizontal(|ui| {
                if ui.button(locale.text(Text::Cancel)).clicked() {
                    ui.close();
                }
                ui.button(locale.text(Text::QuitConfirm)).clicked()
            })
            .inner
        });
        if response.inner {
            self.quit(ctx);
        } else if response.should_close() {
            self.cancel_quit(ctx);
        }
    }

    pub(super) fn quit(&mut self, ctx: &egui::Context) {
        self.end_editor(EditExit::Close, ctx);
        let closing = std::mem::take(&mut self.session.pins);
        self.exiting = true;
        let _ = self.quit_confirmation.take();
        self.services.resolve_quit(true);
        self.close_pin_menu(ctx);
        for (id, pin) in closing {
            pin.release(id, ctx);
        }
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
    }

    pub(super) fn cancel_quit(&mut self, ctx: &egui::Context) {
        // Invalidate the request before dropping a sheet: dismissal may deliver
        // its completion synchronously, but that queued result is now stale.
        let _ = self.quit_confirmation.take();
        self.services.resolve_quit(false);
        ctx.send_viewport_cmd_to(
            ViewportId::ROOT,
            ViewportCommand::WindowLevel(egui::WindowLevel::Normal),
        );
        if let Ok(mut command) = self.relaunch.lock() {
            command.take();
        }
    }

    pub(super) fn menu_state(&self) -> crate::tray::MenuState {
        let capture = self.phase.controls();
        crate::tray::MenuState {
            locale: self.session.launcher.locale(),
            capture_enabled: self.quit_confirmation.is_none()
                && capture.button_enabled(self.session.launcher.recording.active()),
            has_unlocked_pins: self.session.pins.values().any(|pin| !pin.locked()),
            has_locked_pins: self.session.pins.values().any(|pin| pin.locked()),
            capturing: capture == launcher::CaptureState::Capturing,
        }
    }

    pub(super) fn close_home(&mut self, ctx: &egui::Context) {
        if self.exiting {
            return;
        }
        if self.quit_confirmation.as_ref().is_some_and(|confirmation| {
            matches!(&confirmation.presentation, QuitPresentation::Native(dialog) if !dialog.can_dismiss())
        }) {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::CancelClose);
            return;
        }
        if self.tray.is_some() {
            self.cancel_quit(ctx);
            self.hide_home(ctx);
        } else {
            if self.quit_confirmation.is_some()
                || self.session.pins.values().any(|pin| pin.locked())
            {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::CancelClose);
            }
            self.request_quit(ctx);
        }
    }

    pub(super) fn hide_home(&mut self, ctx: &egui::Context) {
        self.session.launcher.dismiss(ctx);
        self.home_visible = false;
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::CancelClose);
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(false));
    }

    pub(super) fn quit_decision(
        &mut self,
        id: u64,
        result: Result<bool, Message>,
        ctx: &egui::Context,
    ) {
        let Some(pending) = &mut self.quit_confirmation else {
            return;
        };
        if pending.id != id {
            return;
        }
        match result {
            Ok(true) => self.quit(ctx),
            Ok(false) => self.cancel_quit(ctx),
            Err(error) => {
                pending.presentation = QuitPresentation::Fallback;
                self.session.message = Some(error);
                ctx.request_repaint_of(ViewportId::ROOT);
            }
        }
    }

    pub(super) fn prepare_quit_prompt(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some(confirmation) = &mut self.quit_confirmation else {
            return;
        };
        match confirmation.presentation {
            QuitPresentation::AwaitingHost => {
                // Let Home's visibility/focus commands reach the native host
                // before attaching a sheet. This is a single event-driven step.
                confirmation.presentation = QuitPresentation::Ready;
                ctx.request_repaint_of(ViewportId::ROOT);
                return;
            }
            QuitPresentation::Ready => {
                // A discarded egui pass can call logic again in the same native
                // frame. Start only on a later frame's first pass.
                if ctx.current_pass_index() != 0 {
                    ctx.request_repaint_of(ViewportId::ROOT);
                    return;
                }
            }
            _ => return,
        }
        let id = confirmation.id;
        let sender = self.sender.clone();
        let wake = ctx.clone();
        let result = move |outcome| {
            let _ = sender.send(Event::QuitDecision {
                request_id: id,
                outcome,
            });
            wake.request_repaint_of(ViewportId::ROOT);
        };
        let opened = match frame.window_handle() {
            Ok(owner) => platform::quit_prompt::show(owner, self.session.launcher.locale(), result),
            Err(_) => Ok(None),
        };
        confirmation.presentation = match opened {
            Ok(Some(dialog)) => QuitPresentation::Native(dialog),
            Ok(None) => QuitPresentation::Fallback,
            Err(error) => {
                self.session.message = Some(error);
                QuitPresentation::Fallback
            }
        };
    }

    pub(super) fn set_startup(&mut self, enabled: bool) {
        if let Some(startup) = &self.startup {
            match startup.set_enabled(enabled) {
                Ok(enabled) => {
                    self.startup_enabled = enabled;
                    self.session.message = None;
                }
                Err(error) => self.session.message = Some(error),
            }
        }
    }

    pub(super) fn apply_recorded_binding(&mut self, binding: Binding, ctx: &egui::Context) {
        let os = ctx.os();
        self.suppress_shortcut_until = Instant::now() + SHORTCUT_SUPPRESSION;
        if binding == self.session.launcher.preferences.binding {
            self.session.launcher.confirm_binding(binding);
            return;
        }
        let mut registration_warning = None;
        if self.shortcut.is_none()
            && !self.uses_test_fixtures()
            && platform::global_shortcuts_supported()
        {
            match register_shortcut(binding, &self.sender, ctx) {
                Ok((shortcut, warning)) => {
                    let capture_registered = shortcut.capture_registered();
                    self.shortcut = Some(shortcut);
                    if !capture_registered {
                        self.session.launcher.recording.set_feedback(
                            warning.expect("failed capture registration has a diagnostic"),
                        );
                        return;
                    }
                    registration_warning = warning;
                }
                Err(error) => {
                    self.session
                        .launcher
                        .recording
                        .set_feedback(Text::ShortcutError.context(error));
                    return;
                }
            }
        } else if let Some(shortcut) = &mut self.shortcut
            && let Err(error) = shortcut.replace(binding, os)
        {
            self.session.launcher.recording.set_feedback(error);
            return;
        }
        let preferences = Preferences {
            binding,
            ..self.session.launcher.preferences
        };
        if let Some(path) = &self.config_path
            && let Err(error) = preferences.save(path)
        {
            let rollback = self
                .shortcut
                .as_mut()
                .map(|shortcut| shortcut.replace(self.session.launcher.preferences.binding, os));
            if let Some(Err(rollback_error)) = rollback {
                // Show the actual registered binding if rollback fails.
                self.session.launcher.preferences.binding = binding;
                self.session
                    .launcher
                    .recording
                    .set_feedback(Message::Combined(vec![error, rollback_error]));
                return;
            }
            self.session.launcher.recording.set_feedback(error);
            return;
        }
        self.session.launcher.preferences = preferences;
        if let Some(warning) = registration_warning {
            self.session.launcher.recording.set_feedback(warning);
        } else {
            self.session.launcher.recording.saved(
                if self
                    .shortcut
                    .as_ref()
                    .is_some_and(Shortcut::capture_registered)
                {
                    Text::ShortcutSaved
                } else {
                    Text::ShortcutSavedLocal
                }
                .into(),
            );
        }
    }

    pub(super) fn change_view_preferences(
        &mut self,
        preferences: Preferences,
        ctx: &egui::Context,
    ) {
        ctx.request_repaint_of(ViewportId::ROOT);
        if let Some(path) = &self.config_path
            && let Err(error) = preferences.save(path)
        {
            self.session.message = Some(error);
            return;
        }
        let previous = self.session.launcher.preferences;
        let locale = self.session.launcher.change_appearance(ctx, preferences);
        if preferences.theme != previous.theme || preferences.icon != previous.icon {
            self.session.message = Some(Text::AppearanceSaved.into());
        }
        if preferences.language == previous.language {
            return;
        }
        ctx.send_viewport_cmd_to(
            ViewportId::ROOT,
            ViewportCommand::Title(locale.text(Text::WindowTitle).into()),
        );
        for id in self.session.pins.keys() {
            ctx.request_repaint_of(pin_id(*id));
        }
        if self.pin_menu.is_some() {
            ctx.request_repaint_of(pin_menu_id());
        }
        if self.layer_presentation.is_some() {
            for layer in self.layers.values() {
                ctx.request_repaint_of(layer.viewport_id());
            }
        }
    }

    pub(super) fn update_icon(&mut self, ctx: &egui::Context) {
        if Native::defer_icon_update(ctx, &self.session.launcher.preferences) {
            return;
        }
        match self.session.launcher.update_icon(ctx) {
            Ok(Some((variant, data))) => {
                self.icon_data = Some(data.clone());
                if let Err(error) = platform::set_app_icon(ctx, variant, data) {
                    self.session.message = Some(error);
                }
            }
            Ok(None) => {}
            Err(error) => {
                self.session.message = Some(error);
            }
        }
    }

    pub(super) fn record_key(&mut self, ui: &egui::Ui) {
        if let Some(binding) = self.session.launcher.recording.update(ui.ctx()) {
            self.apply_recorded_binding(binding, ui.ctx());
        }
    }
}
