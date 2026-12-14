use eframe::egui::{self, RichText, os::OperatingSystem};
use snip2pin::i18n::{Language, Locale, Message, Text};
use snip2pin::icon::{self, Variant};
use snip2pin::pin::PinContent;
use snip2pin::settings::{Binding, Icon, Preferences, Theme};
use std::sync::Arc;

use super::{pin::Action as PinAction, shortcut::Recorder, style::LAUNCHER};
mod list_order;
pub use list_order::cancel_pin_list_drag;

/// The launcher uses one texture across icon changes and shares its decoded
/// icon with the window host.
#[derive(Default)]
pub struct BrandIcon {
    variant: Option<Variant>,
    texture: Option<egui::TextureHandle>,
}

impl BrandIcon {
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        preference: Icon,
    ) -> Result<Option<(Variant, Arc<egui::IconData>)>, Message> {
        let variant = preference.resolve(ctx.theme());
        if self.variant == Some(variant) {
            return Ok(None);
        }
        self.variant = Some(variant);
        let pixels = icon::render(variant, icon::WINDOW_SIZE)?;
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [pixels.width() as usize, pixels.height() as usize],
            pixels.as_raw(),
        );
        if let Some(texture) = &mut self.texture {
            texture.set(image, egui::TextureOptions::LINEAR);
        } else {
            self.texture =
                Some(ctx.load_texture("application-icon", image, egui::TextureOptions::LINEAR));
        }
        let data = Arc::new(egui::IconData {
            width: pixels.width(),
            height: pixels.height(),
            rgba: pixels.into_raw(),
        });
        Ok(Some((variant, data)))
    }

    pub fn texture(&self) -> Option<&egui::TextureHandle> {
        self.texture.as_ref()
    }
}

/// Preferences and interaction state shared by the native and browser launchers.
pub struct State {
    pub preferences: Preferences,
    pub recording: Recorder,
    system_locale: Locale,
    brand_icon: BrandIcon,
}

impl State {
    pub fn new(mut preferences: Preferences, system_locale: Locale, os: OperatingSystem) -> Self {
        let mut recording = Recorder::default();
        if let Err(error) = preferences.binding.validate_capture(os) {
            preferences.binding = Binding::default_capture(os);
            recording.set_feedback(error);
        }
        Self {
            preferences,
            recording,
            system_locale,
            brand_icon: BrandIcon::default(),
        }
    }

    pub fn locale(&self) -> Locale {
        self.preferences.language.resolve(self.system_locale)
    }

    pub fn apply_appearance(&self, ctx: &egui::Context) -> Locale {
        self.preferences.apply_appearance(ctx, self.system_locale)
    }

    pub fn change_appearance(&mut self, ctx: &egui::Context, preferences: Preferences) -> Locale {
        self.preferences = preferences;
        self.apply_appearance(ctx)
    }

    pub fn confirm_binding(&mut self, binding: Binding) {
        self.preferences.binding = binding;
        self.recording.saved(Text::ShortcutConfirmed.into());
    }

    pub fn dismiss(&mut self, ctx: &egui::Context) {
        self.recording.dismiss(ctx);
        cancel_pin_list_drag(ctx);
    }

    pub fn update_icon(
        &mut self,
        ctx: &egui::Context,
    ) -> Result<Option<(Variant, Arc<egui::IconData>)>, Message> {
        self.brand_icon.update(ctx, self.preferences.icon)
    }

    pub fn icon_texture(&self) -> Option<&egui::TextureHandle> {
        self.brand_icon.texture()
    }
}

pub enum Action {
    Capture,
    RecordShortcut,
    ViewPreferences(Preferences),
    Startup(bool),
    OpenCaptureSettings,
    Restart,
    Pin(PinAction),
}

pub struct PinEntry<'a> {
    pub id: u64,
    pub name: &'a str,
    pub texture: &'a egui::TextureHandle,
    pub orientation: snip2pin::pin::Orientation,
    pub size: [usize; 2],
    pub locked: bool,
    pub selected: bool,
}

