//! Native capture request delivery and display-epoch validation.
use super::*;

impl CaptureHost for Snip2Pin {
    fn capture_intent(&self, ctx: &egui::Context) -> CaptureIntent {
        if self.exiting || self.quit_confirmation.is_some() {
            return CaptureIntent::Ignore;
        }
        self.phase
            .intent(self.session.launcher.recording.blocks_input(ctx))
    }

    fn begin_desktop_capture(&mut self, ctx: &egui::Context) {
        if !self.display_layout_is_current() {
            return;
        }
        self.end_editor(false, ctx);
        self.session.pins.forget_input(ctx);
        self.clear_layer_presentation(ctx);
        if !self.check_capture_permission(
            ctx,
            platform::capture_permission,
            platform::request_capture_permission,
        ) {
            return;
        }
        // A logic-only tick may still see input from before this capture began.
        consume_escape(ctx);
        let id = self.start_capture_request();
        self.close_pin_menu(ctx);
        self.session.message = None;
        if let Err(error) = self.request_capture(id, ctx) {
            self.session.message = Some(error);
            self.reset_capture(ctx);
        }
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    fn cancel_desktop_capture(&mut self, ctx: &egui::Context) {
        self.reset_capture(ctx);
    }
}

impl Snip2Pin {
    pub(super) fn request_capture(&mut self, id: u64, ctx: &egui::Context) -> Result<(), Message> {
        let isolated = self.uses_test_fixtures();
        let worker = match &mut self.capture_worker {
            Some(worker) => worker,
            slot @ None => {
                let sender = self.sender.clone();
                let repaint = ctx.clone();
                slot.insert(capture::Worker::new(
                    move |cancelled| {
                        #[cfg(test)]
                        if isolated {
                            return Ok(vec![fixtures::windows()]);
                        }
                        capture::desktop(cancelled)
                    },
                    move |id, result| {
                        let pointer = result
                            .as_ref()
                            .ok()
                            .and_then(|_| Self::read_pointer(isolated));
                        let _ = sender.send(Event::Ready {
                            request_id: id,
                            result,
                            pointer,
                        });
                        repaint.request_repaint_of(ViewportId::ROOT);
                    },
                )?)
            }
        };
        // Capture the visible desktop without changing window visibility.
        worker.request(id)
    }

    pub(super) fn start_capture_request(&mut self) -> u64 {
        debug_assert!(matches!(self.phase, Phase::Idle));
        self.next_capture_id = self.next_capture_id.wrapping_add(1);
        let id = self.next_capture_id;
        self.phase = Phase::Reading(id);
        id
    }

    pub(super) fn check_capture_permission(
        &mut self,
        ctx: &egui::Context,
        preflight: impl FnMut() -> bool,
        request: impl FnOnce() -> bool,
    ) -> bool {
        if self.uses_test_fixtures() || self.permission.authorize(preflight, request) {
            return true;
        }
        self.session.message = None;
        self.tray_action(crate::tray::Action::Home, ctx);
        false
    }

    pub(super) fn cancel_capture(&mut self, ctx: &egui::Context) {
        if let Phase::Selecting(PinSelection { pending_pin, .. }) = &mut self.phase
            && let Some(id) = pending_pin.take()
        {
            self.close_pin(id, ctx);
        }
        self.reset_capture(ctx);
    }

    pub(super) fn reset_capture(&mut self, ctx: &egui::Context) {
        drop(self.release_layer_presentation());
        ctx.set_cursor_icon(egui::CursorIcon::Default);
        if let Some(worker) = &self.capture_worker {
            worker.cancel();
        }
        let was_selecting = matches!(self.phase, Phase::Selecting(_));
        for layer in self.layers.values_mut() {
            layer.selection = None;
            layer.paint_pending = true;
            ctx.send_viewport_cmd_to(layer.viewport_id(), ViewportCommand::MousePassthrough(true));
        }
        self.phase = Phase::Idle;
        self.active_display = None;
        if was_selecting && !self.uses_test_fixtures() {
            platform::finish_capture(ctx);
        }
        Self::request_layer_update(ctx);
    }

