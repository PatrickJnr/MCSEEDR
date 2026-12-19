use super::*;

pub(super) fn apply_theme(ctx: &egui::Context, theme: Theme) {
    set_palette(theme);
    let p = active_palette();
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = p.panel;
    visuals.window_fill = p.card;
    visuals.extreme_bg_color = p.placeholder;
    visuals.faint_bg_color = p.card;
    visuals.override_text_color = Some(p.text);
    visuals.window_stroke = egui::Stroke::new(1.0, p.border);
    visuals.window_corner_radius = egui::CornerRadius::same(4);
    visuals.selection.bg_fill = p.selection;
    visuals.selection.stroke = egui::Stroke::new(1.0, p.accent);
    visuals.hyperlink_color = p.accent;
    visuals.widgets.noninteractive.bg_fill = p.panel;
    visuals.widgets.noninteractive.weak_bg_fill = p.panel;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, p.border);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, p.text);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(3);
    visuals.widgets.inactive.bg_fill = p.tab;
    visuals.widgets.inactive.weak_bg_fill = p.tab;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, p.border);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, p.text);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(3);
    visuals.widgets.hovered.bg_fill = p.hover;
    visuals.widgets.hovered.weak_bg_fill = p.hover;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, p.accent);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, p.text);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(3);
    visuals.widgets.active.bg_fill = p.accent_dim;
    visuals.widgets.active.weak_bg_fill = p.accent_dim;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, p.accent);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, p.accent);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(3);
    visuals.widgets.open.bg_fill = p.tab;
    visuals.widgets.open.weak_bg_fill = p.tab;
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0, p.accent);
    visuals.widgets.open.corner_radius = egui::CornerRadius::same(3);
    ctx.global_style_mut(|style| {
        style.visuals = visuals.clone();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size = egui::vec2(38.0, 28.0);
        style.spacing.slider_width = 128.0;
        style.spacing.combo_width = 140.0;
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.menu_margin = egui::Margin::same(6);
    });
}

pub(super) fn section_label(ui: &mut egui::Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(title.to_ascii_uppercase())
            .size(10.5)
            .strong()
            .color(c_muted()),
    );
}

pub(super) fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).size(11.5).color(c_muted())).wrap());
}

pub(super) fn primary_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    let button = if enabled {
        egui::Button::new(egui::RichText::new(text).strong().color(c_accent_text()))
            .fill(c_accent())
            .stroke(egui::Stroke::NONE)
    } else {
        egui::Button::new(egui::RichText::new(text).strong().color(c_muted()))
            .fill(c_tab())
            .stroke(egui::Stroke::NONE)
    }
    .corner_radius(egui::CornerRadius::same(3))
    .min_size(egui::vec2(0.0, 28.0));
    ui.add_enabled(enabled, button)
}

pub(super) fn secondary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(text)
            .fill(c_tab())
            .corner_radius(egui::CornerRadius::same(3))
            .min_size(egui::vec2(0.0, 28.0)),
    )
}

pub(super) fn theme_card(
    ui: &mut egui::Ui,
    theme: Theme,
    selected: bool,
    width: f32,
) -> egui::Response {
    let p = palette(theme);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 62.0), egui::Sense::click());
    let fill = if selected { p.selection } else { p.card };
    let stroke = if selected {
        egui::Stroke::new(1.5, p.accent)
    } else if response.hovered() {
        egui::Stroke::new(1.0, p.accent)
    } else {
        egui::Stroke::new(1.0, p.border)
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(3), fill);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(3),
        stroke,
        egui::StrokeKind::Inside,
    );
    let swatch = egui::Rect::from_min_size(rect.min + egui::vec2(8.0, 8.0), egui::vec2(24.0, 46.0));
    for (index, color) in p.swatches.iter().enumerate() {
        let cell = egui::Rect::from_min_size(
            swatch.min + egui::vec2(0.0, index as f32 * 11.5),
            egui::vec2(24.0, 11.5),
        );
        ui.painter()
            .rect_filled(cell, egui::CornerRadius::ZERO, *color);
    }
    ui.painter().text(
        rect.min + egui::vec2(40.0, 12.0),
        egui::Align2::LEFT_TOP,
        theme.label(),
        egui::FontId::proportional(12.5),
        p.text,
    );
    ui.painter().text(
        rect.min + egui::vec2(40.0, 31.0),
        egui::Align2::LEFT_TOP,
        theme.key(),
        egui::FontId::monospace(10.5),
        p.muted,
    );
    response.on_hover_text(theme.description())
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
            28,
        ))
        .stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.75)))
        .corner_radius(egui::CornerRadius::same(3))
        .inner_margin(egui::Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(11.0).strong().color(color));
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
        .corner_radius(egui::CornerRadius::same(3))
        .inner_margin(egui::Margin::same(10))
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

