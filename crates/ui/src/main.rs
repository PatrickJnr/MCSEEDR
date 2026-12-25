mod autoplay;
mod engine;
mod famous;
mod gallery;
mod helpers;
mod navigation;
mod panels_display;
mod panels_world;
mod photo_export;
mod player;
mod saved_seeds;
mod saved_spots;
mod stream;
#[cfg(test)]
mod tests;
mod theme;
mod tour;
mod view;
mod viewport;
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
    Aspect, AtlasImage, CapabilityLevel, ChunkPos, Dimension, Edition, Seed, SimpleEntity,
    StructureKind, VersionEntry, VoxelBlock, VoxelFluid, VoxelSource, default_cache_dir, find,
    for_edition, is_bedrock_slime_chunk, is_slime_chunk, jar_version_ids,
};
use mcseedr_cubiomes::{
    CubiomesGenerator, GenFlags, GridPos, SeedSearchEvent, SeedSearchHandle, SeedSearchRequest,
    SeedSearchRow, biome_color, biome_name, is_structure_supported, shaded_relief_color,
    start_seed_search, structure_config, structure_pos, supported_structures,
};
use mcseedr_export::{
    ExportConfig, ExportProgress, ExportSummary, JarDownloadProgress, JarDownloadSummary,
    UpdateInfo, auto_scale, check_for_updates, default_export_dir, default_jars_dir,
    download_all_java_jars, export, jar_file_ready, structure_rows_for_saved_seed,
    structure_rows_json as batch_structure_rows_json, update_result_text,
};
use mcseedr_java::{
    BiomeEntry, BlockTextures, CHUNK_CACHE_REVISION, ChunkCacheStats, ChunkData, ChunkDiskCache,
    DEFAULT_CHUNK_CACHE_BYTES, EnvironmentColors, FluidKind, Java263Data, StructureCacheRequest,
    jar_fingerprint, structure_cache_key,
};
use mcseedr_renderer::{
    Camera, FrameGlobals, GpuChunkMesh, GpuMeshOptions, LightingMode, RenderChunk, RenderOptions,
    camera_axes, emitter_boxes, emitter_quads, emitter_uvs, mesh_gpu_chunk,
    orthographic_view_projection, project_ndc, render_gpu_meshes, view_projection_matrix,
};
use saved_seeds::{SavedSeed, SavedSeeds, default_saved_seeds_path, export_slug};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use stream::{ChunkStreamer, DataKey, HoverHit, RayFixtureEntry, StreamStatus};
use viewport::{GpuStats, ReadbackImage, ReadbackState, ViewportCallback};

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

static RAY_QUERY_ADAPTER_SUPPORTED: AtomicBool = AtomicBool::new(false);

const ISO_DEFAULT_YAW: f64 = 45.0;
const ISO_DEFAULT_PITCH: f64 = 35.264;
const ISO_DEFAULT_SCALE: f64 = 48.0;

