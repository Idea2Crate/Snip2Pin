//! Present the editor palette and style picker as standard egui viewports.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use egui::{self, ViewportCommand, ViewportId};
use snip2pin::{
    editor::EditorPlacement,
    i18n::Message,
    ui::{
        self,
        editor::{
            self as view, Command, EDITOR_STYLE_WINDOW_TITLE, EDITOR_WINDOW_TITLE, ToolbarLayout,
        },
    },
};

use super::window::pin_id;

fn toolbar_viewport(id: u64, generation: u64) -> ViewportId {
    ViewportId::from_hash_of(("pin-editor", id, generation))
}

/// Offer keyboard access to the visible toolbar from the focused image.
pub(crate) fn route_toolbar_focus(ui: &egui::Ui, id: u64) {
    let ctx = ui.ctx();
    if ctx.current_pass_index() != 0
        || ctx.text_edit_focused()
        || ui::pin::MenuInput::blocks_input(ctx)
        || egui::Popup::is_any_open(ctx)
    {
        return;
    }
    let Some(generation) =
        view::get(ctx, id).and_then(|session| session.lock().ok()?.active_generation())
    else {
        return;
    };
    let toolbar = toolbar_viewport(id, generation);
    let tabbed = ui.input_mut(|input| {
        input.focused
            && input.raw.viewports.get(&toolbar).is_some_and(|viewport| {
                viewport.inner_rect.is_some() && viewport.minimized != Some(true)
            })
            && input.consume_key(egui::Modifiers::NONE, egui::Key::Tab)
    });
    if tabbed {
        ctx.send_viewport_cmd_to(toolbar, ViewportCommand::Focus);
    }
}

fn panel_viewport(title: &str) -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_title(title)
        .with_decorations(false)
        .with_resizable(false)
        .with_has_shadow(true)
        .with_always_on_top()
        .with_window_type(egui::X11WindowType::Utility)
        .with_taskbar(false)
}

fn style_close_requested(input: &egui::InputState, focused: &AtomicBool) -> bool {
    if input.viewport().close_requested() {
        return true;
    }
    let mut had_focus = focused.load(Ordering::Acquire);
    for event in &input.events {
        match event {
            egui::Event::WindowFocused(true) => had_focus = true,
            egui::Event::WindowFocused(false) if had_focus => return true,
            _ => {}
        }
    }
    focused.store(
        had_focus || input.viewport().focused == Some(true),
        Ordering::Release,
    );
    false
}

fn observation_key(viewport: ViewportId) -> egui::Id {
    egui::Id::unique(("editor-viewport-observation", viewport))
}

#[derive(Clone, Copy, PartialEq)]
struct ViewportObservation {
    bounds: Option<egui::Rect>,
    content_size: egui::Vec2,
}

