use super::*;

pub(super) const RAIL_WIDTH: f32 = 66.0;
pub(super) const CONTROL_HEIGHT: f32 = 30.0;
pub(super) const CONTROL_HEIGHT_SMALL: f32 = 24.0;
pub(super) const RADIUS: u8 = 4;
pub(super) const RADIUS_SMALL: u8 = 3;

pub(super) fn mix_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    egui::Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

pub(super) fn focus_ring(ui: &egui::Ui, rect: egui::Rect, radius: u8) {
    let outer = rect.expand(2.0);
    ui.painter().rect_stroke(
        outer,
        egui::CornerRadius::same(radius.min(RADIUS)),
        egui::Stroke::new(1.8, c_accent()),
        egui::StrokeKind::Outside,
    );
}

pub(super) fn with_focus_ring(response: egui::Response, radius: u8) -> egui::Response {
    if response.has_focus() {
        response.ctx.layer_painter(response.layer_id).rect_stroke(
            response.rect.expand(2.0),
            egui::CornerRadius::same(radius.min(RADIUS)),
            egui::Stroke::new(1.8, c_accent()),
            egui::StrokeKind::Outside,
        );
    }
    response
}

pub(super) fn apply_theme(ctx: &egui::Context, theme: Theme) {
    set_palette(theme);
    let p = active_palette();
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = p.panel;
    visuals.window_fill = p.card;
    visuals.extreme_bg_color = p.placeholder;
    visuals.faint_bg_color = p.card;
    visuals.override_text_color = Some(p.text);
    visuals.window_stroke = egui::Stroke::new(1.0, p.border_soft);
    visuals.window_corner_radius = egui::CornerRadius::same(RADIUS);
    visuals.menu_corner_radius = egui::CornerRadius::same(RADIUS);
    visuals.window_shadow = egui::Shadow::NONE;
    visuals.popup_shadow = egui::Shadow::NONE;
    visuals.selection.bg_fill = p.selection;
    visuals.selection.stroke = egui::Stroke::new(1.0, p.accent);
    visuals.hyperlink_color = p.accent;
    visuals.widgets.noninteractive.bg_fill = p.panel;
    visuals.widgets.noninteractive.weak_bg_fill = p.panel;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, p.border);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, p.text);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(RADIUS_SMALL);
    visuals.widgets.inactive.bg_fill = p.card;
    visuals.widgets.inactive.weak_bg_fill = p.tab;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, p.border);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, p.text);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(RADIUS_SMALL);
    visuals.widgets.hovered.bg_fill = p.hover;
    visuals.widgets.hovered.weak_bg_fill = p.hover;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, p.accent);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, p.text);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(RADIUS_SMALL);
    visuals.widgets.active.bg_fill = p.accent_dim;
    visuals.widgets.active.weak_bg_fill = p.accent_dim;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, p.accent);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, p.accent);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(RADIUS_SMALL);
    visuals.widgets.open.bg_fill = p.card;
    visuals.widgets.open.weak_bg_fill = p.card;
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0, p.accent);
    visuals.widgets.open.corner_radius = egui::CornerRadius::same(RADIUS_SMALL);
    ctx.global_style_mut(|style| {
        style.visuals = visuals.clone();
        style.spacing.item_spacing = egui::vec2(8.0, 7.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size = egui::vec2(40.0, CONTROL_HEIGHT);
        style.spacing.slider_width = 116.0;
        style.spacing.combo_width = 140.0;
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.menu_margin = egui::Margin::same(8);
    });
}

pub(super) fn section_label(ui: &mut egui::Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(title.to_ascii_uppercase())
            .size(10.5)
            .strong()
            .color(c_muted()),
    );
    ui.add_space(1.0);
}

pub(super) fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).size(11.5).color(c_muted())).wrap());
}

#[derive(Clone, Copy)]
enum ButtonTone {
    Primary,
    Secondary,
    Danger,
}

#[allow(clippy::too_many_arguments)]
fn action_button(
    ui: &mut egui::Ui,
    text: &str,
    tone: ButtonTone,
    enabled: bool,
    min_width: f32,
    height: f32,
    font_size: f32,
    pad_x: f32,
) -> egui::Response {
    let font = egui::FontId::proportional(font_size);
    let measure_color = match tone {
        ButtonTone::Primary | ButtonTone::Danger => c_accent_text(),
        ButtonTone::Secondary => c_text(),
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), measure_color);
    let width = (galley.size().x + pad_x * 2.0).max(min_width);
    let size = egui::vec2(width, height);
    let response = ui.add_enabled(enabled, egui::Button::new("").frame(false).min_size(size));
    let rect = response.rect;
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (fill, stroke, text_color) = match tone {
        ButtonTone::Primary => {
            if !enabled {
                (c_tab(), egui::Stroke::new(1.0, c_border()), c_muted())
            } else if pressed {
                (
                    c_accent_dim(),
                    egui::Stroke::new(1.0, c_accent()),
                    c_accent(),
                )
            } else if hovered {
                (
                    mix_color(c_accent(), c_text(), 0.12),
                    egui::Stroke::new(1.0, c_accent()),
                    c_accent_text(),
                )
            } else {
                (
                    c_accent(),
                    egui::Stroke::new(1.0, c_accent()),
                    c_accent_text(),
                )
            }
        }
        ButtonTone::Secondary => {
            if !enabled {
                (c_tab(), egui::Stroke::new(1.0, c_border()), c_muted())
            } else if pressed {
                (
                    c_accent_dim(),
                    egui::Stroke::new(1.0, c_accent()),
                    c_accent(),
                )
            } else if hovered {
                (c_hover(), egui::Stroke::new(1.0, c_border_soft()), c_text())
            } else {
                (c_tab(), egui::Stroke::new(1.0, c_border()), c_text())
            }
        }
        ButtonTone::Danger => {
            if !enabled {
                (c_tab(), egui::Stroke::new(1.0, c_border()), c_muted())
            } else if pressed {
                (c_accent_dim(), egui::Stroke::new(1.0, c_error()), c_error())
            } else if hovered {
                (
                    mix_color(c_error(), c_text(), 0.12),
                    egui::Stroke::new(1.0, c_error()),
                    c_accent_text(),
                )
            } else {
                (
                    c_error(),
                    egui::Stroke::new(1.0, c_error()),
                    c_accent_text(),
                )
            }
        }
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(RADIUS_SMALL), fill);
    if stroke.width > 0.0 {
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(RADIUS_SMALL),
            stroke,
            egui::StrokeKind::Inside,
        );
    }
    if response.has_focus() {
        focus_ring(ui, rect, RADIUS_SMALL);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        font,
        text_color,
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    response
}

pub(super) fn primary_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    action_button(
        ui,
        text,
        ButtonTone::Primary,
        enabled,
        0.0,
        CONTROL_HEIGHT,
        12.5,
        13.0,
    )
}