    pub(super) fn refresh_displays(
        &mut self,
        ctx: &egui::Context,
        read: impl FnOnce() -> Result<Vec<Display>, Message>,
    ) {
        // Frozen images and coordinates belong to the old topology. Release
        // input before querying the replacement; never capture automatically.
        let was_capturing = self.phase.active();
        let generation = self
            .display_generation
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        self.applied_display_generation = generation;
        let retired = std::mem::take(&mut self.layers);
        self.cancel_capture(ctx);
        for layer in retired.into_values() {
            // Retire every old surface, including displays whose physical IDs
            // survived. A pass-through window can still show an old blue frame.
            ctx.send_viewport_cmd_to(layer.viewport_id(), ViewportCommand::MousePassthrough(true));
            ctx.send_viewport_cmd_to(layer.viewport_id(), ViewportCommand::Close);
        }
        let displays = match read() {
            Ok(displays) => {
                if was_capturing {
                    self.session.message = Some(Text::DisplaysChanged.into());
                }
                displays
            }
            Err(error) => {
                self.session.message = Some(error);
                Vec::new()
            }
        };
        self.refresh_work_areas(&displays, ctx);
        self.layers = displays
            .into_iter()
            .map(|display| {
                let mut layer = Layer::idle(display, generation);
                layer.paint_pending = true;
                (layer.display.id, layer)
            })
            .collect();
    }

    pub(super) fn display_layout_is_current(&self) -> bool {
        self.applied_display_generation == self.display_generation.load(Ordering::Acquire)
    }

    fn refresh_work_areas(&mut self, displays: &[Display], ctx: &egui::Context) {
        let work_areas: Arc<[_]> =
            Self::read_work_areas(displays, self.uses_test_fixtures()).into();
        ui::tooltip::WorkAreas::Desktop(work_areas.clone(), DESKTOP_UNITS).install(ctx);
        if work_areas.is_empty() {
            return;
        }
        for (&id, pin) in self.session.pins.iter_mut() {
            pin.window.work_areas = work_areas.clone();
            pin.window.fallback_area = 0;
            ctx.request_repaint_of(pin_id(id));
        }
    }

    pub(super) fn accept_capture(
        &mut self,
        id: u64,
        result: Result<Vec<Snapshot>, Message>,
        pointer: Option<[f32; 2]>,
        ctx: &egui::Context,
    ) {
        if !matches!(self.phase, Phase::Reading(current) if current == id) {
            return;
        }
        // Notifications can arrive after root drained its event batch. Do not
        // adopt the new epoch for an old result while invalidation is queued.
        if !self.display_layout_is_current() {
            self.cancel_capture(ctx);
            return;
        }
        let result = result.and_then(|snapshots| {
            let limit = ctx.input(|input| input.max_texture_side);
            if snapshots.iter().any(|snapshot| {
                snapshot
                    .pixels
                    .resolution()
                    .iter()
                    .any(|side| *side > limit)
            }) {
                Err(Text::TextureLimit.with(limit))
            } else {
                Ok(snapshots)
            }
        });
        match result {
            Ok(snapshots) if !snapshots.is_empty() => {
                let generation = self.applied_display_generation;
                let displays = snapshots
                    .iter()
                    .map(|snapshot| snapshot.display.clone())
                    .collect::<Vec<_>>();
                self.refresh_work_areas(&displays, ctx);
                if !self.display_layout_is_current() {
                    self.cancel_capture(ctx);
                    return;
                }
                self.active_display = pointer
                    .and_then(|point| snapshots.iter().find(|shot| shot.display.contains(point)))
                    .or_else(|| snapshots.first())
                    .map(|shot| shot.display.id);
                // Refresh topology on every capture, including display hot-plug.
                self.layers = snapshots
                    .into_iter()
                    .map(|snapshot| {
                        let step = platform::selection_pixel_step(&snapshot);
                        let selection = overlay::Selection::new(
                            ctx,
                            snapshot.pixels,
                            snapshot.display.capture_surface(step),
                            snapshot.windows.iter().copied(),
                        );
                        let mut layer = Layer::idle(snapshot.display, generation);
                        layer.selection = Some(Arc::new(Mutex::new(selection)));
                        (layer.display.id, layer)
                    })
                    .collect();
                self.phase = Phase::Selecting(PinSelection {
                    id,
                    pending_pin: None,
                });
                if cfg!(target_os = "windows") {
                    self.layer_presentation = Some(LayerPresentation {
                        purpose: LayerPurpose::Capture,
                        areas: self
                            .layers
                            .iter()
                            .map(|(&id, layer)| (id, layer.display.logical_bounds()))
                            .collect(),
                        until: None,
                        ready: BTreeMap::new(),
                        visible_ready: BTreeSet::new(),
                        raised: Arc::new(AtomicBool::new(false)),
                    });
                    self.queue_layer_paints(self.layers.keys().copied().collect::<Vec<_>>(), ctx);
                }
                for layer in self.layers.values() {
                    ctx.request_repaint_of(layer.viewport_id());
                }
                ctx.request_repaint_of(ViewportId::ROOT);
            }
            result => {
                self.session.message =
                    Some(result.err().unwrap_or_else(|| Text::NoDisplays.into()));
                if !self.uses_test_fixtures() && !platform::capture_permission() {
                    self.permission = ScreenPermission::Required;
                }
                self.reset_capture(ctx);
                self.tray_action(crate::tray::Action::Home, ctx);
            }
        }
    }

