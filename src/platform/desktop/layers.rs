//! Native capture and notice viewports, including compositor handoff.
use super::*;

impl Snip2Pin {
    pub(super) fn release_layer_presentation(&mut self) -> Option<LayerPresentation> {
        let previous = self.layer_presentation.take()?;
        // Hide a passive layered HWND before a subsequent builder can
        // expand the same window from a notice panel to the desktop.
        if !self.uses_test_fixtures() {
            let _ = platform::conceal_screen_layers();
        }
        // A retained old callback must not prepare native opacity after
        // cancellation or after a newer generation has already appeared.
        previous.raised.store(true, Ordering::Release);
        Some(previous)
    }

    pub(super) fn clear_layer_presentation(&mut self, ctx: &egui::Context) {
        if let Some(previous) = self.release_layer_presentation() {
            self.queue_layer_paints(previous.areas.into_keys(), ctx);
        }
    }

    pub(super) fn queue_layer_paints(
        &mut self,
        displays: impl IntoIterator<Item = u32>,
        ctx: &egui::Context,
    ) {
        for display in displays {
            if let Some(layer) = self.layers.get_mut(&display) {
                layer.paint_pending = true;
            }
        }
        Self::request_layer_update(ctx);
    }

    pub(super) fn request_layer_update(ctx: &egui::Context) {
        // Logic-only passes cannot publish deferred viewport callbacks. Force a
        // root UI pass before asking children to paint the new presentation.
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::RequestPaintWhileHidden);
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    pub(super) fn paint_pending_layers(&mut self, ctx: &egui::Context) {
        for layer in self.layers.values_mut() {
            if std::mem::take(&mut layer.paint_pending) {
                ctx.send_viewport_cmd_to(
                    layer.viewport_id(),
                    ViewportCommand::RequestPaintWhileHidden,
                );
                ctx.request_repaint_of(layer.viewport_id());
            }
        }
    }

    pub(super) fn show_unlock_hint(
        &mut self,
        id: u64,
        point: Option<[f32; 2]>,
        ctx: &egui::Context,
    ) {
        if self.phase.blocks_input()
            || !self.display_layout_is_current()
            || !self.session.pins.get(&id).is_some_and(|pin| pin.locked())
        {
            return;
        }
        // Missing desktop coordinates (for example Wayland) must not make a
        // recovery notice unreachable. Use all known display layers there.
        let display = point.and_then(|point| {
            self.layers
                .iter()
                .find(|(_, layer)| layer.display.contains(point))
                .map(|(&id, _)| id)
        });
        let displays: Vec<_> = self
            .layers
            .values()
            .filter(|layer| display.is_none_or(|id| layer.display.id == id))
            .map(|layer| layer.display.clone())
            .collect();
        if displays.is_empty() {
            return;
        }
        if let Some(current) = &mut self.layer_presentation
            && matches!(current.purpose, LayerPurpose::Hint { pin } if pin == id)
            && current
                .areas
                .keys()
                .copied()
                .eq(displays.iter().map(|display| display.id))
        {
            // Movement may arrive while the first frame is still preparing.
            // Reuse it, or extend an already presented notice without hiding it.
            if let Some(until) = &mut current.until {
                *until = Instant::now() + ui::screen_hint::UNLOCK_DURATION;
                ctx.request_repaint_after_for(ui::screen_hint::UNLOCK_DURATION, ViewportId::ROOT);
            }
            return;
        }
        self.clear_layer_presentation(ctx);
        self.layer_presentation = Some(LayerPresentation {
            purpose: LayerPurpose::Hint { pin: id },
            areas: displays
                .iter()
                .zip(Self::read_work_areas(&displays, self.uses_test_fixtures()))
                .map(|(display, area)| (display.id, area / DESKTOP_UNITS.per_point(display.scale)))
                .collect(),
            until: None,
            ready: BTreeMap::new(),
            visible_ready: BTreeSet::new(),
            raised: Arc::new(AtomicBool::new(false)),
        });
        self.queue_layer_paints(displays.iter().map(|display| display.id), ctx);
    }

