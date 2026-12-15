//! Pin creation, clipboard transfers, movement and locking.
use super::*;

impl Snip2Pin {
    pub(super) fn first_pin_frame(&mut self, id: u64, ctx: &egui::Context) {
        // Pin IDs are never reused. A queued frame for a closed pin has no owner.
        let Some(pin) = self.session.pins.get(&id) else {
            return;
        };
        let focus_paste = self
            .pending_paste_focus
            .take_if(|pending| *pending == id)
            .is_some();
        if !self.uses_test_fixtures()
            && let Err(error) = integration::prepare_pin_order(id)
        {
            self.session.message = Some(error);
            if focus_paste {
                return;
            }
        }
        if focus_paste
            && !self.phase.blocks_input()
            && self.quit_confirmation.is_none()
            && self.pin_menu.is_none()
            && !self.session.launcher.recording.blocks_input(ctx)
        {
            self.activate_pin(id, platform::pin_window::Activation::Paste, ctx);
            return;
        }
        if !matches!(self.phase, Phase::Selecting(PinSelection { pending_pin: Some(pending), .. }) if pending == id)
        {
            return;
        }
        if !self.display_layout_is_current() {
            self.cancel_capture(ctx);
            return;
        }
        // Copy only after this pin draws on the current display layout.
        let bounds = observed_pin_bounds(ctx, id).unwrap_or_else(|| {
            let units = ctx.zoom_factor() * DESKTOP_UNITS.per_point(pin.window.display_scale);
            pin.window.initial * units
        });
        if let Err(error) = self.session.pins.transfer_image(
            id,
            |_| Some(bounds),
            false,
            |pixels| self.clipboard.write(ctx, pixels),
        ) {
            self.session.message = Some(error);
        }
        self.reset_capture(ctx);
    }

    pub(super) fn copy_image_text(
        &mut self,
        id: u64,
        selection: Option<pin::ImageTextSelection>,
        ctx: &egui::Context,
    ) {
        match self
            .session
            .pins
            .copy_text(ctx, id, selection.as_ref(), |text| {
                self.clipboard.write_text(ctx, text)
            }) {
            Ok(true) => {
                self.close_pin_menu(ctx);
                self.session.message = None;
            }
            Ok(false) => {}
            Err(error) => {
                self.tray_action(crate::tray::Action::Home, ctx);
                self.session.message = Some(error);
            }
        }
    }

    pub(super) fn transfer_pin_image(&mut self, id: u64, ctx: &egui::Context, cut: bool) {
        let bounds = observed_pin_bounds(ctx, id);
        let removed = match self.session.pins.transfer_image(
            id,
            |_| bounds,
            cut,
            |pixels| self.clipboard.write(ctx, pixels),
        ) {
            Ok(ImageTransfer::Copied) => None,
            Ok(ImageTransfer::Cut(pin)) => Some(pin),
            Ok(ImageTransfer::Skipped) => return,
            Err(error) => {
                self.tray_action(crate::tray::Action::Home, ctx);
                self.session.message = Some(error);
                return;
            }
        };
        if matches!(
            self.session.message,
            Some(Message::Text(Text::ClipboardError, _))
        ) {
            self.session.message = None;
        }
        if let Some(pin) = removed {
            self.finish_pin_close(id, pin, ctx);
        }
    }

    pub(super) fn paste(&mut self, image: Option<Arc<ColorImage>>, ctx: &egui::Context) {
        let max_edge = ctx.input(|input| input.max_texture_side);
        let pixels = image.map_or_else(|| self.clipboard.read(ctx, max_edge), Ok);
        let isolated = self.uses_test_fixtures();
        let result = self.session.pins.paste(pixels, max_edge, |id, image| {
            Self::place_pasted_pin(ctx, id, image, isolated)
        });
        match result {
            Ok(id) => {
                self.pending_paste_focus = Some(id);
                ctx.request_repaint_of(ViewportId::ROOT);
                self.session.message = None;
                self.close_pin_menu(ctx);
            }
            Err(error) => {
                self.session.message = Some(error);
                self.tray_action(crate::tray::Action::Home, ctx);
            }
        }
    }

