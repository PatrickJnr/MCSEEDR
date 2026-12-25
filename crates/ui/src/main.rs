#![cfg_attr(not(test), windows_subsystem = "windows")]

mod camera;
mod engine;
mod famous;
mod gallery;
mod helpers;
mod navigation;
mod panels_display;
mod panels_world;
mod photo_export;
mod player;
mod pool;
mod saved_seeds;
mod saved_spots;
mod stream;
#[cfg(test)]
mod tests;
mod theme;
mod tour;
mod view;
mod viewport;
use camera::{CameraMode, FARTHEST, Keys, Pose, Rig, SPEED_RANGE};
use engine::*;
use helpers::*;
use saved_spots::*;
use theme::*;

use chunker_data::McVersion;
use eframe::egui;
use eframe::egui_wgpu;
use mcseedr_core::cache as cache_data;
use mcseedr_core::version::ALL_ASPECTS;
use mcseedr_core::{
    Aspect, CapabilityLevel, ChunkPos, Dimension, Edition, Seed, StructureKind, VersionEntry,
    VoxelFluid, default_cache_dir, find, for_edition, is_bedrock_slime_chunk, is_slime_chunk,
    jar_version_ids,
};
use mcseedr_cubiomes::{
    CubiomesGenerator, GenFlags, GridPos, SeedSearchEvent, SeedSearchHandle, SeedSearchRequest,
    SeedSearchRow, biome_color, biome_name, is_structure_supported, shaded_relief_color,
    start_seed_search, structure_config, structure_pos, supported_structures,
};
use mcseedr_export::{
    ExportConfig, ExportProgress, ExportSummary, JarDownloadProgress, JarDownloadSummary,
    UpdateInfo, auto_scale, check_for_updates, default_export_dir, default_jars_dir,
    download_all_java_jars, download_version_jars, export, jar_file_ready,
    structure_rows_for_saved_seed, structure_rows_json as batch_structure_rows_json,
    update_result_text,
};
use mcseedr_java::{
    BiomeEntry, BlockTextures, CHUNK_CACHE_REVISION, ChunkDiskCache, DEFAULT_CHUNK_CACHE_BYTES,
    EnvironmentColors, Java263Data, StructureCacheRequest, jar_fingerprint, structure_cache_key,
};
use mcseedr_renderer::{FrameGlobals, WaterQuality};
use saved_seeds::{SavedSeed, SavedSeeds, default_saved_seeds_path, export_slug};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use stream::{HoverHit, LOD_RANGE_MAX, StreamStatus, StreamView, Streamer, WorldSpec};
use viewport::{Lens, SharedStats, ViewportCallback};

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum PanelKind {
    World,
    Player,
    Gallery,
    Biomes,
    Structures,
    Find,
    Compare,
    SeedHunt,
    Pins,
    Nearby,
    Display,
    GoTo,
    Export,
    Cache,
    Help,
}