pub(super) fn primary_button_sized(
    ui: &mut egui::Ui,
    text: &str,
    enabled: bool,
    min_width: f32,
) -> egui::Response {
    action_button(
        ui,
        text,
        ButtonTone::Primary,
        enabled,
        min_width,
        CONTROL_HEIGHT,
        12.5,
        13.0,
    )
}

pub(super) fn secondary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    action_button(
        ui,
        text,
        ButtonTone::Secondary,
        true,
        0.0,
        CONTROL_HEIGHT,
        12.5,
        12.0,
    )
}

pub(super) fn secondary_button_enabled(
    ui: &mut egui::Ui,
    text: &str,
    enabled: bool,
) -> egui::Response {
    action_button(
        ui,
        text,
        ButtonTone::Secondary,
        enabled,
        0.0,
        CONTROL_HEIGHT,
        12.5,
        12.0,
    )
}

pub(super) fn danger_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    action_button(
        ui,
        text,
        ButtonTone::Danger,
        enabled,
        0.0,
        CONTROL_HEIGHT,
        12.5,
        13.0,
    )
}

pub(super) fn compact_primary_button(
    ui: &mut egui::Ui,
    text: &str,
    min_width: f32,
) -> egui::Response {
    action_button(
        ui,
        text,
        ButtonTone::Primary,
        true,
        min_width,
        CONTROL_HEIGHT_SMALL,
        11.5,
        8.0,
    )
}

pub(super) fn compact_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    action_button(
        ui,
        text,
        ButtonTone::Secondary,
        true,
        0.0,
        CONTROL_HEIGHT_SMALL,
        11.5,
        8.0,
    )
}

pub(super) fn icon_button(
    ui: &mut egui::Ui,
    glyph: &str,
    tooltip: &str,
    size: f32,
) -> egui::Response {
    let font = egui::FontId::proportional(15.0);
    let mut response = ui.add(
        egui::Button::new("")
            .frame(false)
            .min_size(egui::vec2(size, size)),
    );
    let rect = response.rect;
    let hovered = response.hovered();
    let fill = if response.is_pointer_button_down_on() {
        c_accent_dim()
    } else if hovered {
        c_hover()
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(RADIUS_SMALL), fill);
    if response.has_focus() {
        focus_ring(ui, rect, RADIUS_SMALL);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        font,
        if hovered || response.has_focus() {
            c_text()
        } else {
            c_muted()
        },
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    response = response.on_hover_text(tooltip);
    response
}

pub(super) fn choice_button(
    ui: &mut egui::Ui,
    selected: bool,
    label: &str,
    min_width: f32,
) -> egui::Response {
    let font = egui::FontId::proportional(12.0);
    let measure = if selected { c_accent() } else { c_text() };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), measure);
    let width = (galley.size().x + 20.0).max(min_width);
    let size = egui::vec2(width, 26.0);
    let response = ui.add(egui::Button::new("").frame(false).min_size(size));
    let rect = response.rect;
    let hovered = response.hovered();
    let fill = if selected {
        c_accent_dim()
    } else if hovered {
        c_hover()
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(RADIUS_SMALL), fill);
    if selected {
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(RADIUS_SMALL),
            egui::Stroke::new(1.0, c_accent().gamma_multiply(0.78)),
            egui::StrokeKind::Inside,
        );
    }
    if response.has_focus() {
        focus_ring(ui, rect, RADIUS_SMALL);
    }
    let color = if selected { c_accent() } else { c_text() };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        color,
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    response
}

pub(super) fn segmented(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(c_card())
        .stroke(egui::Stroke::new(1.0, c_border()))
        .corner_radius(egui::CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                add_contents(ui);
            });
        });
}

pub(super) fn text_field(
    ui: &mut egui::Ui,
    value: &mut String,
    width: f32,
    hint: &str,
) -> egui::Response {
    let width = width.min(ui.available_width()).max(80.0);
    let response = ui.add(
        egui::TextEdit::singleline(value)
            .desired_width(width)
            .hint_text(egui::RichText::new(hint).color(c_muted().gamma_multiply(0.85)))
            .font(egui::FontId::proportional(12.5))
            .margin(egui::Margin::symmetric(9, 6))
            .align(egui::Align2::LEFT_CENTER),
    );
    with_focus_ring(response, RADIUS_SMALL)
}

pub(super) fn check_box(ui: &mut egui::Ui, checked: &mut bool, text: &str) -> egui::Response {
    let response = ui.checkbox(checked, text);
    with_focus_ring(response, RADIUS_SMALL)
}

pub(super) fn progress_bar(
    ui: &mut egui::Ui,
    fraction: f32,
    width: f32,
    height: f32,
    show_percentage: bool,
) -> egui::Response {
    let mut bar = egui::ProgressBar::new(fraction.clamp(0.0, 1.0))
        .corner_radius(egui::CornerRadius::same(RADIUS_SMALL));
    if width > 0.0 {
        bar = bar.desired_width(width);
    }
    if height > 0.0 {
        bar = bar.desired_height(height);
    }
    if show_percentage {
        bar = bar.show_percentage();
    }
    ui.add(bar)
}

pub(super) fn ui_thread_partition(logical: usize) -> (usize, usize) {
    let stream = logical.clamp(2, 8).min(logical.saturating_sub(1).max(1));
    let search = logical.saturating_sub(stream).max(1);
    (stream, search)
}

pub(super) fn ui_stream_threads() -> usize {
    let logical = thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(4);
    ui_thread_partition(logical).0
}

pub(super) fn ui_seed_search_threads() -> usize {
    let logical = thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(4);
    ui_thread_partition(logical).1
}

pub(super) fn toolbar_divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(1.0, 20.0), egui::Sense::hover());
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::ZERO,
        c_border().gamma_multiply(0.9),
    );
}

pub(super) fn theme_card(
    ui: &mut egui::Ui,
    theme: Theme,
    selected: bool,
    width: f32,
) -> egui::Response {
    let p = palette(theme);
    let mut response = ui.add(
        egui::Button::new("")
            .frame(false)
            .min_size(egui::vec2(width, 64.0)),
    );
    let rect = response.rect;
    let hovered = response.hovered();
    let fill = if selected {
        p.selection
    } else if hovered {
        mix_color(p.card, p.hover, 0.8)
    } else {
        p.card
    };
    let stroke = if selected {
        egui::Stroke::new(1.5, p.accent)
    } else if hovered {
        egui::Stroke::new(1.0, p.border_soft)
    } else {
        egui::Stroke::new(1.0, p.border)
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(RADIUS), fill);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(RADIUS),
        stroke,
        egui::StrokeKind::Inside,
    );
    if response.has_focus() {
        focus_ring(ui, rect, RADIUS);
    }
    for (index, color) in p.swatches.iter().enumerate() {
        let cell = egui::Rect::from_min_size(
            rect.min
                + egui::vec2(
                    10.0 + (index % 2) as f32 * 13.0,
                    10.0 + (index / 2) as f32 * 22.0,
                ),
            egui::vec2(11.0, 20.0),
        );
        ui.painter()
            .rect_filled(cell, egui::CornerRadius::same(3), *color);
    }
    ui.painter().text(
        rect.min + egui::vec2(42.0, 14.0),
        egui::Align2::LEFT_TOP,
        theme.label(),
        egui::FontId::proportional(12.5),
        p.text,
    );
    ui.painter().text(
        rect.min + egui::vec2(42.0, 34.0),
        egui::Align2::LEFT_TOP,
        theme.key(),
        egui::FontId::monospace(10.5),
        p.muted,
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            true,
            selected,
            format!("{} theme", theme.label()),
        )
    });
    response = response.on_hover_text(theme.description());
    response
}

