use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

use eframe::egui::{self, ColorImage, ViewportCommand, ViewportId};
use raw_window_handle::HasWindowHandle;
use snip2pin::{
    capture::{self, DESKTOP_UNITS, Display, Snapshot},
    i18n::{Locale, Message, Text},
    permission::ScreenPermission,
    pin,
    settings::{self, Binding, Preferences},
    ui::{self, launcher, overlay, pin::Action as PinAction},
};

use crate::app::capture::{
    CaptureHost, CaptureIntent, CapturePhase, SelectionOutcome, consume_escape, resolve_selection,
};
use crate::app::pins::{PinWindow, pin_builder, pin_id};
use crate::app::session::{AppSession, EditExit, EditorHost, PinHost};
use crate::platform::home_window::{self, HomeWindowBackend, Native};
use crate::platform::{self, shortcuts::Shortcut};

const SHORTCUT_SUPPRESSION: Duration = Duration::from_millis(200);
mod capture_session;
mod editor;
#[cfg(test)]
#[path = "../../app/tests/desktop_fixtures.rs"]
mod fixtures;
mod home;
mod integration;
mod launch;
mod layer_window;
mod layers;
mod pin_actions;
mod pin_views;
mod startup;
mod tray;

pub(crate) use launch::run;

fn menu_callback(ctx: &egui::Context, sender: &Sender<Event>) -> impl Fn(tray::Action) + use<> {
    let ctx = ctx.clone();
    let sender = sender.clone();
    move |action| {
        let _ = sender.send(Event::Tray(action));
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}

fn pin_menu_id() -> ViewportId {
    ViewportId::from_hash_of("pin-menu")
}

fn pin_event(action: PinAction, ctx: &egui::Context) -> Event {
    let observation = match &action {
        PinAction::Zoom(id, _) if ctx.viewport_id() == pin_id(*id) => {
            ctx.native_pixels_per_point().map(|scale| {
                PinObservation::ContentSize(ObservedSize {
                    content_size: ctx.content_rect().size() * ctx.zoom_factor(),
                    native_pixels_per_point: scale,
                })
            })
        }
        PinAction::Move(id, _) if ctx.viewport_id() == pin_id(*id) => {
            let zoom = ctx.zoom_factor();
            ctx.input(|input| ObservedPosition::from_viewport(input.viewport(), zoom))
                .map(PinObservation::OuterPosition)
        }
        _ => None,
    };
    Event::Pin(action, observation.unwrap_or_default())
}

fn dispatch_pin(action: PinAction, events: &Sender<Event>, ctx: &egui::Context) {
    let _ = events.send(pin_event(action, ctx));
    ctx.request_repaint_of(ViewportId::ROOT);
}

fn dispatch_pin_menu(
    generation: u64,
    action: PinMenuEvent,
    events: &Sender<Event>,
    ctx: &egui::Context,
) {
    if ui::pin::MenuInput::consume(ctx, generation) {
        let _ = events.send(Event::PinMenu { generation, action });
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}

fn route_pin_menu_input(ctx: &egui::Context, events: &Sender<Event>) {
    if ctx.viewport_id() != pin_menu_id()
        && ctx.current_pass_index() == 0
        && let Some(menu) = ui::pin::MenuInput::current(ctx)
    {
        let action = ctx.input(|input| {
            if input.key_pressed(egui::Key::Escape) || input.pointer.any_pressed() {
                Some(PinMenuEvent::Close(None))
            } else if input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::WindowFocused(false)))
            {
                Some(PinMenuEvent::FocusLost)
            } else {
                None
            }
        });
        if let Some(action) = action {
            dispatch_pin_menu(menu.generation, action, events, ctx);
        }
    }
}

#[derive(Clone, Copy)]
pub struct ObservedSize {
    /// Content size in native window points.
    pub content_size: egui::Vec2,
    pub native_pixels_per_point: f32,
}

#[derive(Clone, Copy)]
pub struct ObservedPosition {
    /// Outer origin in native window points.
    pub outer_origin: egui::Pos2,
    pub native_pixels_per_point: f32,
}

impl ObservedPosition {
    fn from_viewport(viewport: &egui::ViewportInfo, zoom: f32) -> Option<Self> {
        Some(Self {
            outer_origin: viewport.outer_rect?.min * zoom,
            native_pixels_per_point: viewport.native_pixels_per_point?,
        })
    }
}

