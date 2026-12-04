use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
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
#[cfg(target_os = "macos")]
use std::cell::Cell;

use super::capture::{
    CaptureHost, CaptureIntent, CapturePhase, SelectionOutcome, consume_escape, resolve_selection,
};
use super::editor::route_toolbar_focus;
use super::editor_host::EditorHost;
use super::session::AppSession;
use super::window::{ImageTransfer, PinWindow, pin_builder, pin_id};
use crate::platform::{self, Shortcut};

const SHORTCUT_SUPPRESSION: Duration = Duration::from_millis(200);
const OVERLAY_SIZE_TOLERANCE: f32 = 0.5;
#[path = "capture_session.rs"]
mod capture_session;
#[cfg(target_os = "macos")]
#[path = "../macos/dock.rs"]
mod dock;
#[path = "editor.rs"]
mod editor;
#[cfg(test)]
#[path = "../../app/tests/desktop_fixtures.rs"]
mod fixtures;
#[path = "launch.rs"]
mod launch;
#[path = "layers.rs"]
mod layers;

pub(crate) use launch::run;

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

pub enum Event {
    DisplaysChanged,
    LayerFrameDrawn {
        hint: Arc<AtomicBool>,
        display: u32,
        bounds: egui::Rect,
    },
    LayerVisibleFrameDrawn {
        hint: Arc<AtomicBool>,
        display: u32,
    },
    LayerError {
        hint: Arc<AtomicBool>,
        error: Message,
    },
    Shortcut {
        id: u32,
        owner: ui::shortcut::InputOwner,
    },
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
    #[cfg(target_os = "macos")]
    BeginPinDrag {
        pin_id: u64,
        press: platform::macos_drag::PressId,
    },
    Pin(PinAction, PinObservation),
    PinMenu {
        generation: u64,
        action: PinMenuEvent,
    },
    Tray(crate::tray::Action),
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
    positioned: Arc<AtomicBool>,
    paint_pending: bool,
}