impl<'a> PinEntry<'a> {
    pub fn new(id: u64, content: &'a PinContent, selected: bool) -> Self {
        Self {
            id,
            name: &content.name,
            texture: &content.bitmap().texture,
            orientation: content.orientation,
            size: content.bitmap().pixels.resolution(),
            locked: content.locked(),
            selected,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CaptureState {
    Idle,
    /// The host is acquiring pixels. The capture button can cancel the request.
    Capturing,
    /// A selection or its final input frame still owns capture input.
    Busy,
}

impl CaptureState {
    pub fn button_enabled(self, recording: bool) -> bool {
        self != Self::Busy && !recording
    }
}

pub struct Model<'a> {
    pub pins: &'a [PinEntry<'a>],
    pub message: Option<&'a Message>,
    pub global_shortcut: bool,
    pub capture: CaptureState,
    pub startup: Option<bool>,
    pub permission_required: bool,
}

pub fn show(ui: &mut egui::Ui, state: &State, model: Model<'_>) -> Option<Action> {
    let locale = state.locale();
    let text = |key| locale.text(key);
    let idle = model.capture == CaptureState::Idle;
    ui.painter()
        .rect_filled(ui.max_rect(), 0, ui.visuals().panel_fill);
    footer(ui, locale);
    let mut action = None;
    egui::ScrollArea::vertical().show(ui, |ui| {
        let margin = if ui.available_width() < LAUNCHER.window[0] {
            LAUNCHER.compact_margin
        } else {
            LAUNCHER.margin
        };
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(margin, LAUNCHER.margin))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = LAUNCHER.item_gap;
                ui.horizontal(|ui| {
                    if let Some(texture) = state.icon_texture() {
                        ui.image((texture.id(), egui::Vec2::splat(LAUNCHER.brand_icon)));
                    }
                    ui.label(
                        RichText::new(snip2pin::APP_NAME)
                            .size(LAUNCHER.brand)
                            .strong(),
                    );
                });
                ui.add_space(LAUNCHER.section_gap);
                Text::Heading.tag(
                    ui.label(
                        RichText::new(text(Text::Heading))
                            .size(LAUNCHER.heading)
                            .strong(),
                    ),
                );
                ui.weak(text(Text::Subtitle));
                ui.add_space(LAUNCHER.section_gap);
                let capture = egui::Button::new(
                    RichText::new(if model.capture == CaptureState::Capturing {
                        text(Text::Capturing)
                    } else if model.permission_required {
                        text(Text::RetryCapture)
                    } else {
                        text(Text::Capture)
                    })
                    .color(LAUNCHER.capture_text),
                )
                .fill(LAUNCHER.capture_fill)
                .stroke(egui::Stroke::NONE)
                .corner_radius(LAUNCHER.button_radius);
                if Text::Capture
                    .tag(
                        ui.add_enabled_ui(
                            model.capture.button_enabled(state.recording.active()),
                            |ui| {
                                ui.add_sized(
                                    [ui.available_width(), LAUNCHER.capture_height],
                                    capture,
                                )
                            },
                        )
                        .inner
                        .on_hover_ui(|ui| super::tooltip(ui, text(Text::CaptureHelp))),
                    )
                    .clicked()
                {
                    action = Some(Action::Capture);
                }
                if model.permission_required {
                    ui.add_space(LAUNCHER.action_gap);
                    ui.label(text(Text::PermissionTitle));
                    ui.weak(text(Text::PermissionHelp));
                    if ui
                        .add_enabled(idle, egui::Button::new(text(Text::OpenSettings)))
                        .clicked()
                    {
                        action = Some(Action::OpenCaptureSettings);
                    }
                    ui.weak(text(Text::RestartHelp));
                    if ui
                        .add_enabled(idle, egui::Button::new(text(Text::Restart)))
                        .on_hover_ui(|ui| super::tooltip(ui, text(Text::RestartWarning)))
                        .clicked()
                    {
                        action = Some(Action::Restart);
                    }
                }
                ui.add_space(LAUNCHER.action_gap);
                let shortcut = ui.scope(|ui| {
                    let binding = state.preferences.binding.label(ui.ctx().os());
                    let label = if state.recording.active() {
                        let current = state.recording.live_label(ui.ctx());
                        if current.is_empty() {
                            text(Text::ShortcutWaiting).to_owned()
                        } else {
                            current
                        }
                    } else if model.global_shortcut {
                        binding
                    } else {
                        Text::LocalShortcut.with(binding).render(locale)
                    };
                    let shortcut_action = if state.recording.active() {
                        Text::CancelEdit
                    } else {
                        Text::ChangeShortcut
                    };
                    if shortcut_action
                        .tag(action_row(ui, &label, text(shortcut_action), idle))
                        .clicked()
                    {
                        action = Some(Action::RecordShortcut);
                    }
                    if state.recording.active() {
                        Text::RecordShortcut.tag(ui.weak(text(Text::RecordShortcut)));
                    }
                    if let Some(feedback) = state.recording.feedback() {
                        let (message, color) = match feedback {
                            Ok(message) => (message, ui.visuals().weak_text_color()),
                            Err(message) => (message, ui.visuals().error_fg_color),
                        };
                        ui.add(
                            egui::Label::new(RichText::new(message.render(locale)).color(color))
                                .wrap(),
                        );
                    }
                });
                if state.recording.blocks_input(ui.ctx()) {
                    shortcut.response.scroll_to_me(None);
                }
                if !model.pins.is_empty() {
                    ui.add_space(LAUNCHER.action_gap);
                    egui::CollapsingHeader::new(locale.pin_count(model.pins.len()))
                        .id_salt("pin-list")
                        .default_open(true)
                        .show_unindented(ui, |ui| {
                            if !idle {
                                ui.disable();
                            }
                            let row_height = pin_row_height(ui);
                            let default_height = row_height * LAUNCHER.pin_list_visible_rows;
                            let selected =
                                if model.pins.len() as f32 <= LAUNCHER.pin_list_visible_rows {
                                    pin_list_rows(ui, model.pins, locale, default_height)
                                } else {
                                    let handle = ui.visuals().resize_corner_size;
                                    let min_height = row_height + handle;
                                    let max_height = (ui.ctx().content_rect().height()
                                        - f32::from(LAUNCHER.margin) * 2.0)
                                        .max(min_height)
                                        .min(model.pins.len() as f32 * row_height + handle);
                                    let width = ui.available_width();
                                    egui::Resize::default()
                                        .id(egui::Id::unique("pin-list-resize"))
                                        .resizable([false, true])
                                        .with_stroke(false)
                                        .default_size(egui::vec2(width, default_height + handle))
                                        .min_size(egui::vec2(width, min_height))
                                        .max_size(egui::vec2(width, max_height))
                                        .show(ui, |ui| {
                                            ui.spacing_mut().item_spacing.y = 0.0;
                                            let selected = pin_list_rows(
                                                ui,
                                                model.pins,
                                                locale,
                                                (ui.available_height() - handle).max(row_height),
                                            );
                                            ui.add_space(handle);
                                            selected
                                        })
                                };
                            if let Some(pin_action) = selected {
                                action = Some(Action::Pin(pin_action));
                            }
                            if ui
                                .add_enabled(
                                    model.pins.iter().any(|pin| !pin.locked),
                                    egui::Link::new(text(Text::ClosePins)),
                                )
                                .clicked()
                            {
                                action = Some(Action::Pin(PinAction::ClosePins));
                            }
                        });
                }
                ui.add_space(LAUNCHER.section_gap);
                ui.separator();
                let mut preferences = state.preferences;
                ui.add_enabled_ui(idle && !state.recording.active(), |ui| {
                    setting_row(
                        ui,
                        text(Text::Theme),
                        LAUNCHER.control_width,
                        |ui, label| {
                            egui::ComboBox::from_id_salt("theme")
                                .width(LAUNCHER.control_width.min(ui.available_width()))
                                .truncate()
                                .selected_text(preferences.theme.label(locale))
                                .show_ui(ui, |ui| {
                                    for choice in [Theme::System, Theme::Light, Theme::Dark] {
                                        ui.selectable_value(
                                            &mut preferences.theme,
                                            choice,
                                            choice.label(locale),
                                        );
                                    }
                                })
                                .response
                                .labelled_by(label);
                        },
                    );
                    setting_row(ui, text(Text::Icon), LAUNCHER.control_width, |ui, label| {
                        Text::Icon.tag(
                            egui::ComboBox::from_id_salt("icon")
                                .width(LAUNCHER.control_width.min(ui.available_width()))
                                .truncate()
                                .selected_text(preferences.icon.label(locale))
                                .show_ui(ui, |ui| {
                                    for choice in [Icon::Auto, Icon::Line, Icon::Metal] {
                                        choice.text().tag(ui.selectable_value(
                                            &mut preferences.icon,
                                            choice,
                                            choice.label(locale),
                                        ));
                                    }
                                })
                                .response
                                .labelled_by(label),
                        );
                    });
                    setting_row(
                        ui,
                        text(Text::Language),
                        LAUNCHER.control_width,
                        |ui, label| {
                            egui::ComboBox::from_id_salt("language")
                                .width(LAUNCHER.control_width.min(ui.available_width()))
                                .truncate()
                                .selected_text(preferences.language.label(locale))
                                .show_ui(ui, |ui| {
                                    for choice in
                                        [Language::System, Language::Chinese, Language::English]
                                    {
                                        ui.selectable_value(
                                            &mut preferences.language,
                                            choice,
                                            choice.label(locale),
                                        );
                                    }
                                })
                                .response
                                .labelled_by(label);
                        },
                    );
                    if let Some(mut enabled) = model.startup {
                        setting_row(
                            ui,
                            text(Text::Startup),
                            ui.spacing().interact_size.y,
                            |ui, label| {
                                if ui
                                    .checkbox(&mut enabled, "")
                                    .labelled_by(label)
                                    .on_hover_ui(|ui| super::tooltip(ui, text(Text::StartupHelp)))
                                    .changed()
                                {
                                    action = Some(Action::Startup(enabled));
                                }
                            },
                        );
                    }
                });
                if preferences != state.preferences {
                    action = Some(Action::ViewPreferences(preferences));
                }
                if let Some(message) = model.message {
                    ui.colored_label(ui.visuals().warn_fg_color, message.render(locale));
                }
            });
    });
    action
}