    pub(super) fn selection_action(
        &mut self,
        id: u64,
        display_id: u32,
        action: overlay::Action,
        ctx: &egui::Context,
    ) {
        let isolated = self.uses_test_fixtures();
        if !self.display_layout_is_current() {
            self.cancel_capture(ctx);
            return;
        }
        let Phase::Selecting(PinSelection {
            id: current,
            pending_pin,
        }) = &mut self.phase
        else {
            return;
        };
        if id != *current || (pending_pin.is_some() && !matches!(action, overlay::Action::Cancel)) {
            return;
        }
        let layer = self.layers.get(&display_id);
        let outcome = resolve_selection(action, |rect| {
            layer?
                .selection
                .as_ref()
                .and_then(|selection| selection.lock().ok()?.crop(rect))
        });
        match (outcome, layer) {
            (SelectionOutcome::Pin(crop), Some(layer)) => {
                let display_scale = layer.display.scale;
                let displays: Vec<_> = self
                    .layers
                    .values()
                    .map(|layer| layer.display.clone())
                    .collect();
                let work_areas = Self::read_work_areas(&displays, isolated);
                let source_area = displays
                    .iter()
                    .position(|display| display.id == display_id)
                    .expect("source display in current layers");
                // Native work-area queries may deliver another display notification.
                // Commit the crop only while its frozen coordinate space is valid.
                if self.applied_display_generation
                    != self.display_generation.load(Ordering::Acquire)
                {
                    self.cancel_capture(ctx);
                    return;
                }
                self.pending_paste_focus = None;
                let source_bounds =
                    work_areas[source_area] / DESKTOP_UNITS.per_point(display_scale);
                let pin_id = self.session.pins.add_capture(
                    ctx,
                    crop,
                    source_bounds,
                    ctx.zoom_factor().recip(),
                    |id, initial| {
                        NativeWindow::new(
                            id,
                            initial,
                            display_scale,
                            source_area,
                            work_areas.into(),
                        )
                    },
                );
                // Keep the selection image until the pin has painted its first frame.
                *pending_pin = Some(pin_id);
                ctx.request_repaint_of(ViewportId::ROOT);
            }
            (SelectionOutcome::Activate, Some(_)) => {
                self.active_display = Some(display_id);
                for layer in self.layers.values() {
                    ctx.request_repaint_of(layer.viewport_id());
                }
            }
            (SelectionOutcome::Activate, None) => {}
            (SelectionOutcome::Cancel | SelectionOutcome::Pin(_), _) => self.cancel_capture(ctx),
        }
    }
}