/// Native geometry captured by the input viewport before the root handles the action.
#[derive(Default)]
pub enum PinObservation {
    #[default]
    None,
    ContentSize(ObservedSize),
    OuterPosition(ObservedPosition),
    MenuPosition(egui::Pos2),
}

pub enum PinMenuEvent {
    Close(Option<PinAction>),
    FocusLost,
}

pub enum LayerReport {
    Measured(u32, egui::Rect),
    Visible(u32),
    Failed(Message),
}

pub enum Event {
    DisplaysChanged,
    Layer(Arc<AtomicBool>, LayerReport),
    Shortcut {
        id: u32,
        owner: ui::shortcut::InputOwner,
    },
    ReadDesktop(u64),
    Ready {
        request_id: u64,
        result: Result<Vec<Snapshot>, Message>,
        pointer: Option<[f32; 2]>,
    },
    Selection {
        request_id: u64,
        display_id: u32,
        action: overlay::Action,
    },
    PinFrameDrawn(u64),
    BeginPinDrag {
        pin_id: u64,
        press: integration::PressId,
    },
    Pin(PinAction, PinObservation),
    PinMenu {
        generation: u64,
        action: PinMenuEvent,
    },
    Tray(tray::Action),
    QuitDecision {
        request_id: u64,
        outcome: Result<bool, Message>,
    },
}

type Phase = CapturePhase<u64, PinSelection>;

struct PinSelection {
    id: u64,
    pending_pin: Option<u64>,
}

struct Layer {
    display: Display,
    generation: u64,
    selection: Option<Arc<Mutex<overlay::Selection>>>,
    applied_ratio: Arc<AtomicU32>,
    paint_pending: bool,
}

impl Layer {
    fn idle(display: Display, generation: u64) -> Self {
        Self {
            display,
            generation,
            selection: None,
            applied_ratio: Arc::default(),
            paint_pending: false,
        }
    }

    fn viewport_id(&self) -> ViewportId {
        ViewportId::from_hash_of(("selection", self.display.id, self.generation))
    }
}

enum LayerPurpose {
    Hint { pin: u64 },
    Capture,
}

struct LayerPresentation {
    purpose: LayerPurpose,
    areas: BTreeMap<u32, egui::Rect>,
    until: Option<Instant>,
    ready: BTreeMap<u32, egui::Rect>,
    visible_ready: BTreeSet<u32>,
    raised: Arc<AtomicBool>,
}

type Pin = PinWindow<NativeWindow>;

pub(crate) struct NativeWindow {
    zoom: platform::pin_zoom::PinZoom,
    initial: egui::Rect,
    display_scale: f32,
    fallback_area: usize,
    work_areas: Arc<[egui::Rect]>,
    // The UI callback has drawn the image; compositor presentation is not observed.
    first_frame_drawn: Arc<AtomicBool>,
    presentation: integration::PinPresentation,
}

impl NativeWindow {
    fn new(
        id: u64,
        initial: egui::Rect,
        display_scale: f32,
        fallback_area: usize,
        work_areas: Arc<[egui::Rect]>,
    ) -> Self {
        Self {
            initial,
            display_scale,
            fallback_area,
            work_areas,
            zoom: platform::pin_zoom::PinZoom::new(id),
            first_frame_drawn: Arc::new(AtomicBool::new(false)),
            presentation: Default::default(),
        }
    }
}

impl PinWindow<NativeWindow> {
    fn release(self, id: u64, ctx: &egui::Context) -> bool {
        let closed_menu = ui::pin::forget(ctx, id);
        if self.window.first_frame_drawn.load(Ordering::Acquire) {
            ctx.send_viewport_cmd_to(pin_id(id), ViewportCommand::Close);
        }
        closed_menu
    }
}

struct PinMenu {
    focused: Arc<AtomicBool>,
    native_focus: platform::pin_window::AppFocus,
}

struct QuitConfirmation {
    id: u64,
    presentation: QuitPresentation,
}

enum QuitPresentation {
    AwaitingHost,
    Ready,
    Native(platform::quit_prompt::Dialog),
    Fallback,
}

