use super::*;
use egui::epaint::text::VariationCoords;
use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Rect, Response, RichText, Sense, Ui,
};
use std::ops::RangeInclusive;

pub(super) const RADIUS: u8 = 4;
pub(super) const RADIUS_SMALL: u8 = 3;
pub(super) const CONTROL: f32 = 30.0;
pub(super) const CONTROL_SMALL: f32 = 24.0;
const BOLD: &str = "bold";
const BOLD_WEIGHT: f32 = 620.0;
const TEXT_LIFT: f32 = -0.07;
const ICON_LIFT: f32 = -0.02;
const PILL_PAD: egui::Vec2 = egui::vec2(8.0, 4.0);

fn lifted(font: egui::FontData, lift: f32) -> egui::FontData {
    let tweak = egui::FontTweak {
        y_offset_factor: lift,
        ..font.tweak.clone()
    };
    font.tweak(tweak)
}

fn system_font(names: &[&str]) -> Option<Vec<u8>> {
    let folder = PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    names
        .iter()
        .find_map(|name| std::fs::read(folder.join(name)).ok())
}

pub(super) fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let family = |fonts: &egui::FontDefinitions, family: &FontFamily| {
        fonts.families.get(family).cloned().unwrap_or_default()
    };
    let mut text = family(&fonts, &FontFamily::Proportional);
    let mut bold = text.clone();
    let icons = egui_phosphor::Variant::Regular.font_data();
    let icons = lifted(icons, ICON_LIFT);
    fonts.font_data.insert("phosphor".into(), Arc::new(icons));
    let mut mono = family(&fonts, &FontFamily::Monospace);
    if let Some(bytes) = system_font(&["SegUIVar.ttf"]) {
        let heavy = egui::FontTweak {
            coords: VariationCoords::new([("wght", BOLD_WEIGHT)]),
            ..Default::default()
        };
        let heavy = egui::FontData::from_owned(bytes.clone()).tweak(heavy);
        let light = lifted(egui::FontData::from_owned(bytes), TEXT_LIFT);
        let heavy = lifted(heavy, TEXT_LIFT);
        fonts.font_data.insert("text".into(), Arc::new(light));
        fonts.font_data.insert(BOLD.into(), Arc::new(heavy));
        text.insert(0, "text".into());
        bold.insert(0, BOLD.into());
    } else if let (Some(regular), Some(heavy)) =
        (system_font(&["segoeui.ttf"]), system_font(&["seguisb.ttf"]))
    {
        let light = lifted(egui::FontData::from_owned(regular), TEXT_LIFT);
        let heavy = lifted(egui::FontData::from_owned(heavy), TEXT_LIFT);
        fonts.font_data.insert("text".into(), Arc::new(light));
        fonts.font_data.insert(BOLD.into(), Arc::new(heavy));
        text.insert(0, "text".into());
        bold.insert(0, BOLD.into());
    }
    if let Some(bytes) = system_font(&["CascadiaMono.ttf", "consola.ttf"]) {
        fonts
            .font_data
            .insert("mono".into(), Arc::new(egui::FontData::from_owned(bytes)));
        mono.insert(0, "mono".into());
    }
    fonts.families.insert(FontFamily::Proportional, text);
    fonts.families.insert(FontFamily::Monospace, mono);
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold);
    ctx.set_fonts(fonts);
}

pub(super) fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

pub(super) fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    let ([ar, ag, ab, aa], [br, bg, bb, ba]) = (a.to_array(), b.to_array());
    Color32::from_rgba_premultiplied(mix(ar, br), mix(ag, bg), mix(ab, bb), mix(aa, ba))
}

pub(super) fn with_focus_ring(response: Response, radius: u8) -> Response {
    if response.has_focus() {
        response.ctx.layer_painter(response.layer_id).rect_stroke(
            response.rect.expand(2.0),
            CornerRadius::same(radius.min(RADIUS)),
            egui::Stroke::new(1.8, c_accent()),
            egui::StrokeKind::Outside,
        );
    }
    response
}