const AUTOPLAY_STAGES: [(&str, f32); 187] = [
    ("initial-overworld-26.3", 3.0),
    ("biomes-panel-java-26.3", 3.0),
    ("structures-panel-java-26.3-search", 3.0),
    ("java-1.21.4-terrain-biomes", 2.5),
    ("java-1.21.4-structures-search", 4.0),
    ("back-to-26.3-overworld", 2.5),
    ("nether", 3.0),
    ("end", 3.0),
    ("overworld-orbit-stream", 6.5),
    ("fly-stream", 3.0),
    ("goto-panel-underground-cut", 4.0),
    ("help-panel", 2.0),
    ("compare-panel-two-seeds", 5.0),
    ("saved-seeds-list", 5.0),
    ("gpu-entity-translucency", 5.0),
    ("saved-seeds-batch-export", 8.0),
    ("version-switch-texture-check", 24.0),
    ("camera-move-resort-check", 12.0),
    ("goto-mansion-forest", 14.0),
    ("village-face-check", 30.0),
    ("view-day-sky", 6.5),
    ("view-sunset", 6.5),
    ("view-night", 6.5),
    ("view-end-sky", 6.5),
    ("view-nether-fog", 6.5),
    ("view-rain", 12.0),
    ("view-village", 10.0),
    ("view-ice", 18.0),
    ("view-lava", 20.0),
    ("view-end-sky-live", 8.0),
    ("view-fx-layers", 8.0),
    ("view-desert-well", 16.0),
    ("view-noon", 6.5),
    ("view-sunset-glow", 6.5),
    ("view-night-stars", 6.5),
    ("view-dawn-glow", 6.5),
    ("view-isometric-village", 35.0),
    ("biome-desert", 20.0),
    ("biome-badlands", 20.0),
    ("biome-jungle", 20.0),
    ("biome-taiga", 90.0),
    ("biome-ice-spikes", 20.0),
    ("biome-swamp", 20.0),
    ("biome-mushroom-fields", 20.0),
    ("biome-nether-crimson-forest", 20.0),
    ("biome-end-highlands", 20.0),
    ("chunk-load-animation", 28.0),
    ("chunk-load-frame-check", 16.0),
    ("phantom-motion-sequence", 12.0),
    ("ghast-motion-sequence", 12.0),
    ("default-high-vista", 65.0),
    ("default-village-far", 26.0),
    ("view-desert-farm", 90.0),
    ("view-desert-cactus", 35.0),
    ("cache-panel-clear", 150.0),
    ("view-desert-mushrooms", 35.0),
    ("view-mansion-grass", 35.0),
    ("view-mansion-flowers", 35.0),
    ("view-ray-end-portal", 40.0),
    ("round78-outpost-a", 40.0),
    ("round78-outpost-b", 40.0),
    ("round79-sky-day", 40.0),
    ("round79-sky-night", 40.0),
    ("round79-sky-grazing", 40.0),
    ("round80-jar-stars", 40.0),
    ("round80-sky-025", 40.0),
    ("round80-sky-050", 40.0),
    ("round80-sky-062", 40.0),
    ("round80-sky-074", 40.0),
    ("round80-cloud-inside", 40.0),
    ("round80-sky-grazing", 40.0),
    ("round80-sky-ray", 40.0),
    ("round81-plants-raster", 40.0),
    ("round81-plants-ray", 40.0),
    ("round81-plants-close-raster", 40.0),
    ("round81-plants-close-ray", 40.0),
    ("round82-lava-moments", 22.0),
    ("round82-fire-moments", 22.0),
    ("round82-water-surface", 22.0),
    ("round82-water-underwater", 22.0),
    ("round82-ray-lava-fire", 26.0),
    ("round82-fire-raster", 22.0),
    ("round82-fire-ray", 26.0),
    ("round82-fire-close", 20.0),
    ("round86-cache-panel", 60.0),
    ("round86-cache-cleared", 60.0),
    ("round87-bench", 27.0),
    ("round91-spots-panel", 5.0),
    ("round91-spot-jumped", 9.0),
    ("round91-jump-list", 10.0),
    ("round91-after-restart", 3.0),
    ("round92-spot-renamed", 12.0),
    ("round92-spot-deleted", 12.0),
    ("round92-wrong-seed", 12.0),
    ("round92-export", 75.0),
    ("round95-held-sword", 20.0),
    ("round95-held-pickaxe", 20.0),
    ("round95-held-offhand", 20.0),
    ("round95-fire-variants", 20.0),
    ("round95-soul-fire", 20.0),
    ("round95-panda-faces", 20.0),
    ("round95-llama-carpet", 20.0),
    ("round97-panda-genes", 20.0),
    ("round97-panda-brown", 20.0),
    ("round97-llama-chest", 20.0),
    ("round97-llama-carpet", 20.0),
    ("round97-held-block", 20.0),
    ("round97-held-torch-apple", 20.0),
    ("round97-held-bow", 20.0),
    ("round98-held-bucket", 20.0),
    ("round98-held-carrot", 20.0),
    ("round98-held-shield", 20.0),
    ("round98-grip-sword", 20.0),
    ("round99-held-trident", 20.0),
    ("round99-held-shield-pose", 20.0),
    ("round99-bow-drawn", 20.0),
    ("round99-grip-pickaxe", 20.0),
    ("round99-grip-torch", 20.0),
    ("round99-live-mob-item", 20.0),
    ("round100-bow-pull-01", 20.0),
    ("round100-crossbow-charged", 20.0),
    ("round100-grip-row", 20.0),
    ("round100-fishing-cast", 20.0),
    ("round101-mobs-day", 20.0),
    ("round101-mobs-night", 20.0),
    ("round102-zombified-piglin", 20.0),
    ("round102-baby-pair", 20.0),
    ("round102-mooshroom", 20.0),
    ("round102-shulker", 20.0),
    ("round102-strider", 20.0),
    ("round102-mobs-day", 20.0),
    ("round105-baby-textures", 20.0),
    ("round105-atlas-blocks", 20.0),
    ("round105-mobs-day", 20.0),
    ("round106-baby-textures", 20.0),
    ("round109-arrow-boat", 20.0),
    ("round110-arrow", 20.0),
    ("round110-minecart", 20.0),
    ("round116-item-falling", 60.0),
    ("round116-item-anim", 60.0),
    ("round117-partial-mobs", 60.0),
    ("round119-gallery-overview", 30.0),
    ("round119-gallery-variants", 30.0),
    ("round119-gallery-details", 30.0),
    ("round121-walk-swing", 20.0),
    ("round121-idle-head", 20.0),
    ("round121-gallery-animated", 30.0),
    ("round121-ray-mobs-motion", 20.0),
    ("round122-clouds-day", 120.0),
    ("round122-clouds-night", 120.0),
    ("round122-clouds-side", 120.0),
    ("round123-seed-hunt", 120.0),
    ("round123-seed-hunt-jump", 120.0),
    ("round123-famous-alpha-hill", 120.0),
    ("round124-gallery-gear", 30.0),
    ("round124-gallery-variants-gear", 30.0),
    ("round124-gallery-toggles", 30.0),
    ("round125-gallery-bench", 10.0),
    ("water-lake", 34.0),
    ("water-lake-underwater", 34.0),
    ("water-river", 34.0),
    ("water-swamp", 34.0),
    ("water-ocean", 34.0),
    ("water-end", 34.0),
    ("water-dusk", 34.0),
    ("water-night", 34.0),
    ("water-rain", 34.0),
    ("water-seam", 34.0),
    ("water-wave-a", 34.0),
    ("water-wave-b", 34.0),
    ("water-ocean-underwater", 34.0),
    ("round126-lod-bench", 150.0),
    ("round126-lod-high-vista", 120.0),
    ("round126-lod-border-zoom", 120.0),
    ("water-river-underwater", 34.0),
    ("water-swamp-underwater", 34.0),
    ("round126-lod-far-edge", 120.0),
    ("round128-gallery-shot", 120.0),
    ("round130-lod-village", 120.0),
    ("round130-lod-taiga", 120.0),
    ("round130-lod-vista", 120.0),
    ("round130-lod-taiga-aerial", 120.0),
    ("round130-lod-village-aerial", 120.0),
    ("round130-lod-far-edge", 120.0),
    ("round130-lod-village-close", 120.0),
    ("round130-lod-far-village", 120.0),
    ("round131-lod-desert-origin", 120.0),
];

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum CameraMode {
    Orbit,
    Fly,
    Walk,
}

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
    raymarch: bool,
    ray_query: bool,
    underground: bool,
    camera_mode: String,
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