impl Layer {
    fn idle(display: Display, generation: u64) -> Self {
        Self {
            display,
            generation,
            selection: None,
            positioned: Arc::new(AtomicBool::new(false)),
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
    #[cfg(target_os = "macos")]
    lock_limits: Option<platform::PinLock>,
    #[cfg(target_os = "macos")]
    // Visible(true) has been sent after hidden initialization.
    show_requested: Cell<bool>,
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
            #[cfg(target_os = "macos")]
            lock_limits: None,
            #[cfg(target_os = "macos")]
            show_requested: Cell::new(false),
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
    #[cfg(target_os = "macos")]
    editor_lock: Option<platform::PinLock>,
    clipboard: platform::clipboard::Clipboard,
    events: Receiver<Event>,
    sender: Sender<Event>,
    phase: Phase,
    next_capture_id: u64,
    capture_worker: Option<capture::Worker>,
    display_generation: Arc<AtomicU64>,
    applied_display_generation: u64,
    #[cfg(target_os = "macos")]
    _display_observer: Option<platform::macos_displays::DisplayChanges>,
    layers: BTreeMap<u32, Layer>,
    active_display: Option<u32>,
    pin_menu: Option<PinMenu>,
    layer_presentation: Option<LayerPresentation>,
    quit_confirmation: Option<QuitConfirmation>,
    next_quit_request: u64,
    #[cfg(target_os = "macos")]
    pin_drag: platform::macos_drag::DragEvents,
    // Only the newest paste can take focus after its first frame.
    pending_paste_focus: Option<u64>,
    shortcut: Option<Shortcut>,
    icon_data: Option<Arc<egui::IconData>>,
    config_path: Option<PathBuf>,
    suppress_shortcut_until: Instant,
    #[cfg(test)]
    test_fixtures: bool,
    tray: Option<crate::tray::Tray>,
    #[cfg(target_os = "macos")]
    dock: Option<dock::Dock>,
    startup: Option<crate::startup::Startup>,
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

    fn read_displays(_isolated: bool) -> Result<Vec<Display>, Message> {
        #[cfg(test)]
        if _isolated {
            return Ok(vec![fixtures::display()]);
        }
        capture::displays()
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
            super::initialize_launcher(&cc.egui_ctx, loaded.unwrap_or(defaults), Locale::system());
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
        let displays = capture::displays();
        if let Err(error) = &displays {
            message = Some(error.clone());
        }
        let layers: BTreeMap<_, _> = displays
            .unwrap_or_default()
            .into_iter()
            .map(|display| (display.id, Layer::idle(display, 0)))
            .collect();
        let tray = {
            let sender = sender.clone();
            let ctx = cc.egui_ctx.clone();
            match crate::tray::Tray::new(locale, move |action| {
                let _ = sender.send(Event::Tray(action));
                ctx.request_repaint_of(ViewportId::ROOT);
            }) {
                Ok(tray) => Some(tray),
                Err(error) => {
                    message = Some(Text::TrayError.context(error));
                    cc.egui_ctx
                        .send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(true));
                    cc.egui_ctx
                        .send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Decorations(true));
                    cc.egui_ctx.send_viewport_cmd_to(
                        ViewportId::ROOT,
                        ViewportCommand::MousePassthrough(false),
                    );
                    None
                }
            }
        };
        let (startup, startup_enabled) = match crate::startup::Startup::new()
            .and_then(|startup| startup.enabled().map(|enabled| (startup, enabled)))
        {
            Ok((startup, enabled)) => (Some(startup), enabled),
            Err(error) => {
                message = Some(Text::StartupError.context(error));
                (None, false)
            }
        };
        #[cfg(target_os = "macos")]
        let dock = {
            let sender = sender.clone();
            let ctx = cc.egui_ctx.clone();
            match dock::Dock::new(move |action| {
                let _ = sender.send(Event::Tray(action));
                ctx.request_repaint_of(ViewportId::ROOT);
            }) {
                Ok(mut dock) => {
                    if let Err(error) = dock.load_menu() {
                        message = Some(error);
                    }
                    Some(dock)
                }
                Err(error) => {
                    message = Some(error);
                    None
                }
            }
        };
        let home_visible = !std::env::args().any(|arg| arg == "--background")
            || tray.is_none()
            || layers.is_empty();
        #[cfg(target_os = "macos")]
        let pin_drag = platform::macos_drag::DragEvents::install().unwrap_or_else(|error| {
            message = Some(error);
            platform::macos_drag::DragEvents::default()
        });
        let display_generation = Arc::new(AtomicU64::new(0));
        #[cfg(target_os = "macos")]
        let display_observer = {
            let generation = display_generation.clone();
            let sender = sender.clone();
            let ctx = cc.egui_ctx.clone();
            match platform::macos_displays::DisplayChanges::install(move || {
                generation.fetch_add(1, Ordering::AcqRel);
                let _ = sender.send(Event::DisplaysChanged);
                ctx.send_viewport_cmd_to(
                    ViewportId::ROOT,
                    ViewportCommand::RequestPaintWhileHidden,
                );
                ctx.request_repaint_of(ViewportId::ROOT);
            }) {
                Ok(observer) => Some(observer),
                Err(error) => {
                    message = Some(error);
                    None
                }
            }
        };
        Self {
            events,
            #[cfg(target_os = "macos")]
            editor_lock: None,
            session: AppSession::new(launcher, message),
            sender,
            phase: Phase::Idle,
            next_capture_id: 0,
            capture_worker: None,
            display_generation,
            applied_display_generation: 0,
            #[cfg(target_os = "macos")]
            _display_observer: display_observer,
            layers,
            active_display: None,
            clipboard,
            pin_menu: None,
            layer_presentation: None,
            quit_confirmation: None,
            next_quit_request: 0,
            #[cfg(target_os = "macos")]
            pin_drag,
            pending_paste_focus: None,
            shortcut,
            icon_data: None,
            config_path,
            suppress_shortcut_until: Instant::now(),
            #[cfg(test)]
            test_fixtures: false,
            tray,
            #[cfg(target_os = "macos")]
            dock,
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
    fn restart(&mut self, ctx: &egui::Context) {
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
                self.tray_action(crate::tray::Action::Quit, ctx);
            }
            Err(error) => self.session.message = Some(error),
        }
    }