pub(super) fn apply_theme(ctx: &egui::Context, theme: Theme) {
    set_palette(theme);
    let p = active_palette();
    let line = |color: Color32| egui::Stroke::new(1.0, color);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = p.panel;
    visuals.window_fill = p.panel;
    visuals.extreme_bg_color = p.placeholder;
    visuals.faint_bg_color = p.card;
    visuals.window_stroke = line(p.border_soft);
    visuals.window_corner_radius = CornerRadius::same(RADIUS);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS);
    visuals.window_shadow = shadow();
    visuals.popup_shadow = shadow();
    visuals.selection.bg_fill = p.selection;
    visuals.selection.stroke = line(p.accent);
    visuals.hyperlink_color = p.accent;
    visuals.warn_fg_color = p.warn;
    visuals.error_fg_color = p.error;
    visuals.weak_text_color = Some(p.muted);
    visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    let widgets = &mut visuals.widgets;
    for (state, fill, stroke, text) in [
        (&mut widgets.noninteractive, p.panel, p.border, p.text),
        (&mut widgets.inactive, p.tab, p.border, p.text),
        (&mut widgets.hovered, p.hover, p.border_soft, p.text),
        (&mut widgets.active, p.accent_dim, p.accent, p.accent),
        (&mut widgets.open, p.hover, p.border_soft, p.text),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = line(stroke);
        state.fg_stroke = line(text);
        state.corner_radius = CornerRadius::same(RADIUS_SMALL);
        state.expansion = 0.0;
    }
    ctx.global_style_mut(|style| {
        style.visuals = visuals;
        style.animation_time = 0.12;
        style.spacing.item_spacing = egui::vec2(8.0, 7.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size = egui::vec2(36.0, CONTROL_SMALL);
        style.spacing.menu_margin = egui::Margin::same(8);
        style.spacing.slider_rail_height = 4.0;
        style.spacing.tooltip_width = 320.0;
        style.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 6.0,
            floating_width: 4.0,
            floating_allocated_width: 8.0,
            ..egui::style::ScrollStyle::floating()
        };
        style.interaction.tooltip_delay = 0.35;
        style.interaction.selectable_labels = false;
        style.text_styles = [
            (egui::TextStyle::Heading, bold_font(16.0)),
            (egui::TextStyle::Body, FontId::proportional(13.0)),
            (egui::TextStyle::Button, FontId::proportional(13.0)),
            (egui::TextStyle::Small, FontId::proportional(11.5)),
            (egui::TextStyle::Monospace, FontId::monospace(12.5)),
        ]
        .into();
    });
}

fn shadow() -> egui::Shadow {
    egui::Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(96),
    }
}

pub(super) fn float_frame(margin: impl Into<egui::Margin>) -> egui::Frame {
    egui::Frame::new()
        .fill(c_overlay())
        .stroke(egui::Stroke::new(1.0, c_border()))
        .corner_radius(CornerRadius::same(RADIUS))
        .shadow(shadow())
        .inner_margin(margin)
}

pub(super) fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(bold_font(size)).color(c_text())
}

pub(super) fn section(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(bold(title, 13.0));
}

pub(super) fn note(ui: &mut Ui, text: impl Into<String>) -> Response {
    let text = RichText::new(text).size(11.5).color(c_muted());
    ui.add(egui::Label::new(text).wrap())
}

pub(super) fn problem(ui: &mut Ui, text: impl Into<String>) {
    let text = RichText::new(text).size(12.0).color(c_error());
    ui.add(egui::Label::new(text).wrap());
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Primary,
    Plain,
    Danger,
    Quiet,
}

pub(super) struct Btn<'a> {
    icon: &'a str,
    text: &'a str,
    tip: &'a str,
    tone: Tone,
    on: bool,
    enabled: bool,
    small: bool,
    width: f32,
}

pub(super) fn btn(text: &str) -> Btn<'_> {
    Btn {
        icon: "",
        text,
        tip: "",
        tone: Tone::Plain,
        on: false,
        enabled: true,
        small: false,
        width: 0.0,
    }
}

pub(super) fn icon_btn<'a>(icon: &'a str, tip: &'a str) -> Btn<'a> {
    Btn {
        icon,
        tip,
        tone: Tone::Quiet,
        ..btn("")
    }
}