pub(super) fn draw_info_card(
    painter: &egui::Painter,
    pos: egui::Pos2,
    align: egui::Align2,
    biome: &str,
    coords: &str,
    detail: &str,
    stats: Option<&str>,
) {
    let title = painter.layout_no_wrap(
        biome.to_string(),
        egui::FontId::proportional(14.5),
        c_text(),
    );
    let coords = painter.layout_no_wrap(
        coords.to_string(),
        egui::FontId::monospace(12.5),
        c_accent(),
    );
    let detail = painter.layout_no_wrap(
        detail.to_string(),
        egui::FontId::proportional(11.5),
        c_muted(),
    );
    let stats = stats.map(|line| {
        painter.layout_no_wrap(line.to_string(), egui::FontId::monospace(11.0), c_muted())
    });
    let mut width = title.size().x.max(coords.size().x).max(detail.size().x);
    let mut height = title.size().y + coords.size().y + detail.size().y;
    if let Some(stats) = &stats {
        width = width.max(stats.size().x);
        height += stats.size().y + 2.0;
    }
    let width = width + 24.0;
    let height = height + 24.0;
    let rect = align.anchor_size(pos, egui::vec2(width.max(220.0), height));
    painter.rect_filled(rect, egui::CornerRadius::same(4), c_overlay());
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.0, c_border_soft()),
        egui::StrokeKind::Inside,
    );
    let mut y = rect.min.y + 10.0;
    let x = rect.min.x + 12.0;
    let title_height = title.size().y;
    painter.galley(egui::pos2(x, y), title, c_text());
    y += title_height + 3.0;
    let coords_height = coords.size().y;
    painter.galley(egui::pos2(x, y), coords, c_accent());
    y += coords_height + 3.0;
    let detail_height = detail.size().y;
    painter.galley(egui::pos2(x, y), detail, c_muted());
    y += detail_height + 2.0;
    if let Some(stats) = stats {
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
    let galley = painter.layout_no_wrap(text.to_string(), egui::FontId::proportional(12.5), color);
    let size = galley.size();
    let pad = egui::vec2(10.0, 6.0);
    let rect = align.anchor_size(pos, size + pad * 2.0);
    painter.rect_filled(rect, egui::CornerRadius::same(4), c_overlay_soft());
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.0, c_border_soft()),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.min + pad, galley, color);
}

pub(super) fn end_flash_state(ticks: i64) -> (f32, f32, f32) {
    let mask = (1_i64 << 48) - 1;
    let mut state = ((ticks / 600) ^ 0x0005_DEEC_E66D_i64) & mask;
    let mut next = |bits: u32| -> i64 {
        state = state.wrapping_mul(0x0005_DEEC_E66D_i64).wrapping_add(0xB) & mask;
        state >> (48 - bits)
    };
    let _ = next(24);
    let offset = (next(31) % 201) as i32;
    let max_duration = 380_i64.min(600 - offset as i64);
    let duration = 100 + (next(31) % (max_duration - 100 + 1)) as i32;
    let x_angle = (next(24) as f32 / 16_777_216.0) * 70.0 - 60.0;
    let y_angle = (next(24) as f32 / 16_777_216.0) * 360.0 - 180.0;
    let t = (ticks % 600) as i32;
    let intensity = if t >= offset && t <= offset + duration {
        (((t - offset) as f32) * std::f32::consts::PI / duration as f32).sin()
    } else {
        0.0
    };
    (intensity, x_angle, y_angle)
}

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

pub(super) fn compute_cubiomes_map(
    version: &'static VersionEntry,
    seed: Seed,
    dimension: Dimension,
    center: (i64, i64),
    relief: bool,
    slime: bool,
) -> Result<MapPayload, String> {
    let generator = CubiomesGenerator::new(version, dimension, seed, GenFlags::NONE)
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
    Ok(MapPayload {
        width: size,
        height: size,
        rgb,
        legend,
        note,
        center_world: [center.0 as f64 * 16.0 + 8.0, center.1 as f64 * 16.0 + 8.0],
        blocks_per_pixel: 4.0,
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
    std::fs::create_dir_all(dir).map_err(|err| format!("creating {}: {err}", dir.display()))?;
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
    let size = image.resolution();
    let mut rgba = Vec::with_capacity(size[0] * size[1] * 4);
    for pixel in image.pixels() {
        rgba.extend_from_slice(&pixel.to_array());
    }
    let file = std::fs::File::create(&path)
        .map_err(|err| format!("creating {}: {err}", path.display()))?;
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
        .map_err(|err| format!("writing PNG data: {err}"))?;
    Ok(path)
}

pub(super) fn load_icon() -> Option<Arc<egui::IconData>> {
    let bytes = include_bytes!("../../../assets/icon/mcseedr-256.png");
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes.as_slice()))
        .read_info()
        .ok()?;
    let mut buffer = vec![0u8; reader.output_buffer_size()];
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
