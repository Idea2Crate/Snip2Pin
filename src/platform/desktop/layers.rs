//! Native capture and notice viewports, including compositor handoff.
use super::*;

impl LayerPresentation {
    fn new(purpose: LayerPurpose, areas: BTreeMap<u32, egui::Rect>) -> Self {
        Self {
            purpose,
            areas,
            until: None,
            ready: BTreeMap::new(),
            visible_ready: BTreeSet::new(),
            raised: Arc::new(AtomicBool::new(false)),
        }
    }

    fn start_hint_timer(&mut self, ctx: &egui::Context) {
        let duration = ui::screen_hint::UNLOCK_DURATION;
        self.until = Some(Instant::now() + duration);
        ctx.request_repaint_after_for(duration, ViewportId::ROOT);
    }
}

impl Snip2Pin {
    pub(super) fn prepare_capture_layers(&mut self, ctx: &egui::Context) {
        if let Ok(mode) = std::env::var("S2P_FOCUS_QA") {
            eprintln!("[focus-qa] mode={mode} starting");
        }
        if let Some(areas) = layer_window::capture_areas(&self.layers) {
            self.layer_presentation = Some(LayerPresentation::new(LayerPurpose::Capture, areas));
            for layer in self.layers.values_mut() {
                layer.paint_pending = true;
            }
        }
        for layer in self.layers.values() {
            ctx.request_repaint_of(layer.viewport_id());
        }
        Self::request_layer_update(ctx);
    }

    pub(super) fn layer_report(
        &mut self,
        token: &Arc<AtomicBool>,
        report: LayerReport,
        ctx: &egui::Context,
    ) {
        let isolated = self.uses_test_fixtures();
        // A retired viewport may still submit a frame or an error.
        let Some(current) = self
            .layer_presentation
            .as_mut()
            .filter(|presentation| Arc::ptr_eq(&presentation.raised, token))
        else {
            return;
        };

        match report {
            LayerReport::Measured(display, bounds) => {
                if !current.areas.contains_key(&display)
                    || current.ready.contains_key(&display)
                    || !bounds.is_finite()
                    || !bounds.is_positive()
                {
                    return;
                }
                current.ready.insert(display, bounds);
                if !current.needs_frame(display) && current.until.is_none() {
                    current.start_hint_timer(ctx);
                }
                // A hidden frame may be lost when the compositor maps the window.
                self.queue_layer_paints([display], ctx);
            }
            LayerReport::Visible(display) => {
                if !current.ready.contains_key(&display) || !current.needs_frame(display) {
                    return;
                }
                current.visible_ready.insert(display);
                // A late visible frame must not extend an already timed notice.
                if current.visible_ready.len() != current.areas.len() || current.until.is_some() {
                    return;
                }
                if !isolated && let Err(error) = platform::reveal_screen_layers() {
                    self.layer_failed(error, ctx);
                    return;
                }
                match current.purpose {
                    LayerPurpose::Hint { .. } => current.start_hint_timer(ctx),
                    LayerPurpose::Capture => {
                        let displays = current.areas.keys().copied().collect::<Vec<_>>();
                        self.queue_layer_paints(displays, ctx);
                    }
                }
            }
            LayerReport::Failed(error) => self.layer_failed(error, ctx),
        }
    }