const PANELS: [(PanelKind, &str); 15] = [
    (PanelKind::World, "World"),
    (PanelKind::Player, "Player"),
    (PanelKind::Gallery, "Gallery"),
    (PanelKind::Biomes, "Biomes"),
    (PanelKind::Structures, "Structures"),
    (PanelKind::Find, "Find"),
    (PanelKind::Compare, "Compare"),
    (PanelKind::SeedHunt, "Hunt"),
    (PanelKind::Pins, "Spots"),
    (PanelKind::Nearby, "Nearby"),
    (PanelKind::Display, "Display"),
    (PanelKind::GoTo, "Go to"),
    (PanelKind::Export, "Export"),
    (PanelKind::Cache, "Cached data"),
    (PanelKind::Help, "Help"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ViewMode {
    Surface,
    Underground,
}

#[derive(Clone, Serialize, Deserialize)]
struct Pin {
    name: String,
    seed: String,
    version: String,
    dimension: Dimension,
    x: f64,
    y: f64,
    z: f64,
    yaw: f64,
    pitch: f64,
    distance: f64,
    fov: f64,
    time_of_day: f32,
    underground: bool,
    #[serde(default)]
    camera_mode: CameraMode,
}

type NearbyResult = Result<(String, Vec<StructureRow>, usize), String>;

const PHOTO_SIZES: [(u32, u32); 4] = [(1920, 1080), (2560, 1440), (3840, 2160), (7680, 4320)];

struct PhotoExport {
    spot: Pin,
    target_w: u32,
    target_h: u32,
    internal_w: u32,
    internal_h: u32,
    phase: u8,
    phase_start: Instant,
    previous_size: [f32; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortMode {
    Nearest,
    Farthest,
    X,
    Z,
}

impl SortMode {
    fn label(self) -> &'static str {
        match self {
            SortMode::Nearest => "Nearest",
            SortMode::Farthest => "Farthest",
            SortMode::X => "X",
            SortMode::Z => "Z",
        }
    }

    fn compare(self, a: &StructureRow, b: &StructureRow) -> std::cmp::Ordering {
        match self {
            SortMode::Nearest => a
                .distance
                .partial_cmp(&b.distance)
                .unwrap_or(std::cmp::Ordering::Equal),
            SortMode::Farthest => b
                .distance
                .partial_cmp(&a.distance)
                .unwrap_or(std::cmp::Ordering::Equal),
            SortMode::X => a.x.cmp(&b.x).then(a.z.cmp(&b.z)),
            SortMode::Z => a.z.cmp(&b.z).then(a.x.cmp(&b.x)),
        }
    }
}

#[derive(Clone)]
struct StructureRow {
    dimension: Dimension,
    kind: StructureKind,
    x: i64,
    y: Option<i64>,
    z: i64,
    distance: f64,
    status: &'static str,
}

const GOTO_HISTORY_LIMIT: usize = 10;

#[derive(Clone, Debug, PartialEq)]
struct GotoHistoryEntry {
    dimension: Dimension,
    x: f64,
    y: f64,
    z: f64,
}

fn record_goto(history: &mut Vec<GotoHistoryEntry>, entry: GotoHistoryEntry) {
    history.retain(|existing| {
        existing.dimension != entry.dimension
            || (existing.x - entry.x).abs() > 0.01
            || (existing.y - entry.y).abs() > 0.01
            || (existing.z - entry.z).abs() > 0.01
    });
    history.insert(0, entry);
    history.truncate(GOTO_HISTORY_LIMIT);
}

struct MapKey {
    edition: Edition,
    version: String,
    seed: Option<u64>,
    dimension: Dimension,
    center: (i64, i64),
    terrain_version: u64,
    relief: bool,
    slime: bool,
    contours: bool,
    markers: bool,
}

impl PartialEq for MapKey {
    fn eq(&self, other: &Self) -> bool {
        self.edition == other.edition
            && self.version == other.version
            && self.seed == other.seed
            && self.dimension == other.dimension
            && self.center == other.center
            && self.terrain_version == other.terrain_version
            && self.relief == other.relief
            && self.slime == other.slime
            && self.contours == other.contours
            && self.markers == other.markers
    }
}

struct MapPayload {
    width: usize,
    height: usize,
    rgb: Vec<u8>,
    legend: Vec<(String, [u8; 3], usize)>,
    note: String,
    center_world: [f64; 2],
    blocks_per_pixel: f64,
    markers: Vec<(f64, f64, &'static str)>,
}

struct MapState {
    requested: Option<MapKey>,
    rx: Option<mpsc::Receiver<(MapKey, Result<MapPayload, String>)>>,
    texture: Option<egui::TextureHandle>,
    texture_size: [usize; 2],
    legend: Vec<(String, [u8; 3], usize)>,
    note: String,
    error: Option<String>,
    loading: bool,
    center_world: [f64; 2],
    blocks_per_pixel: f64,
    markers: Vec<(f64, f64, &'static str)>,
}

impl MapState {
    fn new() -> Self {
        Self {
            requested: None,
            rx: None,
            texture: None,
            texture_size: [1, 1],
            legend: Vec::new(),
            note: String::new(),
            error: None,
            loading: false,
            center_world: [0.0, 0.0],
            blocks_per_pixel: 1.0,
            markers: Vec::new(),
        }
    }
}

type SpawnResult = Result<(i32, i32, i32), String>;

struct SearchDone {
    id: u64,
    find_mode: bool,
    result: Result<(Dimension, Vec<StructureRow>), String>,
    elapsed_ms: f32,
}

struct CompareDone {
    result_a: Result<(Dimension, Vec<StructureRow>), String>,
    result_b: Result<(Dimension, Vec<StructureRow>), String>,
    elapsed_ms: f32,
}

#[derive(Clone)]
struct HuntResult {
    id: u64,
    seed: String,
    version_id: &'static str,
    version_label: &'static str,
    kind: StructureKind,
    radius: f64,
    rows: Vec<StructureRow>,
    elapsed_ms: f32,
}

struct HuntDone {
    id: u64,
    seed: String,
    version: &'static VersionEntry,
    kind: StructureKind,
    radius: f64,
    result: Result<Vec<StructureRow>, String>,
    elapsed_ms: f32,
}

enum ExportMessage {
    Progress(ExportProgress),
    Done(Result<ExportSummary, String>),
}

enum JarsMessage {
    Progress(JarDownloadProgress),
    Done(Result<JarDownloadSummary, String>),
}

type StructureInventoryResult = (Vec<StructureKind>, Option<String>);
type StructureInventoryMessage = (String, StructureInventoryResult);

struct McseedrApp {
    tour: Option<tour::Tour>,
    about_open: bool,
    shortcuts_open: bool,
    saved_seeds: SavedSeeds,
    saved_seed_edit: Option<(usize, String)>,
    saved_seeds_message: String,
    saved_seeds_io_path: String,
    saved_export_out: String,
    saved_export_rx: Option<mpsc::Receiver<SavedExportEvent>>,
    saved_export_running: bool,
    saved_export_message: String,
    recent_seeds: Vec<String>,
    copy_message: String,
    screenshot_rx: Option<mpsc::Receiver<String>>,
    screenshot_busy: bool,
    screenshot_message: Option<String>,
    structure_export_message: Option<String>,
    structure_inventory_cache: HashMap<String, StructureInventoryResult>,
    structure_inventory_pending: HashSet<String>,
    structure_inventory_rx: Vec<mpsc::Receiver<StructureInventoryMessage>>,
    update_on_launch: bool,
    update_checking: bool,
    update_silent: bool,
    update_rx: Option<mpsc::Receiver<Result<UpdateInfo, String>>>,
    update_result: Option<String>,
    update_available: bool,
    update_url: String,
    jars_rx: Option<mpsc::Receiver<JarsMessage>>,
    jars_downloading: bool,
    jars_message: String,
    jars_progress: f32,
    jars_summary: Option<String>,
    search_rx: Option<mpsc::Receiver<SearchDone>>,
    search_loading: bool,
    spawn_rx: Option<mpsc::Receiver<SpawnResult>>,
    spawn_error: Option<String>,
    assets_rx: Option<mpsc::Receiver<VersionAssets>>,
    pending_load: bool,
    search_next_id: u64,
    search_active_id: u64,
    search_last_ms: f32,
    edition: Edition,
    version_key: String,
    seed_text: String,
    dimension: Dimension,
    panel: PanelKind,
    panel_open: bool,
    streamer: Streamer,
    stream_status: StreamStatus,
    world_active: bool,
    load_error: Option<String>,
    downloading: bool,
    download_rx: Option<mpsc::Receiver<DownloadMessage>>,
    download_message: Option<String>,
    pending_auto_y: bool,
    textures: Option<Arc<BlockTextures>>,
    textures_version: Option<String>,
    textures_failed: bool,
    map: MapState,
    gallery: gallery::GalleryState,
    player_skin: Option<mcseedr_renderer::PlayerSkin>,
    player_skin_default: bool,
    player_profile_cape: Option<mcseedr_renderer::PlayerCape>,
    player_loaded_cape: Option<mcseedr_renderer::PlayerCape>,
    player_cape_visible: bool,
    player_walk: bool,
    player_skin_name: String,
    player_skin_path: String,
    player_slim: bool,
    player_turntable: bool,
    player_idle: bool,
    player_username: String,
    player_message: String,
    player_message_error: bool,
    player_export_message: String,
    player_dirty: bool,
    player_texture: Option<egui::TextureHandle>,
    player_preview_size: [usize; 2],
    player_time: f32,
    player_last_render: f32,
    player_yaw: f64,
    player_pitch: f64,
    player_distance: f64,
    player_goal_yaw: f64,
    player_goal_pitch: f64,
    player_goal_distance: f64,
    player_target: [f64; 3],
    player_goal_target: [f64; 3],
    player_yaw_angle: f64,
    player_lookup_rx: Option<mpsc::Receiver<player::PlayerLookupResult>>,
    player_lookup_busy: bool,
    player_browse_open: bool,
    player_browse_mode: player::PlayerFileMode,
    player_browse_dir: PathBuf,
    player_browse_path: String,
    map_relief: bool,
    map_slime: bool,
    map_contours: bool,
    map_markers: bool,
    visual_effects: bool,
    visual_effects_bloom: bool,
    shadows: bool,
    ambient_occlusion: bool,
    light_shafts: bool,
    reflections: bool,
    water_preset: String,
    water_resolved: WaterQuality,
    water_reflections: f32,
    water_wave_intensity: f32,
    water_surface_detail: f32,
    water_foam: f32,
    water_auto_samples: VecDeque<f32>,
    water_auto_skip: u32,
    rig: Rig,
    grab: Option<view::Grab>,
    zoom_anchor: Option<view::Grab>,
    mouse_look: bool,
    mouse_held: bool,
    release_mouse: bool,
    view_height: f32,
    biomes: Vec<view::BiomeShare>,
    rain: f32,
    scene_clock: Option<f64>,
    view_mode: ViewMode,
    view_distance: i32,
    lod_enabled: bool,
    lod_range: i32,
    fog_enabled: bool,
    animations: bool,
    chunk_animation: bool,
    smooth_lighting: bool,
    time_of_day: f32,
    time_cycle: bool,
    day_counter: u32,
    weather: bool,
    environment: EnvironmentColors,
    continuous: bool,
    show_fps: bool,
    theme: Theme,
    settings_message: String,
    y_slider: i32,
    applied_cut: Option<i32>,
    gpu_stats: SharedStats,
    pins: Vec<Pin>,
    pin_name: String,
    pin_rename_index: Option<usize>,
    pin_rename_text: String,
    pin_message: String,
    nearby_biome: String,
    nearby_rows: Vec<StructureRow>,
    nearby_note: String,
    nearby_loading: bool,
    nearby_rx: Option<mpsc::Receiver<NearbyResult>>,
    export_spot_index: usize,
    export_res_index: usize,
    export_photo_message: String,
    export_clean: bool,
    photo: Option<PhotoExport>,
    photo_rx: Option<mpsc::Receiver<Result<String, String>>>,
    hover: Option<HoverHit>,
    struct_kind: StructureKind,
    struct_radius: f64,
    struct_min_distance: f64,
    struct_limit: usize,
    struct_sort: SortMode,
    struct_results: Vec<StructureRow>,
    struct_note: String,
    struct_error: Option<String>,
    find_kind: StructureKind,
    find_radius: f64,
    find_min_distance: f64,
    find_limit: usize,
    find_sort: SortMode,
    find_results: Vec<StructureRow>,
    find_note: String,
    find_error: Option<String>,
    seed_search_handle: Option<SeedSearchHandle>,
    seed_search_running: bool,
    seed_search_start: String,
    seed_search_count: u64,
    seed_search_ordered: bool,
    seed_search_progress: (u64, u64),
    seed_search_rows: Vec<SeedSearchRow>,
    seed_search_note: String,
    seed_search_error: Option<String>,
    compare_seed_a: String,
    compare_seed_b: String,
    compare_kind: StructureKind,
    compare_radius: f64,
    compare_limit: usize,
    compare_a: Option<Result<Vec<StructureRow>, String>>,
    compare_b: Option<Result<Vec<StructureRow>, String>>,
    compare_note: String,
    compare_loading: bool,
    compare_rx: Option<mpsc::Receiver<CompareDone>>,
    hunt_kind: StructureKind,
    hunt_seed: String,
    hunt_radius: f64,
    hunt_running: bool,
    hunt_rx: Option<mpsc::Receiver<HuntDone>>,
    hunt_history: Vec<HuntResult>,
    hunt_note: String,
    hunt_error: Option<String>,
    hunt_next_id: u64,
    famous_active: Option<(usize, usize)>,
    goto_x: f64,
    goto_y: f64,
    goto_z: f64,
    goto_cx: i64,
    goto_cz: i64,
    goto_history: Vec<GotoHistoryEntry>,
    camera_bookmarks: Vec<GotoHistoryEntry>,
    bookmark_index: usize,
    show_player_marker: bool,
    export_seed: String,
    export_version: String,
    export_dimension: Dimension,
    export_chunksize: u32,
    export_pos: String,
    export_out: String,
    export_rx: Option<mpsc::Receiver<ExportMessage>>,
    export_running: bool,
    export_progress: f32,
    export_stage: String,
    export_message: String,
    export_result: Option<Result<ExportSummary, String>>,
    export_started: Option<Instant>,
    last_frame: Option<Instant>,
    frame_times: VecDeque<f32>,
    fps: f32,
    frame_ms: f32,
    started: bool,
    cache_report: Option<Vec<cache_data::CacheEntry>>,
    cache_confirm: bool,
    cache_clear_category: Option<&'static str>,
    cache_message: String,
}

fn server_jar_candidates(version_id: &str) -> Vec<PathBuf> {
    let ids = jar_version_ids(version_id);
    let mut paths = Vec::new();
    for id in &ids {
        paths.push(
            default_cache_dir()
                .join(id)
                .join(format!("server-{id}.jar")),
        );
    }
    for id in &ids {
        paths.push(default_jars_dir().join(id).join(format!("server-{id}.jar")));
    }
    paths
}

fn server_jar_ready(version_id: &str) -> Option<PathBuf> {
    server_jar_candidates(version_id)
        .into_iter()
        .find(|path| jar_file_ready(path))
}

fn client_jar_candidates(version_id: &str) -> Vec<PathBuf> {
    jar_version_ids(version_id)
        .into_iter()
        .map(|id| {
            default_jars_dir()
                .join(&id)
                .join(format!("client-{id}.jar"))
        })
        .collect()
}

fn client_jar_ready(version_id: &str) -> Option<PathBuf> {
    client_jar_candidates(version_id)
        .into_iter()
        .find(|path| jar_file_ready(path))
}

fn missing_jar_message(version_id: &str, path: &Path) -> String {
    if path.exists() {
        format!(
            "The server jar for Java {version_id} at {} is broken or incomplete. Delete it and press Load to download it again, or open World and press Download official jars.",
            path.display()
        )
    } else {
        format!(
            "No server jar for Java {version_id} yet. Press Load to download it from Mojang, or open World and press Download official jars. It is stored under {} or {}.",
            default_cache_dir().display(),
            default_jars_dir().display()
        )
    }
}

impl McseedrApp {
    fn new(ctx: &egui::Context, prefs: UiSettings) -> Self {
        let repaint = ctx.clone();
        let water_resolved = WaterQuality::from_label(&prefs.water_preset)
            .or_else(|| WaterQuality::from_label(&prefs.water_resolved))
            .unwrap_or(WaterQuality::Cinematic);
        let mut rig = Rig::new(prefs.fov);
        rig.set_mode(prefs.camera_mode, None);
        let mut app = Self {
            tour: tour::Tour::from_env(),
            about_open: false,
            shortcuts_open: false,
            saved_seeds: SavedSeeds::load(&default_saved_seeds_path()),
            saved_seed_edit: None,
            saved_seeds_message: String::new(),
            saved_seeds_io_path: default_export_dir()
                .join("saved-seeds.json")
                .display()
                .to_string(),
            saved_export_out: default_export_dir()
                .join("saved-seeds-export")
                .display()
                .to_string(),
            saved_export_rx: None,
            saved_export_running: false,
            saved_export_message: String::new(),
            recent_seeds: Vec::new(),
            copy_message: String::new(),
            screenshot_rx: None,
            screenshot_busy: false,
            screenshot_message: None,
            structure_export_message: None,
            structure_inventory_cache: HashMap::new(),
            structure_inventory_pending: HashSet::new(),
            structure_inventory_rx: Vec::new(),
            update_on_launch: true,
            update_checking: false,
            update_silent: false,
            update_rx: None,
            update_result: None,
            update_available: false,
            update_url: "https://github.com/PatrickJnr/MCSEEDR".to_string(),
            jars_rx: None,
            jars_downloading: false,
            jars_message: String::new(),
            jars_progress: 0.0,
            jars_summary: None,
            search_rx: None,
            search_loading: false,
            spawn_rx: None,
            spawn_error: None,
            assets_rx: None,
            pending_load: false,
            search_next_id: 1,
            search_active_id: 0,
            search_last_ms: 0.0,
            edition: Edition::Java,
            version_key: "26.3".to_string(),
            seed_text: "dasboot".to_string(),
            dimension: Dimension::Overworld,
            panel: PanelKind::World,
            panel_open: false,
            streamer: Streamer::new(ui_stream_threads(), move || repaint.request_repaint()),
            stream_status: StreamStatus::default(),
            world_active: false,
            load_error: None,
            downloading: false,
            download_rx: None,
            download_message: None,
            pending_auto_y: false,
            textures: None,
            textures_version: None,
            textures_failed: false,
            map: MapState::new(),
            gallery: gallery::GalleryState::new(),
            player_skin: None,
            player_skin_default: true,
            player_profile_cape: None,
            player_loaded_cape: None,
            player_cape_visible: prefs.player_cape_visible,
            player_walk: prefs.player_walk,
            player_skin_name: "No skin loaded".to_string(),
            player_skin_path: prefs.player_skin_path.clone(),
            player_slim: prefs.player_slim,
            player_turntable: prefs.player_turntable,
            player_idle: prefs.player_idle,
            player_username: prefs.player_username.clone(),
            player_message: String::new(),
            player_message_error: false,
            player_export_message: String::new(),
            player_dirty: true,
            player_texture: None,
            player_preview_size: [0, 0],
            player_time: 0.0,
            player_last_render: -1.0,
            player_yaw: prefs.player_yaw,
            player_pitch: prefs.player_pitch,
            player_distance: prefs.player_distance,
            player_goal_yaw: prefs.player_yaw,
            player_goal_pitch: prefs.player_pitch,
            player_goal_distance: prefs.player_distance,
            player_target: prefs.player_target,
            player_goal_target: prefs.player_target,
            player_yaw_angle: prefs.player_yaw_angle,
            player_lookup_rx: None,
            player_lookup_busy: false,
            player_browse_open: false,
            player_browse_mode: player::PlayerFileMode::Skin,
            player_browse_dir: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            player_browse_path: prefs.player_skin_path.clone(),
            map_relief: true,
            map_slime: false,
            map_contours: true,
            map_markers: true,
            visual_effects: prefs.visual_effects,
            visual_effects_bloom: prefs.visual_effects_bloom,
            shadows: prefs.shadows,
            ambient_occlusion: prefs.ambient_occlusion,
            light_shafts: prefs.light_shafts,
            reflections: prefs.reflections,
            water_preset: prefs.water_preset,
            water_resolved,
            water_reflections: prefs.water_reflections,
            water_wave_intensity: prefs.water_wave_intensity,
            water_surface_detail: prefs.water_surface_detail,
            water_foam: prefs.water_foam,
            water_auto_samples: VecDeque::new(),
            water_auto_skip: 0,
            rig,
            grab: None,
            zoom_anchor: None,
            mouse_look: false,
            mouse_held: false,
            release_mouse: false,
            view_height: 900.0,
            biomes: Vec::new(),
            rain: 0.0,
            scene_clock: None,
            view_mode: ViewMode::Surface,
            view_distance: prefs.view_distance,
            lod_enabled: prefs.lod_enabled,
            lod_range: prefs.lod_range,
            fog_enabled: prefs.fog_enabled,
            animations: prefs.animations,
            chunk_animation: prefs.chunk_animation,
            smooth_lighting: prefs.smooth_lighting,
            time_of_day: prefs.time_of_day,
            time_cycle: prefs.time_cycle,
            day_counter: 0,
            weather: prefs.weather,
            environment: EnvironmentColors::default(),
            continuous: prefs.continuous,
            show_fps: prefs.show_fps,
            theme: prefs.theme,
            settings_message: String::new(),
            y_slider: 80,
            applied_cut: None,
            gpu_stats: SharedStats::default(),
            pins: load_saved_spots(),
            pin_name: String::new(),
            pin_rename_index: None,
            pin_rename_text: String::new(),
            pin_message: String::new(),
            nearby_biome: String::new(),
            nearby_rows: Vec::new(),
            nearby_note: String::new(),
            nearby_loading: false,
            nearby_rx: None,
            export_spot_index: 0,
            export_res_index: 2,
            export_photo_message: String::new(),
            export_clean: false,
            photo: None,
            photo_rx: None,
            hover: None,
            struct_kind: StructureKind::Village,
            struct_radius: 1024.0,
            struct_min_distance: 0.0,
            struct_limit: 48,
            struct_sort: SortMode::Nearest,
            struct_results: Vec::new(),
            struct_note: String::new(),
            struct_error: None,
            find_kind: StructureKind::Village,
            find_radius: 4096.0,
            find_min_distance: 0.0,
            find_limit: 48,
            find_sort: SortMode::Nearest,
            find_results: Vec::new(),
            find_note: String::new(),
            find_error: None,
            seed_search_handle: None,
            seed_search_running: false,
            seed_search_start: "0".to_string(),
            seed_search_count: 100,
            seed_search_ordered: true,
            seed_search_progress: (0, 0),
            seed_search_rows: Vec::new(),
            seed_search_note: String::new(),
            seed_search_error: None,
            compare_seed_a: String::new(),
            compare_seed_b: String::new(),
            compare_kind: StructureKind::Village,
            compare_radius: 2048.0,
            compare_limit: 20,
            compare_a: None,
            compare_b: None,
            compare_note: String::new(),
            compare_loading: false,
            compare_rx: None,
            hunt_kind: StructureKind::Village,
            hunt_seed: "dasboot".to_string(),
            hunt_radius: 2048.0,
            hunt_running: false,
            hunt_rx: None,
            hunt_history: Vec::new(),
            hunt_note: String::new(),
            hunt_error: None,
            hunt_next_id: 1,
            famous_active: None,
            goto_x: 0.0,
            goto_y: 80.0,
            goto_z: 0.0,
            goto_cx: 0,
            goto_cz: 0,
            goto_history: Vec::new(),
            camera_bookmarks: Vec::new(),
            bookmark_index: 0,
            show_player_marker: prefs.show_player_marker,
            export_seed: "dasboot".to_string(),
            export_version: "26.3".to_string(),
            export_dimension: Dimension::Overworld,
            export_chunksize: 16,
            export_pos: "0,0".to_string(),
            export_out: default_export_dir().display().to_string(),
            export_rx: None,
            export_running: false,
            export_progress: 0.0,
            export_stage: String::new(),
            export_message: String::new(),
            export_result: None,
            export_started: None,
            last_frame: None,
            frame_times: VecDeque::with_capacity(90),
            fps: 0.0,
            frame_ms: 0.0,
            started: false,
            cache_report: None,
            cache_confirm: false,
            cache_clear_category: None,
            cache_message: String::new(),
        };
        app.init_player();
        app
    }
}

impl eframe::App for McseedrApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.started {
            self.started = true;
            self.startup(&ctx);
        }
        self.poll_background(&ctx);
        self.poll_player_lookup(&ctx);
        if self.poll_structure_inventory() {
            ctx.request_repaint();
        }
        self.frame_tick();
        self.tour_step(&ctx);
        self.poll_spot_export(&ctx);
        if ui.input(|input| input.key_pressed(egui::Key::F1)) {
            self.shortcuts_open = !self.shortcuts_open;
        }
        if ui.input(|input| input.key_pressed(egui::Key::F2)) && self.world_active {
            self.request_view_screenshot(&ctx);
        }
        if ui.input(|input| input.key_pressed(egui::Key::F3)) {
            self.show_fps = !self.show_fps;
        }
        if ui.input(|input| input.key_pressed(egui::Key::F4)) && self.world_active {
            self.save_current_spot();
        }
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.about_open = false;
            self.shortcuts_open = false;
        }
        if self.panel == PanelKind::Biomes {
            self.refresh_map_key(&ctx);
        }
        if self.export_clean {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(c_bg()))
                .show(ui, |ui| self.viewport_panel(ui, &ctx));
            ctx.request_repaint();
            return;
        }
        let screen_width = ctx.content_rect().width();
        let compact_layout = screen_width < 900.0;
        let top_height = egui::Panel::top("top-bar")
            .frame(
                egui::Frame::new()
                    .fill(c_panel())
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .stroke(egui::Stroke::new(1.0, c_border())),
            )
            .show(ui, |ui| self.top_bar(ui, &ctx))
            .response
            .rect
            .height();
        egui::Panel::left("icon-rail")
            .default_size(RAIL_WIDTH)
            .min_size(RAIL_WIDTH)
            .max_size(RAIL_WIDTH)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(c_panel())
                    .inner_margin(egui::Margin::symmetric(5, 0))
                    .stroke(egui::Stroke::new(1.0, c_border())),
            )
            .show(ui, |ui| self.icon_rail(ui));
        if self.panel_open && self.panel != PanelKind::GoTo {
            if compact_layout {
                let panel_width = (screen_width - RAIL_WIDTH - 20.0).clamp(270.0, 340.0);
                let panel_height = (ctx.content_rect().height() - top_height - 44.0).max(180.0);
                egui::Area::new(egui::Id::unique("side-panel-overlay"))
                    .order(egui::Order::Middle)
                    .fixed_pos(egui::pos2(RAIL_WIDTH + 8.0, top_height + 8.0))
                    .constrain_to(ctx.content_rect())
                    .show(&ctx, |ui| {
                        egui::Frame::new()
                            .fill(c_panel())
                            .stroke(egui::Stroke::new(1.0, c_border_soft()))
                            .corner_radius(egui::CornerRadius::same(RADIUS))
                            .inner_margin(egui::Margin::same(14))
                            .show(ui, |ui| {
                                ui.set_width(panel_width - 28.0);
                                ui.set_max_height(panel_height - 28.0);
                                self.side_panel(ui, &ctx, Some(panel_height - 28.0));
                            });
                    });
            } else {
                egui::Panel::left("side-panel")
                    .default_size(if screen_width < 1120.0 { 300.0 } else { 318.0 })
                    .min_size(260.0)
                    .max_size(380.0)
                    .resizable(true)
                    .frame(
                        egui::Frame::new()
                            .fill(c_panel())
                            .inner_margin(egui::Margin::same(14)),
                    )
                    .show(ui, |ui| self.side_panel(ui, &ctx, None));
            }
        }
        egui::Panel::bottom("status-bar")
            .frame(
                egui::Frame::new()
                    .fill(c_panel())
                    .inner_margin(egui::Margin::symmetric(14, 5))
                    .stroke(egui::Stroke::new(1.0, c_border())),
            )
            .show(ui, |ui| self.status_bar(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(c_bg()))
            .show(ui, |ui| self.viewport_panel(ui, &ctx));
        if self.panel_open && self.panel == PanelKind::GoTo {
            self.goto_dialog(&ctx);
        }
        if self.about_open {
            self.about_dialog(&ctx);
        }
        self.player_browser_window(&ctx);
        if self.shortcuts_open {
            self.shortcuts_dialog(&ctx);
        }
        if self.world_active
            && (self.continuous || !self.stream_status.settled() || !self.rig.settled())
        {
            ctx.request_repaint();
        }
        if self.photo.is_some()
            || self.map.loading
            || self.downloading
            || self.export_running
            || self.jars_downloading
            || self.update_checking
            || self.assets_loading()
        {
            ctx.request_repaint();
        }
    }
}

fn main() -> eframe::Result {
    let window_size = std::env::var("MCSEEDR_WINDOW_SIZE")
        .ok()
        .and_then(|value| {
            let (width, height) = value.split_once('x')?;
            let width = width.trim().parse::<f32>().ok()?;
            let height = height.trim().parse::<f32>().ok()?;
            if width.is_finite() && height.is_finite() {
                Some([width.clamp(760.0, 4096.0), height.clamp(600.0, 2160.0)])
            } else {
                None
            }
        })
        .unwrap_or([1440.0, 900.0]);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("MCSEEDR · World Explorer")
        .with_inner_size(window_size)
        .with_min_inner_size([760.0, 600.0]);
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }
    let prefs = UiSettings::load(&default_ui_settings_path());
    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    if std::env::var_os("MCSEEDR_TOUR").is_some() {
        wgpu_options.surface.present_mode = wgpu::PresentMode::AutoNoVsync;
    }
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut wgpu_options.wgpu_setup {
        let previous = setup.device_descriptor.clone();
        setup.device_descriptor = std::sync::Arc::new(move |adapter| {
            let mut descriptor = previous(adapter);
            descriptor.required_features |= adapter.features() & mcseedr_renderer::GPU_FEATURES;
            descriptor.required_limits.max_buffer_size =
                adapter.limits().max_buffer_size.min(1 << 30);
            descriptor
        });
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        ..Default::default()
    };
    eframe::run_native(
        "MCSEEDR",
        options,
        Box::new(move |cc| {
            apply_theme(&cc.egui_ctx, prefs.theme);
            if let Some(render_state) = &cc.wgpu_render_state {
                viewport::install_renderer(render_state);
            }
            Ok(Box::new(McseedrApp::new(&cc.egui_ctx, prefs)))
        }),
    )
}
