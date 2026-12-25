use super::*;
use serde::{Deserialize, Serialize};
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Navy,
    Minecraft,
    End,
    Nether,
}

impl Theme {
    pub const ALL: [Theme; 4] = [Theme::Navy, Theme::Minecraft, Theme::End, Theme::Nether];

    pub fn label(self) -> &'static str {
        match self {
            Theme::Navy => "Navy",
            Theme::Minecraft => "Minecraft",
            Theme::End => "The End",
            Theme::Nether => "Nether",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Theme::Navy => "Dark navy panels with teal accents, the default look.",
            Theme::Minecraft => "Grass, dirt and stone tones with leaf green accents.",
            Theme::End => "Pale end stone text, purple and void accents on a dark sky.",
            Theme::Nether => "Dark crimson panels with lava orange and soul blue accents.",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Theme::Navy => "navy",
            Theme::Minecraft => "minecraft",
            Theme::End => "end",
            Theme::Nether => "nether",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: egui::Color32,
    pub panel: egui::Color32,
    pub card: egui::Color32,
    pub tab: egui::Color32,
    pub border: egui::Color32,
    pub border_soft: egui::Color32,
    pub text: egui::Color32,
    pub muted: egui::Color32,
    pub accent: egui::Color32,
    pub accent_dim: egui::Color32,
    pub accent_text: egui::Color32,
    pub hover: egui::Color32,
    pub selection: egui::Color32,
    pub warn: egui::Color32,
    pub error: egui::Color32,
    pub exact: egui::Color32,
    pub compatible: egui::Color32,
    pub approx: egui::Color32,
    pub unsupported: egui::Color32,
    pub overlay: egui::Color32,
    pub overlay_soft: egui::Color32,
    pub placeholder: egui::Color32,
    pub swatches: [egui::Color32; 4],
}

fn rgb(r: u8, g: u8, b: u8) -> egui::Color32 {
    egui::Color32::from_rgb(r, g, b)
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn palette(theme: Theme) -> Palette {
    match theme {
        Theme::Navy => Palette {
            bg: rgb(12, 15, 20),
            panel: rgb(17, 21, 29),
            card: rgb(24, 30, 41),
            tab: rgb(27, 34, 46),
            border: rgb(43, 52, 68),
            border_soft: rgb(60, 72, 92),
            text: rgb(238, 243, 250),
            muted: rgb(168, 182, 203),
            accent: rgb(76, 201, 176),
            accent_dim: rgb(24, 62, 62),
            accent_text: rgb(10, 20, 18),
            hover: rgb(36, 45, 60),
            selection: rgb(34, 82, 78),
            warn: rgb(248, 189, 92),
            error: rgb(248, 125, 125),
            exact: rgb(70, 214, 150),
            compatible: rgb(110, 168, 254),
            approx: rgb(246, 190, 85),
            unsupported: rgb(132, 142, 160),
            overlay: rgba(12, 16, 23, 232),
            overlay_soft: rgba(12, 16, 23, 215),
            placeholder: rgb(10, 13, 19),
            swatches: [
                rgb(12, 15, 20),
                rgb(24, 30, 41),
                rgb(76, 201, 176),
                rgb(238, 243, 250),
            ],
        },
        Theme::Minecraft => Palette {
            bg: rgb(20, 24, 17),
            panel: rgb(29, 35, 24),
            card: rgb(41, 49, 33),
            tab: rgb(49, 59, 39),
            border: rgb(76, 92, 56),
            border_soft: rgb(101, 121, 76),
            text: rgb(244, 241, 225),
            muted: rgb(190, 194, 163),
            accent: rgb(124, 196, 84),
            accent_dim: rgb(50, 88, 40),
            accent_text: rgb(12, 25, 8),
            hover: rgb(64, 79, 49),
            selection: rgb(63, 103, 46),
            warn: rgb(244, 196, 92),
            error: rgb(244, 116, 104),
            exact: rgb(134, 210, 94),
            compatible: rgb(120, 170, 230),
            approx: rgb(238, 190, 88),
            unsupported: rgb(150, 150, 132),
            overlay: rgba(20, 25, 16, 232),
            overlay_soft: rgba(20, 25, 16, 215),
            placeholder: rgb(17, 21, 14),
            swatches: [
                rgb(20, 24, 17),
                rgb(41, 49, 33),
                rgb(124, 196, 84),
                rgb(132, 96, 64),
            ],
        },
        Theme::End => Palette {
            bg: rgb(13, 10, 23),
            panel: rgb(20, 15, 34),
            card: rgb(30, 23, 49),
            tab: rgb(39, 30, 62),
            border: rgb(75, 59, 110),
            border_soft: rgb(108, 86, 148),
            text: rgb(244, 237, 215),
            muted: rgb(184, 172, 202),
            accent: rgb(206, 180, 255),
            accent_dim: rgb(62, 44, 94),
            accent_text: rgb(18, 10, 30),
            hover: rgb(51, 40, 78),
            selection: rgb(74, 52, 116),
            warn: rgb(246, 214, 138),
            error: rgb(255, 130, 166),
            exact: rgb(172, 218, 186),
            compatible: rgb(170, 150, 255),
            approx: rgb(240, 210, 140),
            unsupported: rgb(142, 132, 162),
            overlay: rgba(13, 10, 23, 232),
            overlay_soft: rgba(13, 10, 23, 215),
            placeholder: rgb(10, 8, 18),
            swatches: [
                rgb(13, 10, 23),
                rgb(30, 23, 49),
                rgb(206, 180, 255),
                rgb(244, 237, 215),
            ],
        },
        Theme::Nether => Palette {
            bg: rgb(22, 10, 12),
            panel: rgb(32, 14, 18),
            card: rgb(46, 20, 25),
            tab: rgb(56, 24, 30),
            border: rgb(92, 42, 46),
            border_soft: rgb(126, 63, 62),
            text: rgb(250, 238, 224),
            muted: rgb(207, 170, 158),
            accent: rgb(255, 138, 54),
            accent_dim: rgb(104, 44, 22),
            accent_text: rgb(28, 9, 2),
            hover: rgb(76, 34, 34),
            selection: rgb(112, 48, 30),
            warn: rgb(255, 196, 96),
            error: rgb(255, 110, 120),
            exact: rgb(126, 210, 146),
            compatible: rgb(104, 176, 255),
            approx: rgb(255, 178, 84),
            unsupported: rgb(154, 134, 132),
            overlay: rgba(22, 10, 12, 232),
            overlay_soft: rgba(22, 10, 12, 215),
            placeholder: rgb(17, 8, 10),
            swatches: [
                rgb(22, 10, 12),
                rgb(46, 20, 25),
                rgb(255, 138, 54),
                rgb(104, 176, 255),
            ],
        },
    }
}

thread_local! {
    static CURRENT: Cell<Palette> = Cell::new(palette(Theme::Navy));
}

pub fn set_palette(theme: Theme) {
    CURRENT.with(|current| current.set(palette(theme)));
}

pub fn active_palette() -> Palette {
    CURRENT.with(|current| current.get())
}

pub fn c_bg() -> egui::Color32 {
    active_palette().bg
}

pub fn c_panel() -> egui::Color32 {
    active_palette().panel
}

pub fn c_card() -> egui::Color32 {
    active_palette().card
}

pub fn c_tab() -> egui::Color32 {
    active_palette().tab
}

pub fn c_border() -> egui::Color32 {
    active_palette().border
}

pub fn c_border_soft() -> egui::Color32 {
    active_palette().border_soft
}

pub fn c_text() -> egui::Color32 {
    active_palette().text
}

pub fn c_muted() -> egui::Color32 {
    active_palette().muted
}

pub fn c_accent() -> egui::Color32 {
    active_palette().accent
}

pub fn c_accent_dim() -> egui::Color32 {
    active_palette().accent_dim
}

pub fn c_accent_text() -> egui::Color32 {
    active_palette().accent_text
}

pub fn c_hover() -> egui::Color32 {
    active_palette().hover
}

pub fn c_warn() -> egui::Color32 {
    active_palette().warn
}

pub fn c_error() -> egui::Color32 {
    active_palette().error
}

pub fn c_exact() -> egui::Color32 {
    active_palette().exact
}

pub fn c_compatible() -> egui::Color32 {
    active_palette().compatible
}

pub fn c_approx() -> egui::Color32 {
    active_palette().approx
}

pub fn c_unsupported() -> egui::Color32 {
    active_palette().unsupported
}

pub fn c_overlay() -> egui::Color32 {
    active_palette().overlay
}

pub fn c_overlay_soft() -> egui::Color32 {
    active_palette().overlay_soft
}

pub fn c_placeholder() -> egui::Color32 {
    active_palette().placeholder
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiSettings {
    pub theme: Theme,
    pub view_distance: i32,
    pub lod_enabled: bool,
    pub lod_range: i32,
    pub fog_enabled: bool,
    pub animations: bool,
    pub chunk_animation: bool,
    pub lighting_full: bool,
    pub time_of_day: f32,
    pub time_cycle: bool,
    pub weather: bool,
    pub continuous: bool,
    pub show_fps: bool,
    pub show_player_marker: bool,
    pub fov: f64,
    pub iso_enabled: bool,
    pub visual_effects: bool,
    pub visual_effects_bloom: bool,
    pub shadows: bool,
    pub ambient_occlusion: bool,
    pub reflections: bool,
    pub water_preset: String,
    pub water_resolved: String,
    pub water_reflection_steps: f32,
    pub water_reflection_rays: f32,
    pub water_refraction_taps: f32,
    pub water_wave_layers: f32,
    pub water_wave_intensity: f32,
    pub water_surface_detail: f32,
    pub water_foam: f32,
    pub water_underwater: f32,
    pub water_distance: f32,
    pub water_roughness: f32,
    pub raymarch: bool,
    pub ray_query: bool,
    pub player_slim: bool,
    pub player_turntable: bool,
    pub player_idle: bool,
    pub player_walk: bool,
    pub player_cape_visible: bool,
    pub player_username: String,
    pub player_skin_path: String,
    pub player_yaw: f64,
    pub player_pitch: f64,
    pub player_distance: f64,
    pub player_target: [f64; 3],
    pub player_yaw_angle: f64,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            theme: Theme::Navy,
            view_distance: 8,
            lod_enabled: true,
            lod_range: crate::stream::LOD_RANGE_DEFAULT,
            fog_enabled: true,
            animations: true,
            chunk_animation: true,
            lighting_full: true,
            time_of_day: 0.25,
            time_cycle: false,
            weather: true,
            continuous: true,
            show_fps: true,
            show_player_marker: false,
            fov: 62.0,
            iso_enabled: false,
            visual_effects: true,
            visual_effects_bloom: true,
            shadows: true,
            ambient_occlusion: true,
            reflections: true,
            water_preset: "auto".to_string(),
            water_resolved: "cinematic".to_string(),
            water_reflection_steps: 64.0,
            water_reflection_rays: 3.0,
            water_refraction_taps: 4.0,
            water_wave_layers: 8.0,
            water_wave_intensity: 1.0,
            water_surface_detail: 1.0,
            water_foam: 1.0,
            water_underwater: 1.0,
            water_distance: 1.0,
            water_roughness: 0.05,
            raymarch: false,
            ray_query: true,
            player_slim: false,
            player_turntable: false,
            player_idle: true,
            player_walk: false,
            player_cape_visible: true,
            player_username: String::new(),
            player_skin_path: String::new(),
            player_yaw: 160.0,
            player_pitch: 10.0,
            player_distance: 7.2,
            player_target: [0.0, 1.0, 0.0],
            player_yaw_angle: 0.0,
        }
    }
}

impl UiSettings {
    pub fn load(path: &Path) -> Self {
        let mut settings = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<UiSettings>(&text).ok())
            .unwrap_or_default();
        settings.sanitize();
        settings
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("Could not create settings folder: {err}"))?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|err| format!("Could not encode settings: {err}"))?;
        std::fs::write(path, text).map_err(|err| format!("Could not write settings: {err}"))
    }

    pub fn sanitize(&mut self) {
        self.view_distance = self.view_distance.clamp(2, 8);
        self.lod_range = self
            .lod_range
            .clamp(crate::stream::LOD_RANGE_MIN, crate::stream::LOD_RANGE_MAX);
        self.lod_range = (self.lod_range + 128) / 256 * 256;
        self.lod_range = self
            .lod_range
            .clamp(crate::stream::LOD_RANGE_MIN, crate::stream::LOD_RANGE_MAX);
        self.water_reflection_steps = self.water_reflection_steps.clamp(6.0, 96.0);
        self.water_reflection_rays = self.water_reflection_rays.clamp(1.0, 4.0);
        self.water_refraction_taps = self.water_refraction_taps.clamp(1.0, 4.0);
        self.water_wave_layers = self.water_wave_layers.clamp(4.0, 8.0);
        self.water_wave_intensity = self.water_wave_intensity.clamp(0.0, 1.5);
        self.water_surface_detail = self.water_surface_detail.clamp(0.0, 1.5);
        self.water_foam = self.water_foam.clamp(0.0, 1.5);
        self.water_underwater = self.water_underwater.clamp(0.0, 1.0);
        self.water_distance = self.water_distance.clamp(0.25, 1.0);
        self.water_roughness = self.water_roughness.clamp(0.02, 0.35);
        if !self.time_of_day.is_finite() {
            self.time_of_day = 0.25;
        }
        self.time_of_day = self.time_of_day.clamp(0.0, 1.0);
        if !self.fov.is_finite() {
            self.fov = 62.0;
        }
        self.fov = self.fov.clamp(30.0, 100.0);
        if !self.player_yaw.is_finite() {
            self.player_yaw = 160.0;
        }
        self.player_yaw = self.player_yaw.rem_euclid(360.0);
        if !self.player_pitch.is_finite() {
            self.player_pitch = 10.0;
        }
        self.player_pitch = self.player_pitch.clamp(-89.0, 89.0);
        if !self.player_distance.is_finite() {
            self.player_distance = 7.2;
        }
        self.player_distance = self.player_distance.clamp(1.2, 20.0);
        if self.player_target.iter().any(|value| !value.is_finite()) {
            self.player_target = [0.0, 1.0, 0.0];
        }
        for value in &mut self.player_target {
            *value = value.clamp(-4.0, 4.0);
        }
        if !self.player_yaw_angle.is_finite() {
            self.player_yaw_angle = 0.0;
        }
        self.player_yaw_angle = self.player_yaw_angle.rem_euclid(360.0);
    }
}

pub fn default_ui_settings_path() -> PathBuf {
    saved_seeds::default_user_dir().join("ui-settings.json")
}