impl<'a> Btn<'a> {
    pub(super) fn icon(self, icon: &'a str) -> Self {
        Self { icon, ..self }
    }

    pub(super) fn tip(self, tip: &'a str) -> Self {
        Self { tip, ..self }
    }

    pub(super) fn primary(self) -> Self {
        Self {
            tone: Tone::Primary,
            ..self
        }
    }

    pub(super) fn danger(self) -> Self {
        Self {
            tone: Tone::Danger,
            ..self
        }
    }

    pub(super) fn on(self, on: bool) -> Self {
        Self { on, ..self }
    }

    pub(super) fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }

    pub(super) fn small(self) -> Self {
        Self {
            small: true,
            ..self
        }
    }

    pub(super) fn width(self, width: f32) -> Self {
        Self { width, ..self }
    }

    pub(super) fn show(self, ui: &mut Ui) -> Response {
        let height = if self.small { CONTROL_SMALL } else { CONTROL };
        let (size, glyph) = if self.small {
            (12.0, 14.0)
        } else {
            (13.0, 17.0)
        };
        let shade = |fill: Color32, with: Color32, part: f32| {
            (mix_color(fill, with, part), c_accent_text())
        };
        let strong = |fill: Color32| {
            [
                (fill, c_accent_text()),
                shade(fill, Color32::WHITE, 0.16),
                shade(fill, Color32::BLACK, 0.14),
            ]
        };
        let chosen = (c_accent_dim(), c_accent());
        let [rest, over, press] = match self.tone {
            _ if !self.enabled => [(c_tab(), c_unsupported()); 3],
            Tone::Primary => strong(c_accent()),
            Tone::Danger => strong(c_error()),
            Tone::Plain | Tone::Quiet if self.on => [chosen; 3],
            Tone::Plain => [(c_tab(), c_text()), (c_hover(), c_text()), chosen],
            Tone::Quiet => [
                (Color32::TRANSPARENT, c_muted()),
                (c_hover(), c_text()),
                chosen,
            ],
        };
        let before = ui.style().clone();
        let visuals = ui.visuals_mut();
        visuals.disabled_alpha = 1.0;
        let widgets = &mut visuals.widgets;
        for (state, (fill, text)) in [
            (&mut widgets.noninteractive, rest),
            (&mut widgets.inactive, rest),
            (&mut widgets.hovered, over),
            (&mut widgets.active, press),
            (&mut widgets.open, over),
        ] {
            state.weak_bg_fill = fill;
            state.bg_stroke = egui::Stroke::NONE;
            state.fg_stroke = egui::Stroke::new(1.0, text);
        }
        let alone = self.text.is_empty();
        let padding = match alone {
            true => 0.0,
            false if self.width > 0.0 => 4.0,
            false => 10.0,
        };
        ui.spacing_mut().button_padding = egui::vec2(padding, 0.0);
        ui.spacing_mut().interact_size.y = height;
        let icon = RichText::new(self.icon).size(glyph);
        let text = RichText::new(self.text).size(size);
        let text = match self.tone {
            Tone::Primary | Tone::Danger => text.font(bold_font(size)),
            _ => text,
        };
        let grow = egui::Atom::grow;
        let button = match (self.icon.is_empty(), alone) {
            (true, _) => egui::Button::new((grow(), text, grow())).gap(0.0),
            (false, true) => egui::Button::new((grow(), icon, grow())).gap(0.0),
            _ if self.width > 0.0 => egui::Button::new((grow(), icon, text, grow())).gap(6.0),
            _ => egui::Button::new((icon, text)).gap(6.0),
        };
        let width = self.width.max(if alone { height } else { 0.0 });
        let button = button
            .wrap_mode(egui::TextWrapMode::Extend)
            .min_size(egui::vec2(width, height));
        let response = ui.add_enabled(self.enabled, button);
        ui.set_style(before);
        let label = if self.text.is_empty() {
            self.tip
        } else {
            self.text
        };
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, self.enabled, self.on, label)
        });
        let response = with_focus_ring(response, RADIUS_SMALL);
        if self.tip.is_empty() {
            response
        } else {
            response
                .on_hover_text(self.tip)
                .on_disabled_hover_text(self.tip)
        }
    }

    pub(super) fn clicked(self, ui: &mut Ui) -> bool {
        self.show(ui).clicked()
    }
}