    fn layer_failed(&mut self, error: Message, ctx: &egui::Context) {
        let Some(current) = &self.layer_presentation else {
            return;
        };
        self.session.message = Some(match current.purpose {
            LayerPurpose::Capture => {
                self.reset_capture(ctx);
                error
            }
            LayerPurpose::Hint { .. } => {
                self.clear_layer_presentation(ctx);
                Text::ScreenHintError.context(error)
            }
        });
    }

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
            if current.until.is_some() {
                current.start_hint_timer(ctx);
            }
            return;
        }
        self.clear_layer_presentation(ctx);
        let areas = displays
            .iter()
            .zip(Self::read_work_areas(&displays, self.uses_test_fixtures()))
            .map(|(display, area)| (display.id, area / DESKTOP_UNITS.per_point(display.scale)))
            .collect();
        self.layer_presentation = Some(LayerPresentation::new(
            LayerPurpose::Hint { pin: id },
            areas,
        ));
        self.queue_layer_paints(displays.iter().map(|display| display.id), ctx);
    }

    pub(super) fn show_layers(&self, ctx: &egui::Context) {
        let session = match &self.phase {
            Phase::Selecting(selection) => Some(selection.id),
            _ => None,
        };
        let isolated = self.uses_test_fixtures();
        let presentation = self.layer_presentation.as_ref();
        let preparing_capture = presentation.is_some_and(|current| {
            matches!(current.purpose, LayerPurpose::Capture)
                && current.visible_ready.len() != current.areas.len()
        });
        for (&display_id, layer) in &self.layers {
            let current_display_generation = self.display_generation.clone();
            let display_generation = layer.generation;
            let current = current_display_generation.load(Ordering::Acquire) == display_generation;
            let viewport_id = layer.viewport_id();
            // The layer owns the session. Retained framework callbacks must not
            // keep a cancelled selection (and its highlight) alive.
            let selection = layer.selection.as_ref().map(Arc::downgrade);
            let positioned = layer.positioned.clone();
            let events = self.sender.clone();
            let active = current && selection.is_some();
            let pointer_display = self.active_display == Some(display_id);
            let display = layer.display.clone();
            let hint_area = presentation.and_then(|p| p.areas.get(&display_id).copied());
            let hint_panel = presentation.and_then(|p| p.ready.get(&display_id).copied());
            let pending = presentation
                .filter(|p| p.needs_frame(display_id))
                .map(|p| p.raised.clone());
            let display_bounds = display.logical_bounds();
            let bounds = layer_window::bounds(active, display_bounds, hint_panel);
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
                // Set the X11 role on every builder so overlays cover panels without reserving space.
                .with_window_type(egui::X11WindowType::Dock)
                .with_visible(
                    current
                        && (layer_window::RETAIN_IDLE
                            || (active && !preparing_capture)
                            || hint_panel.is_some()),
                );
            if let Some(bounds) = bounds {
                let bounds = layer_window::builder_bounds(ctx, viewport_id, &display, bounds);
                builder = builder
                    .with_position(bounds.min)
                    .with_inner_size(bounds.size());
            }
            layer_window::show(
                ctx,
                viewport_id,
                builder.with_mouse_passthrough(!active || preparing_capture),
                active && self.layers.len() > 1,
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
                    let first = !positioned.swap(true, Ordering::AcqRel);
                    if !layer_window::position_ready(
                        ui,
                        first,
                        position,
                        size,
                        display.scale,
                        isolated,
                    ) {
                        return;
                    }
                    let report_frame = |ui: &egui::Ui, bounds| {
                        let Some(token) = &pending else { return };
                        if ui.ctx().will_discard() {
                            return;
                        }
                        let report = if !isolated
                            && !token.swap(true, Ordering::AcqRel)
                            && let Err(error) = platform::prepare_screen_layers()
                        {
                            LayerReport::Failed(error)
                        } else if hint_panel.is_some() {
                            LayerReport::Visible(display_id)
                        } else {
                            LayerReport::Measured(display_id, bounds)
                        };
                        let _ = events.send(Event::Layer(token.clone(), report));
                        ui.ctx().request_repaint_of(ViewportId::ROOT);
                    };
                    if !active {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
                        if let Some(area) = hint_area {
                            let ratio = DESKTOP_UNITS.coordinate_ratio(
                                display.scale,
                                ui.ctx().zoom_factor(),
                                ui.ctx().pixels_per_point(),
                            );
                            let origin = position.to_vec2();
                            let local = layer_window::hint_rect(
                                area.translate(-origin) * ratio,
                                ui.max_rect(),
                            );
                            let panel = ui::screen_hint::show(
                                ui,
                                local,
                                &ui::screen_hint::unlock_text(ui.ctx()),
                            );
                            // Enclose the measured panel on the physical pixel grid.
                            let pixels = (panel / ratio).translate(origin) * display.scale;
                            let rect =
                                egui::Rect::from_min_max(pixels.min.floor(), pixels.max.ceil());
                            report_frame(ui, rect / display.scale);
                        }
                        return;
                    }
                    if let (Some(selection), Some(id)) = (&selection, session)
                        && let Ok(mut selection) = selection.lock()
                    {
                        let probe = std::env::var("S2P_FOCUS_QA").ok();
                        let mut accepts = layer_window::can_focus(ui);
                        if let Some(mode) = probe.as_deref() {
                            let arrived = ui.input(|i| {
                                let mut edges = String::new();
                                for e in &i.events {
                                    match e {
                                        egui::Event::PointerMoved(_) => edges.push('M'),
                                        egui::Event::PointerGone => edges.push('G'),
                                        egui::Event::PointerButton{..} => edges.push('B'),
                                        egui::Event::WindowFocused(true) => edges.push('F'),
                                        egui::Event::WindowFocused(false) => edges.push('L'),
                                        _ => (),
                                    }
                                }
                                eprintln!("[focus-qa] d={display_id} active={pointer_display} first={first} pointer={accepts} focus={:?} visible={:?} edges={edges}", i.viewport().focused, i.viewport().visible());
                                edges.contains(['M','B'])
                            });
                            if mode != "normal" {
                                let key = egui::Id::unique(("focus-qa", id, display_id));
                                let entered = ui.ctx().data_mut(|d| {
                                    let seen = d.get_temp_mut_or_default::<bool>(key);
                                    *seen |= arrived;
                                    *seen
                                });
                                accepts &= entered;
                                if mode == "notify" && arrived && pointer_display {
                                    ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
                                    eprintln!("[focus-qa] request on motion");
                                }
                                if mode == "native" && pointer_display && (first || arrived) {
                                    layer_window::probe_focus();
                                }
                                if !entered {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
                                    overlay::prepare(ui, &selection, false);
                                    return;
                                }
                            }
                        }
                        if preparing_capture {
                            overlay::prepare(ui, &selection, pointer_display);
                            report_frame(ui, display_bounds);
                        } else if let Some(action) =
                            overlay::show(ui, &mut selection, pointer_display && accepts)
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