    pub(super) fn show_layers(&self, ctx: &egui::Context) {
        let session = match &self.phase {
            Phase::Selecting(selection) => Some(selection.id),
            _ => None,
        };
        let isolated = self.uses_test_fixtures();
        for (&display_id, layer) in &self.layers {
            let current_display_generation = self.display_generation.clone();
            let display_generation = layer.generation;
            let current = current_display_generation.load(Ordering::Acquire) == display_generation;
            let viewport_id = layer.viewport_id();
            // The layer owns the session. Retained framework callbacks must not
            // keep a cancelled selection (and its highlight) alive.
            let selection = layer.selection.as_ref().map(Arc::downgrade);
            let positioned = layer.positioned.clone();
            let hint_raised = self
                .layer_presentation
                .as_ref()
                .map(|hint| hint.raised.clone());
            let events = self.sender.clone();
            let active = current && selection.is_some();
            let preparing_capture = active
                && cfg!(target_os = "windows")
                && self
                    .layer_presentation
                    .as_ref()
                    .is_some_and(|presentation| {
                        matches!(presentation.purpose, LayerPurpose::Capture)
                            && presentation.visible_ready.len() != presentation.areas.len()
                    });
            let pointer_display = self.active_display == Some(display_id);
            let display = layer.display.clone();
            let hint_area = self
                .layer_presentation
                .as_ref()
                .and_then(|hint| hint.areas.get(&display_id).copied());
            let hint_panel = self
                .layer_presentation
                .as_ref()
                .and_then(|hint| hint.ready.get(&display_id).copied());
            let hint_ready = hint_panel.is_some();
            let hint_visible_ready = self
                .layer_presentation
                .as_ref()
                .is_some_and(|hint| hint.visible_ready.contains(&display_id));
            let display_bounds = display.logical_bounds();
            // Only the painted notice is mapped on Windows. The work area is
            // used for hidden measurement, not as a screen-sized passive window.
            let bounds = if cfg!(target_os = "windows") && !active {
                hint_panel
            } else {
                Some(display_bounds)
            };
            let position = bounds.unwrap_or(display_bounds).min;
            let size = bounds.unwrap_or(display_bounds).size();
            let mut builder = self
                .window_icon(egui::ViewportBuilder::default())
                .with_title(snip2pin::SELECTION_WINDOW_TITLE)
                .with_decorations(false)
                .with_transparent(true)
                .with_has_shadow(false)
                .with_resizable(false)
                .with_always_on_top()
                .with_active(false)
                .with_taskbar(false)
                // Dock overlays cover X11 panels without reserving work space.
                .with_window_type(egui::X11WindowType::Dock)
                .with_visible(
                    current
                        && (cfg!(target_os = "macos")
                            || (active && !preparing_capture)
                            || hint_ready),
                );
            if let Some(bounds) = bounds {
                let bounds = if cfg!(target_os = "windows") {
                    let native_scale = ctx
                        .input(|input| {
                            input
                                .raw
                                .viewports
                                .get(&viewport_id)
                                .and_then(|viewport| viewport.native_pixels_per_point)
                        })
                        .unwrap_or(display.scale);
                    let ratio = DESKTOP_UNITS.coordinate_ratio(
                        display.scale,
                        ctx.zoom_factor(),
                        native_scale * ctx.zoom_factor(),
                    );
                    egui::Rect::from_min_max(bounds.min * ratio, bounds.max * ratio)
                } else {
                    bounds
                };
                builder = builder
                    .with_position(bounds.min)
                    .with_inner_size(bounds.size());
            }
            ctx.show_viewport_deferred(
                viewport_id,
                builder.with_mouse_passthrough(!active || preparing_capture),
                move |ui, _| {
                    if retire_stale_layer(ui.ctx(), display_generation, &current_display_generation)
                    {
                        return;
                    }
                    let selection = selection.as_ref().and_then(|selection| selection.upgrade());
                    if active && selection.is_none() {
                        return;
                    }
                    // Cancellation remains reachable while native display
                    // dimensions are changing, before any geometry preparation.
                    if let Some(id) = session
                        && ui.input(overlay::cancel_requested)
                    {
                        let _ = events.send(Event::Selection {
                            request_id: id,
                            display_id,
                            action: overlay::Action::Cancel,
                        });
                        ui.ctx().request_repaint_of(ViewportId::ROOT);
                        return;
                    }
                    // Root logic reports any pin-adapter failure.
                    if !isolated {
                        let _ = platform::prepare_floating_windows();
                    }
                    // AppKit preparation can synchronously deliver a display
                    // notification. Recheck before any geometry or painting.
                    if retire_stale_layer(ui.ctx(), display_generation, &current_display_generation)
                    {
                        return;
                    }
                    if cfg!(target_os = "macos") && !positioned.swap(true, Ordering::AcqRel) {
                        // AppKit can relocate a retained layer when a display is
                        // disconnected. An unchanged builder does not restore it
                        // after reconnection. Apply this capture's topology once,
                        // before waiting for native resize input.
                        let zoom = ui.ctx().zoom_factor();
                        ui.ctx()
                            .send_viewport_cmd(ViewportCommand::InnerSize(size / zoom));
                        ui.ctx()
                            .send_viewport_cmd(ViewportCommand::OuterPosition(position / zoom));
                    }
                    if cfg!(target_os = "macos") && !isolated {
                        // Native bounds can change after this frame's input was
                        // collected. Wait for the resize event instead of squeezing
                        // the whole desktop into a menu-bar-constrained viewport.
                        let expected = egui::vec2(size[0], size[1]) / ui.ctx().zoom_factor();
                        let actual = ui.max_rect().size();
                        if (actual.x - expected.x).abs() > OVERLAY_SIZE_TOLERANCE
                            || (actual.y - expected.y).abs() > OVERLAY_SIZE_TOLERANCE
                        {
                            return;
                        }
                    }
                    // Correct initial placement after the native window resolves
                    // its actual monitor/DPI (especially mixed-DPI Windows).
                    if !cfg!(target_os = "macos") && !positioned.swap(true, Ordering::AcqRel) {
                        let scale = ui.ctx().pixels_per_point();
                        let target = position * (display.scale / scale);
                        ui.ctx()
                            .send_viewport_cmd(ViewportCommand::OuterPosition(target));
                    }
                    if !active {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
                        if let Some(area) = hint_area {
                            let ratio = DESKTOP_UNITS.coordinate_ratio(
                                display.scale,
                                ui.ctx().zoom_factor(),
                                ui.ctx().pixels_per_point(),
                            );
                            let origin = position.to_vec2();
                            let local = egui::Rect::from_min_max(
                                (area.min - origin) * ratio,
                                (area.max - origin) * ratio,
                            );
                            // Keep the original available width and top offset
                            // when the same HWND shrinks to the measured panel.
                            let local = if cfg!(target_os = "windows") {
                                local
                            } else {
                                local.intersect(ui.max_rect())
                            };
                            let panel = ui::screen_hint::show(
                                ui,
                                local,
                                &ui::screen_hint::unlock_text(ui.ctx()),
                            );
                            if (!hint_ready || (cfg!(target_os = "windows") && !hint_visible_ready))
                                && !ui.ctx().will_discard()
                                && let Some(hint) = &hint_raised
                            {
                                if !isolated
                                    && !hint.swap(true, Ordering::AcqRel)
                                    && let Err(error) = platform::prepare_screen_layers()
                                {
                                    let _ = events.send(Event::LayerError {
                                        hint: hint.clone(),
                                        error,
                                    });
                                    ui.ctx().request_repaint_of(ViewportId::ROOT);
                                    return;
                                }
                                let event = if hint_ready {
                                    Event::LayerVisibleFrameDrawn {
                                        hint: hint.clone(),
                                        display: display_id,
                                    }
                                } else {
                                    Event::LayerFrameDrawn {
                                        hint: hint.clone(),
                                        display: display_id,
                                        bounds: egui::Rect::from_min_max(
                                            ((origin + panel.min.to_vec2() / ratio)
                                                * display.scale)
                                                .floor()
                                                .to_pos2()
                                                / display.scale,
                                            ((origin + panel.max.to_vec2() / ratio)
                                                * display.scale)
                                                .ceil()
                                                .to_pos2()
                                                / display.scale,
                                        ),
                                    }
                                };
                                let _ = events.send(event);
                                ui.ctx().request_repaint_of(ViewportId::ROOT);
                            }
                        }
                    }
                    if let (Some(selection), Some(id)) = (&selection, session)
                        && let Ok(mut selection) = selection.lock()
                    {
                        if preparing_capture {
                            overlay::prepare(ui, &selection, pointer_display);
                            if !ui.ctx().will_discard()
                                && let Some(hint) = &hint_raised
                            {
                                if !isolated
                                    && !hint.swap(true, Ordering::AcqRel)
                                    && let Err(error) = platform::prepare_screen_layers()
                                {
                                    let _ = events.send(Event::LayerError {
                                        hint: hint.clone(),
                                        error,
                                    });
                                } else {
                                    let event = if hint_ready {
                                        Event::LayerVisibleFrameDrawn {
                                            hint: hint.clone(),
                                            display: display_id,
                                        }
                                    } else {
                                        Event::LayerFrameDrawn {
                                            hint: hint.clone(),
                                            display: display_id,
                                            bounds: display_bounds,
                                        }
                                    };
                                    let _ = events.send(event);
                                }
                                ui.ctx().request_repaint_of(ViewportId::ROOT);
                            }
                        } else if let Some(action) =
                            overlay::show(ui, &mut selection, pointer_display)
                        {
                            let _ = events.send(Event::Selection {
                                request_id: id,
                                display_id,
                                action,
                            });
                            ui.ctx().request_repaint_of(ViewportId::ROOT);
                        }
                    }
                },
            );
        }
    }
}