/// Repaint the root when a child window changes position or size.
pub(crate) fn observe_viewport(ui: &egui::Ui, viewport: ViewportId) {
    let ctx = ui.ctx();
    if ctx.current_pass_index() != 0 {
        return;
    }
    let key = observation_key(viewport);
    let observation = ViewportObservation {
        bounds: ui.input(|input| input.viewport().inner_rect),
        content_size: ui.max_rect().size() * ctx.zoom_factor(),
    };
    let changed = ctx.data_mut(|data| {
        if data.get_temp::<ViewportObservation>(key) == Some(observation) {
            return false;
        }
        data.insert_temp(key, observation);
        true
    });
    if changed {
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn observed_content_size(
    ctx: &egui::Context,
    viewport: ViewportId,
) -> Option<egui::Vec2> {
    ctx.data(|data| {
        data.get_temp::<ViewportObservation>(observation_key(viewport))
            .map(|observation| observation.content_size)
    })
}

pub(crate) struct Panels {
    pub(crate) id: u64,
    generation: u64,
    initial: Option<egui::Pos2>,
    position: Option<egui::Pos2>,
    // The callback reads this through a Weak so it expires when this panel closes.
    styles: Option<Arc<AtomicBool>>,
    styles_generation: u64,
}

impl Panels {
    pub(crate) fn new(id: u64, generation: u64) -> Self {
        Self {
            id,
            generation,
            initial: None,
            position: None,
            styles: None,
            styles_generation: 0,
        }
    }

    pub(crate) fn viewport(&self) -> ViewportId {
        toolbar_viewport(self.id, self.generation)
    }

    pub(crate) fn styles_viewport(&self) -> ViewportId {
        ViewportId::from_hash_of((
            "pin-editor-styles",
            self.id,
            self.generation,
            self.styles_generation,
        ))
    }

    fn close_styles(&mut self, ctx: &egui::Context) {
        if self.styles.take().is_some() {
            ctx.send_viewport_cmd_to(self.styles_viewport(), ViewportCommand::Close);
        }
    }

    pub(crate) fn close(mut self, ctx: &egui::Context) {
        ctx.data_mut(|data| {
            data.remove::<ViewportObservation>(observation_key(pin_id(self.id)));
            data.remove::<ViewportObservation>(observation_key(self.viewport()));
        });
        ctx.send_viewport_cmd_to(self.viewport(), ViewportCommand::Close);
        self.close_styles(ctx);
        ctx.request_repaint_of(pin_id(self.id));
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        placement: Option<EditorPlacement>,
        observed_toolbar: Option<egui::Rect>,
        message: &mut Option<Message>,
        emit: impl Fn(ui::pin::Action, &egui::Context) + Clone + Send + Sync + 'static,
    ) {
        let Some(shared) = view::get(ctx, self.id) else {
            return;
        };
        let preferred = shared
            .lock()
            .ok()
            .and_then(|session| session.toolbar_position)
            .map(|requested| {
                observed_toolbar
                    .map(|rect| rect.min)
                    .or(self.position)
                    .or(self.initial)
                    .unwrap_or(requested)
            });
        let (layout, toolbar_size, position) = placement
            .and_then(|placement| {
                placement.toolbar(ctx, preferred, observed_toolbar.map(|rect| rect.size()))
            })
            .map_or_else(
                || (ToolbarLayout::FULL, ToolbarLayout::FULL.size(ctx), None),
                |(layout, size, origin)| (layout, size, Some(origin)),
            );
        let visible = position.is_some();
        view::set_toolbar_space_hint(message, !visible);
        let created = self.initial.is_some();
        let Some(initial) = self.initial.or(position) else {
            return;
        };
        self.initial = Some(initial);
        if created && visible != self.position.is_some() {
            ctx.send_viewport_cmd_to(self.viewport(), ViewportCommand::Visible(visible));
        }
        if created
            && position != preferred
            && position != self.position
            && let Some(position) = position
        {
            ctx.send_viewport_cmd_to(self.viewport(), ViewportCommand::OuterPosition(position));
        }
        self.position = position;
        let builder = panel_viewport(EDITOR_WINDOW_TITLE)
            .with_active(false)
            .with_visible(visible)
            .with_position(initial)
            .with_inner_size(toolbar_size);
        let id = self.id;
        let generation = self.generation;
        let palette = self.viewport();
        let emit_toolbar = emit.clone();
        let toolbar_shared = Arc::downgrade(&shared);
        let fallback = position.map(|point| egui::Rect::from_min_size(point, toolbar_size));
        ctx.show_viewport_deferred(palette, builder, move |ui, _| {
            let ctx = ui.ctx().clone();
            let Some(toolbar_shared) = toolbar_shared.upgrade() else {
                return;
            };
            let Ok(mut session) = toolbar_shared.lock() else {
                return;
            };
            if session.active_generation() != Some(generation) {
                return;
            }
            if ui.input(|input| input.viewport().close_requested()) {
                emit_toolbar(
                    ui::pin::Action::Editor(id, generation, Command::Cancel),
                    &ctx,
                );
                return;
            }
            let emit = |action| emit_toolbar(action, &ctx);
            let observed = ui.input(|input| input.viewport().inner_rect).or(fallback);
            let drag = placement
                .zip(observed)
                .map(|(editor, toolbar)| view::ToolbarPlacement {
                    editor,
                    toolbar,
                    input_origin: toolbar.min,
                });
            view::toolbar(ui, id, &mut session, layout, drag, &emit);
            observe_viewport(ui, palette);
        });
        let toolbar = placement
            .zip(fallback)
            .map(|(editor, toolbar)| (editor, observed_toolbar.unwrap_or(toolbar)));
        let styles = shared
            .lock()
            .ok()
            .and_then(|mut session| view::place_style_panel(ctx, id, &mut session, toolbar));
        let Some((position, size)) = styles else {
            self.close_styles(ctx);
            return;
        };
        let focused = Arc::downgrade(self.styles.get_or_insert_with(|| {
            // Reopening the panel may show a different tool and size. Give it
            // fresh viewport geometry and keep old close events with the old panel.
            self.styles_generation = self.styles_generation.wrapping_add(1);
            Arc::new(AtomicBool::new(false))
        }));
        let shared = Arc::downgrade(&shared);
        let builder = panel_viewport(EDITOR_STYLE_WINDOW_TITLE)
            .with_active(true)
            .with_inner_size(size)
            .with_position(position);
        ctx.show_viewport_deferred(self.styles_viewport(), builder, move |ui, _| {
            let Some(focused) = focused.upgrade() else {
                return;
            };
            let Some(shared) = shared.upgrade() else {
                return;
            };
            let ctx = ui.ctx().clone();
            let Ok(mut session) = shared.lock() else {
                return;
            };
            if session.active_generation() != Some(generation) || !session.style_open {
                return;
            }
            let emit = |action| emit(action, &ctx);
            if ui.input(|input| style_close_requested(input, &focused)) {
                view::close_style(&ctx, id, &mut session);
                focused.store(false, Ordering::Release);
                emit(ui::pin::Action::Editor(id, generation, Command::Changed));
                return;
            }
            view::style_panel(ui, id, &mut session, &emit);
        });
    }
}