    fn handle_event(&mut self, event: Event, ctx: &egui::Context) {
        match event {
            Event::Pin(action, observation) => {
                self.handle_pin_action(action, observation, ctx);
            }
            Event::DisplaysChanged => {
                let isolated = self.uses_test_fixtures();
                self.refresh_displays(ctx, || Self::read_displays(isolated));
            }
            Event::LayerFrameDrawn {
                hint,
                display,
                bounds,
            } => {
                if let Some(current) = &mut self.layer_presentation
                    && Arc::ptr_eq(&current.raised, &hint)
                    && current.areas.contains_key(&display)
                    && !current.ready.contains_key(&display)
                    && bounds.is_finite()
                    && bounds.is_positive()
                {
                    current.ready.insert(display, bounds);
                    if !cfg!(target_os = "windows")
                        && matches!(current.purpose, LayerPurpose::Hint { .. })
                    {
                        let until = *current.until.get_or_insert_with(|| {
                            Instant::now() + ui::screen_hint::UNLOCK_DURATION
                        });
                        ctx.request_repaint_after_for(
                            until.saturating_duration_since(Instant::now()),
                            ViewportId::ROOT,
                        );
                    }
                    // Hidden GL drawing need not survive showing the window.
                    // Publish visibility before requesting the visible child frame.
                    if let Some(layer) = self.layers.get_mut(&display) {
                        layer.paint_pending = true;
                    }
                    Self::request_layer_update(ctx);
                }
            }
            Event::LayerVisibleFrameDrawn { hint, display } => {
                let isolated = self.uses_test_fixtures();
                if cfg!(target_os = "windows")
                    && let Some(current) = &mut self.layer_presentation
                    && Arc::ptr_eq(&current.raised, &hint)
                    && current.ready.contains_key(&display)
                    && current.visible_ready.insert(display)
                    && current.visible_ready.len() == current.areas.len()
                    && current.until.is_none()
                {
                    // Root consumes this only after the visible child's renderer
                    // has returned. Keep every target transparent until then.
                    match if isolated {
                        Ok(())
                    } else {
                        platform::reveal_screen_layers()
                    } {
                        Ok(()) => {
                            if matches!(current.purpose, LayerPurpose::Hint { .. }) {
                                current.until =
                                    Some(Instant::now() + ui::screen_hint::UNLOCK_DURATION);
                                ctx.request_repaint_after_for(
                                    ui::screen_hint::UNLOCK_DURATION,
                                    ViewportId::ROOT,
                                );
                            } else {
                                let displays = current.areas.keys().copied().collect::<Vec<_>>();
                                self.queue_layer_paints(displays, ctx);
                            }
                        }
                        Err(error) => {
                            if matches!(current.purpose, LayerPurpose::Capture) {
                                self.reset_capture(ctx);
                                self.session.message = Some(error);
                            } else {
                                self.clear_layer_presentation(ctx);
                                self.session.message = Some(Text::ScreenHintError.context(error));
                            }
                        }
                    }
                }
            }
            Event::LayerError { hint, error } => {
                if self
                    .layer_presentation
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(&current.raised, &hint))
                {
                    if self
                        .layer_presentation
                        .as_ref()
                        .is_some_and(|current| matches!(current.purpose, LayerPurpose::Capture))
                    {
                        self.reset_capture(ctx);
                        self.session.message = Some(error);
                    } else {
                        self.clear_layer_presentation(ctx);
                        self.session.message = Some(Text::ScreenHintError.context(error));
                    }
                }
            }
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
            #[cfg(target_os = "macos")]
            Event::BeginPinDrag { pin_id: id, press } => {
                if !self.session.launcher.recording.blocks_input(ctx) && self.can_transform_pin(id)
                {
                    self.pin_drag.begin(id, press);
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
        if self.exiting || self.quit_confirmation.is_some() {
            return;
        }
        let Some((action, editor_clipboard)) =
            self.session
                .route_pin_action(ctx, action, self.phase.blocks_input())
        else {
            return;
        };
        if editor_clipboard {
            self.close_pin_menu(ctx);
        }
        match action {
            PinAction::LocatePin(id) => self.select_pin(id, ctx),
            PinAction::RenamePin(id, name) => self.session.pins.rename(id, name),
            PinAction::Flip(id, horizontal) => {
                self.session.pins.flip(id, horizontal, ctx);
                self.close_pin_menu(ctx);
            }
            PinAction::EditPin(id) => self.begin_editor(id, ctx),
            PinAction::Editor(id, generation, command) => {
                self.editor_command(id, generation, command, ctx)
            }
            PinAction::UnlockAll => self.unlock_pins(ctx),
            PinAction::UnlockHint(id) => {
                self.show_unlock_hint(id, Self::read_pointer(self.uses_test_fixtures()), ctx);
            }
            PinAction::TransferImage { id, cut } => {
                self.transfer_pin_image(id, ctx, cut);
                if !cut {
                    self.close_pin_menu(ctx);
                }
            }
            PinAction::CopyImageText { id, selection } => self.copy_image_text(id, selection, ctx),
            PinAction::RetryImageText(id) => self.session.pins.retry_image_text(ctx, id),
            PinAction::RequestPaste(_) => self.paste(None, ctx),
            PinAction::Paste { image, .. } => self.paste(image, ctx),
            PinAction::ClosePin(id) => self.close_pin(id, ctx),
            PinAction::ClosePins => self.close_pins(ctx),
            PinAction::ToggleLock(id) => self.toggle_pin_lock(id, ctx),
            PinAction::Zoom(id, commands) => {
                let size = match observation {
                    PinObservation::ContentSize(size) => Some(size),
                    _ => None,
                };
                self.zoom_pin(id, &commands, size, ctx);
            }
            PinAction::Move(id, steps) => {
                let position = match observation {
                    PinObservation::OuterPosition(position) => Some(position),
                    _ => None,
                };
                self.move_pin(id, steps, position, ctx);
            }
            PinAction::MenuPin(id, _) => {
                let position = match observation {
                    PinObservation::MenuPosition(position) => Some(position),
                    _ => None,
                };
                self.open_pin_menu(id, position, ctx);
            }
        }
    }

    fn tray_action(&mut self, action: crate::tray::Action, ctx: &egui::Context) {
        use crate::tray::Action;
        match action {
            Action::Home => {
                self.home_visible = true;
                // Only a pending confirmation needs to stay above locked pins.
                ctx.send_viewport_cmd_to(
                    ViewportId::ROOT,
                    ViewportCommand::WindowLevel(if self.quit_confirmation.is_some() {
                        egui::WindowLevel::AlwaysOnTop
                    } else {
                        egui::WindowLevel::Normal
                    }),
                );
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Decorations(true));
                ctx.send_viewport_cmd_to(
                    ViewportId::ROOT,
                    ViewportCommand::MousePassthrough(false),
                );
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(true));
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
                // Visible(true) can make Home key before egui-winit handles
                // Focus, causing its key-window guard to skip app activation.
                #[cfg(target_os = "macos")]
                if !self.uses_test_fixtures()
                    && let Err(error) = platform::activate_application()
                {
                    self.session.message = Some(error);
                }
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
            }
            Action::Capture => self.capture_command(ctx),
            Action::Help => ctx.open_url(egui::OpenUrl::new_tab(snip2pin::HELP_URL)),
            #[cfg(target_os = "windows")]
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
            Action::Quit => {
                if self.exiting {
                    #[cfg(target_os = "macos")]
                    if let Some(dock) = &self.dock {
                        dock.resolve_quit(true);
                    }
                    return;
                }
                if self.quit_confirmation.is_some() {
                    return;
                }
                self.session.launcher.recording.cancel();
                self.reset_capture(ctx);
                if self.session.pins.values().any(|pin| pin.locked()) {
                    self.next_quit_request = self.next_quit_request.wrapping_add(1);
                    self.quit_confirmation = Some(QuitConfirmation {
                        id: self.next_quit_request,
                        presentation: if self.uses_test_fixtures() {
                            QuitPresentation::Fallback
                        } else {
                            QuitPresentation::AwaitingHost
                        },
                    });
                    self.tray_action(Action::Home, ctx);
                } else {
                    self.quit(ctx);
                }
            }
        }
    }