struct Autoplay {
    start: Instant,
    stage: usize,
    frames: Vec<f32>,
    compare_step: u8,
    compare_timer: f32,
    saved_step: u8,
    saved_timer: f32,
    gpu_step: u8,
    gpu_timer: f32,
    batch_step: u8,
    batch_timer: f32,
    texture_step: u8,
    texture_timer: f32,
    texture_atlas_a: u64,
    texture_atlas_b: u64,
    texture_entities_a: u32,
    texture_entities_b: u32,
    camera_step: u8,
    camera_timer: f32,
    camera_resorts_before: u64,
    camera_resorts_after: u64,
    goto_step: u8,
    goto_timer: f32,
    hunt_step: u8,
    hunt_timer: f32,
    visual_step: u8,
    visual_timer: f32,
    chunk_step: u8,
    chunk_timer: f32,
    chunk_ok: u8,
    chunk_min_settle: f32,
    chunk_on_seen: bool,
    chunk_off_animating: u32,
    chunk_samples: Vec<f32>,
    chunk_on_ms: f32,
    chunk_off_ms: f32,
    motion_step: u8,
    motion_timer: f32,
    motion_frames: u8,
    motion_ok: u8,
    profile_started: u64,
    profile_finished: u64,
    profile_uploaded: usize,
    lod_bench_loaded: f32,
}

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
    autoplay: Option<Autoplay>,
    tour: Option<tour::Tour>,
    about_open: bool,
    shortcuts_open: bool,
    saved_seeds: SavedSeeds,
    saved_seed_edit: Option<(usize, String)>,
    saved_seeds_message: String,
    saved_seeds_io_path: String,
    pending_saved_position: Option<[f64; 3]>,
    autoplay_entities: bool,
    autoplay_entity_chunk: Option<RenderChunk>,
    round82_fixture_applied: bool,
    gpu_readback: Arc<Mutex<ReadbackState>>,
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
    textures_rx: Option<mpsc::Receiver<Option<Arc<BlockTextures>>>>,
    pending_start_load: bool,
    pending_apply_world: Option<bool>,
    search_next_id: u64,
    search_active_id: u64,
    search_last_ms: f32,
    edition: Edition,
    version_key: String,
    seed_text: String,
    seed_focused: bool,
    dimension: Dimension,
    panel: PanelKind,
    panel_open: bool,
    streamer: ChunkStreamer,
    stream_status: StreamStatus,
    ray_fixture_applied: bool,
    world_active: bool,
    load_error: Option<String>,
    downloading: bool,
    download_rx: Option<mpsc::Receiver<Result<(), String>>>,
    download_message: Option<String>,
    data_origin: Option<String>,
    pending_auto_y: bool,
    textures: Option<Arc<BlockTextures>>,
    textures_version: Option<String>,
    atlas: Option<Arc<AtlasImage>>,
    texture_source: Option<String>,
    textures_tried: bool,
    textures_failed: bool,
    map: MapState,
    gallery: gallery::GalleryState,
    player_skin: Option<mcseedr_renderer::PlayerSkin>,
    player_skin_default: bool,
    player_profile_cape: Option<mcseedr_renderer::PlayerCape>,
    player_loaded_cape: Option<mcseedr_renderer::PlayerCape>,
    player_cape_visible: bool,
    player_walk: bool,
    player_auto_export: Option<(PathBuf, usize, usize)>,
    player_auto_timer: f32,
    player_auto_export_done: bool,
    player_auto_shot: bool,
    player_auto_delay: f32,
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
    reflections: bool,
    water_preset: String,
    water_resolved: mcseedr_renderer::WaterQuality,
    water_reflection_steps: f32,
    water_reflection_rays: f32,
    water_refraction_taps: f32,
    water_wave_layers: f32,
    water_wave_intensity: f32,
    water_surface_detail: f32,
    water_foam: f32,
    water_underwater: f32,
    water_distance: f32,
    water_roughness: f32,
    water_auto_samples: VecDeque<f32>,
    water_auto_skip: u32,
    raymarch: bool,
    ray_query: bool,
    camera_mode: CameraMode,
    view_mode: ViewMode,
    orbit_target: [f64; 3],
    orbit_goal_target: [f64; 3],
    orbit_yaw: f64,
    orbit_goal_yaw: f64,
    orbit_pitch: f64,
    orbit_goal_pitch: f64,
    orbit_distance: f64,
    orbit_goal_distance: f64,
    fov: f64,
    fly_pos: [f64; 3],
    fly_yaw: f64,
    fly_pitch: f64,
    fly_speed: f64,
    fly_no_clip: bool,
    walk_pos: [f64; 3],
    walk_yaw: f64,
    walk_pitch: f64,
    walk_vel_y: f64,
    walk_on_ground: bool,
    view_distance: i32,
    lod_enabled: bool,
    lod_range: i32,
    fog_enabled: bool,
    animations: bool,
    chunk_animation: bool,
    lighting_mode: LightingMode,
    time_of_day: f32,
    time_cycle: bool,
    day_counter: u32,
    iso_enabled: bool,
    iso_target: [f64; 3],
    iso_goal_target: [f64; 3],
    iso_yaw: f64,
    iso_goal_yaw: f64,
    iso_pitch: f64,
    iso_goal_pitch: f64,
    iso_scale: f64,
    iso_goal_scale: f64,
    weather: bool,
    environment: EnvironmentColors,
    environment_source: String,
    continuous: bool,
    show_fps: bool,
    theme: Theme,
    settings_message: String,
    y_slider: i32,
    applied_cut: Option<i32>,
    gpu_stats: Arc<Mutex<GpuStats>>,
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
    hover_screen: Option<egui::Pos2>,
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
    chunk_cache_stats: ChunkCacheStats,
    chunk_cache_checked: Option<Instant>,
    cache_report: Option<Vec<cache_data::CachePanelRow>>,
    cache_confirm: bool,
    cache_clear_category: Option<&'static str>,
    cache_message: String,
    trace_draw_logged: bool,
    trace_full_logged: bool,
    trace_upload_base: usize,
    bench_reloaded: bool,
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
    fn new(shared_stats: Arc<Mutex<GpuStats>>) -> Self {
        let camera_env = std::env::var("MCSEEDR_CAMERA")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let mut prefs = UiSettings::load(&default_ui_settings_path());
        if let Ok(theme) = std::env::var("MCSEEDR_THEME") {
            prefs.theme = match theme.to_ascii_lowercase().as_str() {
                "minecraft" => Theme::Minecraft,
                "end" | "the-end" => Theme::End,
                "nether" => Theme::Nether,
                _ => Theme::Navy,
            };
        }
        let panel_env = std::env::var("MCSEEDR_UI_PANEL")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let about_open = panel_env == "about";
        let shortcuts_open = panel_env == "keys";
        let env_panel = match panel_env.as_str() {
            "world" => Some(PanelKind::World),
            "player" => Some(PanelKind::Player),
            "gallery" | "entities" | "mobs" => Some(PanelKind::Gallery),
            "biomes" => Some(PanelKind::Biomes),
            "structures" => Some(PanelKind::Structures),
            "find" => Some(PanelKind::Find),
            "compare" => Some(PanelKind::Compare),
            "pins" | "waypoints" | "spots" => Some(PanelKind::Pins),
            "nearby" | "jump" => Some(PanelKind::Nearby),
            "display" => Some(PanelKind::Display),
            "goto" => Some(PanelKind::GoTo),
            "export" => Some(PanelKind::Export),
            "cache" => Some(PanelKind::Cache),
            "help" => Some(PanelKind::Help),
            _ => None,
        };
        let panel_open = env_panel.is_some();
        let autoplay_mode = std::env::var_os("MCSEEDR_AUTOPLAY").is_some();
        if autoplay_mode {
            prefs.view_distance = 4;
            prefs.weather = false;
        }
        let mut visual_effects = prefs.visual_effects;
        if let Ok(value) = std::env::var("MCSEEDR_VISUAL_EFFECTS") {
            visual_effects = value != "0";
        }
        let mut visual_effects_bloom = prefs.visual_effects_bloom;
        if let Ok(value) = std::env::var("MCSEEDR_BLOOM") {
            visual_effects_bloom = value != "0";
        }
        let mut shadows = prefs.shadows;
        if let Ok(value) = std::env::var("MCSEEDR_SHADOWS") {
            shadows = value != "0";
        }
        let mut ambient_occlusion = prefs.ambient_occlusion;
        if let Ok(value) = std::env::var("MCSEEDR_AO") {
            ambient_occlusion = value != "0";
        }
        let mut reflections = prefs.reflections;
        if let Ok(value) = std::env::var("MCSEEDR_REFLECTIONS") {
            reflections = value != "0";
        }
        let mut raymarch = prefs.raymarch;
        if let Ok(value) = std::env::var("MCSEEDR_RAYMARCH") {
            raymarch = value != "0";
        }
        let mut ray_query = prefs.ray_query;
        if let Ok(value) = std::env::var("MCSEEDR_RAY_QUERY") {
            ray_query = !matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "0" | "off" | "false" | "no" | "dda"
            );
        }
        let iso_enabled = if camera_env.is_empty() {
            prefs.iso_enabled
        } else {
            matches!(
                camera_env.as_str(),
                "isometric" | "iso" | "ortho" | "orthographic"
            )
        };
        let env_f64 = |name: &str, default: f64, min: f64, max: f64| -> f64 {
            std::env::var(name)
                .ok()
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite())
                .map(|value| value.clamp(min, max))
                .unwrap_or(default)
        };
        let iso_goal_yaw = env_f64("MCSEEDR_ISO_YAW", ISO_DEFAULT_YAW, 0.0, 360.0);
        let iso_goal_pitch = env_f64("MCSEEDR_ISO_PITCH", ISO_DEFAULT_PITCH, -89.0, 89.0);
        let iso_goal_scale = env_f64("MCSEEDR_ISO_SCALE", ISO_DEFAULT_SCALE, 4.0, 400.0);
        let water_preset = std::env::var("MCSEEDR_WATER_PRESET")
            .ok()
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| {
                value == "auto"
                    || value == "custom"
                    || mcseedr_renderer::WaterQuality::from_label(value).is_some()
            })
            .unwrap_or_else(|| prefs.water_preset.clone());
        let water_resolved = mcseedr_renderer::WaterQuality::from_label(&water_preset)
            .unwrap_or_else(|| {
                mcseedr_renderer::WaterQuality::from_label(&prefs.water_resolved)
                    .unwrap_or(mcseedr_renderer::WaterQuality::Cinematic)
            });
        let autoplay = std::env::var_os("MCSEEDR_AUTOPLAY").map(|_| Autoplay {
            start: Instant::now(),
            stage: 0,
            frames: Vec::new(),
            compare_step: 0,
            compare_timer: 0.0,
            saved_step: 0,
            saved_timer: 0.0,
            gpu_step: 0,
            gpu_timer: 0.0,
            batch_step: 0,
            batch_timer: 0.0,
            texture_step: 0,
            texture_timer: 0.0,
            texture_atlas_a: 0,
            texture_atlas_b: 0,
            texture_entities_a: 0,
            texture_entities_b: 0,
            camera_step: 0,
            camera_timer: 0.0,
            camera_resorts_before: 0,
            camera_resorts_after: 0,
            goto_step: 0,
            goto_timer: 0.0,
            hunt_step: 0,
            hunt_timer: 0.0,
            visual_step: 0,
            visual_timer: 0.0,
            chunk_step: 0,
            chunk_timer: 0.0,
            chunk_ok: 0,
            chunk_min_settle: 1.0,
            chunk_on_seen: false,
            chunk_off_animating: 0,
            chunk_samples: Vec::new(),
            chunk_on_ms: 0.0,
            chunk_off_ms: 0.0,
            motion_step: 0,
            motion_timer: 0.0,
            motion_frames: 0,
            motion_ok: 0,
            profile_started: 0,
            profile_finished: 0,
            profile_uploaded: 0,
            lod_bench_loaded: 0.0,
        });
        let mut app = Self {
            autoplay,
            tour: tour::Tour::from_env(),
            about_open,
            shortcuts_open,
            saved_seeds: SavedSeeds::load(&default_saved_seeds_path()),
            saved_seed_edit: None,
            saved_seeds_message: String::new(),
            saved_seeds_io_path: default_export_dir()
                .join("saved-seeds.json")
                .display()
                .to_string(),
            pending_saved_position: None,
            autoplay_entities: false,
            autoplay_entity_chunk: None,
            round82_fixture_applied: false,
            gpu_readback: Arc::new(Mutex::new(ReadbackState::new())),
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
            textures_rx: None,
            pending_start_load: false,
            pending_apply_world: None,
            search_next_id: 1,
            search_active_id: 0,
            search_last_ms: 0.0,
            edition: Edition::Java,
            version_key: "26.3".to_string(),
            seed_text: "dasboot".to_string(),
            seed_focused: false,
            dimension: Dimension::Overworld,
            panel: env_panel.unwrap_or(PanelKind::World),
            panel_open,
            streamer: ChunkStreamer::new(),
            stream_status: StreamStatus::default(),
            ray_fixture_applied: false,
            world_active: false,
            load_error: None,
            downloading: false,
            download_rx: None,
            download_message: None,
            data_origin: None,
            pending_auto_y: false,
            textures: None,
            textures_version: None,
            atlas: None,
            texture_source: None,
            textures_tried: false,
            textures_failed: false,
            map: MapState::new(),
            gallery: gallery::GalleryState::new(),
            player_skin: None,
            player_skin_default: true,
            player_profile_cape: None,
            player_loaded_cape: None,
            player_cape_visible: prefs.player_cape_visible,
            player_walk: prefs.player_walk,
            player_auto_export: None,
            player_auto_timer: 0.0,
            player_auto_export_done: false,
            player_auto_shot: false,
            player_auto_delay: 1.5,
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
            visual_effects,
            visual_effects_bloom,
            shadows,
            ambient_occlusion,
            reflections,
            water_preset,
            water_resolved,
            water_reflection_steps: prefs.water_reflection_steps,
            water_reflection_rays: prefs.water_reflection_rays,
            water_refraction_taps: prefs.water_refraction_taps,
            water_wave_layers: prefs.water_wave_layers,
            water_wave_intensity: prefs.water_wave_intensity,
            water_surface_detail: prefs.water_surface_detail,
            water_foam: prefs.water_foam,
            water_underwater: prefs.water_underwater,
            water_distance: prefs.water_distance,
            water_roughness: prefs.water_roughness,
            water_auto_samples: VecDeque::new(),
            water_auto_skip: 0,
            raymarch,
            ray_query,
            camera_mode: CameraMode::Orbit,
            view_mode: ViewMode::Surface,
            orbit_target: [0.5, 80.0, 0.5],
            orbit_goal_target: [0.5, 80.0, 0.5],
            orbit_yaw: 35.0,
            orbit_goal_yaw: 35.0,
            orbit_pitch: 58.0,
            orbit_goal_pitch: 58.0,
            orbit_distance: 96.0,
            orbit_goal_distance: 96.0,
            fov: prefs.fov,
            fly_pos: [180.0, 110.0, 10.0],
            fly_yaw: 215.0,
            fly_pitch: -20.0,
            fly_speed: 28.0,
            fly_no_clip: false,
            walk_pos: [0.5, 80.0, 0.5],
            walk_yaw: 215.0,
            walk_pitch: 0.0,
            walk_vel_y: 0.0,
            walk_on_ground: false,
            view_distance: prefs.view_distance,
            lod_enabled: prefs.lod_enabled,
            lod_range: prefs.lod_range,
            fog_enabled: prefs.fog_enabled,
            animations: prefs.animations,
            chunk_animation: if autoplay_mode {
                false
            } else {
                prefs.chunk_animation
            },
            lighting_mode: if prefs.lighting_full {
                LightingMode::Full15
            } else {
                LightingMode::Simple
            },
            time_of_day: prefs.time_of_day,
            time_cycle: prefs.time_cycle,
            day_counter: 0,
            iso_enabled,
            iso_target: [0.5, 80.0, 0.5],
            iso_goal_target: [0.5, 80.0, 0.5],
            iso_yaw: iso_goal_yaw,
            iso_goal_yaw,
            iso_pitch: iso_goal_pitch,
            iso_goal_pitch,
            iso_scale: iso_goal_scale,
            iso_goal_scale,
            weather: prefs.weather,
            environment: EnvironmentColors::default(),
            environment_source: "built-in 26.3 defaults".to_string(),
            continuous: prefs.continuous,
            show_fps: prefs.show_fps,
            theme: prefs.theme,
            settings_message: String::new(),
            y_slider: 80,
            applied_cut: None,
            gpu_stats: shared_stats,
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
            hover_screen: None,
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
            chunk_cache_stats: ChunkCacheStats::default(),
            chunk_cache_checked: None,
            cache_report: None,
            cache_confirm: false,
            cache_clear_category: None,
            cache_message: String::new(),
            trace_draw_logged: false,
            trace_full_logged: false,
            trace_upload_base: 0,
            bench_reloaded: false,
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
        self.frame_tick(&ctx);
        self.autoplay_step(&ctx);
        self.tour_step(&ctx);
        self.poll_spot_export(&ctx);
        self.cache_trace_tick(&ctx);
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
        if self
            .chunk_cache_checked
            .is_none_or(|checked| checked.elapsed().as_secs_f32() > 5.0)
        {
            let cache = ChunkDiskCache::new(&default_cache_dir(), DEFAULT_CHUNK_CACHE_BYTES);
            self.chunk_cache_stats = cache.stats();
            self.chunk_cache_checked = Some(Instant::now());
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
            && (self.continuous || self.stream_status.busy || !self.camera_settled())
        {
            ctx.request_repaint();
        }
        if self.photo.is_some()
            || self.map.loading
            || self.downloading
            || self.export_running
            || self.jars_downloading
            || self.update_checking
            || self.textures_loading()
            || self.pending_start_load
        {
            ctx.request_repaint();
        }
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|arg| arg == "--shot") {
        let scene = args.get(pos + 1).cloned().unwrap_or_default();
        let output = args.get(pos + 2).cloned().unwrap_or_default();
        let (ray, scene_name) = match scene.strip_suffix("-ray") {
            Some(base) => (true, base.to_string()),
            None => (false, scene.clone()),
        };
        let stage = match scene_name.as_str() {
            "mobs-day" => Some(130),
            "baby-textures" => Some(133),
            "atlas-blocks" => Some(132),
            "arrow-boat" => Some(134),
            "arrow" => Some(135),
            "minecart" => Some(136),
            "boat" => Some(137),
            "item-falling" => Some(138),
            "item-anim" => Some(139),
            "partial-mobs" => Some(140),
            "gallery-overview" => Some(141),
            "gallery-variants" => Some(142),
            "gallery-details" => Some(143),
            "round121-walk-swing" => Some(144),
            "round121-idle-head" => Some(145),
            "round121-gallery-animated" => Some(146),
            "round121-ray-mobs-motion" => Some(147),
            "round122-clouds" => Some(148),
            "round122-clouds-day" => Some(148),
            "round122-clouds-night" => Some(149),
            "round122-clouds-side" => Some(150),
            "round123-seed-hunt" => Some(151),
            "round123-seed-hunt-jump" => Some(152),
            "round123-famous-alpha-hill" => Some(153),
            "round124-gallery-gear" => Some(154),
            "round124-gallery-variants-gear" => Some(155),
            "round124-gallery-toggles" => Some(156),
            "water-lake" => Some(158),
            "water-lake-underwater" => Some(159),
            "water-river" => Some(160),
            "water-swamp" => Some(161),
            "water-ocean" => Some(162),
            "water-end" => Some(163),
            "water-dusk" => Some(164),
            "water-night" => Some(165),
            "water-rain" => Some(166),
            "water-seam" => Some(167),
            "water-wave-a" => Some(168),
            "water-wave-b" => Some(169),
            "water-ocean-underwater" => Some(170),
            "water-river-underwater" => Some(174),
            "water-swamp-underwater" => Some(175),
            other => other.parse::<usize>().ok(),
        };
        let Some(stage) = stage else {
            eprintln!("SHOT FAILED unknown scene {scene}");
            std::process::exit(2);
        };
        if output.is_empty() {
            eprintln!("SHOT FAILED missing output path");
            std::process::exit(2);
        }
        let cap: u64 = std::env::var("MCSEEDR_SHOT_TIMEOUT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(24);
        let cap_output = output.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(cap));
            eprintln!("SHOT FAILED timeout after {cap}s for {cap_output}");
            std::process::exit(4);
        });
        unsafe {
            std::env::set_var("MCSEEDR_AUTOPLAY", "1");
            std::env::set_var("MCSEEDR_AUTOPLAY_STAGE", stage.to_string());
            let shot_size =
                std::env::var("MCSEEDR_SHOT_SIZE").unwrap_or_else(|_| "1280x720".to_string());
            std::env::set_var("MCSEEDR_WINDOW_SIZE", shot_size);
            std::env::set_var("MCSEEDR_RAYMARCH", if ray { "1" } else { "0" });
            std::env::set_var("MCSEEDR_SHADOWS", "1");
            std::env::set_var("MCSEEDR_SHOT_OUTPUT", &output);
        }
    }
    let shared_stats = Arc::new(Mutex::new(GpuStats::default()));
    let creation_stats = shared_stats.clone();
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
    let startup_prefs = UiSettings::load(&default_ui_settings_path());
    let startup_theme = startup_prefs.theme;
    let startup_ray_query = mcseedr_renderer::ray_query_requested_with(startup_prefs.ray_query);
    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    if std::env::var_os("MCSEEDR_TOUR").is_some() {
        wgpu_options.surface.present_mode = wgpu::PresentMode::AutoNoVsync;
    }
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut wgpu_options.wgpu_setup {
        let previous = setup.device_descriptor.clone();
        setup.device_descriptor = std::sync::Arc::new(move |adapter| {
            let mut descriptor = previous(adapter);
            descriptor.required_features |= adapter.features()
                & (wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES);
            let supports_ray_query = adapter
                .features()
                .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY);
            RAY_QUERY_ADAPTER_SUPPORTED.store(supports_ray_query, Ordering::Relaxed);
            if startup_ray_query && supports_ray_query {
                descriptor.required_features |= wgpu::Features::EXPERIMENTAL_RAY_QUERY;
                descriptor.experimental_features = unsafe { wgpu::ExperimentalFeatures::enabled() };
                descriptor.required_limits = descriptor
                    .required_limits
                    .clone()
                    .using_acceleration_structure_values(adapter.limits());
            }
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
            apply_theme(&cc.egui_ctx, startup_theme);
            if let Some(render_state) = &cc.wgpu_render_state {
                viewport::install_renderer(render_state);
            }
            Ok(Box::new(McseedrApp::new(creation_stats.clone())))
        }),
    )
}