    pub(super) fn place_pasted_pin(
        ctx: &egui::Context,
        id: u64,
        image: pin::PreparedPaste<'_>,
        isolated: bool,
    ) -> Result<Pin, Message> {
        let displays = Self::read_displays(isolated)?;
        let pointer = Self::read_pointer(isolated);
        let work_areas = Self::read_work_areas(&displays, isolated);
        let fallback = pointer
            .and_then(|point| displays.iter().position(|display| display.contains(point)))
            .unwrap_or(0);
        let paste_areas = displays
            .iter()
            .zip(&work_areas)
            .map(|(display, &bounds)| {
                let units = DESKTOP_UNITS.per_point(display.scale);
                pin::PasteArea {
                    bounds,
                    pixels_per_unit: display.scale / units,
                    units_per_point: units,
                }
            })
            .collect::<Vec<_>>();
        let pin::PastedPin {
            area: selected,
            bounds: native,
            content,
        } = image
            .place(ctx, id, &paste_areas, fallback)
            .ok_or(Text::NoDisplays)?;
        let display = &displays[selected];
        let zoom = ctx.zoom_factor();
        let units = DESKTOP_UNITS.per_point(display.scale) * zoom;
        let initial = native / units;
        Ok(Pin::new(
            content,
            NativeWindow::new(id, initial, display.scale, selected, work_areas.into()),
        ))
    }

    pub(super) fn close_pin(&mut self, id: u64, ctx: &egui::Context) {
        if let Some(pin) = self.session.pins.take_unlocked(id) {
            self.finish_pin_close(id, pin, ctx);
        }
    }

    pub(super) fn finish_pin_close(&mut self, id: u64, pin: Pin, ctx: &egui::Context) {
        self.pending_paste_focus.take_if(|pending| *pending == id);
        if self.session.editing_pin() == Some(id) {
            self.end_editor(false, ctx);
        }
        if pin.release(id, ctx) {
            self.close_pin_menu_window(ctx);
        }
        if matches!(&self.phase, Phase::Selecting(PinSelection { pending_pin: Some(pending), .. }) if *pending == id)
        {
            self.reset_capture(ctx);
        }
    }

    pub(super) fn close_pins(&mut self, ctx: &egui::Context) {
        self.close_pin_menu(ctx);
        for id in self.session.pins.ids_with_lock(false) {
            self.close_pin(id, ctx);
        }
    }

    pub(super) fn toggle_pin_lock(&mut self, id: u64, ctx: &egui::Context) {
        if let Some(pin) = self.session.pins.get(&id) {
            self.set_pin_locked(id, !pin.locked(), ctx);
        }
    }

    pub(super) fn unlock_pins(&mut self, ctx: &egui::Context) {
        for id in self.session.pins.ids_with_lock(true) {
            self.set_pin_locked(id, false, ctx);
        }
    }