pub struct Snip2Pin {
    session: AppSession<NativeWindow>,
    services: integration::Services,
    clipboard: platform::clipboard::Clipboard,
    events: Receiver<Event>,
    sender: Sender<Event>,
    phase: Phase,
    next_capture_id: u64,
    capture_worker: Option<capture::Worker>,
    display_generation: Arc<AtomicU64>,
    applied_display_generation: u64,
    layers: BTreeMap<u32, Layer>,
    active_display: Option<u32>,
    pin_menu: Option<PinMenu>,
    layer_presentation: Option<LayerPresentation>,
    quit_confirmation: Option<QuitConfirmation>,
    next_quit_request: u64,
    // Only the newest paste can take focus after its first frame.
    pending_paste_focus: Option<u64>,
    shortcut: Option<Shortcut>,
    icon_data: Option<Arc<egui::IconData>>,
    config_path: Option<PathBuf>,
    suppress_shortcut_until: Instant,
    #[cfg(test)]
    test_fixtures: bool,
    tray: Option<tray::Tray>,
    startup: Option<startup::Startup>,
    startup_enabled: bool,
    exiting: bool,
    home_visible: bool,
    booting: bool,
    permission: ScreenPermission,
    relaunch: launch::Relaunch,
}

impl Snip2Pin {
    fn uses_test_fixtures(&self) -> bool {
        #[cfg(test)]
        return self.test_fixtures;
        #[cfg(not(test))]
        false
    }

    fn read_displays(ctx: &egui::Context, _isolated: bool) -> Result<Vec<Display>, Message> {
        #[cfg(test)]
        if _isolated {
            return Ok(vec![fixtures::display()]);
        }
        let mut displays = capture::displays()?;
        Native::sync_displays(ctx, &mut displays);
        Ok(displays)
    }

    fn read_work_areas(displays: &[Display], _isolated: bool) -> Vec<egui::Rect> {
        #[cfg(test)]
        if _isolated {
            return displays.iter().map(Display::desktop_bounds).collect();
        }
        platform::pin_work_areas(displays)
    }

    fn read_pointer(_isolated: bool) -> Option<[f32; 2]> {
        #[cfg(test)]
        if _isolated {
            return None;
        }
        platform::pointer_position()
    }

    pub(super) fn from_context(cc: &eframe::CreationContext<'_>) -> Self {
        platform::install_fonts(&cc.egui_ctx);
        let relaunch = launch::take_relaunch(&cc.egui_ctx);
        let clipboard = platform::clipboard::Clipboard::Native(None);
        let (sender, events) = mpsc::channel();
        let config_path = settings::path();
        let os = cc.egui_ctx.os();
        let defaults = Preferences::defaults_for(os);
        let loaded = config_path
            .as_deref()
            .map(Preferences::load)
            .unwrap_or(Ok(defaults));
        let mut message = loaded.as_ref().err().cloned();
        let mut launcher =
            crate::app::initialize_ui(&cc.egui_ctx, loaded.unwrap_or(defaults), Locale::system());
        let locale = launcher.locale();
        cc.egui_ctx.send_viewport_cmd_to(
            ViewportId::ROOT,
            ViewportCommand::Title(locale.text(Text::WindowTitle).into()),
        );
        let shortcut = match register_shortcut(launcher.preferences.binding, &sender, &cc.egui_ctx)
        {
            Ok((shortcut, warning)) => {
                if let Some(warning) = warning {
                    launcher.recording.set_feedback(warning);
                }
                Some(shortcut)
            }
            Err(error) => {
                launcher
                    .recording
                    .set_feedback(Text::GlobalShortcutError.context(error));
                None
            }
        };
        Native::bind_monitors(cc);
        let displays = Self::read_displays(&cc.egui_ctx, false);
        if let Err(error) = &displays {
            message = Some(error.clone());
        }
        let displays = displays.unwrap_or_default();
        platform::tooltip::configure(&cc.egui_ctx, || platform::pin_work_areas(&displays).into());
        let layers: BTreeMap<_, _> = displays
            .into_iter()
            .map(|display| (display.id, Layer::idle(display, 0)))
            .collect();
        let tray = tray::Tray::new(locale, menu_callback(&cc.egui_ctx, &sender))
            .map_err(|error| {
                message = Some(Text::TrayError.context(error));
                home_window::prepare(&cc.egui_ctx);
                cc.egui_ctx
                    .send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(true));
            })
            .ok();
        let (startup, startup_enabled) = match startup::Startup::new()
            .and_then(|startup| startup.enabled().map(|enabled| (startup, enabled)))
        {
            Ok((startup, enabled)) => (Some(startup), enabled),
            Err(error) => {
                message = Some(Text::StartupError.context(error));
                (None, false)
            }
        };
        let home_visible = !std::env::args().any(|arg| arg == "--background")
            || tray.is_none()
            || layers.is_empty();
        let display_generation = Arc::new(AtomicU64::new(0));
        let services = integration::Services::install(
            &cc.egui_ctx,
            &sender,
            &display_generation,
            &mut message,
        );
        Self {
            events,
            services,
            session: AppSession::new(launcher, message),
            sender,
            phase: Phase::Idle,
            next_capture_id: 0,
            capture_worker: None,
            display_generation,
            applied_display_generation: 0,
            layers,
            active_display: None,
            clipboard,
            pin_menu: None,
            layer_presentation: None,
            quit_confirmation: None,
            next_quit_request: 0,
            pending_paste_focus: None,
            shortcut,
            icon_data: None,
            config_path,
            suppress_shortcut_until: Instant::now(),
            #[cfg(test)]
            test_fixtures: false,
            tray,
            startup,
            startup_enabled,
            exiting: false,
            home_visible,
            booting: true,
            permission: ScreenPermission::default(),
            relaunch,
        }
    }
}