fn pin_name_id(id: u64) -> egui::Id {
    egui::Id::unique(("pin-name", id))
}

fn pin_list_rows(
    ui: &mut egui::Ui,
    pins: &[PinEntry<'_>],
    locale: Locale,
    height: f32,
) -> Option<PinAction> {
    let indices = list_order::indices(ui, pins);
    let drag = list_order::active(ui);
    let names = pins
        .iter()
        .map(|pin| {
            if pin.name.is_empty() {
                std::borrow::Cow::Owned(Text::PinLabel.with(pin.id).render(locale))
            } else {
                std::borrow::Cow::Borrowed(pin.name)
            }
        })
        .collect::<Vec<_>>();
    let mut counts = std::collections::HashMap::new();
    for name in &names {
        *counts.entry(name.as_ref()).or_insert(0_usize) += 1;
    }
    let paint = |ui: &mut egui::Ui, index: usize, lifted| {
        let (pin, name) = (&pins[index], &names[index]);
        let duplicate = counts.get(name.as_ref()).is_some_and(|&count| count > 1);
        ui.push_id(("pin-row", pin.id), |ui| {
            pin_row(ui, pin, locale, name, duplicate, lifted)
        })
        .inner
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let row_height = pin_row_height(ui);
        egui::ScrollArea::vertical()
            .id_salt("pin-list-scroll")
            .max_height(height)
            .show_rows(ui, row_height, indices.len(), |ui, rows| {
                let mut action = None;
                for &index in &indices[rows] {
                    if drag.as_ref().is_some_and(|drag| drag.id == pins[index].id) {
                        ui.add_space(row_height);
                    } else if let Some(selected) = paint(ui, index, false) {
                        action = Some(selected);
                    }
                }
                if let Some(drag) = drag
                    && let Some(index) = pins.iter().position(|pin| pin.id == drag.id)
                {
                    list_order::lifted_row(ui, row_height, *drag, |ui| {
                        paint(ui, index, true);
                    });
                }
                list_order::scroll(ui, row_height);
                action
            })
            .inner
    })
    .inner
}