    pub(super) fn set_pin_locked(&mut self, id: u64, locked: bool, ctx: &egui::Context) {
        let isolated = self.uses_test_fixtures();
        if self
            .session
            .pins
            .get(&id)
            .is_none_or(|pin| pin.locked() == locked)
        {
            return;
        }
        if locked && self.session.editing_pin() == Some(id) {
            self.end_editor(false, ctx);
        }
        let Some(pin) = self.session.pins.get_mut(&id) else {
            return;
        };
        if let Err(error) = pin
            .window
            .presentation
            .set_locked(ctx, id, locked, isolated)
        {
            self.session.message = Some(error);
            return;
        }
        pin.set_locked(ctx, id, locked);
        if !locked && self.layer_presentation.as_ref().is_some_and(|presentation| matches!(presentation.purpose, LayerPurpose::Hint { pin } if pin == id)) {
            self.clear_layer_presentation(ctx);
        }
        self.close_pin_menu(ctx);
        ctx.request_repaint_of(pin_id(id));
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    pub(super) fn select_pin(&mut self, id: u64, ctx: &egui::Context) {
        self.activate_pin(id, platform::pin_window::Activation::Locate, ctx);
    }

    pub(super) fn activate_pin(
        &mut self,
        id: u64,
        activation: platform::pin_window::Activation,
        ctx: &egui::Context,
    ) {
        if !self.session.pins.contains_key(&id) {
            return;
        }
        if !self.uses_test_fixtures()
            && let Err(error) = platform::pin_window::activate(id, activation)
        {
            self.session.message = Some(error);
        }
        ctx.request_repaint_of(pin_id(id));
    }

    pub(super) fn can_transform_pin(&self, id: u64) -> bool {
        self.session
            .pins
            .get(&id)
            .is_some_and(|pin| pin.content.can_transform())
    }

    pub(super) fn update_text_recognition(&mut self, ctx: &egui::Context) {
        let can_start =
            !self.exiting && self.quit_confirmation.is_none() && !self.phase.blocks_input();
        self.session.update_recognition(ctx, can_start);
    }

    pub(super) fn zoom_pin(
        &mut self,
        id: u64,
        commands: &[pin::Zoom],
        observed: Option<ObservedSize>,
        ctx: &egui::Context,
    ) {
        if self.can_transform_pin(id) {
            self.apply_pin_zoom(id, commands, observed, ctx);
        }
    }

    pub(super) fn apply_pin_zoom(
        &mut self,
        id: u64,
        commands: &[pin::Zoom],
        observed: Option<ObservedSize>,
        ctx: &egui::Context,
    ) {
        let isolated = self.uses_test_fixtures();
        let editing = self.session.editing_pin() == Some(id);
        let Some(pin) = self
            .session
            .pins
            .get_mut(&id)
            .filter(|pin| !pin.locked() && !commands.is_empty())
        else {
            return;
        };
        let pixels = pin.content.bitmap().pixels.resolution();
        let zoom = ctx.zoom_factor();
        let viewport = pin_id(id);
        let (bounds, native_scale) = ctx.input(|input| {
            input
                .raw
                .viewports
                .get(&viewport)
                .map_or((None, None), |info| {
                    (info.inner_rect, info.native_pixels_per_point)
                })
        });
        let geometry = observed.or_else(|| {
            let (content_size, native_pixels_per_point) = match (bounds, commands.first()?) {
                (Some(bounds), _) => (bounds.size() * zoom, native_scale?),
                (None, pin::Zoom::Original) => {
                    let scale = native_scale?;
                    (
                        egui::vec2(pixels[0] as f32, pixels[1] as f32) / scale,
                        scale,
                    )
                }
                // A host without global coordinates can still resize to the crop.
                (None, pin::Zoom::Crop { .. }) => (
                    editor::observed_content_size(ctx, viewport)?,
                    native_scale.unwrap_or(pin.window.display_scale),
                ),
                (None, _) => return None,
            };
            Some(ObservedSize {
                content_size,
                native_pixels_per_point,
            })
        });
        let Some(ObservedSize {
            content_size: current,
            native_pixels_per_point: scale,
        }) = geometry
        else {
            self.close_pin_menu(ctx);
            return;
        };
        if !isolated {
            match pin.window.zoom.apply(pixels, scale, commands, editing) {
                Ok(platform::pin_zoom::Outcome::Applied) => {
                    self.close_pin_menu(ctx);
                    return;
                }
                Ok(platform::pin_zoom::Outcome::SizeOnly) => {}
                Err(error) => {
                    self.session.message = Some(error);
                    return;
                }
            }
        }
        let scale = DESKTOP_UNITS.window_scale(scale);
        let size = if isolated
            && commands.iter().any(pin::Zoom::uses_position)
            && let Some(bounds) = bounds
            && let Some(target) = pin::zoom_rect(
                egui::Rect::from_min_size(bounds.min * zoom, current),
                pixels,
                scale,
                commands,
            ) {
            ctx.send_viewport_cmd_to(viewport, ViewportCommand::OuterPosition(target.min / zoom));
            Some(target.size())
        } else {
            commands.iter().try_fold(current, |size, &command| {
                pin::zoom_size(size, pixels, scale, command)
            })
        };
        if let Some(size) = size {
            ctx.send_viewport_cmd_to(viewport, ViewportCommand::InnerSize(size / zoom));
        }
        self.close_pin_menu(ctx);
    }

    pub(super) fn move_pin(
        &self,
        id: u64,
        steps: [i32; 2],
        observed: Option<ObservedPosition>,
        ctx: &egui::Context,
    ) {
        if !self.can_transform_pin(id) {
            return;
        }
        let zoom = ctx.zoom_factor();
        let geometry = observed.or_else(|| {
            ctx.input(|input| {
                let viewport = input.raw.viewports.get(&pin_id(id))?;
                ObservedPosition::from_viewport(viewport, zoom)
            })
        });
        if let Some(ObservedPosition {
            outer_origin: position,
            native_pixels_per_point: scale,
        }) = geometry
            && let Some(target) =
                pin::moved_origin(position, steps, DESKTOP_UNITS.window_scale(scale))
        {
            ctx.send_viewport_cmd_to(pin_id(id), ViewportCommand::OuterPosition(target / zoom));
        }
    }
}