pub(super) fn capability_color(level: CapabilityLevel) -> egui::Color32 {
    match level {
        CapabilityLevel::Exact => c_exact(),
        CapabilityLevel::Compatible => c_compatible(),
        CapabilityLevel::Approximate => c_approx(),
        CapabilityLevel::Unsupported => c_unsupported(),
    }
}

pub(super) fn level_explanation(level: CapabilityLevel) -> &'static str {
    match level {
        CapabilityLevel::Exact => "Computed by the exact matching backend from official game data.",
        CapabilityLevel::Compatible => {
            "Closely matches the target version algorithms; small differences are possible."
        }
        CapabilityLevel::Approximate => "A rough estimate that can differ from the real game.",
        CapabilityLevel::Unsupported => "Not available in this build. Nothing is shown or guessed.",
    }
}

pub(super) fn capability_chip(ui: &mut egui::Ui, label: &str, level: CapabilityLevel) {
    let color = capability_color(level);
    let text = format!("{label}: {}", level.label());
    let response = egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            26,
        ))
        .stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.65)))
        .corner_radius(egui::CornerRadius::same(RADIUS_SMALL))
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(10.5).strong().color(color));
        })
        .response;
    response.on_hover_text(format!("{}: {}", level.label(), level_explanation(level)));
}

pub(super) fn unsupported_card(ui: &mut egui::Ui, message: &str) {
    ui.add_space(8.0);
    card(ui, |ui| {
        ui.label(
            egui::RichText::new("Unsupported")
                .strong()
                .color(c_unsupported()),
        );
        ui.label(egui::RichText::new(message).color(c_muted()).size(12.5));
    });
}

pub(super) fn card<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(c_card())
        .stroke(egui::Stroke::new(1.0, c_border()))
        .corner_radius(egui::CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::same(12))
        .show(ui, add_contents)
        .inner
}