pub(super) fn segments<T: Copy + PartialEq>(
    ui: &mut Ui,
    options: &[(T, &str, &str)],
    value: &mut T,
    width: Option<f32>,
) -> bool {
    let before = *value;
    egui::Frame::new()
        .fill(c_placeholder())
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let count = options.len() as f32;
                let each = width.map_or(0.0, |width| (width - 4.0 - 2.0 * (count - 1.0)) / count);
                for (option, label, tip) in options {
                    let on = *option == *value;
                    let response = Btn {
                        tone: Tone::Quiet,
                        ..btn(label).small().on(on).width(each).tip(tip)
                    }
                    .show(ui);
                    if response.clicked() {
                        *value = *option;
                    }
                }
            });
        });
    *value != before
}

pub(super) fn tabs(ui: &mut Ui, names: &[&str], current: &mut u8) {
    let options: Vec<(u8, &str, &str)> = names
        .iter()
        .enumerate()
        .map(|(index, name)| (index as u8, *name, ""))
        .collect();
    let width = ui.available_width();
    segments(ui, &options, current, Some(width));
}

pub(super) fn text_field(ui: &mut Ui, value: &mut String, width: f32, hint: &str) -> Response {
    let width = width.min(ui.available_width()).max(60.0);
    let response = ui.add_sized(
        [width, CONTROL],
        egui::TextEdit::singleline(value)
            .hint_text(RichText::new(hint).color(c_unsupported()))
            .margin(egui::Margin::symmetric(9, 6)),
    );
    with_focus_ring(response, RADIUS_SMALL)
}

pub(super) fn number_field<N: egui::emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut N,
    range: RangeInclusive<N>,
    width: f32,
) -> Response {
    let response = ui.add_sized(
        [width, CONTROL],
        egui::DragValue::new(value)
            .range(range)
            .max_decimals(0)
            .prefix(format!("{label}  ")),
    );
    with_focus_ring(response, RADIUS_SMALL)
}

pub(super) fn toggle(ui: &mut Ui, on: &mut bool, label: &str, tip: &str) -> Response {
    let size = egui::vec2(ui.available_width(), CONTROL_SMALL + 2.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, label)
    });
    let part = ui.ctx().animate_bool(response.id, *on);
    let faded = |color: Color32| {
        if ui.is_enabled() {
            color
        } else {
            color.gamma_multiply(0.45)
        }
    };
    let track = Rect::from_center_size(
        rect.right_center() - egui::vec2(17.0, 0.0),
        egui::vec2(34.0, 18.0),
    );
    let painter = ui.painter();
    let label_color = if response.hovered() {
        c_text()
    } else {
        mix_color(c_text(), c_muted(), 0.35)
    };
    painter
        .with_clip_rect(rect.with_max_x(track.left() - 6.0))
        .text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            faded(label_color),
        );
    let fill = mix_color(c_border(), c_accent(), part);
    painter.rect_filled(track, CornerRadius::same(RADIUS), faded(fill));
    let knob = Rect::from_center_size(
        egui::pos2(
            egui::lerp(track.left() + 9.0..=track.right() - 9.0, part),
            track.center().y,
        ),
        egui::vec2(12.0, 12.0),
    );
    let knob_color = mix_color(c_text(), c_accent_text(), part);
    painter.rect_filled(knob, CornerRadius::same(RADIUS_SMALL), faded(knob_color));
    let response = with_focus_ring(response, RADIUS_SMALL);
    if tip.is_empty() {
        response
    } else {
        response.on_hover_text(tip)
    }
}