    fn set_startup(&mut self, enabled: bool) {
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

    fn prepare_home(&mut self, ctx: &egui::Context) -> bool {
        if !self.home_visible {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(false));
            if self.booting {
                self.booting = false;
                ctx.request_repaint();
            }
            false
        } else {
            if self.booting {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Decorations(true));
                ctx.send_viewport_cmd_to(
                    ViewportId::ROOT,
                    ViewportCommand::MousePassthrough(false),
                );
            }
            self.booting = false;
            true
        }
    }

    fn first_pin_frame(&mut self, id: u64, ctx: &egui::Context) {
        // Pin IDs are never reused. A queued frame for a closed pin has no owner.
        let Some(pin) = self.session.pins.get(&id) else {
            return;
        };
        let focus_paste = self
            .pending_paste_focus
            .take_if(|pending| *pending == id)
            .is_some();
        #[cfg(target_os = "windows")]
        if !self.uses_test_fixtures()
            && let Err(error) = platform::pin_window::prepare_pin_order(id)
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

    fn copy_image_text(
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

    fn transfer_pin_image(&mut self, id: u64, ctx: &egui::Context, cut: bool) {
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

    fn paste(&mut self, image: Option<Arc<ColorImage>>, ctx: &egui::Context) {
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

    fn place_pasted_pin(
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

    fn open_pin_menu(&mut self, id: u64, position: Option<egui::Pos2>, ctx: &egui::Context) {
        if !self.session.pins.contains_key(&id) {
            return;
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if !self.uses_test_fixtures() {
            ui::pin::forget_input(ctx, id);
            let pin = &self.session.pins[&id];
            if let Err(error) = platform::pin_menu::show(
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

    fn close_pin_menu(&mut self, ctx: &egui::Context) {
        if self.pin_menu.is_some() {
            ui::pin::MenuInput::close(ctx);
            self.close_pin_menu_window(ctx);
        }
    }

    fn close_pin_menu_window(&mut self, ctx: &egui::Context) {
        if self.pin_menu.take().is_some() {
            ctx.send_viewport_cmd_to(pin_menu_id(), ViewportCommand::Close);
        }
    }

    fn check_pin_menu_focus(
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

    fn close_pin(&mut self, id: u64, ctx: &egui::Context) {
        if let Some(pin) = self.session.pins.take_unlocked(id) {
            self.finish_pin_close(id, pin, ctx);
        }
    }

    fn finish_pin_close(&mut self, id: u64, pin: Pin, ctx: &egui::Context) {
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

    fn close_pins(&mut self, ctx: &egui::Context) {
        self.close_pin_menu(ctx);
        for id in self.session.pins.ids_with_lock(false) {
            self.close_pin(id, ctx);
        }
    }

    fn toggle_pin_lock(&mut self, id: u64, ctx: &egui::Context) {
        if let Some(pin) = self.session.pins.get(&id) {
            self.set_pin_locked(id, !pin.locked(), ctx);
        }
    }

    fn unlock_pins(&mut self, ctx: &egui::Context) {
        for id in self.session.pins.ids_with_lock(true) {
            self.set_pin_locked(id, false, ctx);
        }
    }

    fn set_pin_locked(&mut self, id: u64, locked: bool, ctx: &egui::Context) {
        #[cfg(target_os = "macos")]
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
        #[cfg(target_os = "macos")]
        if !isolated
            && let Err(error) = platform::set_pin_locked(id, locked, &mut pin.window.lock_limits)
        {
            self.session.message = Some(error);
            return;
        }
        pin.set_locked(ctx, id, locked);
        #[cfg(not(target_os = "macos"))]
        ctx.send_viewport_cmd_to(pin_id(id), ViewportCommand::Resizable(!locked));
        if !locked && self.layer_presentation.as_ref().is_some_and(|presentation| matches!(presentation.purpose, LayerPurpose::Hint { pin } if pin == id)) {
            self.clear_layer_presentation(ctx);
        }
        self.close_pin_menu(ctx);
        ctx.request_repaint_of(pin_id(id));
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    fn select_pin(&mut self, id: u64, ctx: &egui::Context) {
        self.activate_pin(id, platform::pin_window::Activation::Locate, ctx);
    }

    fn activate_pin(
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

    fn can_transform_pin(&self, id: u64) -> bool {
        self.session
            .pins
            .get(&id)
            .is_some_and(|pin| pin.content.can_transform())
    }

    fn update_text_recognition(&mut self, ctx: &egui::Context) {
        let can_start =
            !self.exiting && self.quit_confirmation.is_none() && !self.phase.blocks_input();
        self.session.update_recognition(ctx, can_start);
    }

    fn zoom_pin(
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

    fn apply_pin_zoom(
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

    fn move_pin(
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

    fn quit(&mut self, ctx: &egui::Context) {
        let closing = self.session.pins.take_all();
        self.end_editor(false, ctx);
        self.exiting = true;
        let _ = self.quit_confirmation.take();
        #[cfg(target_os = "macos")]
        if let Some(dock) = &self.dock {
            dock.resolve_quit(true);
        }
        self.close_pin_menu(ctx);
        for (id, pin) in closing {
            pin.release(id, ctx);
        }
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
    }

    fn cancel_quit(&mut self, ctx: &egui::Context) {
        // Invalidate the request before dropping a sheet: dismissal may deliver
        // its completion synchronously, but that queued result is now stale.
        let _ = self.quit_confirmation.take();
        #[cfg(target_os = "macos")]
        if let Some(dock) = &self.dock {
            dock.resolve_quit(false);
        }
        ctx.send_viewport_cmd_to(
            ViewportId::ROOT,
            ViewportCommand::WindowLevel(egui::WindowLevel::Normal),
        );
        if let Ok(mut command) = self.relaunch.lock() {
            command.take();
        }
    }

    fn menu_state(&self) -> crate::tray::MenuState {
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

    fn close_home(&mut self, ctx: &egui::Context) {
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
            self.tray_action(crate::tray::Action::Quit, ctx);
        }
    }

    fn hide_home(&mut self, ctx: &egui::Context) {
        self.session.launcher.dismiss(ctx);
        self.home_visible = false;
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::CancelClose);
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(false));
    }

    fn quit_decision(&mut self, id: u64, result: Result<bool, Message>, ctx: &egui::Context) {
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

    fn prepare_quit_prompt(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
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

    fn apply_recorded_binding(&mut self, binding: Binding, ctx: &egui::Context) {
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

    fn change_view_preferences(&mut self, preferences: Preferences, ctx: &egui::Context) {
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

    fn update_icon(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "macos")]
        if self.session.launcher.preferences.icon == settings::Icon::Auto
            && self.session.launcher.preferences.theme == settings::Theme::System
            && ctx.system_theme().is_none()
        {
            // A logic-only startup pass has no theme yet. Keep the bundle icon
            // until the normal theme event supplies an authoritative choice.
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

    fn window_icon(&self, builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
        match &self.icon_data {
            Some(data) => builder.with_icon(data.clone()),
            None => builder,
        }
    }

    fn record_key(&mut self, ui: &egui::Ui) {
        if let Some(binding) = self.session.launcher.recording.update(ui.ctx()) {
            self.apply_recorded_binding(binding, ui.ctx());
        }
    }

    fn show_pins(&self, ctx: &egui::Context) {
        let fallback_menu = self.uses_test_fixtures() || cfg!(target_os = "linux");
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
            #[cfg(target_os = "macos")]
            let native_drag = (!self.uses_test_fixtures()).then(|| self.pin_drag.requests());
            let builder = self.window_icon(pin_builder(
                platform::pin_window::title(id),
                initial,
                cfg!(target_os = "macos") || pin.content.can_transform(),
            ));
            #[cfg(target_os = "windows")]
            let builder = builder.with_maximize_button(false);
            #[cfg(target_os = "macos")]
            let builder = {
                // Querying maximized state moves an ordered borderless AppKit window.
                // Native geometry confirms hidden backend initialization, even when
                // occlusion prevents the image callback from painting its first frame.
                let initialized = ctx.input(|input| {
                    input
                        .raw
                        .viewports
                        .get(&pin_id(id))
                        .is_some_and(|viewport| viewport.inner_rect.is_some())
                });
                if initialized && !pin.window.show_requested.replace(true) {
                    ctx.send_viewport_cmd_to(pin_id(id), ViewportCommand::Visible(true));
                }
                builder.with_visible(false)
            };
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
                #[cfg(target_os = "macos")]
                let press_origin = ui.input(|input| input.pointer.press_origin());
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
                        // AppKit owns the native resize border; winit does not
                        // support programmatic drag_resize_window on macOS.
                        #[cfg(target_os = "macos")]
                        if matches!(command, ViewportCommand::BeginResize(_)) {
                            return;
                        }
                        #[cfg(target_os = "macos")]
                        if command == ViewportCommand::StartDrag
                            && let Some(requests) = &native_drag
                        {
                            if ctx.current_pass_index() == 0
                                && let Some(origin) = press_origin
                                && let Some(press) =
                                    requests.matching(id, origin, ctx.pixels_per_point())
                            {
                                let _ = events.send(Event::BeginPinDrag { pin_id: id, press });
                                ctx.request_repaint_of(ViewportId::ROOT);
                            }
                            return;
                        }
                        ctx.send_viewport_cmd(command);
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

    fn show_pin_menu(&self, ctx: &egui::Context) {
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
        let mut builder = self
            .window_icon(egui::ViewportBuilder::default())
            .with_title(self.session.launcher.locale().text(Text::PinMenuTitle))
            .with_decorations(false)
            .with_transparent(false)
            .with_inner_size(ui::pin::MENU_SIZE)
            .with_resizable(false)
            .with_has_shadow(true)
            .with_always_on_top()
            // X11 compositors stack popup menus above always-on-top images.
            // Keep WM management for focus and dismissal; no override-redirect.
            .with_window_type(egui::X11WindowType::PopupMenu)
            .with_taskbar(false)
            // Linux popup windows may keep keyboard focus on their owner.
            // Shared menu ownership routes its input without forcing activation.
            .with_active(!cfg!(target_os = "linux"));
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

impl eframe::App for Snip2Pin {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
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
        let menu_state = self.menu_state();
        if let Some(tray) = &mut self.tray {
            tray.update(menu_state);
        }
        if ctx.input(|input| input.viewport().close_requested()) {
            self.close_home(ctx);
        }
        self.prepare_quit_prompt(ctx, frame);
        self.update_text_recognition(ctx);
        #[cfg(target_os = "macos")]
        {
            let menu_state = self.menu_state();
            if let Some(dock) = &mut self.dock {
                dock.update(menu_state);
            }
        }
        self.show_pins(ctx);
        self.show_editor(ctx);
        self.show_pin_menu(ctx);
        self.show_layers(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        route_pin_menu_input(&ctx, &self.sender);
        self.paint_pending_layers(&ctx);
        let focused = ctx.input(focused_viewport).and_then(|viewport| {
            self.session
                .pins
                .keys()
                .copied()
                .find(|&id| pin_id(id) == viewport)
        });
        if !self.session.launcher.recording.blocks_input(&ctx)
            && !ui::pin::MenuInput::blocks_input(&ctx)
        {
            ui::pin::route_gesture(ui, &|action| dispatch_pin(action, &self.sender, &ctx));
            if !self.phase.blocks_input() {
                let target = self.session.pins.clipboard_target(focused);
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
        let pins = self.session.pins.entries(focused, |pin| {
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
                        global_shortcut: self
                            .shortcut
                            .as_ref()
                            .is_some_and(Shortcut::capture_registered),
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
                self.end_editor(false, &ctx);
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
        if self.quit_confirmation.as_ref().is_some_and(|confirmation| {
            matches!(confirmation.presentation, QuitPresentation::Fallback)
        }) {
            let response =
                egui::Modal::new(egui::Id::unique("quit-locked-pins")).show(&ctx, |ui| {
                    ui.heading(locale.text(Text::QuitLockedTitle));
                    ui.label(locale.text(Text::QuitLockedHelp));
                    let mut confirm = false;
                    ui.horizontal(|ui| {
                        if ui.button(locale.text(Text::Cancel)).clicked() {
                            self.cancel_quit(&ctx);
                        }
                        if ui.button(locale.text(Text::QuitConfirm)).clicked() {
                            confirm = true;
                        }
                    });
                    confirm
                });
            if response.inner {
                self.quit(&ctx);
            } else if response.should_close() {
                self.cancel_quit(&ctx);
            }
        }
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
        let units = match DESKTOP_UNITS {
            pin::DesktopUnits::Points => zoom,
            pin::DesktopUnits::Pixels => zoom * viewport.native_pixels_per_point?,
        };
        let rect = viewport.inner_rect? * units;
        (rect.is_finite() && rect.is_positive()).then_some(rect)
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