pub(super) fn draw_panel_icon(
    painter: &egui::Painter,
    rect: egui::Rect,
    panel: PanelKind,
    color: egui::Color32,
) {
    let c = rect.center();
    let stroke = egui::Stroke::new(1.8, color);
    match panel {
        PanelKind::World => {
            painter.circle_stroke(c, 8.5, stroke);
            painter.line_segment(
                [c + egui::vec2(0.0, -8.5), c + egui::vec2(0.0, 8.5)],
                stroke,
            );
            painter.line_segment(
                [c + egui::vec2(-8.5, 0.0), c + egui::vec2(8.5, 0.0)],
                stroke,
            );
            painter.circle_stroke(c, 3.8, egui::Stroke::new(1.2, color));
        }
        PanelKind::Player => {
            painter.circle_stroke(c + egui::vec2(0.0, -4.8), 3.6, stroke);
            painter.line_segment(
                [c + egui::vec2(-6.0, 8.0), c + egui::vec2(-5.0, 1.8)],
                stroke,
            );
            painter.line_segment([c + egui::vec2(6.0, 8.0), c + egui::vec2(5.0, 1.8)], stroke);
            painter.line_segment(
                [c + egui::vec2(-5.0, 1.8), c + egui::vec2(5.0, 1.8)],
                stroke,
            );
            painter.line_segment([c + egui::vec2(0.0, 1.8), c + egui::vec2(0.0, 5.6)], stroke);
        }
        PanelKind::Biomes => {
            for dx in [-5.5, 1.0] {
                for dy in [-5.5, 1.0] {
                    let cell =
                        egui::Rect::from_min_size(c + egui::vec2(dx, dy), egui::vec2(4.5, 4.5));
                    painter.rect_stroke(
                        cell,
                        egui::CornerRadius::same(1),
                        stroke,
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
        PanelKind::Structures => {
            let points = vec![
                c + egui::vec2(0.0, -8.0),
                c + egui::vec2(8.0, 0.0),
                c + egui::vec2(0.0, 8.0),
                c + egui::vec2(-8.0, 0.0),
            ];
            painter.add(egui::Shape::closed_line(points, stroke));
            painter.circle_filled(c, 2.2, color);
        }
        PanelKind::Find => {
            painter.circle_stroke(c + egui::vec2(-2.0, -2.0), 6.0, stroke);
            painter.line_segment(
                [c + egui::vec2(2.5, 2.5), c + egui::vec2(8.0, 8.0)],
                egui::Stroke::new(2.2, color),
            );
        }
        PanelKind::SeedHunt => {
            painter.circle_stroke(c + egui::vec2(-1.5, -1.5), 5.5, stroke);
            painter.line_segment(
                [c + egui::vec2(2.5, 2.5), c + egui::vec2(8.0, 8.0)],
                egui::Stroke::new(2.2, color),
            );
            painter.line_segment(
                [c + egui::vec2(-5.0, -4.0), c + egui::vec2(-5.0, 1.0)],
                stroke,
            );
            painter.line_segment(
                [c + egui::vec2(-7.5, -1.5), c + egui::vec2(-2.5, -1.5)],
                stroke,
            );
        }
        PanelKind::Compare => {
            let left = egui::Rect::from_min_size(c + egui::vec2(-8.0, -6.5), egui::vec2(7.0, 13.0));
            let right = egui::Rect::from_min_size(c + egui::vec2(1.0, -6.5), egui::vec2(7.0, 13.0));
            painter.rect_stroke(
                left,
                egui::CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.rect_stroke(
                right,
                egui::CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment(
                [c + egui::vec2(-1.0, -5.0), c + egui::vec2(-1.0, 5.0)],
                stroke,
            );
        }
        PanelKind::Pins => {
            painter.circle_stroke(c + egui::vec2(0.0, -2.0), 4.5, stroke);
            painter.line_segment([c + egui::vec2(0.0, 2.5), c + egui::vec2(0.0, 8.5)], stroke);
        }
        PanelKind::Nearby => {
            painter.circle_stroke(c, 7.0, stroke);
            painter.line_segment(
                [c + egui::vec2(-7.0, 0.0), c + egui::vec2(7.0, 0.0)],
                stroke,
            );
            painter.line_segment(
                [c + egui::vec2(0.0, -7.0), c + egui::vec2(0.0, 7.0)],
                stroke,
            );
        }
        PanelKind::Display => {
            painter.circle_stroke(c, 8.0, stroke);
            painter.line_segment(
                [c + egui::vec2(0.0, -8.0), c + egui::vec2(0.0, 8.0)],
                stroke,
            );
            painter.circle_filled(c + egui::vec2(-3.0, 0.0), 2.0, color);
        }
        PanelKind::GoTo => {
            painter.circle_stroke(c, 7.5, stroke);
            painter.line_segment(
                [c + egui::vec2(-8.0, 0.0), c + egui::vec2(8.0, 0.0)],
                stroke,
            );
            painter.line_segment(
                [c + egui::vec2(0.0, -8.0), c + egui::vec2(0.0, 8.0)],
                stroke,
            );
            painter.circle_filled(c, 2.0, color);
        }
        PanelKind::Cache => {
            painter.rect_stroke(
                egui::Rect::from_center_size(c, egui::vec2(14.0, 10.0)),
                egui::CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment(
                [c + egui::vec2(-7.0, -2.0), c + egui::vec2(7.0, -2.0)],
                stroke,
            );
            painter.line_segment(
                [c + egui::vec2(-7.0, 2.0), c + egui::vec2(7.0, 2.0)],
                stroke,
            );
        }
        PanelKind::Export => {
            painter.line_segment(
                [c + egui::vec2(0.0, -8.0), c + egui::vec2(0.0, 3.0)],
                stroke,
            );
            painter.line_segment(
                [c + egui::vec2(0.0, 3.0), c + egui::vec2(-4.0, -1.0)],
                stroke,
            );
            painter.line_segment(
                [c + egui::vec2(0.0, 3.0), c + egui::vec2(4.0, -1.0)],
                stroke,
            );
            painter.line_segment(
                [c + egui::vec2(-7.0, 5.0), c + egui::vec2(-7.0, 8.0)],
                stroke,
            );
            painter.line_segment(
                [c + egui::vec2(-7.0, 8.0), c + egui::vec2(7.0, 8.0)],
                stroke,
            );
            painter.line_segment([c + egui::vec2(7.0, 8.0), c + egui::vec2(7.0, 5.0)], stroke);
        }
        PanelKind::Gallery => {
            let frame = egui::Rect::from_center_size(c, egui::vec2(17.0, 15.0));
            painter.rect_stroke(
                frame,
                egui::CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.circle_filled(c + egui::vec2(-4.5, -3.0), 1.5, color);
            painter.line_segment(
                [c + egui::vec2(-7.0, 5.5), c + egui::vec2(-2.0, 0.5)],
                stroke,
            );
            painter.line_segment(
                [c + egui::vec2(-2.0, 0.5), c + egui::vec2(1.5, 3.5)],
                stroke,
            );
            painter.line_segment(
                [c + egui::vec2(1.5, 3.5), c + egui::vec2(6.5, -1.5)],
                stroke,
            );
        }
        PanelKind::Help => {
            painter.text(
                c,
                egui::Align2::CENTER_CENTER,
                "?",
                egui::FontId::proportional(17.0),
                color,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_info_card(
    painter: &egui::Painter,
    pos: egui::Pos2,
    align: egui::Align2,
    max_width: f32,
    biome: &str,
    coords: &str,
    detail: &str,
    stats: Option<&str>,
) {
    let pad = 14.0;
    let text_width = (max_width - pad * 2.0).max(180.0);
    let title = painter.layout(
        biome.to_string(),
        egui::FontId::proportional(15.0),
        c_text(),
        text_width,
    );
    let coords = painter.layout_no_wrap(
        coords.to_string(),
        egui::FontId::monospace(12.5),
        c_accent(),
    );
    let detail = painter.layout(
        detail.to_string(),
        egui::FontId::proportional(11.5),
        c_muted(),
        text_width,
    );
    let stats = stats.map(|line| {
        painter.layout(
            line.to_string(),
            egui::FontId::monospace(11.0),
            c_muted(),
            text_width,
        )
    });
    let mut width = title.size().x.max(coords.size().x).max(detail.size().x);
    let mut height = title.size().y + coords.size().y + detail.size().y + 8.0;
    if let Some(stats) = &stats {
        width = width.max(stats.size().x);
        height += stats.size().y + 15.0;
    }
    let width = (width.max(238.0) + pad * 2.0).min(max_width);
    let height = height + pad * 2.0;
    let rect = align.anchor_size(pos, egui::vec2(width, height));
    painter.rect_filled(rect, egui::CornerRadius::same(RADIUS), c_overlay());
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(RADIUS),
        egui::Stroke::new(1.0, c_border_soft()),
        egui::StrokeKind::Inside,
    );
    let mut y = rect.min.y + pad;
    let x = rect.min.x + pad;
    painter.galley(egui::pos2(x, y), title.clone(), c_text());
    y += title.size().y + 4.0;
    painter.galley(egui::pos2(x, y), coords.clone(), c_accent());
    y += coords.size().y + 4.0;
    painter.galley(egui::pos2(x, y), detail.clone(), c_muted());
    y += detail.size().y + 10.0;
    if let Some(stats) = stats.clone() {
        painter.line_segment(
            [egui::pos2(x, y), egui::pos2(rect.right() - pad, y)],
            egui::Stroke::new(1.0, c_border()),
        );
        y += 6.0;
        painter.galley(egui::pos2(x, y), stats, c_muted());
    }
}

pub(super) fn draw_pill(
    painter: &egui::Painter,
    pos: egui::Pos2,
    align: egui::Align2,
    text: &str,
    color: egui::Color32,
) {
    let galley = painter.layout_no_wrap(text.to_string(), egui::FontId::proportional(11.5), color);
    let size = galley.size();
    let pad = egui::vec2(10.0, 5.0);
    let rect = align.anchor_size(pos, size + pad * 2.0);
    painter.rect_filled(rect, egui::CornerRadius::same(RADIUS), c_overlay_soft());
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(RADIUS),
        egui::Stroke::new(1.0, c_border_soft()),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.min + pad, galley, color);
}

pub(super) use mcseedr_renderer::end_flash_state;

pub(super) fn normalize3(v: [f64; 3]) -> [f64; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if length < 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        [v[0] / length, v[1] / length, v[2] / length]
    }
}

pub(super) fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(super) fn strip_ns(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

pub(super) fn parse_export_pos(text: &str) -> Result<(i64, i64), String> {
    let parts: Vec<&str> = text
        .split(|ch: char| ch == ',' || ch.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 2 {
        return Err("Position must be x,z in block coordinates (for example 0,0)".to_string());
    }
    let x = parts[0]
        .parse::<i64>()
        .map_err(|_| format!("Invalid position x {}", parts[0]))?;
    let z = parts[1]
        .parse::<i64>()
        .map_err(|_| format!("Invalid position z {}", parts[1]))?;
    Ok((x, z))
}

pub(super) fn open_folder(path: &Path) {
    let folder = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| path.to_path_buf())
    };
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(&folder).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(&folder).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(&folder).spawn();
    }
}

pub(super) fn pretty(name: &str) -> String {
    let short = strip_ns(name);
    let mut out = String::new();
    for (index, word) in short.split('_').enumerate() {
        if index > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

pub(super) fn biome_map_color(
    biome: &BiomeEntry,
    environment: &EnvironmentColors,
    dimension: Dimension,
    name: &str,
    x: i32,
    z: i32,
) -> [u8; 3] {
    match dimension {
        Dimension::Overworld => {
            if name.contains("ocean") || matches!(name, "river" | "frozen_river") {
                biome.water_tint
            } else {
                biome.grass_at(x, z)
            }
        }
        _ => {
            let fog = environment.fog_color(dimension, &biome.name);
            let max = fog[0].max(fog[1]).max(fog[2]).max(0.05);
            let scale = if max < 0.75 { 0.75 / max } else { 1.0 };
            [
                (fog[0] * scale * 255.0).round().clamp(0.0, 255.0) as u8,
                (fog[1] * scale * 255.0).round().clamp(0.0, 255.0) as u8,
                (fog[2] * scale * 255.0).round().clamp(0.0, 255.0) as u8,
            ]
        }
    }
}

pub(super) fn version_group(entry: &VersionEntry) -> &'static str {
    match entry.backend {
        "chunker-worldgen" => "Real terrain",
        "cubiomes" => {
            if entry.capability(Aspect::Biomes).is_supported() {
                "Biome and relief maps"
            } else {
                "Unsupported"
            }
        }
        "cubiomes-biomes" => "Biome maps",
        _ => "Unsupported",
    }
}

pub(super) fn terrain_versions_text() -> String {
    for_edition(Edition::Java)
        .filter(|entry| entry.backend == "chunker-worldgen")
        .map(|entry| entry.id)
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn all_versions_text() -> String {
    let java: Vec<&str> = for_edition(Edition::Java).map(|entry| entry.id).collect();
    let bedrock: Vec<&str> = for_edition(Edition::Bedrock)
        .map(|entry| entry.id)
        .collect();
    format!(
        "{} entries: Java {} ({}); Bedrock {} ({}).",
        java.len() + bedrock.len(),
        java.len(),
        java.join(", "),
        bedrock.len(),
        bedrock.join(", ")
    )
}

pub(super) fn edition_short(edition: Edition) -> &'static str {
    match edition {
        Edition::Java => "Java",
        Edition::Bedrock => "Bedrock",
    }
}

pub(super) fn blend_slime_color(color: [u8; 3]) -> [u8; 3] {
    let overlay = [64u8, 230, 140];
    [
        ((color[0] as u16 * 72 + overlay[0] as u16 * 28) / 100) as u8,
        ((color[1] as u16 * 72 + overlay[1] as u16 * 28) / 100) as u8,
        ((color[2] as u16 * 72 + overlay[2] as u16 * 28) / 100) as u8,
    ]
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compute_cubiomes_map(
    version: &'static VersionEntry,
    seed: Seed,
    dimension: Dimension,
    center: (i64, i64),
    relief: bool,
    slime: bool,
    contours: bool,
    markers_enabled: bool,
) -> Result<MapPayload, String> {
    let mut generator = CubiomesGenerator::new(version, dimension, seed, GenFlags::NONE)
        .map_err(|err| err.to_string())?;
    let scale = 4i32;
    let size = 160usize;
    let half = size as i64 / 2;
    let center_cell_x = center.0 * 4 + 2;
    let center_cell_z = center.1 * 4 + 2;
    let origin = GridPos {
        x: i32::try_from(center_cell_x - half)
            .map_err(|_| "map centre is outside the supported range".to_string())?,
        y: 63,
        z: i32::try_from(center_cell_z - half)
            .map_err(|_| "map centre is outside the supported range".to_string())?,
    };
    let grid = generator
        .biomes(scale, origin, [size, 1, size])
        .map_err(|err| err.to_string())?;
    let heights = if relief
        && dimension == Dimension::Overworld
        && version.capability(Aspect::Terrain).is_supported()
    {
        generator
            .approx_heights(origin.x, origin.z, size, size)
            .ok()
    } else {
        None
    };
    let mut rgb = vec![0u8; size * size * 3];
    let mut counts: HashMap<i32, usize> = HashMap::new();
    let mut slime_pixels = 0usize;
    for iz in 0..size {
        for ix in 0..size {
            let id = grid.get(ix, 0, iz).unwrap_or(-1);
            let mut color = biome_color(mcseedr_core::BiomeId(id));
            if let Some(heights) = heights.as_deref() {
                color = shaded_relief_color(color, heights, size, size, ix, iz);
                if contours {
                    let at = |x: usize, z: usize| heights[z * size + x];
                    let center_h = at(ix, iz);
                    if center_h.is_finite() {
                        let level = (center_h / 8.0).floor() as i32;
                        let east = if ix + 1 < size {
                            (at(ix + 1, iz) / 8.0).floor() as i32
                        } else {
                            level
                        };
                        let south = if iz + 1 < size {
                            (at(ix, iz + 1) / 8.0).floor() as i32
                        } else {
                            level
                        };
                        if level != east || level != south {
                            color = [
                                (color[0] as f32 * 0.68).round() as u8,
                                (color[1] as f32 * 0.68).round() as u8,
                                (color[2] as f32 * 0.68).round() as u8,
                            ];
                        }
                    }
                }
            }
            if slime && dimension == Dimension::Overworld {
                let world_x = center.0 * 16 + 8 + (ix as i64 - half) * 4 + 2;
                let world_z = center.1 * 16 + 8 + (iz as i64 - half) * 4 + 2;
                let cx = world_x.div_euclid(16) as i32;
                let cz = world_z.div_euclid(16) as i32;
                let is_slime = if version.edition == Edition::Bedrock {
                    is_bedrock_slime_chunk(cx, cz)
                } else {
                    is_slime_chunk(seed, cx, cz)
                };
                if is_slime {
                    color = blend_slime_color(color);
                    slime_pixels += 1;
                }
            }
            let offset = (iz * size + ix) * 3;
            rgb[offset] = color[0];
            rgb[offset + 1] = color[1];
            rgb[offset + 2] = color[2];
            *counts.entry(id).or_default() += 1;
        }
    }
    let mut legend: Vec<(String, [u8; 3], usize)> = counts
        .into_iter()
        .map(|(id, count)| {
            let biome = mcseedr_core::BiomeId(id);
            (biome_name(version, biome), biome_color(biome), count)
        })
        .collect();
    legend.sort_by_key(|entry| std::cmp::Reverse(entry.2));
    let edition = match version.edition {
        Edition::Java => "Java",
        Edition::Bedrock => "Bedrock",
    };
    let note = if version.edition == Edition::Bedrock {
        format!(
            "{} {} {} biome model (Compatible with Java since 1.18.30), scale 1:4, centred on chunk ({}, {}); biome map only: terrain, features, caves, structures and spawn are Unsupported; Bedrock slime chunks use the fixed seed-independent pattern",
            edition,
            version.id,
            dimension.label(),
            center.0,
            center.1
        )
    } else if heights.is_some() {
        format!(
            "Cubiomes {} biome model for {} {} (Compatible) with Approximate surface relief shading (Cubiomes height estimate, not block terrain), scale 1:4, centred on chunk ({}, {})",
            dimension.label(),
            edition,
            version.id,
            center.0,
            center.1
        )
    } else if relief {
        format!(
            "Cubiomes {} biome model for {} {} (Compatible), scale 1:4, centred on chunk ({}, {}); approximate relief is not available for {} so only biome colours are drawn",
            dimension.label(),
            edition,
            version.id,
            center.0,
            center.1,
            dimension.label()
        )
    } else {
        format!(
            "Cubiomes {} biome model for {} {} (Compatible), scale 1:4, centred on chunk ({}, {})",
            dimension.label(),
            edition,
            version.id,
            center.0,
            center.1
        )
    };
    let mut markers: Vec<(f64, f64, &'static str)> = Vec::new();
    if markers_enabled {
        let center_world_x = center.0 as f64 * 16.0 + 8.0;
        let center_world_z = center.1 as f64 * 16.0 + 8.0;
        let half_blocks = (size * scale as usize) as f64 * 0.5;
        let min_x = center_world_x - half_blocks;
        let max_x = center_world_x + half_blocks;
        let min_z = center_world_z - half_blocks;
        let max_z = center_world_z + half_blocks;
        for kind in supported_structures(version) {
            if kind == StructureKind::Stronghold {
                continue;
            }
            let Ok(Some(config)) = structure_config(version, kind) else {
                continue;
            };
            if config.dimension != dimension {
                continue;
            }
            let region_blocks = config.region_size as f64 * 16.0;
            if region_blocks <= 0.0 {
                continue;
            }
            let reg_x0 = (min_x / region_blocks).floor() as i64 - 1;
            let reg_x1 = (max_x / region_blocks).ceil() as i64 + 1;
            let reg_z0 = (min_z / region_blocks).floor() as i64 - 1;
            let reg_z1 = (max_z / region_blocks).ceil() as i64 + 1;
            for reg_z in reg_z0..=reg_z1 {
                for reg_x in reg_x0..=reg_x1 {
                    let (Ok(reg_x), Ok(reg_z)) = (i32::try_from(reg_x), i32::try_from(reg_z))
                    else {
                        continue;
                    };
                    let Ok(Some(pos)) = structure_pos(version, kind, seed, reg_x, reg_z) else {
                        continue;
                    };
                    let x = pos.x as f64 + 0.5;
                    let z = pos.z as f64 + 0.5;
                    if !(min_x..=max_x).contains(&x) || !(min_z..=max_z).contains(&z) {
                        continue;
                    }
                    let viable = match (i32::try_from(pos.x), i32::try_from(pos.z)) {
                        (Ok(px), Ok(pz)) => {
                            generator.structure_viable(kind, px, pz).unwrap_or(true)
                        }
                        _ => false,
                    };
                    if viable {
                        markers.push((x, z, kind.label()));
                    }
                }
            }
        }
    }
    let note = if slime && slime_pixels > 0 {
        format!(
            "{note}; green overlay marks {} slime chunks",
            if version.edition == Edition::Bedrock {
                "fixed seed-independent Bedrock"
            } else {
                "Java"
            }
        )
    } else if slime && dimension != Dimension::Overworld {
        format!("{note}; slime overlay applies to Overworld only")
    } else {
        note
    };
    let note = if contours && heights.is_some() {
        format!("{note}; dark contour lines mark 8-block height steps")
    } else {
        note
    };
    let note = if markers_enabled && !markers.is_empty() {
        format!(
            "{note}; gold diamonds mark {} structure positions",
            markers.len()
        )
    } else {
        note
    };
    Ok(MapPayload {
        width: size,
        height: size,
        rgb,
        legend,
        note,
        center_world: [center.0 as f64 * 16.0 + 8.0, center.1 as f64 * 16.0 + 8.0],
        blocks_per_pixel: 4.0,
        markers,
    })
}

pub(super) fn compare_summary(result: &Option<Result<Vec<StructureRow>, String>>) -> String {
    match result {
        None => "No results yet".to_string(),
        Some(Err(message)) => message.clone(),
        Some(Ok(rows)) => {
            if rows.is_empty() {
                "0 results".to_string()
            } else {
                let nearest = rows
                    .iter()
                    .map(|row| row.distance)
                    .fold(f64::INFINITY, f64::min);
                format!(
                    "{} {} · nearest {:.0} blocks",
                    rows.len(),
                    if rows.len() == 1 { "result" } else { "results" },
                    nearest
                )
            }
        }
    }
}

pub(super) fn search_structures(
    version: &'static VersionEntry,
    seed: Seed,
    kind: StructureKind,
    center: [f64; 2],
    radius: f64,
    min_distance: f64,
    limit: usize,
) -> Result<(Dimension, Vec<StructureRow>), String> {
    let [center_x, center_z] = center;
    if !version.capability(Aspect::Structures).is_supported() {
        return Err(format!(
            "Structures are {} for Java {} in this build.",
            version.capability(Aspect::Structures).label(),
            version.id
        ));
    }
    if let Some(note) = kind.non_structure_note() {
        return Err(note.to_string());
    }
    if version.backend != "chunker-worldgen"
        && !kind.is_world_spawn()
        && !is_structure_supported(version, kind)
    {
        return Err(format!(
            "{} is not available for Java {} in the Cubiomes finder.",
            kind.label(),
            version.id
        ));
    }
    if version.backend == "chunker-worldgen" {
        let cache = default_cache_dir();
        let Some(jar) = server_jar_ready(version.id) else {
            return Err(format!(
                "No usable official {} server jar in {} or {}. Open World and press Download official jars, or load the version once.",
                version.id,
                cache.display(),
                default_jars_dir().display()
            ));
        };
        let dimension = kind.default_dimension();
        let mc_version = McVersion::parse(version.id)
            .ok_or_else(|| format!("unsupported chunker version {}", version.id))?;
        let data = Java263Data::open_version(&cache, mc_version, Some(&jar), false, None)
            .map_err(|err| format!("{err:#}"))?;
        if !kind.is_world_spawn() {
            let inventory = data
                .structure_inventory()
                .map_err(|err| format!("{err:#}"))?;
            if !inventory.iter().any(|detail| detail.kind == kind) {
                return Err(format!(
                    "{} is not present in the loaded official {} server jar structure data.",
                    kind.label(),
                    version.id
                ));
            }
        }
        let jar_fp = jar_fingerprint(&jar);
        let cache = ChunkDiskCache::new(&cache, DEFAULT_CHUNK_CACHE_BYTES);
        let key = structure_cache_key(&StructureCacheRequest {
            version_id: version.id,
            seed,
            dimension,
            kind: kind.id(),
            center: [center_x, center_z],
            radius,
            min_distance,
            limit,
            revision: CHUNK_CACHE_REVISION,
            jar_fingerprint: jar_fp,
        });
        let sites = if let Some(sites) = cache.load_structures(&key) {
            sites
        } else {
            let generator = data
                .generator(seed, dimension)
                .map_err(|err| format!("{err:#}"))?;
            let sites = generator
                .find_structures(kind, center_x, center_z, radius, min_distance, limit)
                .map_err(|err| format!("{err:#}"))?;
            cache.store_structures(&key, &sites);
            sites
        };
        let status = if kind.is_world_spawn() {
            "jar world spawn"
        } else {
            "jar structure start"
        };
        let rows = sites
            .into_iter()
            .map(|site| StructureRow {
                dimension,
                kind,
                x: site.x,
                y: Some(site.y),
                z: site.z,
                distance: site.distance,
                status,
            })
            .collect::<Vec<_>>();
        return Ok((dimension, rows));
    }
    if kind.is_world_spawn() {
        let mut generator =
            CubiomesGenerator::new(version, Dimension::Overworld, seed, GenFlags::NONE)
                .map_err(|err| err.to_string())?;
        let spawn = generator.spawn().map_err(|err| err.to_string())?;
        let distance =
            ((spawn.x as f64 - center_x).powi(2) + (spawn.z as f64 - center_z).powi(2)).sqrt();
        let rows = if (radius == 0.0 || distance <= radius) && distance >= min_distance && limit > 0
        {
            vec![StructureRow {
                dimension: Dimension::Overworld,
                kind,
                x: spawn.x,
                y: None,
                z: spawn.z,
                distance,
                status: "cubiomes spawn estimate (approximate)",
            }]
        } else {
            Vec::new()
        };
        return Ok((Dimension::Overworld, rows));
    }
    if kind == StructureKind::Stronghold {
        let mut generator =
            CubiomesGenerator::new(version, Dimension::Overworld, seed, GenFlags::NONE)
                .map_err(|err| err.to_string())?;
        let mut search = generator
            .start_strongholds()
            .map_err(|err| err.to_string())?;
        let mut rows = Vec::new();
        while rows.len() < limit {
            let Some(position) = search.next(&generator).map_err(|err| err.to_string())? else {
                break;
            };
            let distance = ((position.x as f64 - center_x).powi(2)
                + (position.z as f64 - center_z).powi(2))
            .sqrt();
            if (radius > 0.0 && distance > radius) || distance < min_distance {
                continue;
            }
            rows.push(StructureRow {
                dimension: Dimension::Overworld,
                kind,
                x: position.x,
                y: None,
                z: position.z,
                distance,
                status: "ring-viable",
            });
        }
        rows.sort_by(|a, b| {
            a.distance
                .partial_cmp(&b.distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        return Ok((Dimension::Overworld, rows));
    }
    let Some(config) = structure_config(version, kind).map_err(|err| err.to_string())? else {
        return Err(format!(
            "{} is not in the Cubiomes region-grid finder.",
            kind.label()
        ));
    };
    let region_size = i64::from(config.region_size.max(1));
    let center_chunk_x = (center_x / 16.0).floor() as i64;
    let center_chunk_z = (center_z / 16.0).floor() as i64;
    let radius_chunks = (radius / 16.0).ceil().max(0.0) as i64;
    let min_rx = (center_chunk_x - radius_chunks).div_euclid(region_size);
    let max_rx = (center_chunk_x + radius_chunks).div_euclid(region_size);
    let min_rz = (center_chunk_z - radius_chunks).div_euclid(region_size);
    let max_rz = (center_chunk_z + radius_chunks).div_euclid(region_size);
    let count = (max_rx - min_rx + 1) * (max_rz - min_rz + 1);
    if count > 2_500_000 {
        return Err(format!(
            "Search area covers {count} regions. Reduce the radius."
        ));
    }
    let mut generator = CubiomesGenerator::new(version, config.dimension, seed, GenFlags::NONE)
        .map_err(|err| err.to_string())?;
    let mut rows = Vec::new();
    for rz in min_rz..=max_rz {
        for rx in min_rx..=max_rx {
            let rx32 = i32::try_from(rx)
                .map_err(|_| "region x is outside the supported range".to_string())?;
            let rz32 = i32::try_from(rz)
                .map_err(|_| "region z is outside the supported range".to_string())?;
            let Some(position) =
                structure_pos(version, kind, seed, rx32, rz32).map_err(|err| err.to_string())?
            else {
                continue;
            };
            let distance = ((position.x as f64 - center_x).powi(2)
                + (position.z as f64 - center_z).powi(2))
            .sqrt();
            if (radius > 0.0 && distance > radius) || distance < min_distance {
                continue;
            }
            let x = i32::try_from(position.x)
                .map_err(|_| "structure x is outside the supported range".to_string())?;
            let z = i32::try_from(position.z)
                .map_err(|_| "structure z is outside the supported range".to_string())?;
            let viable = if kind == StructureKind::Mineshaft {
                true
            } else {
                generator
                    .structure_viable(kind, x, z)
                    .map_err(|err| err.to_string())?
            };
            if viable {
                rows.push(StructureRow {
                    dimension: config.dimension,
                    kind,
                    x: position.x,
                    y: None,
                    z: position.z,
                    distance,
                    status: "biome-viable",
                });
            }
        }
    }
    rows.sort_by(|a, b| {
        a.distance
            .partial_cmp(&b.distance)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rows.truncate(limit);
    Ok((config.dimension, rows))
}

pub(super) struct FlyKeys {
    pub(super) forward: bool,
    pub(super) back: bool,
    pub(super) left: bool,
    pub(super) right: bool,
    pub(super) up: bool,
    pub(super) down: bool,
    pub(super) boost: bool,
}

pub(super) fn ui_keys(ctx: &egui::Context) -> FlyKeys {
    ctx.input(|input| FlyKeys {
        forward: input.key_down(egui::Key::W) || input.key_down(egui::Key::ArrowUp),
        back: input.key_down(egui::Key::S) || input.key_down(egui::Key::ArrowDown),
        left: input.key_down(egui::Key::A) || input.key_down(egui::Key::ArrowLeft),
        right: input.key_down(egui::Key::D) || input.key_down(egui::Key::ArrowRight),
        up: input.key_down(egui::Key::Space),
        down: input.key_down(egui::Key::C) || input.modifiers.ctrl,
        boost: input.modifiers.shift,
    })
}

pub(super) fn csv_escape(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

pub(super) fn structure_rows_csv(rows: &[StructureRow]) -> String {
    let mut out = String::from("kind,x,z,distance,status,dimension\n");
    for row in rows {
        out.push_str(&format!(
            "{},{},{},{:.1},{},{}\n",
            csv_escape(row.kind.label()),
            row.x,
            row.z,
            row.distance,
            csv_escape(row.status),
            csv_escape(row.dimension.label())
        ));
    }
    out
}

pub(super) fn structure_rows_json(rows: &[StructureRow]) -> String {
    let entries: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "kind": row.kind.label(),
                "x": row.x,
                "z": row.z,
                "distance": row.distance,
                "status": row.status,
                "dimension": row.dimension.label(),
            })
        })
        .collect();
    serde_json::to_string_pretty(&entries).unwrap_or_else(|_| "[]".to_string())
}

pub(super) fn export_structure_rows(
    rows: &[StructureRow],
    seed: &str,
    version: &str,
    dimension: Dimension,
    format: &str,
) -> Result<PathBuf, String> {
    let dir = default_export_dir().join("structures");
    std::fs::create_dir_all(&dir).map_err(|err| format!("creating {}: {err}", dir.display()))?;
    let extension = if format.eq_ignore_ascii_case("json") {
        "json"
    } else {
        "csv"
    };
    let file_name = format!(
        "structures-{}-{}-{}.{extension}",
        sanitize_file_part(seed),
        sanitize_file_part(version),
        sanitize_file_part(dimension.label())
    );
    let path = dir.join(file_name);
    let body = if extension == "json" {
        structure_rows_json(rows)
    } else {
        structure_rows_csv(rows)
    };
    std::fs::write(&path, body).map_err(|err| format!("writing {}: {err}", path.display()))?;
    Ok(path)
}

pub(super) fn sanitize_file_part(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    if cleaned.is_empty() {
        "view".to_string()
    } else {
        cleaned
    }
}

pub(super) fn median_ms(mut samples: Vec<f32>) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_by(|a, b| a.total_cmp(b));
    let middle = samples.len() / 2;
    if samples.len() % 2 == 1 {
        samples[middle]
    } else {
        (samples[middle - 1] + samples[middle]) * 0.5
    }
}

pub(super) fn save_color_image_png(
    image: &egui::ColorImage,
    dir: &Path,
    seed: &str,
    version: &str,
) -> Result<PathBuf, String> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let file_name = format!(
        "mcseedr-view-{}-{}-{stamp}.png",
        sanitize_file_part(seed),
        sanitize_file_part(version)
    );
    let path = dir.join(file_name);
    write_color_image_png(image, &path)?;
    Ok(path)
}

pub(super) fn write_color_image_png(image: &egui::ColorImage, path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|err| format!("creating {}: {err}", dir.display()))?;
    }
    let size = image.resolution();
    let mut rgba = Vec::with_capacity(size[0] * size[1] * 4);
    for pixel in image.pixels() {
        rgba.extend_from_slice(&pixel.to_array());
    }
    let file =
        std::fs::File::create(path).map_err(|err| format!("creating {}: {err}", path.display()))?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        size[0] as u32,
        size[1] as u32,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|err| format!("writing PNG header: {err}"))?;
    writer
        .write_image_data(&rgba)
        .map_err(|err| format!("writing PNG data: {err}"))
}

pub(super) fn load_icon() -> Option<Arc<egui::IconData>> {
    let bytes = include_bytes!("../../../assets/icon/mcseedr-256.png");
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes.as_slice()))
        .read_info()
        .ok()?;
    let mut buffer = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    let data = &buffer[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2], 255])
            .collect(),
        _ => return None,
    };
    Some(Arc::new(egui::IconData {
        rgba,
        width: info.width,
        height: info.height,
    }))
}

pub(super) fn point_is_solid<F>(solid: &F, point: [f64; 3]) -> bool
where
    F: Fn(i32, i32, i32) -> Option<bool>,
{
    solid(
        point[0].floor() as i32,
        point[1].floor() as i32,
        point[2].floor() as i32,
    ) == Some(true)
}

pub(super) fn fly_move_axis_with<F>(pos: &mut [f64; 3], axis: usize, delta: f64, solid: &F)
where
    F: Fn(i32, i32, i32) -> Option<bool>,
{
    if delta.abs() < 1e-9 {
        return;
    }
    let steps = (delta.abs() / 0.2).ceil().max(1.0) as i32;
    let step = delta / steps as f64;
    for _ in 0..steps {
        let mut next = *pos;
        next[axis] += step;
        if point_is_solid(solid, next) {
            break;
        }
        *pos = next;
    }
}

pub(super) fn walk_collides_with<F>(pos: [f64; 3], solid: &F) -> bool
where
    F: Fn(i32, i32, i32) -> Option<bool>,
{
    let x0 = (pos[0] - 0.3).floor() as i32;
    let x1 = (pos[0] + 0.3).floor() as i32;
    let y0 = pos[1].floor() as i32;
    let y1 = (pos[1] + 1.8).floor() as i32;
    let z0 = (pos[2] - 0.3).floor() as i32;
    let z1 = (pos[2] + 0.3).floor() as i32;
    for y in y0..=y1 {
        for z in z0..=z1 {
            for x in x0..=x1 {
                if solid(x, y, z) == Some(true) {
                    return true;
                }
            }
        }
    }
    false
}

pub(super) fn walk_move_axis_with<F>(
    pos: &mut [f64; 3],
    vel_y: &mut f64,
    on_ground: &mut bool,
    axis: usize,
    delta: f64,
    solid: &F,
) where
    F: Fn(i32, i32, i32) -> Option<bool>,
{
    if delta.abs() < 1e-9 {
        return;
    }
    let steps = (delta.abs() / 0.1).ceil().max(1.0) as i32;
    let step = delta / steps as f64;
    for _ in 0..steps {
        let mut next = *pos;
        next[axis] += step;
        if walk_collides_with(next, solid) {
            if axis != 1 && *on_ground {
                let mut stepped = false;
                for lift in [0.3, 0.6] {
                    let mut raised = *pos;
                    raised[1] += lift;
                    if !walk_collides_with(raised, solid) {
                        let mut moved = raised;
                        moved[axis] += step;
                        if !walk_collides_with(moved, solid) {
                            *pos = moved;
                            stepped = true;
                            break;
                        }
                    }
                }
                if stepped {
                    continue;
                }
            }
            if axis == 1 {
                if step < 0.0 {
                    *on_ground = true;
                }
                *vel_y = 0.0;
            }
            break;
        }
        *pos = next;
    }
}

#[cfg(test)]
mod tests {
    use super::ui_thread_partition;

    #[test]
    fn thread_partition_uses_logical_cpus_without_oversubscription() {
        assert_eq!(ui_thread_partition(16), (8, 8));
        assert_eq!(ui_thread_partition(32), (8, 24));
        assert_eq!(ui_thread_partition(8), (7, 1));
        assert_eq!(ui_thread_partition(4), (3, 1));
        assert_eq!(ui_thread_partition(2), (1, 1));
        for logical in 2..=64 {
            let (stream, search) = ui_thread_partition(logical);
            assert_eq!(stream + search, logical);
        }
    }
}