impl Snip2Pin {
    fn global_capture_registered(&self) -> bool {
        self.shortcut
            .as_ref()
            .is_some_and(Shortcut::capture_registered)
    }

    fn handle_event(&mut self, event: Event, ctx: &egui::Context) {
        match event {
            // A pin may still own keyboard focus while the capture layers are opening.
            Event::Pin(PinAction::Escape(_), _) if self.phase.active() => self.cancel_capture(ctx),
            Event::Pin(action, observation) => {
                self.handle_pin_action(action, observation, ctx);
            }
            Event::DisplaysChanged => {
                let isolated = self.uses_test_fixtures();
                self.refresh_displays(ctx, || Self::read_displays(ctx, isolated));
            }
            Event::Layer(token, report) => self.layer_report(&token, report, ctx),
            Event::Shortcut { id, owner } => {
                let unlock = Binding::unlock_all(ctx.os());
                let binding = if id == unlock.0.id() {
                    unlock
                } else if id == self.session.launcher.preferences.binding.0.id() {
                    self.session.launcher.preferences.binding
                } else {
                    return;
                };
                if let ui::shortcut::InputOwner::Recording(generation) = owner {
                    if let Some(binding) = self
                        .session
                        .launcher
                        .recording
                        .registered(generation, binding, ctx)
                    {
                        self.apply_recorded_binding(binding, ctx);
                    }
                } else if owner == ui::shortcut::InputOwner::Application
                    && !self.session.launcher.recording.blocks_input(ctx)
                {
                    if binding == unlock {
                        self.unlock_pins(ctx);
                    } else if Instant::now() >= self.suppress_shortcut_until {
                        self.capture_command(ctx);
                    }
                }
            }
            Event::ReadDesktop(id) => self.read_desktop(id, ctx),
            Event::Ready {
                request_id: id,
                result,
                pointer,
            } => self.accept_capture(id, result, pointer, ctx),
            Event::Selection {
                request_id: id,
                display_id,
                action,
            } => self.selection_action(id, display_id, action, ctx),
            Event::PinFrameDrawn(id) => self.first_pin_frame(id, ctx),
            Event::BeginPinDrag { pin_id: id, press } => {
                if !self.session.launcher.recording.blocks_input(ctx)
                    && self.session.pins.transform_target(id).is_some()
                {
                    self.services.begin_drag(id, press);
                }
            }
            Event::PinMenu { generation, action } => {
                if self.pin_menu.is_none()
                    || ui::pin::MenuInput::current(ctx)
                        .is_none_or(|menu| menu.generation != generation)
                {
                    return;
                }
                match action {
                    PinMenuEvent::Close(action) => {
                        self.close_pin_menu(ctx);
                        if let Some(action) = action {
                            self.handle_pin_action(action, PinObservation::default(), ctx);
                        }
                    }
                    PinMenuEvent::FocusLost => {
                        let isolated = self.uses_test_fixtures();
                        self.check_pin_menu_focus(ctx, |menu| {
                            if isolated {
                                None
                            } else {
                                menu.native_focus.current()
                            }
                        });
                    }
                }
            }
            Event::Tray(action) => self.tray_action(action, ctx),
            Event::QuitDecision {
                request_id: id,
                outcome,
            } => self.quit_decision(id, outcome, ctx),
        }
    }

    fn handle_pin_action(
        &mut self,
        action: PinAction,
        observation: PinObservation,
        ctx: &egui::Context,
    ) {
        if !self.exiting && self.quit_confirmation.is_none() {
            self.dispatch_pin(action, observation, self.phase.blocks_input(), ctx);
        }
    }