pub(super) fn slider<N: egui::emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut N,
    range: RangeInclusive<N>,
    step: f64,
    show: impl Fn(f64) -> String,
) -> Response {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(mix_color(c_text(), c_muted(), 0.35)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let text = show(value.to_f64());
            ui.label(
                RichText::new(text)
                    .font(FontId::monospace(12.0))
                    .color(c_accent()),
            );
        });
    });
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = ui.available_width();
        rail_style(ui);
        let slider = egui::Slider::new(value, range)
            .show_value(false)
            .trailing_fill(true)
            .step_by(step);
        with_focus_ring(ui.add(slider), RADIUS_SMALL)
    })
    .inner
}

pub(super) fn rail_style(ui: &mut Ui) {
    let visuals = ui.visuals_mut();
    visuals.selection.bg_fill = c_accent();
    visuals.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.55 };
    let ring = egui::Stroke::new(1.5, c_accent());
    visuals.widgets.inactive.bg_fill = c_border();
    visuals.widgets.inactive.fg_stroke = ring;
    for state in [&mut visuals.widgets.hovered, &mut visuals.widgets.active] {
        state.bg_fill = c_accent();
        state.fg_stroke = ring;
    }
}

pub(super) fn select(
    ui: &mut Ui,
    id: &str,
    shown: &str,
    size: egui::Vec2,
    add_options: impl FnOnce(&mut Ui),
) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = size.y;
        ui.spacing_mut().button_padding = egui::vec2(10.0, 0.0);
        ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
        egui::ComboBox::from_id_salt(id)
            .selected_text(shown)
            .width(size.x)
            .truncate()
            .height(420.0)
            .icon(|ui, rect, visuals, _| {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    icons::CARET_DOWN,
                    FontId::proportional(12.0),
                    visuals.fg_stroke.color,
                );
            })
            .show_ui(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                add_options(ui);
            })
            .response
    })
    .inner
}

pub(super) fn progress_bar(ui: &mut Ui, part: Option<f32>, height: f32) -> Response {
    let size = egui::vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    paint_progress(ui.painter(), ui.input(|input| input.time), rect, part);
    ui.ctx().request_repaint();
    response
}

pub(super) fn paint_progress(painter: &egui::Painter, time: f64, rect: Rect, part: Option<f32>) {
    let radius = CornerRadius::same(RADIUS_SMALL.min((rect.height() * 0.5) as u8));
    painter.rect_filled(rect, radius, c_border());
    let (from, to) = match part {
        Some(part) => (0.0, part.clamp(0.0, 1.0)),
        None => {
            let head = (time * 0.9).rem_euclid(1.35) as f32;
            ((head - 0.35).max(0.0), head.min(1.0))
        }
    };
    let filled = Rect::from_x_y_ranges(
        egui::lerp(rect.x_range(), from)..=egui::lerp(rect.x_range(), to),
        rect.y_range(),
    );
    painter.rect_filled(filled, radius, c_accent());
}

#[derive(Clone, Copy)]
pub(super) enum Glyph<'a> {
    Icon(&'a str),
    Image(egui::TextureId),
    Swatch(Color32),
}

impl Glyph<'_> {
    fn paint(self, painter: &egui::Painter, at: egui::Pos2, size: f32, color: Color32) {
        let spot = Rect::from_center_size(at, egui::Vec2::splat(size));
        match self {
            Glyph::Icon(icon) => {
                let font = FontId::proportional(size);
                painter.text(at, Align2::CENTER_CENTER, icon, font, color);
            }
            Glyph::Image(image) => {
                let whole = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
                painter.image(image, spot.expand(1.0), whole, Color32::WHITE);
            }
            Glyph::Swatch(color) => {
                painter.rect_filled(spot, CornerRadius::same(RADIUS_SMALL), color);
            }
        }
    }
}

impl<'a> From<&'a str> for Glyph<'a> {
    fn from(icon: &'a str) -> Self {
        Self::Icon(icon)
    }
}

pub(super) struct Row<'a> {
    pub(super) icon: Glyph<'a>,
    pub(super) title: &'a str,
    pub(super) detail: &'a str,
    pub(super) on: bool,
}