fn pin_text_height(ui: &egui::Ui) -> f32 {
    (ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().button_padding.y * 2.0)
        .max(ui.spacing().interact_size.y)
}

fn pin_row_height(ui: &egui::Ui) -> f32 {
    let text_height = pin_text_height(ui)
        + LAUNCHER.pin_metadata_gap
        + ui.text_style_height(&egui::TextStyle::Small);
    LAUNCHER
        .pin_row_min_height
        .max(LAUNCHER.pin_thumbnail[1].max(text_height) + LAUNCHER.pin_row_padding[1] * 2.0)
}

/// Release a closed pin's list order, active row drag, and editor undo history.
pub(super) fn forget_pin(ctx: &egui::Context, id: u64) {
    list_order::forget(ctx, id);
    super::forget_text_input(ctx, pin_name_id(id));
}

fn pin_row(
    ui: &mut egui::Ui,
    pin: &PinEntry<'_>,
    locale: Locale,
    name: &str,
    duplicate: bool,
    lifted: bool,
) -> Option<PinAction> {
    let mut action = None;
    let text_height = pin_text_height(ui);
    let metadata_height = ui.text_style_height(&egui::TextStyle::Small);
    let text_block_height = text_height + LAUNCHER.pin_metadata_gap + metadata_height;
    let height = pin_row_height(ui);
    let (row, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            ui.is_enabled(),
            Text::LocatePin.with(pin.id).render(locale),
        )
    });
    if lifted {
        ui.painter().add(
            ui.visuals()
                .window_shadow
                .as_shape(row, LAUNCHER.button_radius),
        );
        ui.painter()
            .rect_filled(row, LAUNCHER.button_radius, ui.visuals().window_fill);
    } else if pin.selected || response.contains_pointer() {
        ui.painter().rect_filled(
            row,
            LAUNCHER.button_radius,
            if pin.selected {
                ui.visuals().selection.bg_fill
            } else {
                ui.visuals().widgets.hovered.weak_bg_fill
            },
        );
    }
    let content = row.shrink2(egui::Vec2::from(LAUNCHER.pin_row_padding));
    let grip = list_order::handle(ui, row, pin.id, locale);
    let close_text = egui::WidgetText::from("×").into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let button_size = egui::vec2(
        LAUNCHER
            .pin_action_size
            .max(close_text.size().x + ui.spacing().button_padding.x * 2.0),
        LAUNCHER
            .pin_action_size
            .max(text_height + ui.spacing().button_padding.y * 2.0),
    );
    let close_rect = egui::Rect::from_center_size(
        egui::pos2(content.right() - button_size.x / 2.0, row.center().y),
        button_size,
    );
    let lock_rect = close_rect.translate(-egui::vec2(button_size.x + LAUNCHER.pin_action_gap, 0.0));
    let edit_rect = lock_rect.translate(-egui::vec2(button_size.x + LAUNCHER.pin_action_gap, 0.0));
    let show_edit = edit_rect.left()
        - content.left()
        - LAUNCHER.pin_thumbnail[0]
        - LAUNCHER.pin_column_gap * 2.0
        >= text_height * 2.0;
    if show_edit {
        let edit = ui
            .add_enabled_ui(!pin.locked, |ui| {
                ui.put(
                    edit_rect,
                    egui::Button::new(egui::RichText::new("✎").weak()).frame_when_inactive(false),
                )
            })
            .inner
            .on_hover_text(locale.text(Text::EditImage));
        edit.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                ui.is_enabled() && !pin.locked,
                locale.text(Text::EditImage),
            )
        });
        if edit.clicked() {
            action = Some(PinAction::EditPin(pin.id));
        }
    }
    let close = ui
        .add_enabled_ui(!pin.locked, |ui| {
            ui.put(
                close_rect,
                egui::Button::new(egui::RichText::new("×").weak()).frame_when_inactive(false),
            )
        })
        .inner
        .on_hover_text(locale.text(Text::Close));
    close.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            ui.is_enabled() && !pin.locked,
            locale.text(Text::Close),
        )
    });
    if close.clicked() {
        action = Some(PinAction::ClosePin(pin.id));
    }
    let lock = ui
        .put(
            lock_rect,
            egui::Button::new("")
                .selected(pin.locked)
                .frame_when_inactive(false),
        )
        .on_hover_text(locale.text(if pin.locked { Text::Unlock } else { Text::Lock }));
    lock.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            ui.is_enabled(),
            locale.text(if pin.locked { Text::Unlock } else { Text::Lock }),
        )
    });
    super::icons::paint_lock_icon(
        ui,
        lock.rect,
        pin.locked,
        if pin.locked {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color()
        },
    );
    if lock.clicked() {
        action = Some(PinAction::ToggleLock(pin.id));
    }
    let thumbnail = egui::Rect::from_center_size(
        egui::pos2(
            content.left() + LAUNCHER.pin_thumbnail[0] / 2.0,
            row.center().y,
        ),
        egui::Vec2::from(LAUNCHER.pin_thumbnail),
    );
    ui.painter().rect(
        thumbnail,
        LAUNCHER.button_radius,
        ui.visuals().faint_bg_color,
        egui::Stroke::new(
            ui.ctx().pixels_per_point().recip(),
            ui.visuals().widgets.noninteractive.bg_stroke.color,
        ),
        egui::StrokeKind::Inside,
    );
    let preview = thumbnail.shrink(LAUNCHER.pin_thumbnail_padding);
    let size = egui::vec2(pin.size[0] as f32, pin.size[1] as f32);
    let fitted = (size * (preview.size() / size).min_elem())
        .max(egui::Vec2::splat(ui.ctx().pixels_per_point().recip()))
        .min(preview.size());
    egui::Image::new((pin.texture.id(), fitted))
        .uv(pin.orientation.uv())
        .paint_at(ui, egui::Rect::from_center_size(preview.center(), fitted));
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(
            thumbnail.right() + LAUNCHER.pin_column_gap,
            row.center().y - text_block_height / 2.0,
        ),
        egui::pos2(
            ((if show_edit {
                edit_rect.left()
            } else {
                lock.rect.left()
            }) - LAUNCHER.pin_column_gap)
                .max(thumbnail.right() + LAUNCHER.pin_column_gap),
            row.center().y + text_block_height / 2.0,
        ),
    );
    let editor = pin_name_id(pin.id);
    ui.scope_builder(egui::UiBuilder::new().max_rect(text_rect), |ui| {
        let text_clip = egui::Rect::from_min_max(
            egui::pos2(text_rect.left(), row.top()),
            egui::pos2(text_rect.right(), row.bottom()),
        );
        ui.set_clip_rect(ui.clip_rect().intersect(text_clip));
        let name_rect =
            egui::Rect::from_min_size(text_rect.min, egui::vec2(text_rect.width(), text_height));
        if !lifted && ui.memory(|memory| memory.has_focus(editor)) {
            let mut name = pin.name.to_owned();
            let field = ui.put(
                name_rect,
                egui::TextEdit::singleline(&mut name)
                    .id(editor)
                    .hint_text(Text::PinLabel.with(pin.id).render(locale)),
            );
            if field.changed() {
                action = Some(PinAction::RenamePin(pin.id, name));
            }
        } else {
            let label = ui
                .scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(name_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        ui.add(
                            egui::Label::new(name)
                                .truncate()
                                .sense(egui::Sense::click()),
                        )
                    },
                )
                .inner;
            if label.double_clicked() {
                ui.memory_mut(|memory| memory.request_focus(editor));
                ui.ctx().request_repaint();
            } else if label.clicked() {
                action = Some(PinAction::LocatePin(pin.id));
            }
        }
        let dimensions = format!("{} × {}", pin.size[0], pin.size[1]);
        let metadata = if duplicate {
            format!("#{} · {dimensions}", pin.id)
        } else {
            dimensions
        };
        let metadata_rect = egui::Rect::from_min_size(
            egui::pos2(
                text_rect.left(),
                name_rect.bottom() + LAUNCHER.pin_metadata_gap,
            ),
            egui::vec2(text_rect.width(), metadata_height),
        );
        let full_metadata = egui::WidgetText::from(egui::RichText::new(&metadata).small())
            .into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                egui::TextStyle::Small,
            );
        let shown_metadata = if duplicate && full_metadata.size().x > metadata_rect.width() {
            format!("#{}", pin.id)
        } else {
            metadata.clone()
        };
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(metadata_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.add(
                    egui::Label::new(egui::RichText::new(shown_metadata).small().weak())
                        .truncate()
                        .show_tooltip_when_elided(false),
                )
                .on_hover_text(metadata);
            },
        );
    });
    if action.is_none()
        && response.clicked()
        && response.interact_pointer_pos().is_some_and(|point| {
            !(lock.rect.contains(point)
                || close.rect.contains(point)
                || grip.contains(point)
                || show_edit && edit_rect.contains(point))
        })
    {
        action = Some(PinAction::LocatePin(pin.id));
    }
    ui.painter().line_segment(
        [
            egui::pos2(content.left(), row.bottom()),
            egui::pos2(content.right(), row.bottom()),
        ],
        egui::Stroke::new(
            ui.ctx().pixels_per_point().recip(),
            ui.visuals().widgets.noninteractive.bg_stroke.color,
        ),
    );
    list_order::drop_target(ui, &response, pin.id);
    if lifted { None } else { action }
}

