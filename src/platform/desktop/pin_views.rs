//! Native pin viewports and their context menu lifecycle.
use super::*;

impl Snip2Pin {
    pub(super) fn open_pin_menu(
        &mut self,
        id: u64,
        position: Option<egui::Pos2>,
        ctx: &egui::Context,
    ) {
        if !self.session.pins.contains_key(&id) {
            return;
        }
        if !self.uses_test_fixtures()
            && let Some(show) = integration::NATIVE_MENU
        {
            ui::pin::forget_input(ctx, id);
            let pin = &self.session.pins[&id];
            if let Err(error) = show(
                id,
                self.session.launcher.locale(),
                pin.locked(),
                ui::editor::active(ctx, id),
                &pin.content.bitmap().recognition(),
            ) {
                self.session.message = Some(error);
                self.tray_action(crate::tray::Action::Home, ctx);
            }
            return;
        }
        self.pin_menu = Some(PinMenu {
            focused: Arc::new(AtomicBool::new(false)),
            native_focus: platform::pin_window::AppFocus::default(),
        });
        ui::pin::MenuInput::open(ctx, id, position);
        ctx.request_repaint_of(pin_menu_id());
    }

    pub(super) fn close_pin_menu(&mut self, ctx: &egui::Context) {
        if self.pin_menu.is_some() {
            ui::pin::MenuInput::close(ctx);
            self.close_pin_menu_window(ctx);
        }
    }

    pub(super) fn close_pin_menu_window(&mut self, ctx: &egui::Context) {
        if self.pin_menu.take().is_some() {
            ctx.send_viewport_cmd_to(pin_menu_id(), ViewportCommand::Close);
        }
    }

    pub(super) fn check_pin_menu_focus(
        &mut self,
        ctx: &egui::Context,
        current: impl FnOnce(&mut PinMenu) -> Option<bool>,
    ) {
        // Per-viewport focus caches can temporarily all be false during a
        // transfer. Close only when the platform confirms an external owner.
        if self.pin_menu.as_mut().and_then(current) == Some(false) {
            self.close_pin_menu(ctx);
        }
    }