impl Row<'_> {
    pub(super) fn show<R>(self, ui: &mut Ui, actions: impl FnOnce(&mut Ui) -> R) -> (Response, R) {
        const STEP: f32 = 16.0;
        let details: Vec<&str> = self.detail.lines().collect();
        let more = details.len().saturating_sub(1) as f32 * STEP;
        let tall = more > 0.0;
        let (mark_size, text_left) = if tall { (34.0, 52.0) } else { (18.0, 38.0) };
        let size = egui::vec2(ui.available_width(), 42.0 + more);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, self.on, self.title)
        });
        let hovered = response.contains_pointer();
        let fill = if self.on {
            c_accent_dim()
        } else if hovered {
            c_hover()
        } else {
            c_card()
        };
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, CornerRadius::same(RADIUS_SMALL), fill);
        let left = rect.left() + text_left;
        let mark = egui::pos2(rect.left() + text_left * 0.5, rect.center().y);
        let color = if self.on { c_accent() } else { c_muted() };
        self.icon.paint(&painter, mark, mark_size, color);
        let mut side = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(egui::vec2(6.0, 0.0)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        side.spacing_mut().item_spacing.x = 2.0;
        let result = actions(&mut side);
        let right = side.min_rect().left() - 6.0;
        let mut middle = match details.is_empty() {
            true => rect.center().y,
            false => rect.top() + 13.0,
        };
        let title = (self.title, bold_font(12.5), c_text());
        let details = details
            .into_iter()
            .map(|text| (text, FontId::proportional(11.5), c_muted()));
        for (text, font, color) in std::iter::once(title).chain(details) {
            let galley = elided(ui, text, font, color, (right - left).max(20.0));
            let at = egui::pos2(left, middle - galley.size().y * 0.5);
            middle += STEP;
            painter.galley(at, galley, color);
        }
        (with_focus_ring(response, RADIUS_SMALL), result)
    }
}

pub(super) fn row(ui: &mut Ui, icon: &str, title: &str, detail: &str) -> Response {
    let line = Row {
        icon: icon.into(),
        title,
        detail,
        on: false,
    };
    line.show(ui, |_| ()).0
}

pub(super) fn fold(
    ui: &mut Ui,
    icon: &str,
    title: &str,
    detail: &str,
    open_at_first: bool,
    body: impl FnOnce(&mut Ui),
) {
    let id = ui.make_persistent_id(("fold", title));
    let mut open = ui.data_mut(|data| *data.get_temp_mut_or(id, open_at_first));
    let card = egui::Frame::new().fill(c_card());
    card.corner_radius(CornerRadius::same(RADIUS_SMALL))
        .show(ui, |ui| {
            let head = Row {
                icon: icon.into(),
                title,
                detail,
                on: false,
            };
            let (response, _) = head.show(ui, |ui| {
                let caret = if open {
                    icons::CARET_DOWN
                } else {
                    icons::CARET_RIGHT
                };
                ui.label(RichText::new(caret).size(14.0).color(c_muted()));
            });
            if response.clicked() {
                open = !open;
                ui.data_mut(|data| data.insert_temp(id, open));
            }
            response
                .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, title));
            if open {
                let inside = egui::Margin {
                    left: 12,
                    right: 12,
                    top: 4,
                    bottom: 12,
                };
                egui::Frame::new().inner_margin(inside).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 8.0;
                    body(ui);
                });
            }
        });
}

pub(super) fn passage(ui: &mut Ui, text: impl Into<String>) {
    let color = mix_color(c_text(), c_muted(), 0.35);
    let text = RichText::new(text).size(12.5).color(color);
    ui.add(egui::Label::new(text).wrap());
}