fn footer(ui: &mut egui::Ui, locale: Locale) {
    egui::Panel::bottom("launcher-footer")
        .resizable(false)
        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(
            LAUNCHER.margin,
            LAUNCHER.footer_margin,
        )))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.weak(concat!("v", env!("CARGO_PKG_VERSION")));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.hyperlink_to(
                        locale.text(Text::Downloads),
                        concat!(env!("CARGO_PKG_REPOSITORY"), "/releases"),
                    )
                    .on_hover_ui(|ui| super::tooltip(ui, locale.text(Text::DownloadsHelp)));
                    ui.hyperlink_to(locale.text(Text::Help), crate::HELP_URL);
                });
            });
        });
}

fn setting_row<R>(
    ui: &mut egui::Ui,
    label: &str,
    control_width: f32,
    control: impl FnOnce(&mut egui::Ui, egui::Id) -> R,
) -> R {
    let label_width = egui::WidgetText::from(label)
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        )
        .size()
        .x;
    if label_width + ui.spacing().item_spacing.x + control_width > ui.available_width() {
        return ui
            .vertical(|ui| {
                let label = ui.label(label);
                control(ui, label.id)
            })
            .inner;
    }
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), LAUNCHER.row_height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            let label = ui.label(label);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                control(ui, label.id)
            })
            .inner
        },
    )
    .inner
}

fn action_row(ui: &mut egui::Ui, label: &str, action: &str, enabled: bool) -> egui::Response {
    let link_width = egui::WidgetText::from(action)
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            ui.available_width(),
            egui::TextStyle::Body,
        )
        .size()
        .x;
    ui.horizontal_wrapped(|ui| {
        ui.weak(label);
        if ui.available_size_before_wrap().x < link_width {
            ui.end_row();
        }
        ui.add_space((ui.available_size_before_wrap().x - link_width).max(0.0));
        ui.add_enabled(enabled, egui::Link::new(action))
    })
    .inner
}

#[cfg(test)]
mod tests;