    fn tray_action(&mut self, action: tray::Action, ctx: &egui::Context) {
        use tray::Action;
        match action {
            Action::Home => self.show_home(ctx),
            Action::Capture => self.capture_after(ctx, || platform::tooltip::watch_tray_close(ctx)),
            Action::Help => ctx.open_url(egui::OpenUrl::new_tab(
                self.session.launcher.locale().help_url(),
            )),
            Action::ShowMenu => {
                let state = self.menu_state();
                if let Some(tray) = &mut self.tray {
                    tray.update(state);
                    match tray.show_menu() {
                        Ok(true) => self.capture_command(ctx),
                        Ok(false) => {}
                        Err(error) => self.session.message = Some(error),
                    }
                }
            }
            Action::UnlockPins => self.unlock_pins(ctx),
            Action::Pin { id, command } => {
                self.handle_event(pin_event(ui::pin::Action::from_menu(id, command), ctx), ctx);
            }
            Action::ClosePins => {
                self.close_pins(ctx);
                if matches!(
                    self.phase,
                    Phase::Selecting(PinSelection {
                        pending_pin: Some(_),
                        ..
                    })
                ) {
                    self.reset_capture(ctx);
                }
            }
            Action::Quit => self.request_quit(ctx),
        }
    }

    fn window_icon(&self, builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
        match &self.icon_data {
            Some(data) => builder.with_icon(data.clone()),
            None => builder,
        }
    }
}

impl eframe::App for Snip2Pin {
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        tray::disconnect();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.session.pins.sync_clipboard(ctx);
        self.phase.begin_frame(ctx);
        if !self.session.launcher.recording.blocks_input(ctx)
            && ui::shortcut::take_unlock_request(ctx)
        {
            self.unlock_pins(ctx);
        }
        if self.phase.blocks_input() && consume_escape(ctx) {
            self.cancel_capture(ctx);
        }
        self.update_icon(ctx);
        let events = self.events.try_iter().collect::<Vec<_>>();
        let displays_changed = events
            .iter()
            .any(|event| matches!(event, Event::DisplaysChanged));
        if displays_changed {
            // Invalidate the frozen session before consuming any queued crop or
            // capture result, even if that input reached the channel first.
            self.handle_event(Event::DisplaysChanged, ctx);
        }
        for event in events {
            if !matches!(event, Event::DisplaysChanged) {
                self.handle_event(event, ctx);
            }
        }
        // Let this pass retire invalidated windows before preparing the new
        // layers. Deferred callbacks also reject the previous display generation.
        if !displays_changed
            && !self.uses_test_fixtures()
            && let Err(error) = platform::prepare_floating_windows()
        {
            self.session.message = Some(error);
        }
        if let Some(until) = self.layer_presentation.as_ref().and_then(|hint| hint.until) {
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.clear_layer_presentation(ctx);
            } else {
                ctx.request_repaint_after_for(remaining, ViewportId::ROOT);
            }
        }
        if ctx.input(|input| input.viewport().close_requested()) {
            self.close_home(ctx);
        }
        self.prepare_quit_prompt(ctx, frame);
        self.update_text_recognition(ctx);
        let menu = self.menu_state();
        if let Some(tray) = &mut self.tray {
            tray.update(menu);
        }
        self.services.update_menu(menu);
        self.show_pins(ctx);
        self.show_editor(ctx);
        self.show_pin_menu(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        route_pin_menu_input(&ctx, &self.sender);
        self.show_layers(&ctx);
        self.paint_pending_layers(&ctx);
        let target = ctx.input(focused_viewport).and_then(|viewport| {
            self.session
                .pins
                .iter()
                .find_map(|(&id, pin)| (pin_id(id) == viewport).then(|| (id, pin.locked())))
        });
        if !self.session.launcher.recording.blocks_input(&ctx)
            && !ui::pin::MenuInput::blocks_input(&ctx)
        {
            ui::pin::route_gesture(ui, &|action| dispatch_pin(action, &self.sender, &ctx));
            if !self.phase.blocks_input() {
                ui::pin::route_clipboard(ui, target, None, &|action| {
                    dispatch_pin(action, &self.sender, &ctx)
                });
            }
        }
        if !self.prepare_home(&ctx) {
            return;
        }
        if ui::pin::MenuInput::blocks_input(&ctx) {
            ui.disable();
        }
        self.update_icon(&ctx);
        if self.session.launcher.recording.active() && self.quit_confirmation.is_none() {
            self.record_key(ui);
        }
        let capture = self.phase.controls();
        let locale = self.session.launcher.locale();
        let pins = self.session.pins.entries(target.map(|(id, _)| id), |pin| {
            pin.window.first_frame_drawn.load(Ordering::Acquire)
        });
        let action = ui
            .add_enabled_ui(self.quit_confirmation.is_none(), |ui| {
                launcher::show(
                    ui,
                    &self.session.launcher,
                    launcher::Model {
                        pins: &pins,
                        message: self.session.message.as_ref(),
                        global_shortcut: self.global_capture_registered(),
                        capture,
                        startup: self.startup.as_ref().map(|_| self.startup_enabled),
                        permission_required: self.permission == ScreenPermission::Required,
                    },
                )
            })
            .inner;
        match action {
            Some(launcher::Action::Capture) => self.capture_command(&ctx),
            Some(launcher::Action::RecordShortcut) => {
                self.end_editor(EditExit::Cancel, &ctx);
                self.session.launcher.recording.toggle(&ctx);
            }
            Some(launcher::Action::ViewPreferences(preferences)) => {
                self.change_view_preferences(preferences, &ctx)
            }
            Some(launcher::Action::Startup(enabled)) => self.set_startup(enabled),
            Some(launcher::Action::OpenCaptureSettings) => {
                if let Err(error) = platform::open_capture_settings() {
                    self.session.message = Some(error);
                }
            }
            Some(launcher::Action::Restart) => self.restart(&ctx),
            // Root-list operations take effect before the next input frame.
            Some(launcher::Action::Pin(
                action
                @ (PinAction::LocatePin(_) | PinAction::RenamePin(..) | PinAction::ClosePins),
            )) => self.handle_pin_action(action, PinObservation::default(), &ctx),
            Some(launcher::Action::Pin(action)) => dispatch_pin(action, &self.sender, &ctx),
            None => {}
        }
        self.show_quit_modal(&ctx, locale);
        if !self.session.launcher.recording.blocks_input(&ctx)
            && capture == launcher::CaptureState::Idle
            && !self.phase.blocks_input()
            && self.quit_confirmation.is_none()
            && ui::shortcut::take_capture_request(&ctx, self.session.launcher.preferences.binding)
        {
            self.capture_command(&ctx);
        }
    }
}