    pub(super) fn show_pins(&self, ctx: &egui::Context) {
        let fallback_menu = self.uses_test_fixtures() || integration::NATIVE_MENU.is_none();
        self.session.launcher.recording.sync_input(ctx);
        for (&id, pin) in self.session.pins.iter() {
            if ui::pin::publish_image_text(ctx, id, pin.content.bitmap()) {
                ctx.request_repaint_of(pin_id(id));
            }
            let bitmap = Arc::downgrade(pin.content.bitmap());
            let orientation = pin.content.orientation;
            let events = self.sender.clone();
            let first_frame_drawn = pin.window.first_frame_drawn.clone();
            let work_areas = pin.window.work_areas.clone();
            let fallback_area = pin.window.fallback_area;
            let initial = pin.window.initial;
            let read_locked = pin.content.lock_reader();
            let commands = self.services.commands(id, self.uses_test_fixtures());
            let builder = self.window_icon(pin.window.presentation.builder(
                ctx,
                id,
                initial,
                pin.content.can_transform(),
            ));
            ctx.show_viewport_deferred(pin_id(id), builder, move |ui, _| {
                // A shared bitmap can outlive this pin, so also check its live lock.
                let (Some(locked), Some(bitmap)) = (read_locked(), bitmap.upgrade()) else {
                    return;
                };
                let recording = ui::shortcut::Recorder::input_blocked(ui.ctx());
                route_pin_menu_input(ui.ctx(), &events);
                let blocked = recording || ui::pin::MenuInput::blocks_input(ui.ctx());
                if blocked {
                    ui.disable();
                    if ui.input(|input| input.viewport().close_requested()) {
                        ui.ctx().send_viewport_cmd(ViewportCommand::CancelClose);
                    }
                }
                let ctx = ui.ctx().clone();
                let space = platform::pin_input_space(ui);
                let dispatch = |action| {
                    if blocked {
                        return;
                    }
                    let event = if let PinAction::MenuPin(_, point) = action {
                        let position = space.origin.filter(|_| fallback_menu).map(|origin| {
                            pin::menu_position(
                                origin + point.to_vec2(),
                                ui::pin::MENU_SIZE,
                                &work_areas,
                                fallback_area,
                                space.scale,
                            )
                        });
                        let observation = position
                            .map(PinObservation::MenuPosition)
                            .unwrap_or_default();
                        Event::Pin(action, observation)
                    } else {
                        pin_event(action, &ctx)
                    };
                    let _ = events.send(event);
                    ctx.request_repaint_of(ViewportId::ROOT);
                };
                if blocked {
                    ui::pin::forget_input(&ctx, id);
                } else if ui::shortcut::take_unlock_request(&ctx) {
                    dispatch(PinAction::UnlockAll);
                }
                if ui::editor::active(&ctx, id) {
                    editor::observe_viewport(ui, pin_id(id));
                    if !blocked {
                        route_toolbar_focus(ui, id);
                    }
                }
                ui::pin::route_gesture(ui, &dispatch);
                let focused = ctx.input(|input| input.viewport().focused == Some(true));
                ui::pin::show(
                    ui,
                    id,
                    &bitmap.texture,
                    ui::pin::Interaction {
                        locked,
                        orientation,
                        focused,
                        space,
                    },
                    &dispatch,
                    |command| {
                        if blocked {
                            return;
                        }
                        if let Some(press) = commands.send(&ctx, command) {
                            let _ = events.send(Event::BeginPinDrag { pin_id: id, press });
                            ctx.request_repaint_of(ViewportId::ROOT);
                        }
                    },
                );
                ui::pin::route_clipboard(ui, focused.then_some((id, locked)), Some(id), &dispatch);
                if ui.input(|input| {
                    input
                        .events
                        .iter()
                        .any(|event| matches!(event, egui::Event::WindowFocused(_)))
                }) {
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
                if !first_frame_drawn.swap(true, Ordering::AcqRel) {
                    let _ = events.send(Event::PinFrameDrawn(id));
                    ui.ctx().request_repaint_of(ViewportId::ROOT);
                }
            });
        }
    }

    pub(super) fn show_pin_menu(&self, ctx: &egui::Context) {
        let Some(menu) = &self.pin_menu else {
            return;
        };
        let Some(ui::pin::MenuTarget {
            id,
            anchor,
            generation,
            ..
        }) = ui::pin::MenuInput::current(ctx)
        else {
            return;
        };
        let Some(pin) = self.session.pins.get(&id) else {
            return;
        };
        let locked = pin.locked();
        let bitmap = Arc::downgrade(pin.content.bitmap());
        let owner = Arc::downgrade(&menu.focused);
        let events = self.sender.clone();
        let builder = self
            .window_icon(egui::ViewportBuilder::default())
            .with_title(self.session.launcher.locale().text(Text::PinMenuTitle))
            .with_decorations(false)
            .with_transparent(false)
            .with_inner_size(ui::pin::MENU_SIZE)
            .with_resizable(false)
            .with_has_shadow(true)
            .with_always_on_top()
            .with_taskbar(false);
        let mut builder = integration::menu_builder(builder);
        if let Some(position) = anchor {
            builder = builder.with_position(position);
        }
        ctx.show_viewport_deferred(pin_menu_id(), builder, move |ui, _| {
            let Some(focused) = owner.upgrade() else {
                return;
            };
            let has_focus = ui.input(|input| input.focused);
            if has_focus {
                focused.store(true, Ordering::Release);
            }
            let dismiss = ui.input(|input| {
                input.viewport().close_requested() || input.key_pressed(egui::Key::Escape)
            }) || (!has_focus && focused.load(Ordering::Acquire));
            let action = if dismiss {
                None
            } else {
                let recognition = bitmap
                    .upgrade()
                    .map_or(pin::TextRecognition::Unavailable, |bitmap| {
                        bitmap.recognition()
                    });
                let Some(action) = ui::pin::fallback_menu(ui, id, locked, &recognition) else {
                    return;
                };
                Some(action)
            };
            dispatch_pin_menu(generation, PinMenuEvent::Close(action), &events, ui.ctx());
        });
    }
}
