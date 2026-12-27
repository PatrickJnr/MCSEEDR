use super::*;
use std::collections::BTreeMap;

pub const VIEW_DISTANCE_MAX: i32 = 24;
const SETTINGS_REVISION: u32 = 2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiSettings {
    #[serde(default)]
    pub revision: u32,
    pub theme: Theme,
    pub view_distance: i32,
    pub lod_enabled: bool,
    pub lod_range: i32,
    pub fog_enabled: bool,
    pub animations: bool,
    pub particles: bool,
    pub chunk_animation: bool,
    #[serde(alias = "lighting_full")]
    pub smooth_lighting: bool,
    pub brightness: f32,
    pub night_vision: bool,
    pub time_of_day: f32,
    pub time_cycle: bool,
    pub weather: bool,
    pub continuous: bool,
    pub show_fps: bool,
    pub show_player_marker: bool,
    pub update_on_launch: bool,
    pub skipped_update: String,
    pub telemetry: bool,
    pub telemetry_seeds: bool,
    pub install_id: String,
    pub discord: PresenceMode,
    pub minimap: bool,
    pub markers: bool,
    pub map_style: map::MapStyle,
    pub map_sites: bool,
    pub map_places: bool,
    pub map_grid: bool,
    pub map_contours: bool,
    pub map_slime: bool,
    pub map_hidden: Vec<StructureKind>,
    pub fov: f64,
    pub camera_mode: CameraMode,
    pub visual_effects: bool,
    pub visual_effects_bloom: bool,
    pub shadows: bool,
    pub ambient_occlusion: bool,
    pub light_shafts: bool,
    pub reflections: bool,
    pub water_preset: String,
    pub water_resolved: String,
    pub snapshots: Vec<String>,
    pub water_reflections: f32,
    pub water_wave_intensity: f32,
    pub water_surface_detail: f32,
    pub water_foam: f32,
    pub picture_lines: u32,
    #[serde(rename = "sound_on")]
    pub sound: bool,
    pub sound_volume: f32,
    pub music_volume: f32,
    pub best_times: BTreeMap<String, f64>,
    pub bobbing: bool,
    pub mouse_speed: f64,
    pub mouse_flip: bool,
    pub turntable: bool,
    pub player_slim: bool,
    pub player_idle: bool,
    pub player_walk: bool,
    pub player_cape_visible: bool,
    pub player_username: String,
    pub player_skin_path: String,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            revision: SETTINGS_REVISION,
            theme: Theme::Navy,
            view_distance: 12,
            lod_enabled: true,
            lod_range: crate::stream::LOD_RANGE_DEFAULT,
            fog_enabled: true,
            animations: true,
            particles: true,
            chunk_animation: true,
            smooth_lighting: true,
            brightness: 0.5,
            night_vision: false,
            time_of_day: 0.25,
            time_cycle: false,
            weather: false,
            continuous: true,
            show_fps: false,
            show_player_marker: false,
            update_on_launch: true,
            skipped_update: String::new(),
            telemetry: false,
            telemetry_seeds: false,
            install_id: String::new(),
            discord: PresenceMode::Off,
            minimap: true,
            markers: true,
            map_style: map::MapStyle::Terrain,
            map_sites: true,
            map_places: true,
            map_grid: true,
            map_contours: false,
            map_slime: false,
            map_hidden: vec![StructureKind::Mineshaft],
            fov: 70.0,
            camera_mode: CameraMode::Orbit,
            visual_effects: true,
            visual_effects_bloom: true,
            shadows: true,
            ambient_occlusion: true,
            light_shafts: true,
            reflections: true,
            water_preset: "auto".to_string(),
            water_resolved: "cinematic".to_string(),
            snapshots: Vec::new(),
            water_reflections: 1.0,
            water_wave_intensity: 1.0,
            water_surface_detail: 1.0,
            water_foam: 1.0,
            picture_lines: 0,
            sound: false,
            sound_volume: 0.7,
            music_volume: 0.5,
            best_times: BTreeMap::new(),
            bobbing: true,
            mouse_speed: 1.0,
            mouse_flip: false,
            turntable: true,
            player_slim: false,
            player_idle: true,
            player_walk: false,
            player_cape_visible: true,
            player_username: String::new(),
            player_skin_path: String::new(),
        }
    }
}

impl UiSettings {
    pub fn read(path: &Path) -> Option<Self> {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    }

    pub fn take_choices(&mut self, from: &Self) {
        self.discord = from.discord;
        self.telemetry = from.telemetry;
        self.telemetry_seeds = from.telemetry_seeds;
        self.install_id.clone_from(&from.install_id);
        self.update_on_launch = from.update_on_launch;
        self.skipped_update.clone_from(&from.skipped_update);
    }

    pub fn load(path: &Path) -> Self {
        let mut settings = Self::read(path).unwrap_or_default();
        if settings.revision < SETTINGS_REVISION {
            let mut fresh = Self::default();
            fresh.take_choices(&settings);
            settings = Self {
                theme: settings.theme,
                time_of_day: settings.time_of_day,
                show_fps: settings.show_fps,
                player_slim: settings.player_slim,
                player_username: settings.player_username,
                player_skin_path: settings.player_skin_path,
                ..fresh
            };
        }
        settings.sanitize();
        settings
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        write_whole(path, self).map_err(|err| format!("Could not write settings: {err}"))
    }

    pub fn sanitize(&mut self) {
        self.view_distance = self.view_distance.clamp(2, VIEW_DISTANCE_MAX);
        self.lod_range = self
            .lod_range
            .clamp(crate::stream::LOD_RANGE_MIN, crate::stream::LOD_RANGE_MAX);
        self.lod_range = (self.lod_range + 128) / 256 * 256;
        self.lod_range = self
            .lod_range
            .clamp(crate::stream::LOD_RANGE_MIN, crate::stream::LOD_RANGE_MAX);
        self.brightness = self.brightness.clamp(0.0, 1.0);
        self.water_reflections = self.water_reflections.clamp(0.0, 1.0);
        self.water_wave_intensity = self.water_wave_intensity.clamp(0.0, 1.5);
        self.water_surface_detail = self.water_surface_detail.clamp(0.0, 1.5);
        self.water_foam = self.water_foam.clamp(0.0, 1.5);
        for volume in [&mut self.sound_volume, &mut self.music_volume] {
            *volume = if volume.is_finite() {
                volume.clamp(0.0, 1.0)
            } else {
                0.5
            };
        }
        self.best_times
            .retain(|_, seconds| seconds.is_finite() && *seconds > 0.0);
        if !self.time_of_day.is_finite() {
            self.time_of_day = 0.25;
        }
        self.time_of_day = self.time_of_day.clamp(0.0, 1.0);
        if !self.mouse_speed.is_finite() {
            self.mouse_speed = 1.0;
        }
        self.mouse_speed = self.mouse_speed.clamp(0.2, 3.0);
        if !self.fov.is_finite() {
            self.fov = 70.0;
        }
        self.fov = self.fov.clamp(30.0, 100.0);
    }
}

pub fn default_ui_settings_path() -> PathBuf {
    default_user_dir().join("ui-settings.json")
}