#[cfg(test)]
fn layer_id(display_id: u32) -> ViewportId {
    ViewportId::from_hash_of(("selection", display_id, 0_u64))
}

fn retire_stale_layer(ctx: &egui::Context, generation: u64, current: &AtomicU64) -> bool {
    if current.load(Ordering::Acquire) == generation {
        return false;
    }
    ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(true));
    ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    true
}

fn register_shortcut(
    binding: Binding,
    events: &Sender<Event>,
    ctx: &egui::Context,
) -> Result<(Shortcut, Option<Message>), Message> {
    let events = events.clone();
    let ctx = ctx.clone();
    Shortcut::register(binding, ctx.os(), move |id| {
        queue_shortcut(id, &events, &ctx)
    })
}

fn queue_shortcut(id: u32, events: &Sender<Event>, ctx: &egui::Context) {
    // Preserve input ownership at arrival, even if UI cancellation or completion
    // happens before root logic drains this channel.
    let owner = ui::shortcut::Recorder::input_owner(ctx);
    let _ = events.send(Event::Shortcut { id, owner });
    ctx.request_repaint_of(ViewportId::ROOT);
}

/// Snapshot the observed content rectangle, never the pin's initial placement.
fn observed_pin_bounds(ctx: &egui::Context, id: u64) -> Option<egui::Rect> {
    let zoom = ctx.zoom_factor();
    ctx.input(|input| {
        let viewport = input.raw.viewports.get(&pin_id(id))?;
        DESKTOP_UNITS.viewport_bounds(viewport, zoom)
    })
}

fn focused_viewport(input: &egui::InputState) -> Option<ViewportId> {
    if input.viewport().focused == Some(true) {
        return Some(input.raw.viewport_id);
    }
    let mut focused = input
        .raw
        .viewports
        .iter()
        .filter_map(|(&id, info)| (info.focused == Some(true)).then_some(id));
    let owner = focused.next()?;
    // Other viewports' observations can overlap until both have repainted.
    focused.next().is_none().then_some(owner)
}

#[cfg(test)]
#[path = "../../app/tests/desktop.rs"]
mod tests;