pub(super) fn line(ui: &mut Ui, icon: Glyph, label: &str, side: &str, on: bool) -> Response {
    let size = egui::vec2(ui.available_width(), 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    let color = match (on, response.hovered()) {
        (true, _) => c_accent(),
        (_, true) => c_text(),
        _ => mix_color(c_text(), c_muted(), 0.35),
    };
    let painter = ui.painter();
    if on || response.hovered() {
        let fill = if on { c_accent_dim() } else { c_hover() };
        painter.rect_filled(rect, CornerRadius::same(RADIUS_SMALL), fill);
    }
    let middle = rect.left_center() + egui::vec2(17.0, 0.0);
    icon.paint(painter, middle, 16.0, color);
    let at = rect.right_center() - egui::vec2(10.0, 0.0);
    let font = FontId::monospace(11.0);
    let side = painter.text(at, Align2::RIGHT_CENTER, side, font, c_muted());
    let left = rect.left() + 34.0;
    let room = side.left() - 12.0 - left;
    let label = elided(ui, label, FontId::proportional(13.0), color, room.max(20.0));
    let at = egui::pos2(left, rect.center().y - label.size().y * 0.5);
    painter.galley(at, label, color);
    with_focus_ring(response, RADIUS_SMALL)
}

pub(super) fn menu_item(ui: &mut Ui, icon: &str, label: &str, keys: &str, on: bool) -> bool {
    line(ui, icon.into(), label, keys, on).clicked()
}

pub(super) fn elided(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

pub(super) fn empty_state(ui: &mut Ui, icon: &str, text: &str) {
    ui.add_space(26.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(icon).size(30.0).color(c_border_soft()));
        ui.add_space(2.0);
        let text = RichText::new(text).size(12.0).color(c_muted());
        ui.add(egui::Label::new(text).wrap());
    });
    ui.add_space(12.0);
}

pub(super) fn capability_color(level: CapabilityLevel) -> Color32 {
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

pub(super) fn dot(painter: &egui::Painter, at: egui::Pos2, color: Color32) {
    painter.circle_filled(at, 4.0, color);
}

pub(super) fn key_cap(ui: &mut Ui, keys: &str) {
    egui::Frame::new()
        .fill(c_tab())
        .stroke(egui::Stroke::new(1.0, c_border()))
        .corner_radius(CornerRadius::same(RADIUS_SMALL))
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(keys)
                    .font(FontId::monospace(11.0))
                    .color(c_text()),
            );
        });
}

fn pill_text(painter: &egui::Painter, text: &str, color: Color32) -> Arc<egui::Galley> {
    painter.layout_no_wrap(text.to_string(), FontId::proportional(11.5), color)
}

pub(super) fn pill_rect(
    painter: &egui::Painter,
    pos: egui::Pos2,
    align: Align2,
    text: &str,
) -> Rect {
    let size = pill_text(painter, text, c_text()).size();
    align.anchor_size(pos, size + PILL_PAD * 2.0)
}

pub(super) fn draw_pill(
    painter: &egui::Painter,
    pos: egui::Pos2,
    align: Align2,
    text: &str,
    color: Color32,
) {
    let galley = pill_text(painter, text, color);
    let rect = align.anchor_size(pos, galley.size() + PILL_PAD * 2.0);
    painter.rect_filled(rect, CornerRadius::same(RADIUS), c_overlay_soft());
    painter.galley(rect.min + PILL_PAD, galley, color);
}

pub(super) fn decode_picture(bytes: &[u8]) -> Option<egui::ColorImage> {
    const LARGEST_PICTURE: usize = 64 << 20;
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .ok()?;
    let size = reader.output_buffer_size()?;
    if size > LARGEST_PICTURE {
        return None;
    }
    let mut buffer = vec![0u8; size];
    let info = reader.next_frame(&mut buffer).ok()?;
    let size = [info.width as usize, info.height as usize];
    let data = &buffer[..info.buffer_size()];
    match info.color_type {
        png::ColorType::Rgba => Some(egui::ColorImage::from_rgba_unmultiplied(size, data)),
        png::ColorType::Rgb => Some(egui::ColorImage::from_rgb(size, data)),
        _ => None,
    }
}

pub(super) fn load_icon() -> Option<Arc<egui::IconData>> {
    let bytes = include_bytes!("../../../assets/branding/icon/mcseedr-icon-small-256.png");
    let image = decode_picture(bytes)?;
    let [width, height] = image.resolution().map(|side| side as u32);
    let pixels = image.pixels().iter();
    Some(Arc::new(egui::IconData {
        rgba: pixels
            .flat_map(|pixel| pixel.to_srgba_unmultiplied())
            .collect(),
        width,
        height,
    }))
}
