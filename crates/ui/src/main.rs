mod saved_seeds;
mod stream;
mod viewport;

use chunker_data::McVersion;
use eframe::egui;
use eframe::egui_wgpu;
use mcseedr_core::version::ALL_ASPECTS;
#[allow(unused_imports)]
use mcseedr_core::{};
use mcseedr_core::{
    Aspect, AtlasImage, CapabilityLevel, ChunkPos, Dimension, Edition, Seed, SimpleEntity,
    StructureKind, VersionEntry, VoxelBlock, VoxelSource, default_cache_dir, find, for_edition,
    is_bedrock_slime_chunk, is_slime_chunk, jar_version_ids,
};
use mcseedr_cubiomes::{
    CubiomesGenerator, GenFlags, GridPos, biome_color, biome_name, is_structure_supported,
    shaded_relief_color, structure_config, structure_pos, supported_structures,
};
use mcseedr_export::{
    ExportConfig, ExportProgress, ExportSummary, JarDownloadProgress, JarDownloadSummary,
    UpdateInfo, auto_scale, check_for_updates, default_export_dir, default_jars_dir,
    download_all_java_jars, export, jar_file_ready, structure_rows_for_saved_seed,
    structure_rows_json as batch_structure_rows_json,
};
use mcseedr_java::{
    BlockTextures, CHUNK_CACHE_REVISION, ChunkCacheStats, ChunkData, ChunkDiskCache,
    DEFAULT_CHUNK_CACHE_BYTES, FluidKind, Java263Data, StructureCacheRequest, jar_fingerprint,
    structure_cache_key,
};
use mcseedr_renderer::{
    Camera, FrameGlobals, GpuChunkMesh, GpuMeshOptions, LightingMode, RenderChunk, RenderOptions,
    mesh_gpu_chunk, project_ndc, render_gpu_meshes, view_projection_matrix,
};
use saved_seeds::{SavedSeed, SavedSeeds, default_saved_seeds_path, export_slug};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use stream::{ChunkStreamer, DataKey, HoverHit, StreamStatus};
use viewport::{GpuStats, ReadbackImage, ReadbackState, ViewportCallback};

const BG: egui::Color32 = egui::Color32::from_rgb(12, 15, 20);
const PANEL_BG: egui::Color32 = egui::Color32::from_rgb(17, 21, 29);
const CARD_BG: egui::Color32 = egui::Color32::from_rgb(24, 30, 41);
const TAB_BG: egui::Color32 = egui::Color32::from_rgb(27, 34, 46);
const BORDER: egui::Color32 = egui::Color32::from_rgb(43, 52, 68);
const BORDER_SOFT: egui::Color32 = egui::Color32::from_rgb(60, 72, 92);
const TEXT: egui::Color32 = egui::Color32::from_rgb(238, 243, 250);
const MUTED: egui::Color32 = egui::Color32::from_rgb(168, 182, 203);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(76, 201, 176);
const ACCENT_DIM: egui::Color32 = egui::Color32::from_rgb(24, 62, 62);
const WARN: egui::Color32 = egui::Color32::from_rgb(248, 189, 92);
const ERROR: egui::Color32 = egui::Color32::from_rgb(248, 125, 125);
const EXACT_COLOR: egui::Color32 = egui::Color32::from_rgb(70, 214, 150);
const COMPATIBLE_COLOR: egui::Color32 = egui::Color32::from_rgb(110, 168, 254);
const APPROX_COLOR: egui::Color32 = egui::Color32::from_rgb(246, 190, 85);
const UNSUPPORTED_COLOR: egui::Color32 = egui::Color32::from_rgb(132, 142, 160);

#[derive(Clone, Copy, PartialEq, Eq)]
enum PanelKind {
    World,
    Biomes,
    Structures,
    Find,
    Compare,
    Pins,
    Display,
    GoTo,
    Export,
    Help,
}

const AUTOPLAY_STAGES: [(&str, f32); 20] = [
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
    ("version-switch-texture-check", 12.0),
    ("camera-move-resort-check", 12.0),
    ("goto-mansion-forest", 14.0),
    ("village-face-check", 16.0),
];

const PANELS: [(PanelKind, &str); 10] = [
    (PanelKind::World, "World"),
    (PanelKind::Biomes, "Biomes"),
    (PanelKind::Structures, "Structures"),
    (PanelKind::Find, "Find"),
    (PanelKind::Compare, "Compare"),
    (PanelKind::Pins, "Waypoints"),
    (PanelKind::Display, "Display"),
    (PanelKind::GoTo, "Go to"),
    (PanelKind::Export, "Export"),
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

#[derive(Clone)]
struct Pin {
    name: String,
    dimension: Dimension,
    x: i64,
    y: i64,
    z: i64,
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
        }
    }
}

type SpawnResult = Result<(i32, i32, i32), String>;

struct GpuReferenceStats {
    opaque_pixels: usize,
    opaque_mean_diff: f64,
    opaque_max_diff: u8,
    opaque_within_25: f64,
    translucent_pixels: usize,
    translucent_mean_diff: f64,
    translucent_max_diff: u8,
    translucent_within_40: f64,
    background: [u8; 3],
    sky_pixels: usize,
}

fn compare_gpu_reference(
    image: &ReadbackImage,
    chunk: &RenderChunk,
    atlas: Option<&AtlasImage>,
) -> Result<GpuReferenceStats, String> {
    let width = image.width as usize;
    let height = image.height as usize;
    if width == 0 || height == 0 {
        return Err("empty readback image".to_string());
    }
    let pixels = width * height;
    let mut gpu_rgb = vec![0u8; pixels * 3];
    let mut sky_sum = [0u64; 3];
    let mut sky_pixels = 0usize;
    for y in 0..height {
        let row = y * image.bytes_per_row as usize;
        for x in 0..width {
            let index = row + x * 4;
            if index + 3 >= image.pixels.len() {
                continue;
            }
            let (r, g, b) = if image.bgra {
                (
                    image.pixels[index + 2],
                    image.pixels[index + 1],
                    image.pixels[index],
                )
            } else {
                (
                    image.pixels[index],
                    image.pixels[index + 1],
                    image.pixels[index + 2],
                )
            };
            let convert = |value: u8| -> u8 {
                if image.srgb {
                    let c = value as f64 / 255.0;
                    let linear = if c <= 0.04045 {
                        c / 12.92
                    } else {
                        ((c + 0.055) / 1.055).powf(2.4)
                    };
                    (linear * 255.0).round().clamp(0.0, 255.0) as u8
                } else {
                    value
                }
            };
            let (r, g, b) = (convert(r), convert(g), convert(b));
            let out = (y * width + x) * 3;
            gpu_rgb[out] = r;
            gpu_rgb[out + 1] = g;
            gpu_rgb[out + 2] = b;
            if b > r.saturating_add(15) && b > 140 {
                sky_sum[0] += r as u64;
                sky_sum[1] += g as u64;
                sky_sum[2] += b as u64;
                sky_pixels += 1;
            }
        }
    }
    let background = if sky_pixels > 0 {
        [
            (sky_sum[0] / sky_pixels as u64) as u8,
            (sky_sum[1] / sky_pixels as u64) as u8,
            (sky_sum[2] / sky_pixels as u64) as u8,
        ]
    } else {
        [135, 180, 235]
    };
    let options = RenderOptions {
        background,
        fog_start: 1e9,
        fog_end: 2e9,
        near: 0.08,
        time: image.globals.time,
        animate: image.globals.animate,
        cull_back: true,
        sort_translucent: false,
        underwater: false,
    };
    let mut options_a = options.clone();
    options_a.background = [0, 0, 255];
    let mut options_b = options.clone();
    options_b.background = [0, 255, 0];
    let mut sorted_mesh: GpuChunkMesh = (*chunk.mesh).clone();
    sorted_mesh.sort_translucent(&image.camera);
    let meshes: &[GpuChunkMesh] = std::slice::from_ref(&sorted_mesh);
    let reference = render_gpu_meshes(meshes, &image.camera, width, height, &options, atlas);
    let reference_a = render_gpu_meshes(meshes, &image.camera, width, height, &options_a, atlas);
    let reference_b = render_gpu_meshes(meshes, &image.camera, width, height, &options_b, atlas);
    let mut opaque = vec![false; pixels];
    let mut translucent = vec![false; pixels];
    for y in 0..height {
        for x in 0..width {
            let index = (y * width + x) * 3;
            let a = &reference_a.rgb[index..index + 3];
            let b = &reference_b.rgb[index..index + 3];
            let is_background = a == [0, 0, 255] && b == [0, 255, 0];
            if a == b && !is_background {
                opaque[y * width + x] = true;
            } else if a != b && !is_background {
                translucent[y * width + x] = true;
            }
        }
    }
    let erode = |mask: &[bool]| -> Vec<bool> {
        let mut out = vec![false; pixels];
        for y in 1..height.saturating_sub(1) {
            for x in 1..width.saturating_sub(1) {
                let i = y * width + x;
                if mask[i] && mask[i - 1] && mask[i + 1] && mask[i - width] && mask[i + width] {
                    out[i] = true;
                }
            }
        }
        out
    };
    let opaque_mask = erode(&opaque);
    let translucent_mask = erode(&translucent);
    let measure = |mask: &[bool], tolerance: u8| -> (usize, f64, u8, f64) {
        let mut count = 0usize;
        let mut sum = 0f64;
        let mut max = 0u8;
        let mut within = 0usize;
        for y in 0..height {
            for x in 0..width {
                let i = y * width + x;
                if !mask[i] {
                    continue;
                }
                let index = i * 3;
                let dr = reference.rgb[index].abs_diff(gpu_rgb[index]);
                let dg = reference.rgb[index + 1].abs_diff(gpu_rgb[index + 1]);
                let db = reference.rgb[index + 2].abs_diff(gpu_rgb[index + 2]);
                let pixel_max = dr.max(dg).max(db);
                sum += (dr as f64 + dg as f64 + db as f64) / 3.0;
                max = max.max(pixel_max);
                if pixel_max <= tolerance {
                    within += 1;
                }
                count += 1;
            }
        }
        let mean = if count > 0 { sum / count as f64 } else { 0.0 };
        let pct = if count > 0 {
            within as f64 * 100.0 / count as f64
        } else {
            0.0
        };
        (count, mean, max, pct)
    };
    let (opaque_pixels, opaque_mean_diff, opaque_max_diff, opaque_within_25) =
        measure(&opaque_mask, 25);
    let (translucent_pixels, translucent_mean_diff, translucent_max_diff, translucent_within_40) =
        measure(&translucent_mask, 40);
    Ok(GpuReferenceStats {
        opaque_pixels,
        opaque_mean_diff,
        opaque_max_diff,
        opaque_within_25,
        translucent_pixels,
        translucent_mean_diff,
        translucent_max_diff,
        translucent_within_40,
        background,
        sky_pixels,
    })
}

struct SavedExportSummary {
    exported: usize,
    skipped: usize,
    failed: usize,
    structure_lists: usize,
    manifest: String,
}

enum SavedExportEvent {
    Progress { done: usize, total: usize },
    Done(Result<SavedExportSummary, String>),
}

fn analyze_gpu_readback(
    image: &ReadbackImage,
) -> (usize, usize, usize, usize, usize, usize, usize) {
    let mut green = 0usize;
    let mut green_sky = 0usize;
    let mut green_core = 0usize;
    let mut white = 0usize;
    let mut sky = 0usize;
    let mut magenta = 0usize;
    let mut cyan = 0usize;
    for y in 0..image.height {
        let row = (y * image.bytes_per_row) as usize;
        for x in 0..image.width {
            let index = row + (x * 4) as usize;
            if index + 3 >= image.pixels.len() {
                continue;
            }
            let (r, g, b) = if image.bgra {
                (
                    image.pixels[index + 2],
                    image.pixels[index + 1],
                    image.pixels[index],
                )
            } else {
                (
                    image.pixels[index],
                    image.pixels[index + 1],
                    image.pixels[index + 2],
                )
            };
            let is_green = g > r.saturating_add(10) && g > b.saturating_add(10);
            if is_green {
                green += 1;
                if b > 105 {
                    green_sky += 1;
                } else {
                    green_core += 1;
                }
            }
            let max = r.max(g).max(b);
            let min = r.min(g).min(b);
            if r > 170 && g > 170 && b > 170 && max - min < 30 {
                white += 1;
            }
            if b > r.saturating_add(15) && b > 140 {
                sky += 1;
            }
            if r > 170 && b > 170 && g < 100 {
                magenta += 1;
            }
            if g > 170 && b > 170 && r < 90 {
                cyan += 1;
            }
        }
    }
    (green, green_sky, green_core, white, sky, magenta, cyan)
}

fn batch_export_saved(
    entries: Vec<SavedSeed>,
    out_dir: PathBuf,
    chunksize: u32,
    mut progress: impl FnMut(usize, usize),
) -> Result<SavedExportSummary, String> {
    std::fs::create_dir_all(&out_dir).map_err(|err| err.to_string())?;
    let mut rows = Vec::new();
    let mut exported = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    let mut structure_lists = 0usize;
    for (index, entry) in entries.iter().enumerate() {
        let mut row = serde_json::to_value(entry).unwrap_or(serde_json::Value::Null);
        if entry.edition != Edition::Java {
            skipped += 1;
            if let Some(object) = row.as_object_mut() {
                object.insert("png".to_string(), serde_json::Value::Null);
                object.insert(
                    "status".to_string(),
                    serde_json::json!("skipped: PNG export needs a Java version"),
                );
                object.insert("structures".to_string(), serde_json::json!(0));
                object.insert(
                    "structure_status".to_string(),
                    serde_json::json!("skipped: structure list needs a Java version"),
                );
                object.insert("structure_file".to_string(), serde_json::Value::Null);
            }
            rows.push(row);
            progress(index + 1, entries.len());
            continue;
        }
        let slug = export_slug(&entry.name);
        let png_path = out_dir.join(format!("{:02}-{}.png", index + 1, slug));
        let position = entry
            .position
            .map(|value| (value[0] as i64, value[2] as i64))
            .unwrap_or((0, 0));
        let config = ExportConfig {
            seed_text: entry.seed.clone(),
            version: entry.version.clone(),
            dimension: entry.dimension,
            chunksize,
            pos: position,
            out: Some(png_path.clone()),
            scale: None,
            cache_dir: None,
            jars_dir: None,
            server_jar: None,
            client_jar: None,
            allow_download: false,
            threads: Some(2),
        };
        let status = match export(&config, |_| {}) {
            Ok(summary) if summary.failed.is_empty() && !summary.exported.is_empty() => {
                exported += 1;
                "exported".to_string()
            }
            Ok(summary) => {
                failed += 1;
                format!(
                    "failed: {} skipped, {} failed",
                    summary.skipped.len(),
                    summary.failed.len()
                )
            }
            Err(err) => {
                failed += 1;
                format!("failed: {err}")
            }
        };
        let center = entry
            .position
            .map(|value| [value[0], value[2]])
            .unwrap_or([0.0, 0.0]);
        let structures_path = out_dir.join(format!("{:02}-{}-structures.json", index + 1, slug));
        let (structure_count, structure_status) = match structure_rows_for_saved_seed(
            &entry.version,
            &entry.seed,
            entry.dimension,
            center,
            512.0,
            5,
        ) {
            Ok(rows) => {
                let body = batch_structure_rows_json(&rows);
                match std::fs::write(&structures_path, body) {
                    Ok(()) => {
                        structure_lists += 1;
                        (rows.len(), "ok".to_string())
                    }
                    Err(err) => (0, format!("failed: {err}")),
                }
            }
            Err(err) => (0, format!("failed: {err}")),
        };
        if let Some(object) = row.as_object_mut() {
            object.insert(
                "png".to_string(),
                serde_json::json!(png_path.display().to_string()),
            );
            object.insert("status".to_string(), serde_json::json!(status));
            object.insert("structures".to_string(), serde_json::json!(structure_count));
            object.insert(
                "structure_status".to_string(),
                serde_json::json!(structure_status),
            );
            object.insert(
                "structure_file".to_string(),
                serde_json::json!(if structure_status == "ok" {
                    serde_json::json!(structures_path.display().to_string())
                } else {
                    serde_json::Value::Null
                }),
            );
        }
        rows.push(row);
        progress(index + 1, entries.len());
    }
    let manifest_path = out_dir.join("batch-manifest.json");
    let manifest = serde_json::to_string_pretty(&serde_json::json!({
        "version": 1,
        "entries": rows,
    }))
    .map_err(|err| err.to_string())?;
    std::fs::write(&manifest_path, manifest).map_err(|err| err.to_string())?;
    Ok(SavedExportSummary {
        exported,
        skipped,
        failed,
        structure_lists,
        manifest: manifest_path.display().to_string(),
    })
}

struct AutoplayEntitySource {
    entities: Vec<SimpleEntity>,
}

impl VoxelSource for AutoplayEntitySource {
    fn chunk_origin(&self) -> (i64, i64) {
        (0, 0)
    }

    fn min_y(&self) -> i32 {
        0
    }

    fn height(&self) -> i32 {
        8
    }

    fn voxel(&self, _local_x: i32, _y: i32, _local_z: i32) -> Option<VoxelBlock> {
        None
    }

    fn entities(&self) -> &[SimpleEntity] {
        &self.entities
    }
}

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
    about_open: bool,
    shortcuts_open: bool,
    saved_seeds: SavedSeeds,
    saved_seed_edit: Option<(usize, String)>,
    saved_seeds_message: String,
    saved_seeds_io_path: String,
    pending_saved_position: Option<[f64; 3]>,
    autoplay_entities: bool,
    autoplay_entity_chunk: Option<RenderChunk>,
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
    map: MapState,
    map_relief: bool,
    map_slime: bool,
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
    fog_enabled: bool,
    animations: bool,
    lighting_mode: LightingMode,
    continuous: bool,
    show_fps: bool,
    y_slider: i32,
    applied_cut: Option<i32>,
    gpu_stats: Arc<Mutex<GpuStats>>,
    pins: Vec<Pin>,
    pin_name: String,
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
        });
        Self {
            autoplay,
            about_open: false,
            shortcuts_open: false,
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
            panel: PanelKind::World,
            panel_open: false,
            streamer: ChunkStreamer::new(),
            stream_status: StreamStatus::default(),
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
            map: MapState::new(),
            map_relief: true,
            map_slime: false,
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
            fov: 62.0,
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
            view_distance: 4,
            lod_enabled: true,
            fog_enabled: true,
            animations: true,
            lighting_mode: LightingMode::Full15,
            continuous: true,
            show_fps: true,
            y_slider: 80,
            applied_cut: None,
            gpu_stats: shared_stats,
            pins: Vec::new(),
            pin_name: String::new(),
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
            goto_x: 0.0,
            goto_y: 80.0,
            goto_z: 0.0,
            goto_cx: 0,
            goto_cz: 0,
            goto_history: Vec::new(),
            camera_bookmarks: Vec::new(),
            bookmark_index: 0,
            show_player_marker: false,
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
        }
    }

    fn jar_path_for(version_id: &str) -> PathBuf {
        let candidates = server_jar_candidates(version_id);
        candidates
            .iter()
            .find(|path| path.exists())
            .cloned()
            .or_else(|| candidates.into_iter().next())
            .unwrap_or_else(|| {
                default_cache_dir()
                    .join(version_id)
                    .join(format!("server-{version_id}.jar"))
            })
    }

    fn jar_path(&self) -> PathBuf {
        Self::jar_path_for(&self.version_key)
    }

    fn current_entry(&self) -> Option<&'static VersionEntry> {
        find(self.edition, &self.version_key)
    }

    fn is_terrain_version(&self) -> bool {
        self.edition == Edition::Java
            && self
                .current_entry()
                .is_some_and(|entry| entry.backend == "chunker-worldgen")
    }

    fn poll_structure_inventory(&mut self) -> bool {
        let mut changed = false;
        let mut keep = Vec::new();
        for rx in self.structure_inventory_rx.drain(..) {
            let mut done = false;
            loop {
                match rx.try_recv() {
                    Ok((key, result)) => {
                        self.structure_inventory_pending.remove(&key);
                        self.structure_inventory_cache.insert(key, result);
                        changed = true;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        done = true;
                        break;
                    }
                }
            }
            if !done {
                keep.push(rx);
            }
        }
        self.structure_inventory_rx = keep;
        changed
    }

    fn available_structures(
        &mut self,
        entry: Option<&'static VersionEntry>,
    ) -> (Vec<StructureKind>, Option<String>) {
        let Some(entry) = entry else {
            return (Vec::new(), None);
        };
        self.poll_structure_inventory();
        if entry.backend != "chunker-worldgen" {
            let mut available = supported_structures(entry);
            available.push(StructureKind::WorldSpawn);
            return (
                available,
                Some(format!(
                    "Java {} lists only Cubiomes finder entries valid for that version, plus the approximate Cubiomes spawn estimate. World Spawn is not a structure. Amethyst Geode, Dungeon, Ravine, Blue Ice Iceberg, Desert Well, End Gateway and End Island are not searchable Java structures.",
                    entry.id
                )),
            );
        }
        let jar = server_jar_candidates(entry.id).into_iter().find(|path| {
            std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() >= 22)
        });
        let key = match &jar {
            Some(path) => format!(
                "{}:{}:{}",
                entry.id,
                path.display(),
                std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
            ),
            None => format!("{}:missing", entry.id),
        };
        if let Some(cached) = self.structure_inventory_cache.get(&key) {
            return cached.clone();
        }
        if let Some(jar) = jar {
            if !self.structure_inventory_pending.contains(&key) {
                self.structure_inventory_pending.insert(key.clone());
                let id = entry.id;
                let cache = default_cache_dir();
                let (tx, rx) = mpsc::channel();
                self.structure_inventory_rx.push(rx);
                thread::spawn(move || {
                    let outcome = McVersion::parse(id)
                        .ok_or_else(|| format!("unsupported chunker version {id}"))
                        .and_then(|version| {
                            let data =
                                Java263Data::open_version(&cache, version, Some(&jar), false, None)
                                    .map_err(|err| format!("{err:#}"))?;
                            let inventory = data
                                .structure_inventory()
                                .map_err(|err| format!("{err:#}"))?;
                            let mut kinds: Vec<StructureKind> =
                                inventory.into_iter().map(|detail| detail.kind).collect();
                            kinds.push(StructureKind::WorldSpawn);
                            Ok(kinds)
                        });
                    let result = match outcome {
                        Ok(kinds) => (
                            kinds,
                            Some(format!(
                                "Java {id} lists only structure families present in the loaded official server jar data, with spacing, separation, salt, sets, biomes, frequency and height rules read from that jar, plus the exact jar world spawn point. Amethyst Geode, Dungeon, Ravine and Blue Ice Iceberg are not searchable Java structures; no fake positions are returned."
                            )),
                        ),
                        Err(message) => (Vec::new(), Some(message)),
                    };
                    let _ = tx.send((key, result));
                });
            }
            return (
                Vec::new(),
                Some(format!(
                    "Loading structure inventory from the official {} server jar...",
                    entry.id
                )),
            );
        }
        let result = (
            Vec::new(),
            Some(format!(
                "No official {} server jar is cached yet. Press Load or open World and press Download official jars to list the structure families present in that jar data.",
                entry.id
            )),
        );
        self.structure_inventory_cache.insert(key, result.clone());
        result
    }

    fn textures_loading(&self) -> bool {
        self.textures_rx.is_some()
    }

    fn load_progress_fraction(&self) -> f32 {
        let near = if self.stream_status.near_total > 0 {
            self.stream_status.near_loaded as f32 / self.stream_status.near_total as f32
        } else {
            0.0
        };
        let lod = if self.stream_status.lod_total > 0 {
            self.stream_status.lod_loaded as f32 / self.stream_status.lod_total as f32
        } else {
            near
        };
        (near * 0.65 + lod * 0.35).clamp(0.0, 1.0)
    }

    fn textures_ready(&self) -> bool {
        self.textures_tried
            && self.textures_rx.is_none()
            && self.textures_version.as_deref() == Some(self.version_key.as_str())
    }

    fn client_jar_path_for(version_id: &str) -> Option<PathBuf> {
        client_jar_ready(version_id)
    }

    fn begin_texture_load(&mut self, ctx: &egui::Context) {
        if self.textures_rx.is_some()
            || (self.textures_tried
                && self.textures_version.as_deref() == Some(self.version_key.as_str()))
        {
            return;
        }
        self.textures_tried = true;
        self.textures_version = Some(self.version_key.clone());
        let live_edition = self.edition;
        let version_id = self.version_key.clone();
        let client_jar = if live_edition == Edition::Java {
            Self::client_jar_path_for(&version_id)
        } else {
            None
        };
        let (tx, rx) = mpsc::channel();
        self.textures_rx = Some(rx);
        let _ = thread::Builder::new()
            .name("mcseedr-textures".to_string())
            .spawn(move || {
                let loaded = client_jar
                    .as_deref()
                    .and_then(BlockTextures::load_from_client_jar)
                    .or_else(BlockTextures::load);
                let _ = tx.send(loaded);
            });
        ctx.request_repaint();
    }

    fn apply_textures(&mut self, textures: Option<Arc<BlockTextures>>) {
        if let Some(textures) = textures {
            self.atlas = Some(Arc::new(textures.atlas.clone()));
            self.texture_source = Some(textures.source.clone());
            self.textures = Some(textures);
        }
    }

    fn request_view_screenshot(&mut self, ctx: &egui::Context) {
        if self.screenshot_busy || !self.world_active {
            return;
        }
        self.screenshot_busy = true;
        self.screenshot_message = Some("Saving screenshot...".to_string());
        let dir = default_export_dir().join("screenshots");
        let seed = self.seed_text.trim().to_string();
        let version = self.version_key.clone();
        let repaint = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.screenshot_rx = Some(rx);
        ctx.request_screenshot(move |image| {
            let message = match save_color_image_png(&image, &dir, &seed, &version) {
                Ok(path) => format!("Screenshot saved: {}", path.display()),
                Err(err) => format!("Screenshot failed: {err}"),
            };
            let _ = tx.send(message);
            repaint.request_repaint();
        });
        ctx.request_repaint();
    }

    fn start_update_check(&mut self, silent: bool, ctx: &egui::Context) {
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        self.update_silent = silent;
        if !silent {
            self.update_result = Some("Checking GitHub...".to_string());
        }
        self.update_available = false;
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        thread::spawn(move || {
            let result = check_for_updates(env!("CARGO_PKG_VERSION"));
            let _ = tx.send(result);
        });
        ctx.request_repaint();
    }

    fn startup(&mut self, ctx: &egui::Context) {
        if self.update_on_launch {
            self.start_update_check(true, ctx);
        }
        if self.is_terrain_version() && jar_file_ready(&self.jar_path()) {
            if self.textures_ready() {
                self.start_load(ctx, false);
            } else {
                self.pending_start_load = true;
                self.begin_texture_load(ctx);
            }
        } else if self.is_terrain_version() {
            self.load_error = Some(format!(
                "No {} data at {}. Press Load to download the official server jar into the local cache.",
                self.version_key,
                self.jar_path().display()
            ));
        }
        self.refresh_map_key(ctx);
    }

    fn build_autoplay_entity_chunk(&self) -> Option<RenderChunk> {
        let atlas = self.atlas.as_ref()?;
        let mapping = atlas.mapping();
        let source = AutoplayEntitySource {
            entities: vec![
                SimpleEntity {
                    kind: "slime".to_string(),
                    x: 6.5,
                    y: 120.0,
                    z: 8.5,
                    yaw: 0.0,
                },
                SimpleEntity {
                    kind: "phantom".to_string(),
                    x: 8.5,
                    y: 120.0,
                    z: 8.5,
                    yaw: 0.0,
                },
                SimpleEntity {
                    kind: "ghast".to_string(),
                    x: 10.5,
                    y: 120.0,
                    z: 8.5,
                    yaw: 0.0,
                },
            ],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&source),
            None,
            None,
            None,
            None,
        ];
        let mesh = mesh_gpu_chunk(
            &sources,
            &GpuMeshOptions {
                max_y: None,
                lod_step: 1,
                mapping: Some(mapping),
                lighting: LightingMode::Simple,
                entity_variant: 0,
            },
        );
        Some(RenderChunk {
            id: u64::MAX - 17,
            origin: [0.0, 0.0, 0.0],
            bounds_min: mesh.bounds_min,
            bounds_max: mesh.bounds_max,
            mesh: Arc::new(mesh),
        })
    }

    fn saved_position(&self) -> [f64; 3] {
        match self.camera_mode {
            CameraMode::Orbit => self.orbit_goal_target,
            CameraMode::Fly => self.fly_pos,
            CameraMode::Walk => self.walk_pos,
        }
    }

    fn start_saved_batch_export(&mut self, ctx: &egui::Context) {
        if self.saved_export_running {
            return;
        }
        if self.saved_seeds.entries.is_empty() {
            self.saved_export_message = "No saved seeds to export".to_string();
            return;
        }
        let entries = self.saved_seeds.entries.clone();
        let out_text = self.saved_export_out.trim().to_string();
        let out_dir = if out_text.is_empty() {
            default_export_dir().join("saved-seeds-export")
        } else {
            PathBuf::from(&out_text)
        };
        self.saved_export_out = out_text;
        let (tx, rx) = mpsc::channel();
        self.saved_export_rx = Some(rx);
        self.saved_export_running = true;
        self.saved_export_message = format!("Exporting {} saved seeds...", entries.len());
        let spawn = thread::Builder::new()
            .name("mcseedr-saved-export".to_string())
            .spawn(move || {
                let result = batch_export_saved(entries, out_dir, 4, |done, total| {
                    let _ = tx.send(SavedExportEvent::Progress { done, total });
                });
                let _ = tx.send(SavedExportEvent::Done(result));
            });
        if let Err(err) = spawn {
            self.saved_export_running = false;
            self.saved_export_rx = None;
            self.saved_export_message = format!("Could not start batch export: {err}");
        }
        ctx.request_repaint();
    }

    fn persist_saved_seeds(&mut self) {
        self.saved_seeds_message = match self.saved_seeds.save() {
            Ok(()) => format!("Saved seeds file: {}", self.saved_seeds.path.display()),
            Err(err) => format!("Could not write saved seeds file: {err}"),
        };
    }

    fn save_current_seed(&mut self) {
        let seed = self.seed_text.trim().to_string();
        if seed.is_empty() {
            self.copy_message = "Seed is empty".to_string();
            return;
        }
        let entry = SavedSeed {
            name: seed.clone(),
            seed,
            edition: self.edition,
            version: self.version_key.clone(),
            dimension: self.dimension,
            position: Some(self.saved_position()),
        };
        let (_, added) = self.saved_seeds.add(entry);
        self.persist_saved_seeds();
        self.copy_message = if added {
            "Seed saved".to_string()
        } else {
            "Seed updated".to_string()
        };
    }

    fn load_saved_seed(&mut self, index: usize, ctx: &egui::Context) {
        let Some(entry) = self.saved_seeds.get(index).cloned() else {
            return;
        };
        self.edition = entry.edition;
        self.version_key = entry.version.clone();
        self.seed_text = entry.seed.clone();
        self.dimension = entry.dimension;
        self.pending_saved_position = entry.position;
        self.start_load(ctx, true);
        self.copy_message = format!("Loaded saved seed {}", entry.name);
    }

    fn start_load(&mut self, ctx: &egui::Context, allow_download: bool) {
        self.load_error = None;
        self.download_message = None;
        let saved_position = self.pending_saved_position.take();
        let seed = match Seed::parse(self.edition, self.seed_text.trim()) {
            Ok(seed) => seed,
            Err(err) => {
                self.load_error = Some(err.to_string());
                return;
            }
        };
        let seed_label = self.seed_text.trim().to_string();
        if !seed_label.is_empty() {
            self.recent_seeds.retain(|existing| existing != &seed_label);
            self.recent_seeds.insert(0, seed_label);
            self.recent_seeds.truncate(12);
        }
        if self.is_terrain_version() {
            if jar_file_ready(&self.jar_path()) {
                if !self.textures_ready() {
                    self.begin_texture_load(ctx);
                    self.pending_start_load = true;
                    self.pending_saved_position = saved_position;
                    ctx.request_repaint();
                    self.refresh_map_key(ctx);
                    return;
                }
                let cache = default_cache_dir();
                self.streamer.begin(
                    seed,
                    self.dimension,
                    self.version_key.clone(),
                    cache,
                    self.jar_path(),
                    self.textures.clone(),
                );
                self.world_active = true;
                self.reset_camera_home();
                self.pending_auto_y = true;
                if let Some(position) = saved_position {
                    self.orbit_target = position;
                    self.orbit_goal_target = position;
                    self.pending_auto_y = false;
                    match self.camera_mode {
                        CameraMode::Orbit => {}
                        CameraMode::Fly => self.sync_fly_from_orbit(),
                        CameraMode::Walk => self.sync_walk_from_orbit(),
                    }
                }
                self.cancel_search();
                self.struct_results.clear();
                self.find_results.clear();
                self.struct_note.clear();
                self.find_note.clear();
                ctx.request_repaint();
            } else if allow_download && self.download_rx.is_none() {
                let cache = default_cache_dir();
                let version_id = self.version_key.clone();
                let (tx, rx) = mpsc::channel();
                let _ = thread::spawn(move || {
                    let version = McVersion::parse(&version_id);
                    let result = match version {
                        Some(version) => {
                            Java263Data::open_version(&cache, version, None, true, None)
                        }
                        None => Err(anyhow::anyhow!("unsupported chunker version {version_id}")),
                    }
                    .map(|_| ())
                    .map_err(|err| format!("{err:#}"));
                    let _ = tx.send(result);
                });
                self.download_rx = Some(rx);
                self.downloading = true;
                self.download_message = Some(format!(
                    "Downloading the official {} server jar into the local cache...",
                    self.version_key
                ));
                ctx.request_repaint();
            } else if !allow_download {
                self.load_error = Some(missing_jar_message(&self.version_key, &self.jar_path()));
            }
            self.refresh_map_key(ctx);
        } else {
            self.streamer.stop();
            self.world_active = false;
            self.refresh_map_key(ctx);
        }
    }

    fn apply_world_change(&mut self, ctx: &egui::Context, reset_camera: bool) {
        self.load_error = None;
        if self.is_terrain_version() {
            if !self.textures_ready() {
                self.begin_texture_load(ctx);
                self.pending_apply_world = Some(reset_camera);
                ctx.request_repaint();
                return;
            }
            if jar_file_ready(&self.jar_path()) {
                if let Ok(seed) = Seed::parse(Edition::Java, self.seed_text.trim()) {
                    let cache = default_cache_dir();
                    self.streamer.begin(
                        seed,
                        self.dimension,
                        self.version_key.clone(),
                        cache,
                        self.jar_path(),
                        self.textures.clone(),
                    );
                    self.world_active = true;
                } else {
                    self.streamer.stop();
                    self.world_active = false;
                }
            } else {
                self.streamer.stop();
                self.world_active = false;
            }
            if reset_camera {
                self.reset_camera_home();
                self.pending_auto_y = true;
            }
        } else {
            self.streamer.stop();
            self.world_active = false;
        }
        self.cancel_search();
        self.struct_results.clear();
        self.find_results.clear();
        self.struct_note.clear();
        self.find_note.clear();
        self.refresh_map_key(ctx);
        ctx.request_repaint();
    }

    fn cancel_search(&mut self) {
        self.search_next_id += 1;
        self.search_active_id = self.search_next_id;
        self.search_loading = false;
        self.search_rx = None;
    }

    fn reset_camera_home(&mut self) {
        let target = match self.dimension {
            Dimension::Overworld => [0.5, 80.0, 0.5],
            Dimension::Nether => [0.5, 80.0, 0.5],
            Dimension::End => [0.5, 72.0, 0.5],
        };
        let distance = 96.0 + (self.view_distance - 4) as f64 * 12.0;
        self.orbit_target = target;
        self.orbit_goal_target = target;
        self.orbit_yaw = 35.0;
        self.orbit_goal_yaw = 35.0;
        self.orbit_pitch = 58.0;
        self.orbit_goal_pitch = 58.0;
        self.orbit_distance = distance;
        self.orbit_goal_distance = distance;
        self.camera_mode = CameraMode::Orbit;
        self.pending_auto_y = true;
        self.sync_fly_from_orbit();
        self.sync_walk_from_fly();
    }

    fn orbit_max_distance(&self) -> f64 {
        let radius = self.view_distance.clamp(1, 8) as f64;
        let center = self.focus_chunk();
        let cx = center.x as f64;
        let cz = center.z as f64;
        let min_x = (cx - radius).div_euclid(2.0) * 2.0;
        let max_x = ((cx + radius).div_euclid(2.0) + 1.0) * 2.0 - 1.0;
        let min_z = (cz - radius).div_euclid(2.0) * 2.0;
        let max_z = ((cz + radius).div_euclid(2.0) + 1.0) * 2.0 - 1.0;
        let reach = (cx - min_x)
            .abs()
            .max((max_x - cx).abs())
            .max((cz - min_z).abs())
            .max((max_z - cz).abs());
        let half = (reach + radius + 1.0) * 16.0 + 8.0;
        let half_fov = (self.fov * 0.5).to_radians();
        let pitch = self.orbit_goal_pitch.to_radians();
        let horizon_ray = pitch - half_fov;
        let vertical_factor = if horizon_ray > 0.05 {
            pitch.sin() / horizon_ray.tan() - pitch.cos()
        } else {
            1.0
        };
        let horizontal_factor = half_fov.tan() * 1.6;
        let factor = vertical_factor.max(horizontal_factor).max(0.2);
        (half * 0.86 / factor).clamp(120.0, 340.0)
    }

    fn orbit_eye(&self) -> [f64; 3] {
        let yaw = self.orbit_yaw.to_radians();
        let pitch = self.orbit_pitch.clamp(-89.0, 89.0).to_radians();
        let horizontal = self.orbit_distance * pitch.cos();
        [
            self.orbit_target[0] + horizontal * yaw.sin(),
            self.orbit_target[1] + self.orbit_distance * pitch.sin(),
            self.orbit_target[2] + horizontal * yaw.cos(),
        ]
    }

    fn fly_forward(&self) -> [f64; 3] {
        let yaw = self.fly_yaw.to_radians();
        let pitch = self.fly_pitch.to_radians();
        [
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
        ]
    }

    fn walk_eye(&self) -> [f64; 3] {
        [self.walk_pos[0], self.walk_pos[1] + 1.62, self.walk_pos[2]]
    }

    fn walk_forward(&self) -> [f64; 3] {
        let yaw = self.walk_yaw.to_radians();
        let pitch = self.walk_pitch.to_radians();
        [
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
        ]
    }

    fn sync_fly_from_orbit(&mut self) {
        let eye = self.orbit_eye();
        self.fly_pos = eye;
        self.fly_yaw = self.orbit_yaw + 180.0;
        self.fly_pitch = -self.orbit_pitch;
    }

    fn sync_orbit_from_fly(&mut self) {
        let forward = self.fly_forward();
        let target = [
            self.fly_pos[0] + forward[0] * self.orbit_distance,
            self.fly_pos[1] + forward[1] * self.orbit_distance,
            self.fly_pos[2] + forward[2] * self.orbit_distance,
        ];
        self.orbit_target = target;
        self.orbit_goal_target = target;
        self.orbit_yaw = self.fly_yaw + 180.0;
        self.orbit_goal_yaw = self.orbit_yaw;
        self.orbit_pitch = -self.fly_pitch;
        self.orbit_goal_pitch = self.orbit_pitch;
    }

    fn sync_walk_from_fly(&mut self) {
        self.walk_pos = [self.fly_pos[0], self.fly_pos[1] - 1.62, self.fly_pos[2]];
        self.walk_yaw = self.fly_yaw;
        self.walk_pitch = self.fly_pitch.clamp(-89.0, 89.0);
        self.walk_vel_y = 0.0;
        self.walk_on_ground = false;
    }

    fn sync_fly_from_walk(&mut self) {
        self.fly_pos = self.walk_eye();
        self.fly_yaw = self.walk_yaw;
        self.fly_pitch = self.walk_pitch;
    }

    fn sync_orbit_from_walk(&mut self) {
        self.sync_fly_from_walk();
        self.sync_orbit_from_fly();
    }

    fn sync_walk_from_orbit(&mut self) {
        self.sync_fly_from_orbit();
        self.sync_walk_from_fly();
    }

    fn camera_eye_target(&self) -> ([f64; 3], [f64; 3]) {
        match self.camera_mode {
            CameraMode::Orbit => (self.orbit_eye(), self.orbit_target),
            CameraMode::Fly => {
                let forward = self.fly_forward();
                (
                    self.fly_pos,
                    [
                        self.fly_pos[0] + forward[0],
                        self.fly_pos[1] + forward[1],
                        self.fly_pos[2] + forward[2],
                    ],
                )
            }
            CameraMode::Walk => {
                let eye = self.walk_eye();
                let forward = self.walk_forward();
                (
                    eye,
                    [
                        eye[0] + forward[0],
                        eye[1] + forward[1],
                        eye[2] + forward[2],
                    ],
                )
            }
        }
    }

    fn focus_block(&self) -> [f64; 3] {
        match self.camera_mode {
            CameraMode::Orbit => self.orbit_target,
            CameraMode::Fly => {
                let forward = self.fly_forward();
                [
                    self.fly_pos[0] + forward[0] * 56.0,
                    self.fly_pos[1] + forward[1] * 56.0,
                    self.fly_pos[2] + forward[2] * 56.0,
                ]
            }
            CameraMode::Walk => {
                let eye = self.walk_eye();
                let forward = self.walk_forward();
                [
                    eye[0] + forward[0] * 56.0,
                    eye[1] + forward[1] * 56.0,
                    eye[2] + forward[2] * 56.0,
                ]
            }
        }
    }

    fn focus_chunk(&self) -> ChunkPos {
        let focus = self.focus_block();
        ChunkPos::new(
            (focus[0].floor() as i64).div_euclid(16),
            (focus[2].floor() as i64).div_euclid(16),
        )
    }

    fn effective_cut(&self) -> Option<i32> {
        self.applied_cut
    }

    fn fly_move_axis(&mut self, axis: usize, delta: f64) {
        let mut pos = self.fly_pos;
        fly_move_axis_with(&mut pos, axis, delta, &|x, y, z| {
            self.streamer.is_solid(x, y, z)
        });
        self.fly_pos = pos;
    }

    fn walk_move_axis(&mut self, axis: usize, delta: f64) {
        let mut pos = self.walk_pos;
        let mut vel_y = self.walk_vel_y;
        let mut on_ground = self.walk_on_ground;
        walk_move_axis_with(
            &mut pos,
            &mut vel_y,
            &mut on_ground,
            axis,
            delta,
            &|x, y, z| self.streamer.is_solid(x, y, z),
        );
        self.walk_pos = pos;
        self.walk_vel_y = vel_y;
        self.walk_on_ground = on_ground;
    }

    fn tick_camera(&mut self, ctx: &egui::Context, dt: f64) {
        let keys = ui_keys(ctx);
        if self.camera_mode == CameraMode::Fly && !self.seed_focused {
            let mut move_dir = [0.0f64; 3];
            let yaw = self.fly_yaw.to_radians();
            let forward = self.fly_forward();
            let flat_forward = [yaw.sin(), 0.0, yaw.cos()];
            let right = [-yaw.cos(), 0.0, yaw.sin()];
            let mut active = false;
            if keys.forward {
                for axis in 0..3 {
                    move_dir[axis] += flat_forward[axis];
                }
                active = true;
            }
            if keys.back {
                for axis in 0..3 {
                    move_dir[axis] -= flat_forward[axis];
                }
                active = true;
            }
            if keys.right {
                for axis in 0..3 {
                    move_dir[axis] += right[axis];
                }
                active = true;
            }
            if keys.left {
                for axis in 0..3 {
                    move_dir[axis] -= right[axis];
                }
                active = true;
            }
            if keys.up {
                move_dir[1] += 1.0;
                active = true;
            }
            if keys.down {
                move_dir[1] -= 1.0;
                active = true;
            }
            if keys.boost && active {
                for axis in 0..3 {
                    move_dir[axis] += forward[axis] * 0.6;
                }
            }
            let length =
                (move_dir[0] * move_dir[0] + move_dir[1] * move_dir[1] + move_dir[2] * move_dir[2])
                    .sqrt();
            if length > 1e-6 {
                let speed = self.fly_speed * if keys.boost { 3.5 } else { 1.0 };
                let step = speed * dt / length;
                if self.fly_no_clip {
                    for axis in 0..3 {
                        self.fly_pos[axis] += move_dir[axis] * step;
                    }
                } else {
                    for (axis, delta) in move_dir.iter().enumerate() {
                        self.fly_move_axis(axis, delta * step);
                    }
                }
            }
        }
        if self.camera_mode == CameraMode::Walk && !self.seed_focused {
            if keys.up && self.walk_on_ground {
                self.walk_vel_y = 8.6;
                self.walk_on_ground = false;
            }
            let mut move_dir = [0.0f64; 2];
            let yaw = self.walk_yaw.to_radians();
            let flat_forward = [yaw.sin(), yaw.cos()];
            let right = [-yaw.cos(), yaw.sin()];
            if keys.forward {
                for axis in 0..2 {
                    move_dir[axis] += flat_forward[axis];
                }
            }
            if keys.back {
                for axis in 0..2 {
                    move_dir[axis] -= flat_forward[axis];
                }
            }
            if keys.right {
                for axis in 0..2 {
                    move_dir[axis] += right[axis];
                }
            }
            if keys.left {
                for axis in 0..2 {
                    move_dir[axis] -= right[axis];
                }
            }
            let length = (move_dir[0] * move_dir[0] + move_dir[1] * move_dir[1]).sqrt();
            if length > 1e-6 {
                let speed = if keys.boost { 5.6 } else { 4.3 };
                let step = speed * dt / length;
                self.walk_move_axis(0, move_dir[0] * step);
                self.walk_move_axis(2, move_dir[1] * step);
            }
            self.walk_vel_y = (self.walk_vel_y - 28.0 * dt).clamp(-60.0, 20.0);
            let was_ground = self.walk_on_ground;
            self.walk_on_ground = false;
            self.walk_move_axis(1, self.walk_vel_y * dt);
            if !self.walk_on_ground && was_ground && self.walk_vel_y <= 0.0 {
                self.walk_vel_y = 0.0;
            }
            if self.walk_pos[1] < -128.0 {
                self.walk_pos[1] = -128.0;
                self.walk_vel_y = 0.0;
            }
        }
        let blend = 1.0 - (-dt * 14.0).exp();
        if self.camera_mode == CameraMode::Orbit {
            let yaw_delta = ((self.orbit_goal_yaw - self.orbit_yaw + 540.0) % 360.0) - 180.0;
            self.orbit_yaw += yaw_delta * blend;
            self.orbit_pitch += (self.orbit_goal_pitch - self.orbit_pitch) * blend;
            let distance_blend = 1.0 - (-dt * 12.0).exp();
            self.orbit_distance +=
                (self.orbit_goal_distance - self.orbit_distance) * distance_blend;
            for axis in 0..3 {
                self.orbit_target[axis] +=
                    (self.orbit_goal_target[axis] - self.orbit_target[axis]) * blend;
            }
        }
        self.sync_unused_goals();
    }

    fn sync_unused_goals(&mut self) {
        if self.camera_mode == CameraMode::Fly {
            let forward = self.fly_forward();
            self.orbit_target = [
                self.fly_pos[0] + forward[0] * self.orbit_distance,
                self.fly_pos[1] + forward[1] * self.orbit_distance,
                self.fly_pos[2] + forward[2] * self.orbit_distance,
            ];
        }
    }

    fn camera_settled(&self) -> bool {
        if self.camera_mode != CameraMode::Orbit {
            return true;
        }
        let yaw_delta = ((self.orbit_goal_yaw - self.orbit_yaw + 540.0) % 360.0) - 180.0;
        yaw_delta.abs() < 0.05
            && (self.orbit_goal_pitch - self.orbit_pitch).abs() < 0.05
            && (self.orbit_goal_distance - self.orbit_distance).abs() < 0.05
            && (0..3)
                .all(|axis| (self.orbit_goal_target[axis] - self.orbit_target[axis]).abs() < 0.05)
    }

    fn finish_pending_texture_load(&mut self, ctx: &egui::Context) {
        if self.pending_start_load {
            self.pending_start_load = false;
            self.pending_apply_world = None;
            self.start_load(ctx, false);
        } else if let Some(reset) = self.pending_apply_world.take() {
            self.apply_world_change(ctx, reset);
        }
        ctx.request_repaint();
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        if let Some(rx) = self.screenshot_rx.take() {
            match rx.try_recv() {
                Ok(message) => {
                    self.screenshot_busy = false;
                    self.screenshot_message = Some(message);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.screenshot_rx = Some(rx);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.screenshot_busy = false;
                    self.screenshot_message = Some("Screenshot failed".to_string());
                }
            }
        }
        let texture_poll = self.textures_rx.as_ref().map(|rx| match rx.try_recv() {
            Ok(result) => Ok(Some(result)),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => Err(()),
        });
        match texture_poll {
            Some(Ok(Some(result))) => {
                self.textures_rx = None;
                self.apply_textures(result);
                self.finish_pending_texture_load(ctx);
            }
            Some(Err(())) => {
                self.textures_rx = None;
                self.finish_pending_texture_load(ctx);
            }
            _ => {}
        }
        if let Some(rx) = self.update_rx.take() {
            match rx.try_recv() {
                Ok(result) => {
                    self.update_checking = false;
                    match result {
                        Ok(info) => {
                            self.update_available = info.newer;
                            self.update_url = info.url;
                            self.update_result = Some(if info.newer {
                                format!(
                                    "Update available: {} (you have {})",
                                    info.latest_version.as_deref().unwrap_or("new release"),
                                    env!("CARGO_PKG_VERSION")
                                )
                            } else if let Some(latest) = &info.latest_version {
                                format!(
                                    "Up to date: latest tag or release is {} (you have {})",
                                    latest,
                                    env!("CARGO_PKG_VERSION")
                                )
                            } else if let Some(commit) = &info.commit {
                                format!(
                                    "No GitHub release or tag yet. Latest main commit: {commit}"
                                )
                            } else {
                                format!("Up to date: you have {}", env!("CARGO_PKG_VERSION"))
                            });
                        }
                        Err(message) => {
                            if !self.update_silent {
                                self.update_result =
                                    Some(format!("Could not check for updates: {message}"));
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.update_rx = Some(rx);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.update_checking = false;
                }
            }
        }
        if let Some(rx) = self.jars_rx.take() {
            let mut finished = false;
            loop {
                match rx.try_recv() {
                    Ok(JarsMessage::Progress(progress)) => {
                        self.jars_message = progress.message;
                        if progress.total > 0 {
                            self.jars_progress =
                                (progress.done as f32 / progress.total as f32).clamp(0.0, 1.0);
                        }
                    }
                    Ok(JarsMessage::Done(result)) => {
                        self.jars_downloading = false;
                        self.jars_progress = 1.0;
                        self.jars_rx = None;
                        match result {
                            Ok(summary) => {
                                self.jars_message = format!(
                                    "Jars ready in {} · {} downloaded · {} already present · {} not published · {} failed",
                                    default_jars_dir().display(),
                                    summary.downloaded,
                                    summary.existing,
                                    summary.skipped.len(),
                                    summary.failed.len()
                                );
                                self.jars_summary = Some(if !summary.failed.is_empty() {
                                    summary
                                        .failed
                                        .iter()
                                        .map(|(version, error)| format!("{version}: {error}"))
                                        .collect::<Vec<_>>()
                                        .join(" · ")
                                } else if !summary.skipped.is_empty() {
                                    let versions = summary
                                        .skipped
                                        .iter()
                                        .map(|(version, _)| version.as_str())
                                        .collect::<Vec<_>>()
                                        .join(", ");
                                    format!(
                                        "All available official jars are cached. Mojang publishes only a client jar for: {versions}."
                                    )
                                } else {
                                    "All supported official server and client jars are cached."
                                        .to_string()
                                });
                                if self.is_terrain_version() && jar_file_ready(&self.jar_path()) {
                                    if self.textures_ready() {
                                        self.start_load(ctx, false);
                                    } else {
                                        self.pending_start_load = true;
                                        self.begin_texture_load(ctx);
                                    }
                                }
                            }
                            Err(message) => {
                                self.jars_message = format!("Jar download failed: {message}");
                                self.jars_summary = None;
                            }
                        }
                        finished = true;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.jars_downloading = false;
                        self.jars_rx = None;
                        finished = true;
                        break;
                    }
                }
            }
            if !finished {
                self.jars_rx = Some(rx);
            }
        }
        if let Some(rx) = &self.download_rx {
            match rx.try_recv() {
                Ok(result) => {
                    self.download_rx = None;
                    self.downloading = false;
                    match result {
                        Ok(()) => {
                            self.download_message = Some(format!(
                                "{} data is stored in {}.",
                                self.version_key,
                                default_cache_dir().display()
                            ));
                            if self.is_terrain_version() {
                                self.start_load(ctx, false);
                            }
                        }
                        Err(message) => {
                            self.download_message = None;
                            self.load_error = Some(format!(
                                "Could not download the official {} server jar from Mojang. Check your internet connection and try again. Details: {message}",
                                self.version_key
                            ));
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.download_rx = None;
                    self.downloading = false;
                }
            }
        }
        if let Some(rx) = &self.spawn_rx {
            match rx.try_recv() {
                Ok(result) => {
                    self.spawn_rx = None;
                    match result {
                        Ok((x, y, z)) => {
                            self.spawn_error = None;
                            let dimension_changed = self.dimension != Dimension::Overworld;
                            self.dimension = Dimension::Overworld;
                            if dimension_changed && self.is_terrain_version() {
                                self.apply_world_change(ctx, false);
                            }
                            self.camera_mode = CameraMode::Orbit;
                            self.orbit_goal_target =
                                [x as f64 + 0.5, y as f64 + 2.0, z as f64 + 0.5];
                            self.orbit_goal_distance = 72.0;
                            record_goto(
                                &mut self.goto_history,
                                GotoHistoryEntry {
                                    dimension: Dimension::Overworld,
                                    x: x as f64 + 0.5,
                                    y: y as f64,
                                    z: z as f64 + 0.5,
                                },
                            );
                            self.goto_x = x as f64 + 0.5;
                            self.goto_y = y as f64;
                            self.goto_z = z as f64 + 0.5;
                            self.panel_open = false;
                            self.refresh_map_key(ctx);
                            ctx.request_repaint();
                        }
                        Err(message) => {
                            self.spawn_error = Some(format!("World spawn failed: {message}"));
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.spawn_rx = None;
                    self.spawn_error = Some("World spawn worker stopped unexpectedly.".to_string());
                }
            }
        }
        if let Some(rx) = &self.search_rx {
            match rx.try_recv() {
                Ok(done) => {
                    self.search_rx = None;
                    self.search_loading = false;
                    self.search_last_ms = done.elapsed_ms;
                    if done.id == self.search_active_id {
                        let error_slot = if done.find_mode {
                            &mut self.find_error
                        } else {
                            &mut self.struct_error
                        };
                        let rows_slot = if done.find_mode {
                            &mut self.find_results
                        } else {
                            &mut self.struct_results
                        };
                        let note_slot = if done.find_mode {
                            &mut self.find_note
                        } else {
                            &mut self.struct_note
                        };
                        match done.result {
                            Ok((dimension, rows)) => {
                                *error_slot = None;
                                let basis = if rows.iter().any(|row| row.status.contains("jar")) {
                                    "jar-derived structure start, placed by the piece pass"
                                } else {
                                    "biome-viable start, not block-confirmed"
                                };
                                *note_slot = format!(
                                    "{} {} in {} · {} · {:.0} ms",
                                    rows.len(),
                                    if rows.len() == 1 { "result" } else { "results" },
                                    dimension.label(),
                                    basis,
                                    done.elapsed_ms
                                );
                                *rows_slot = rows;
                                if !done.find_mode
                                    && self
                                        .autoplay
                                        .as_ref()
                                        .is_some_and(|autoplay| autoplay.stage == 2)
                                {
                                    self.request_view_screenshot(ctx);
                                }
                            }
                            Err(message) => {
                                *error_slot = Some(message);
                                rows_slot.clear();
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.search_rx = None;
                    self.search_loading = false;
                }
            }
        }
        if let Some(rx) = &self.compare_rx {
            match rx.try_recv() {
                Ok(done) => {
                    self.compare_rx = None;
                    self.compare_loading = false;
                    self.compare_note = format!("Compared both seeds in {:.0} ms", done.elapsed_ms);
                    self.compare_a = Some(done.result_a.map(|(_, rows)| rows));
                    self.compare_b = Some(done.result_b.map(|(_, rows)| rows));
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.compare_rx = None;
                    self.compare_loading = false;
                    self.compare_note = "Compare worker stopped unexpectedly".to_string();
                }
            }
        }
        if let Some(rx) = &self.map.rx {
            match rx.try_recv() {
                Ok((key, result)) => {
                    self.map.rx = None;
                    self.map.loading = false;
                    if self
                        .map
                        .requested
                        .as_ref()
                        .is_some_and(|wanted| *wanted == key)
                    {
                        match result {
                            Ok(payload) => self.apply_map_payload(payload, ctx),
                            Err(message) => {
                                self.map.error = Some(message);
                                self.map.legend.clear();
                                self.map.texture = None;
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.map.rx = None;
                    self.map.loading = false;
                }
            }
        }
        if let Some(rx) = self.saved_export_rx.take() {
            let mut disconnected = false;
            loop {
                match rx.try_recv() {
                    Ok(SavedExportEvent::Progress { done, total }) => {
                        self.saved_export_message =
                            format!("Exporting saved seeds... {done}/{total}");
                    }
                    Ok(SavedExportEvent::Done(result)) => {
                        self.saved_export_running = false;
                        self.saved_export_message = match result {
                            Ok(summary) => format!(
                                "Exported {} PNGs, {} structure lists, {} skipped, {} failed · {}",
                                summary.exported,
                                summary.structure_lists,
                                summary.skipped,
                                summary.failed,
                                summary.manifest
                            ),
                            Err(err) => format!("Batch export failed: {err}"),
                        };
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        self.saved_export_rx = Some(rx);
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            if disconnected {
                self.saved_export_running = false;
                self.saved_export_message = "Batch export worker stopped unexpectedly".to_string();
            }
        }
        if let Some(rx) = self.export_rx.take() {
            let mut finished = false;
            loop {
                match rx.try_recv() {
                    Ok(ExportMessage::Progress(progress)) => {
                        self.export_stage = progress.stage.to_string();
                        self.export_message = progress.message;
                        if progress.total > 0 {
                            self.export_progress =
                                (progress.done as f32 / progress.total as f32).clamp(0.0, 1.0);
                        }
                    }
                    Ok(ExportMessage::Done(result)) => {
                        self.export_result = Some(result);
                        self.export_running = false;
                        self.export_progress = 1.0;
                        self.export_stage = "done".to_string();
                        finished = true;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.export_running = false;
                        finished = true;
                        break;
                    }
                }
            }
            if !finished {
                self.export_rx = Some(rx);
            }
        }
    }

    fn apply_map_payload(&mut self, payload: MapPayload, ctx: &egui::Context) {
        let image = egui::ColorImage::from_rgb([payload.width, payload.height], &payload.rgb);
        match &mut self.map.texture {
            Some(texture) => texture.set(image, egui::TextureOptions::NEAREST),
            None => {
                self.map.texture = Some(ctx.load_texture(
                    "mcseedr-biome-map",
                    image,
                    egui::TextureOptions::NEAREST,
                ));
            }
        }
        self.map.texture_size = [payload.width, payload.height];
        self.map.legend = payload.legend;
        self.map.note = payload.note;
        self.map.error = None;
        self.map.center_world = payload.center_world;
        self.map.blocks_per_pixel = payload.blocks_per_pixel;
    }

    fn desired_map_key(&self) -> MapKey {
        let seed = Seed::parse(self.edition, self.seed_text.trim()).ok();
        let center = self.focus_chunk();
        MapKey {
            edition: self.edition,
            version: self.version_key.clone(),
            seed: seed.map(|value| value.bits()),
            dimension: self.dimension,
            center: (center.x, center.z),
            terrain_version: if self.is_terrain_version() {
                self.stream_status.near_loaded as u64
            } else {
                0
            },
            relief: self.map_relief,
            slime: self.map_slime,
        }
    }

    fn refresh_map_key(&mut self, ctx: &egui::Context) {
        let key = self.desired_map_key();
        if self.map.requested.as_ref().is_some_and(|old| *old == key) {
            return;
        }
        self.map.requested = Some(key);
        self.map.error = None;
        self.map.loading = false;
        self.map.rx = None;
        let Some(entry) = find(self.edition, &self.version_key) else {
            return;
        };
        if entry.capability(Aspect::Biomes) == CapabilityLevel::Unsupported {
            self.map.legend.clear();
            self.map.texture = None;
            self.map.note = format!(
                "Biomes are Unsupported for {} {} in this build.",
                edition_short(entry.edition),
                entry.id
            );
            self.map.error = Some(self.map.note.clone());
            return;
        }
        if entry.backend == "chunker-worldgen" {
            self.build_java_surface_map(ctx);
            return;
        }
        let Some(seed_bits) = self.map.requested.as_ref().and_then(|key| key.seed) else {
            self.map.legend.clear();
            self.map.texture = None;
            self.map.error = Some("Enter a valid seed to compute the biome map.".to_string());
            return;
        };
        let dimension_cap = match self.dimension {
            Dimension::Overworld => Aspect::Overworld,
            Dimension::Nether => Aspect::Nether,
            Dimension::End => Aspect::End,
        };
        if !entry.capability(dimension_cap).is_supported() {
            self.map.legend.clear();
            self.map.texture = None;
            self.map.note = format!(
                "{} is {} for {} {} in this build.",
                self.dimension.label(),
                entry.capability(dimension_cap).label(),
                edition_short(entry.edition),
                entry.id
            );
            self.map.error = Some(self.map.note.clone());
            return;
        }
        let key = self.desired_map_key();
        let seed = Seed::from_bits(seed_bits);
        let dimension = self.dimension;
        let center = key.center;
        let (tx, rx) = mpsc::channel();
        self.map.rx = Some(rx);
        self.map.loading = true;
        let version = entry;
        let relief = key.relief;
        let slime = key.slime;
        let _ = thread::spawn(move || {
            let result = compute_cubiomes_map(version, seed, dimension, center, relief, slime);
            let _ = tx.send((key, result));
        });
    }

    fn build_java_surface_map(&mut self, ctx: &egui::Context) {
        let Some((seed, dimension)) = self.streamer.active_seed() else {
            self.map.legend.clear();
            self.map.texture = None;
            self.map.error = Some(format!(
                "Load Java {} terrain to build the biome map.",
                self.version_key
            ));
            return;
        };
        if !self.world_active {
            self.map.legend.clear();
            self.map.texture = None;
            self.map.error = Some(format!(
                "Load Java {} terrain to build the biome map.",
                self.version_key
            ));
            return;
        }
        let keys = self.streamer.near_chunk_keys();
        if keys.is_empty() {
            return;
        }
        let radius = self.view_distance.clamp(1, 8);
        let side = (radius * 2 + 1) as usize;
        let center = keys[0].pos;
        let min_cx = center.x - radius as i64;
        let min_cz = center.z - radius as i64;
        let width = side * 16;
        let height = side * 16;
        let mut rgb = vec![0u8; width * height * 3];
        let mut counts: HashMap<String, (usize, [u8; 3])> = HashMap::new();
        let mut chunks: HashMap<(i64, i64), &ChunkData> = HashMap::new();
        for key in &keys {
            if let Some(data) = self.streamer.chunk_data(key) {
                chunks.insert((key.pos.x, key.pos.z), data.as_ref());
            }
        }
        for cz_off in 0..side {
            for cx_off in 0..side {
                let cx = min_cx + cx_off as i64;
                let cz = min_cz + cz_off as i64;
                let Some(chunk) = chunks.get(&(cx, cz)) else {
                    continue;
                };
                for lz in 0..16 {
                    for lx in 0..16 {
                        let mut sample_y = chunk.surface_y(lx, lz).unwrap_or(chunk.min_y);
                        if dimension == Dimension::Nether {
                            sample_y = sample_y.min(100);
                        }
                        let biome_name = chunk
                            .biome_at(lx, sample_y, lz)
                            .map(|biome| strip_ns(&biome.name).to_string())
                            .unwrap_or_else(|| "unknown".to_string());
                        let mut color = java_biome_color(&biome_name);
                        let px = cx_off * 16 + lx as usize;
                        let py = cz_off * 16 + lz as usize;
                        if self.map_slime
                            && dimension == Dimension::Overworld
                            && is_slime_chunk(seed, cx as i32, cz as i32)
                        {
                            color = blend_slime_color(color);
                        }
                        let offset = (py * width + px) * 3;
                        rgb[offset] = color[0];
                        rgb[offset + 1] = color[1];
                        rgb[offset + 2] = color[2];
                        let entry = counts.entry(biome_name).or_insert((0, color));
                        entry.0 += 1;
                    }
                }
            }
        }
        let mut legend: Vec<(String, [u8; 3], usize)> = counts
            .into_iter()
            .map(|(name, (count, color))| (name, color, count))
            .collect();
        legend.sort_by_key(|entry| std::cmp::Reverse(entry.2));
        let payload = MapPayload {
            width,
            height,
            rgb,
            legend,
            note: format!(
                "Java {} {} surface biomes from generated chunk data (Exact biomes), {}x{} blocks{}{}",
                self.version_key,
                dimension.label(),
                width,
                height,
                if dimension == Dimension::Nether {
                    ", sub-roof slice at y <= 100"
                } else {
                    ""
                },
                if self.map_slime && dimension == Dimension::Overworld {
                    "; green overlay marks slime chunks"
                } else if self.map_slime {
                    "; slime overlay applies to Overworld only"
                } else {
                    ""
                }
            ),
            center_world: [center.x as f64 * 16.0 + 8.0, center.z as f64 * 16.0 + 8.0],
            blocks_per_pixel: 1.0,
        };
        self.apply_map_payload(payload, ctx);
    }

    fn autoplay_report(&mut self, stage: usize) {
        let Some(autoplay) = &mut self.autoplay else {
            return;
        };
        let mut frames = std::mem::take(&mut autoplay.frames);
        let name = AUTOPLAY_STAGES[stage].0;
        let gpu = self
            .gpu_stats
            .lock()
            .map(|stats| stats.clone())
            .unwrap_or_default();
        if frames.is_empty() {
            eprintln!(
                "AUTOPLAY {stage} {name}: no frames, near {}/{} lod {}/{}",
                self.stream_status.near_loaded,
                self.stream_status.near_total,
                self.stream_status.lod_loaded,
                self.stream_status.lod_total
            );
            return;
        }
        frames.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let count = frames.len();
        let avg = frames.iter().sum::<f32>() / count as f32;
        let p50 = frames[count / 2];
        let p95 = frames[((count as f32 * 0.95) as usize).min(count - 1)];
        let p99 = frames[((count as f32 * 0.99) as usize).min(count - 1)];
        let worst = frames[count - 1];
        eprintln!(
            "AUTOPLAY {stage} {name}: frames={count} fps={:.1} avg_ms={:.2} p50_ms={:.2} p95_ms={:.2} p99_ms={:.2} worst_ms={:.2} near={}/{} lod={}/{} gpu_chunks={} tris={} panel={:?} view={:?} spin={:?} version={} search_rows={} search_ms={:.0} map_loading={}",
            1.0 / avg,
            avg * 1000.0,
            p50 * 1000.0,
            p95 * 1000.0,
            p99 * 1000.0,
            worst * 1000.0,
            self.stream_status.near_loaded,
            self.stream_status.near_total,
            self.stream_status.lod_loaded,
            self.stream_status.lod_total,
            gpu.gpu_chunks,
            gpu.triangles_drawn,
            self.panel_name(),
            self.dimension.label(),
            self.camera_mode_label(),
            self.version_key,
            self.struct_results.len(),
            self.search_last_ms,
            self.map.loading
        );
        eprintln!(
            "AUTOPLAY {stage} cut={:?} view_mode={:?} queued={} gen={} mesh={} avg_gen_ms={:.1} avg_mesh_ms={:.1} err={:?}",
            self.applied_cut,
            self.view_mode,
            self.stream_status.queued_jobs,
            self.stream_status.generated,
            self.stream_status.meshed,
            self.stream_status.avg_gen_ms,
            self.stream_status.avg_mesh_ms,
            self.stream_status.last_error
        );
    }

    fn show_panel(&mut self, panel: PanelKind) {
        self.panel = panel;
        self.panel_open = true;
    }

    fn toggle_panel(&mut self, panel: PanelKind) {
        if self.panel == panel && self.panel_open {
            self.panel_open = false;
        } else {
            self.show_panel(panel);
        }
    }

    fn panel_name(&self) -> &'static str {
        PANELS
            .iter()
            .find(|(panel, _)| *panel == self.panel)
            .map(|(_, name)| *name)
            .unwrap_or("?")
    }

    fn camera_mode_label(&self) -> &'static str {
        match self.camera_mode {
            CameraMode::Orbit => "Orbit",
            CameraMode::Fly => "Fly",
            CameraMode::Walk => "Walk",
        }
    }

    fn autoplay_step(&mut self, ctx: &egui::Context) {
        let Some(autoplay) = &self.autoplay else {
            return;
        };
        let elapsed = autoplay.start.elapsed().as_secs_f32();
        let mut stage = 0usize;
        let mut boundary = 0.0f32;
        for (index, entry) in AUTOPLAY_STAGES.iter().enumerate() {
            boundary += entry.1;
            if elapsed < boundary {
                stage = index;
                break;
            }
            stage = index + 1;
        }
        if stage >= AUTOPLAY_STAGES.len() {
            let pending = self
                .autoplay
                .as_ref()
                .is_some_and(|autoplay| autoplay.stage < AUTOPLAY_STAGES.len());
            if pending {
                let last = AUTOPLAY_STAGES.len() - 1;
                if self
                    .autoplay
                    .as_ref()
                    .is_some_and(|autoplay| !autoplay.frames.is_empty())
                {
                    self.autoplay_report(last);
                }
                if let Some(autoplay) = &mut self.autoplay {
                    autoplay.stage = AUTOPLAY_STAGES.len() + 1;
                }
            }
            if pending {
                eprintln!("AUTOPLAY COMPLETE");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        let previous = self
            .autoplay
            .as_ref()
            .map(|autoplay| autoplay.stage)
            .unwrap_or(0);
        if stage > previous && previous < AUTOPLAY_STAGES.len() {
            if previous > 0 || stage > 0 {
                self.autoplay_report(previous);
            }
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.stage = stage;
                autoplay.frames.clear();
            }
            match stage {
                1 => {
                    self.show_panel(PanelKind::Biomes);
                    self.refresh_map_key(ctx);
                }
                2 => {
                    self.show_panel(PanelKind::Structures);
                    self.execute_structure_search(false);
                }
                3 => {
                    self.version_key = "1.21.4".to_string();
                    self.apply_world_change(ctx, true);
                    self.show_panel(PanelKind::Biomes);
                    self.refresh_map_key(ctx);
                }
                4 => {
                    self.show_panel(PanelKind::Structures);
                    self.execute_structure_search(false);
                }
                5 => {
                    self.version_key = "26.3".to_string();
                    self.seed_text = "dasboot".to_string();
                    self.start_load(ctx, false);
                    self.show_panel(PanelKind::World);
                }
                6 => {
                    self.dimension = Dimension::Nether;
                    self.apply_world_change(ctx, true);
                }
                7 => {
                    self.dimension = Dimension::End;
                    self.apply_world_change(ctx, true);
                }
                8 => {
                    self.dimension = Dimension::Overworld;
                    self.apply_world_change(ctx, true);
                    self.show_panel(PanelKind::Display);
                    self.orbit_goal_target = [0.5, self.orbit_goal_target[1], 0.5];
                    self.orbit_goal_distance = 72.0;
                    self.orbit_goal_yaw = 60.0;
                    self.orbit_goal_pitch = 22.0;
                }
                9 => {
                    self.show_panel(PanelKind::Pins);
                    self.camera_mode = CameraMode::Fly;
                    self.sync_fly_from_orbit();
                    self.fly_speed = 24.0;
                    let focus = self.focus_block();
                    self.pins.push(Pin {
                        name: "Lookout".to_string(),
                        dimension: self.dimension,
                        x: focus[0].floor() as i64,
                        y: focus[1].floor() as i64,
                        z: focus[2].floor() as i64,
                    });
                }
                10 => {
                    self.show_panel(PanelKind::GoTo);
                    self.view_mode = ViewMode::Underground;
                    self.y_slider = 56;
                    self.applied_cut = Some(56);
                }
                11 => {
                    self.show_panel(PanelKind::Help);
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                }
                12 => {
                    self.show_panel(PanelKind::Compare);
                    self.compare_seed_a = "dasboot".to_string();
                    self.compare_seed_b = "12345".to_string();
                    self.compare_kind = StructureKind::Village;
                    self.compare_radius = 2048.0;
                    self.compare_limit = 10;
                    self.execute_compare();
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.compare_step = 1;
                    }
                }
                13 => {
                    self.show_panel(PanelKind::World);
                    self.edition = Edition::Java;
                    self.version_key = "26.3".to_string();
                    self.seed_text = "dasboot".to_string();
                    self.dimension = Dimension::Overworld;
                    self.orbit_target = [12.5, 70.0, -8.5];
                    self.orbit_goal_target = [12.5, 70.0, -8.5];
                    self.saved_seeds_io_path = self
                        .saved_seeds
                        .path
                        .with_file_name("saved-seeds-export.json")
                        .display()
                        .to_string();
                    self.save_current_seed();
                    eprintln!(
                        "AUTOPLAY SAVED saved path={} entries={} name={:?} seed={:?} version={:?} dim={:?} pos={:?}",
                        self.saved_seeds.path.display(),
                        self.saved_seeds.entries.len(),
                        self.saved_seeds
                            .entries
                            .first()
                            .map(|entry| entry.name.as_str()),
                        self.saved_seeds
                            .entries
                            .first()
                            .map(|entry| entry.seed.as_str()),
                        self.saved_seeds
                            .entries
                            .first()
                            .map(|entry| entry.version.as_str()),
                        self.saved_seeds
                            .entries
                            .first()
                            .map(|entry| entry.dimension),
                        self.saved_seeds
                            .entries
                            .first()
                            .and_then(|entry| entry.position)
                    );
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.saved_step = 1;
                        autoplay.saved_timer = 0.0;
                    }
                }
                14 => {
                    self.panel_open = false;
                    self.camera_mode = CameraMode::Orbit;
                    self.dimension = Dimension::Overworld;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.animations = true;
                    self.orbit_target = [8.5, 120.8, 8.5];
                    self.orbit_goal_target = [8.5, 120.8, 8.5];
                    self.orbit_yaw = 145.0;
                    self.orbit_goal_yaw = 145.0;
                    self.orbit_pitch = 12.0;
                    self.orbit_goal_pitch = 12.0;
                    self.orbit_distance = 8.0;
                    self.orbit_goal_distance = 8.0;
                    self.autoplay_entities = true;
                    self.autoplay_entity_chunk = self.build_autoplay_entity_chunk();
                    let stats = self
                        .gpu_stats
                        .lock()
                        .map(|stats| stats.clone())
                        .unwrap_or_default();
                    eprintln!(
                        "AUTOPLAY GPU setup chunk={} entities=3 blend={} depth_write={} depth_compare={} cull={} chunk_order={} triangle_order={} alpha_cutoff={} gpu_chunks={} tris={} translucent_tris={}",
                        self.autoplay_entity_chunk.is_some(),
                        stats.translucency.blend,
                        stats.translucency.depth_write,
                        stats.translucency.depth_compare,
                        stats.translucency.cull,
                        stats.translucency.chunk_order,
                        stats.translucency.triangle_order,
                        stats.translucency.alpha_cutoff,
                        stats.gpu_chunks,
                        stats.triangles_drawn,
                        stats.translucent_triangles_drawn
                    );
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.gpu_step = 1;
                        autoplay.gpu_timer = 0.0;
                    }
                }
                15 => {
                    self.show_panel(PanelKind::World);
                    self.panel_open = true;
                    self.edition = Edition::Java;
                    self.version_key = "26.3".to_string();
                    self.seed_text = "dasboot".to_string();
                    self.dimension = Dimension::Overworld;
                    self.saved_seeds.add(SavedSeed {
                        name: "Autoplay Batch".to_string(),
                        seed: "dasboot".to_string(),
                        edition: Edition::Java,
                        version: "26.3".to_string(),
                        dimension: Dimension::Overworld,
                        position: Some([12.5, 70.0, -8.5]),
                    });
                    self.persist_saved_seeds();
                    self.saved_export_out = self
                        .saved_seeds
                        .path
                        .with_file_name("saved-seeds-batch")
                        .display()
                        .to_string();
                    self.start_saved_batch_export(ctx);
                    eprintln!(
                        "AUTOPLAY BATCH start entries={} out={}",
                        self.saved_seeds.entries.len(),
                        self.saved_export_out
                    );
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.batch_step = 1;
                        autoplay.batch_timer = 0.0;
                    }
                }
                16 => {
                    self.show_panel(PanelKind::World);
                    self.panel_open = false;
                    self.edition = Edition::Java;
                    self.version_key = "1.21.4".to_string();
                    self.seed_text = "dasboot".to_string();
                    self.dimension = Dimension::Overworld;
                    self.view_mode = ViewMode::Surface;
                    self.apply_world_change(ctx, true);
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.texture_step = 1;
                        autoplay.texture_timer = 0.0;
                        autoplay.texture_atlas_a = 0;
                        autoplay.texture_atlas_b = 0;
                        autoplay.texture_entities_a = 0;
                        autoplay.texture_entities_b = 0;
                    }
                }
                17 => {
                    self.panel_open = false;
                    self.camera_mode = CameraMode::Orbit;
                    self.dimension = Dimension::Overworld;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.animations = true;
                    self.orbit_target = [8.5, 120.8, 8.5];
                    self.orbit_goal_target = [8.5, 120.8, 8.5];
                    self.orbit_yaw = 145.0;
                    self.orbit_goal_yaw = 145.0;
                    self.orbit_pitch = 12.0;
                    self.orbit_goal_pitch = 12.0;
                    self.orbit_distance = 8.0;
                    self.orbit_goal_distance = 8.0;
                    self.autoplay_entities = true;
                    self.autoplay_entity_chunk = self.build_autoplay_entity_chunk();
                    let stats = self
                        .gpu_stats
                        .lock()
                        .map(|stats| stats.clone())
                        .unwrap_or_default();
                    let eye = self.orbit_eye();
                    eprintln!(
                        "AUTOPLAY CAMERA setup yaw={:.1} eye={:?} resorts={}",
                        self.orbit_yaw, eye, stats.translucent_resorts
                    );
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.camera_step = 1;
                        autoplay.camera_timer = 0.0;
                        autoplay.camera_resorts_before = stats.translucent_resorts;
                        autoplay.camera_resorts_after = stats.translucent_resorts;
                    }
                }
                18 => {
                    self.panel_open = false;
                    self.edition = Edition::Java;
                    self.version_key = "26.3".to_string();
                    self.seed_text = "dasboot".to_string();
                    self.dimension = Dimension::Overworld;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.camera_mode = CameraMode::Orbit;
                    self.animations = true;
                    self.autoplay_entities = false;
                    self.autoplay_entity_chunk = None;
                    self.pins.clear();
                    self.apply_world_change(ctx, true);
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.goto_step = 1;
                        autoplay.goto_timer = 0.0;
                    }
                    eprintln!(
                        "AUTOPLAY GOTO load seed={} version={} target={:?} world_active={}",
                        self.seed_text, self.version_key, self.orbit_goal_target, self.world_active
                    );
                }
                19 => {
                    self.panel_open = false;
                    self.edition = Edition::Java;
                    self.version_key = "26.3".to_string();
                    self.seed_text = "dasboot".to_string();
                    self.dimension = Dimension::Overworld;
                    self.camera_mode = CameraMode::Orbit;
                    self.view_mode = ViewMode::Underground;
                    self.y_slider = 320;
                    self.applied_cut = Some(320);
                    self.animations = true;
                    self.autoplay_entities = false;
                    self.autoplay_entity_chunk = None;
                    self.orbit_target = [35.0, 66.0, 154.0];
                    self.orbit_goal_target = [35.0, 66.0, 154.0];
                    self.orbit_yaw = 315.0;
                    self.orbit_goal_yaw = 315.0;
                    self.orbit_pitch = 33.0;
                    self.orbit_goal_pitch = 33.0;
                    self.orbit_distance = 22.0;
                    self.orbit_goal_distance = 22.0;
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.goto_step = 0;
                        autoplay.goto_timer = 0.0;
                    }
                }
                _ => {}
            }
        }
        if stage == 19 {
            let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1);
            let mut timer = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.goto_timer)
                .unwrap_or(0.0);
            timer += dt;
            let settled = self.stream_status.near_loaded == self.stream_status.near_total
                && self.stream_status.near_total > 0;
            if (timer >= 8.0 || (settled && timer >= 2.0))
                && self.screenshot_rx.is_none()
                && !self.screenshot_busy
            {
                self.request_view_screenshot(ctx);
            }
            let already = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.goto_step)
                .unwrap_or(1);
            if timer >= 10.0 && already == 0 {
                let stats = self
                    .gpu_stats
                    .lock()
                    .map(|stats| stats.clone())
                    .unwrap_or_default();
                let settled = self.stream_status.near_loaded == self.stream_status.near_total
                    && self.stream_status.near_total > 0
                    && self.stream_status.lod_loaded == self.stream_status.lod_total;
                let check = if settled
                    && self.applied_cut == Some(320)
                    && self.view_mode == ViewMode::Underground
                    && stats.triangles_drawn > 100_000
                {
                    "PASS"
                } else {
                    "FAIL"
                };
                eprintln!(
                    "AUTOPLAY FACE cut={:?} view_mode={:?} near={}/{} lod={}/{} gpu_chunks={} triangles={} screenshot={:?} check={}",
                    self.applied_cut,
                    self.view_mode,
                    self.stream_status.near_loaded,
                    self.stream_status.near_total,
                    self.stream_status.lod_loaded,
                    self.stream_status.lod_total,
                    stats.gpu_chunks,
                    stats.triangles_drawn,
                    self.screenshot_message,
                    check
                );
                if let Some(autoplay) = &mut self.autoplay {
                    autoplay.goto_step = 1;
                }
            }
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.goto_timer = timer;
            }
        }
        if stage == 12 {
            let mut step = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.compare_step)
                .unwrap_or(0);
            match step {
                1 if !self.compare_loading
                    && (self.compare_a.is_some() || self.compare_b.is_some()) =>
                {
                    let a_rows = self
                        .compare_a
                        .as_ref()
                        .and_then(|result| result.as_ref().ok())
                        .map(Vec::len);
                    let b_rows = self
                        .compare_b
                        .as_ref()
                        .and_then(|result| result.as_ref().ok())
                        .map(Vec::len);
                    let timer = self
                        .autoplay
                        .as_ref()
                        .map(|autoplay| autoplay.compare_timer)
                        .unwrap_or(0.0);
                    if timer <= 0.0 {
                        eprintln!(
                            "AUTOPLAY COMPARE results a_rows={:?} b_rows={:?} note={:?}",
                            a_rows, b_rows, self.compare_note
                        );
                        self.request_view_screenshot(ctx);
                        if let Some(autoplay) = &mut self.autoplay {
                            autoplay.compare_timer = 0.4;
                        }
                    } else {
                        let remaining = timer - self.frame_ms / 1000.0;
                        if remaining > 0.0 {
                            if let Some(autoplay) = &mut self.autoplay {
                                autoplay.compare_timer = remaining;
                            }
                        } else {
                            if let Some(autoplay) = &mut self.autoplay {
                                autoplay.compare_timer = 0.0;
                            }
                            if a_rows.is_some_and(|rows| rows > 0)
                                && b_rows.is_some_and(|rows| rows > 0)
                            {
                                std::mem::swap(&mut self.compare_seed_a, &mut self.compare_seed_b);
                                std::mem::swap(&mut self.compare_a, &mut self.compare_b);
                                eprintln!(
                                    "AUTOPLAY COMPARE swapped seed_a={} seed_b={} a_rows={:?} b_rows={:?}",
                                    self.compare_seed_a, self.compare_seed_b, b_rows, a_rows
                                );
                                step = 2;
                            } else {
                                step = 4;
                            }
                        }
                    }
                }
                2 => {
                    let target = self
                        .compare_a
                        .as_ref()
                        .and_then(|result| result.as_ref().ok())
                        .and_then(|rows| {
                            rows.iter().min_by(|a, b| {
                                a.distance
                                    .partial_cmp(&b.distance)
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            })
                        })
                        .map(|row| (row.dimension, row.x, row.z, row.distance));
                    if let Some((dimension, x, z, distance)) = target {
                        let before = self.orbit_goal_target;
                        self.jump_to(dimension, x as f64 + 0.5, z as f64 + 0.5, ctx);
                        let after = self.orbit_goal_target;
                        let history = self.goto_history.first().cloned();
                        eprintln!(
                            "AUTOPLAY COMPARE jump row=({}, {}) dim={:?} dist={:.0} before={:?} after={:?} history={:?} panel_open={}",
                            x, z, dimension, distance, before, after, history, self.panel_open
                        );
                        self.show_panel(PanelKind::Compare);
                        step = 3;
                    } else {
                        step = 4;
                    }
                }
                3 => {
                    self.compare_a = None;
                    self.compare_b = None;
                    self.compare_note.clear();
                    eprintln!(
                        "AUTOPLAY COMPARE cleared a_none={} b_none={} note={:?} loading={}",
                        self.compare_a.is_none(),
                        self.compare_b.is_none(),
                        self.compare_note,
                        self.compare_loading
                    );
                    step = 4;
                }
                _ => {}
            }
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.compare_step = step;
            }
        }
        if stage == 13 {
            let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1);
            let mut step = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.saved_step)
                .unwrap_or(0);
            let mut timer = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.saved_timer)
                .unwrap_or(0.0);
            timer += dt;
            match step {
                1 if timer >= 0.5 => {
                    if self.saved_seeds.rename(0, "Autoplay favourite") {
                        self.persist_saved_seeds();
                    }
                    let export_path = PathBuf::from(self.saved_seeds_io_path.trim());
                    let export_result = self.saved_seeds.export_to(&export_path);
                    eprintln!(
                        "AUTOPLAY SAVED renamed name={:?} message={:?} export={:?} export_path={}",
                        self.saved_seeds
                            .entries
                            .first()
                            .map(|entry| entry.name.as_str()),
                        self.saved_seeds_message,
                        export_result.as_ref().map(|_| "ok"),
                        export_path.display()
                    );
                    self.request_view_screenshot(ctx);
                    step = 2;
                    timer = 0.0;
                }
                2 if timer >= 0.8 => {
                    self.seed_text = "12345".to_string();
                    self.load_saved_seed(0, ctx);
                    eprintln!(
                        "AUTOPLAY SAVED loaded seed={:?} version={:?} dim={:?} target={:?} world_active={} entries={}",
                        self.seed_text,
                        self.version_key,
                        self.dimension,
                        self.orbit_goal_target,
                        self.world_active,
                        self.saved_seeds.entries.len()
                    );
                    step = 3;
                    timer = 0.0;
                }
                3 if timer >= 0.8 => {
                    let removed = self.saved_seeds.remove(0);
                    self.persist_saved_seeds();
                    let reloaded = SavedSeeds::load(&self.saved_seeds.path);
                    eprintln!(
                        "AUTOPLAY SAVED removed name={:?} remaining={} reloaded={} file_exists={} file={}",
                        removed.as_ref().map(|entry| entry.name.as_str()),
                        self.saved_seeds.entries.len(),
                        reloaded.entries.len(),
                        self.saved_seeds.path.exists(),
                        self.saved_seeds.path.display()
                    );
                    step = 4;
                    timer = 0.0;
                }
                4 if timer >= 0.5 => {
                    let import_path = PathBuf::from(self.saved_seeds_io_path.trim());
                    let import_result = self.saved_seeds.import_from(&import_path);
                    if import_result.is_ok() {
                        self.persist_saved_seeds();
                    }
                    eprintln!(
                        "AUTOPLAY SAVED imported result={:?} entries={} name={:?} seed={:?} version={:?} dim={:?} pos={:?}",
                        import_result,
                        self.saved_seeds.entries.len(),
                        self.saved_seeds
                            .entries
                            .first()
                            .map(|entry| entry.name.as_str()),
                        self.saved_seeds
                            .entries
                            .first()
                            .map(|entry| entry.seed.as_str()),
                        self.saved_seeds
                            .entries
                            .first()
                            .map(|entry| entry.version.as_str()),
                        self.saved_seeds
                            .entries
                            .first()
                            .map(|entry| entry.dimension),
                        self.saved_seeds
                            .entries
                            .first()
                            .and_then(|entry| entry.position)
                    );
                    step = 5;
                    timer = 0.0;
                }
                5 if timer >= 0.5 => {
                    let removed = self.saved_seeds.remove(0);
                    self.persist_saved_seeds();
                    let reloaded = SavedSeeds::load(&self.saved_seeds.path);
                    eprintln!(
                        "AUTOPLAY SAVED final removed={:?} remaining={} reloaded={} file_exists={}",
                        removed.as_ref().map(|entry| entry.name.as_str()),
                        self.saved_seeds.entries.len(),
                        reloaded.entries.len(),
                        self.saved_seeds.path.exists()
                    );
                    step = 6;
                    timer = 0.0;
                }
                _ => {}
            }
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.saved_step = step;
                autoplay.saved_timer = timer;
            }
        }
        if stage == 14 {
            let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1);
            let mut step = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.gpu_step)
                .unwrap_or(0);
            let mut timer = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.gpu_timer)
                .unwrap_or(0.0);
            timer += dt;
            match step {
                1 if timer >= 1.2 => {
                    let stats = self
                        .gpu_stats
                        .lock()
                        .map(|stats| stats.clone())
                        .unwrap_or_default();
                    eprintln!(
                        "AUTOPLAY GPU frame blend={} depth_write={} depth_compare={} cull={} chunk_order={} triangle_order={} alpha_cutoff={} gpu_chunks={} tris={} translucent_tris={} rendered_frames={}",
                        stats.translucency.blend,
                        stats.translucency.depth_write,
                        stats.translucency.depth_compare,
                        stats.translucency.cull,
                        stats.translucency.chunk_order,
                        stats.translucency.triangle_order,
                        stats.translucency.alpha_cutoff,
                        stats.gpu_chunks,
                        stats.triangles_drawn,
                        stats.translucent_triangles_drawn,
                        stats.rendered_frames
                    );
                    if let Ok(mut readback) = self.gpu_readback.lock() {
                        readback.request();
                    }
                    self.request_view_screenshot(ctx);
                    step = 2;
                    timer = 0.0;
                }
                2 => {
                    let result = self
                        .gpu_readback
                        .lock()
                        .ok()
                        .and_then(|mut readback| readback.take_result());
                    if let Some(result) = result {
                        match result {
                            Ok(image) => {
                                let (green, green_sky, green_core, white, sky, magenta, cyan) =
                                    analyze_gpu_readback(&image);
                                let terrain_pass = magenta <= 500 && cyan <= 500;
                                let pass = green > 100
                                    && green_sky > 10
                                    && white > 100
                                    && sky > 500
                                    && terrain_pass;
                                eprintln!(
                                    "AUTOPLAY GPU readback width={} height={} green={} green_sky={} green_core={} white={} sky={} magenta={} cyan={} bg={} terrain_check={} check={}",
                                    image.width,
                                    image.height,
                                    green,
                                    green_sky,
                                    green_core,
                                    white,
                                    sky,
                                    magenta,
                                    cyan,
                                    image.bgra,
                                    if terrain_pass { "PASS" } else { "FAIL" },
                                    if pass { "PASS" } else { "FAIL" }
                                );
                                if let Some(chunk) = &self.autoplay_entity_chunk {
                                    match compare_gpu_reference(
                                        &image,
                                        chunk,
                                        self.atlas.as_deref(),
                                    ) {
                                        Ok(stats) => {
                                            let reference_pass = stats.opaque_pixels > 100
                                                && stats.opaque_mean_diff <= 12.0
                                                && stats.opaque_within_25 >= 95.0
                                                && stats.translucent_pixels > 100
                                                && stats.translucent_mean_diff <= 25.0
                                                && stats.translucent_within_40 >= 90.0;
                                            eprintln!(
                                                "AUTOPLAY GPU reference srgb={} time={:.3} animate={} opaque_pixels={} opaque_mean_diff={:.2} opaque_max={} opaque_within25={:.1} translucent_pixels={} translucent_mean_diff={:.2} translucent_max={} translucent_within40={:.1} bg={:?} sky_pixels={} check={}",
                                                image.srgb,
                                                image.globals.time,
                                                image.globals.animate,
                                                stats.opaque_pixels,
                                                stats.opaque_mean_diff,
                                                stats.opaque_max_diff,
                                                stats.opaque_within_25,
                                                stats.translucent_pixels,
                                                stats.translucent_mean_diff,
                                                stats.translucent_max_diff,
                                                stats.translucent_within_40,
                                                stats.background,
                                                stats.sky_pixels,
                                                if reference_pass { "PASS" } else { "FAIL" }
                                            );
                                        }
                                        Err(err) => {
                                            eprintln!(
                                                "AUTOPLAY GPU reference error={err} check=FAIL"
                                            );
                                        }
                                    }
                                }
                            }
                            Err(err) => {
                                eprintln!("AUTOPLAY GPU readback error={err} check=FAIL");
                            }
                        }
                        step = 3;
                        timer = 0.0;
                    } else if timer >= 3.0 {
                        eprintln!("AUTOPLAY GPU readback error=timeout check=FAIL");
                        step = 3;
                        timer = 0.0;
                    }
                }
                3 if timer >= 1.0 => {
                    eprintln!(
                        "AUTOPLAY GPU screenshot={:?} entities={} chunk={} textures_ready={} texture_source={:?}",
                        self.screenshot_message,
                        self.autoplay_entities,
                        self.autoplay_entity_chunk.is_some(),
                        self.textures_ready(),
                        self.texture_source
                    );
                    step = 4;
                    timer = 0.0;
                }
                _ => {}
            }
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.gpu_step = step;
                autoplay.gpu_timer = timer;
            }
        }
        if stage == 15 {
            let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1);
            let mut step = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.batch_step)
                .unwrap_or(0);
            let mut timer = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.batch_timer)
                .unwrap_or(0.0);
            timer += dt;
            if step == 1 && !self.saved_export_running && timer >= 0.8 {
                let dir = PathBuf::from(self.saved_export_out.trim());
                let manifest = dir.join("batch-manifest.json");
                let png_count = std::fs::read_dir(&dir)
                    .map(|entries| {
                        entries
                            .filter_map(|entry| entry.ok())
                            .filter(|entry| {
                                entry.path().extension().and_then(|value| value.to_str())
                                    == Some("png")
                            })
                            .count()
                    })
                    .unwrap_or(0);
                let structure_count = std::fs::read_dir(&dir)
                    .map(|entries| {
                        entries
                            .filter_map(|entry| entry.ok())
                            .filter(|entry| {
                                entry.path().to_string_lossy().ends_with("-structures.json")
                            })
                            .count()
                    })
                    .unwrap_or(0);
                let manifest_structures = manifest
                    .exists()
                    .then(|| std::fs::read_to_string(&manifest).ok())
                    .flatten()
                    .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                    .and_then(|value| value["entries"][0]["structures"].as_u64())
                    .unwrap_or(0);
                eprintln!(
                    "AUTOPLAY BATCH done message={:?} dir={} png_count={} structure_files={} manifest_structures={} manifest_exists={}",
                    self.saved_export_message,
                    dir.display(),
                    png_count,
                    structure_count,
                    manifest_structures,
                    manifest.exists()
                );
                step = 2;
                timer = 0.0;
            }
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.batch_step = step;
                autoplay.batch_timer = timer;
            }
        }
        if stage == 16 {
            let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1);
            let mut step = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.texture_step)
                .unwrap_or(0);
            let mut timer = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.texture_timer)
                .unwrap_or(0.0);
            timer += dt;
            match step {
                1 => {
                    let source = self.texture_source.clone().unwrap_or_default();
                    let ready = self.textures_ready()
                        && self.world_active
                        && self.stream_status.near_loaded > 0
                        && source.contains("1.21.4");
                    if ready {
                        if let Some(atlas) = self.atlas.as_ref() {
                            let slot_count = atlas.entity_mask.count_ones();
                            if let Some(autoplay) = &mut self.autoplay {
                                autoplay.texture_atlas_a = atlas.id;
                                autoplay.texture_entities_a = slot_count;
                            }
                            eprintln!(
                                "AUTOPLAY TEXTURE switch version=1.21.4 atlas_id={} entity_atlas=shared entity_slots={} source={:?}",
                                atlas.id, slot_count, source
                            );
                        }
                        self.version_key = "26.3".to_string();
                        self.seed_text = "dasboot".to_string();
                        self.apply_world_change(ctx, true);
                        step = 2;
                        timer = 0.0;
                    } else if timer >= 7.0 {
                        eprintln!(
                            "AUTOPLAY TEXTURE switch version=1.21.4 timeout textures_ready={} world_active={} near={} source={:?} check=FAIL",
                            self.textures_ready(),
                            self.world_active,
                            self.stream_status.near_loaded,
                            source
                        );
                        step = 4;
                        timer = 0.0;
                    }
                }
                2 => {
                    let source = self.texture_source.clone().unwrap_or_default();
                    let ready = self.textures_ready()
                        && self.world_active
                        && self.stream_status.near_loaded > 0
                        && source.contains("26.3");
                    if ready {
                        let atlas_b = self.atlas.as_ref().map(|atlas| atlas.id).unwrap_or(0);
                        let entity_b = self
                            .atlas
                            .as_ref()
                            .map(|atlas| atlas.entity_mask.count_ones())
                            .unwrap_or(0);
                        if let Some(autoplay) = &mut self.autoplay {
                            autoplay.texture_atlas_b = atlas_b;
                            autoplay.texture_entities_b = entity_b;
                        }
                        let (atlas_a, entity_a) = self
                            .autoplay
                            .as_ref()
                            .map(|autoplay| (autoplay.texture_atlas_a, autoplay.texture_entities_a))
                            .unwrap_or((0, 0));
                        let atlas_changed = atlas_a != 0 && atlas_b != 0 && atlas_a != atlas_b;
                        eprintln!(
                            "AUTOPLAY TEXTURE switched from=1.21.4 to=26.3 atlas_a={} atlas_b={} atlas_changed={} entity_atlas=shared entity_slots_a={} entity_slots_b={} source={:?}",
                            atlas_a, atlas_b, atlas_changed, entity_a, entity_b, source
                        );
                        self.panel_open = false;
                        self.camera_mode = CameraMode::Orbit;
                        self.dimension = Dimension::Overworld;
                        self.view_mode = ViewMode::Surface;
                        self.applied_cut = None;
                        self.animations = true;
                        self.orbit_target = [8.5, 120.8, 8.5];
                        self.orbit_goal_target = [8.5, 120.8, 8.5];
                        self.orbit_yaw = 145.0;
                        self.orbit_goal_yaw = 145.0;
                        self.orbit_pitch = 12.0;
                        self.orbit_goal_pitch = 12.0;
                        self.orbit_distance = 8.0;
                        self.orbit_goal_distance = 8.0;
                        self.autoplay_entities = true;
                        self.autoplay_entity_chunk = self.build_autoplay_entity_chunk();
                        if let Ok(mut readback) = self.gpu_readback.lock() {
                            readback.request();
                        }
                        step = 3;
                        timer = 0.0;
                    } else if timer >= 7.0 {
                        eprintln!(
                            "AUTOPLAY TEXTURE switch version=26.3 timeout textures_ready={} world_active={} near={} source={:?} check=FAIL",
                            self.textures_ready(),
                            self.world_active,
                            self.stream_status.near_loaded,
                            source
                        );
                        step = 4;
                        timer = 0.0;
                    }
                }
                3 => {
                    let result = self
                        .gpu_readback
                        .lock()
                        .ok()
                        .and_then(|mut readback| readback.take_result());
                    if let Some(result) = result {
                        match result {
                            Ok(image) => {
                                let (green, green_sky, _, white, sky, magenta, cyan) =
                                    analyze_gpu_readback(&image);
                                let terrain_pass = magenta <= 500 && cyan <= 500;
                                let entity_pass =
                                    green > 100 && green_sky > 10 && white > 100 && sky > 500;
                                let (atlas_a, atlas_b, entity_a, entity_b) = self
                                    .autoplay
                                    .as_ref()
                                    .map(|autoplay| {
                                        (
                                            autoplay.texture_atlas_a,
                                            autoplay.texture_atlas_b,
                                            autoplay.texture_entities_a,
                                            autoplay.texture_entities_b,
                                        )
                                    })
                                    .unwrap_or((0, 0, 0, 0));
                                let atlas_changed =
                                    atlas_a != 0 && atlas_b != 0 && atlas_a != atlas_b;
                                let entity_atlas_pass = entity_a > 0 && entity_b > 0;
                                let reference_pass =
                                    if let Some(chunk) = &self.autoplay_entity_chunk {
                                        match compare_gpu_reference(
                                            &image,
                                            chunk,
                                            self.atlas.as_deref(),
                                        ) {
                                            Ok(stats) => {
                                                stats.opaque_pixels > 100
                                                    && stats.opaque_mean_diff <= 12.0
                                                    && stats.opaque_within_25 >= 95.0
                                                    && stats.translucent_pixels > 100
                                                    && stats.translucent_mean_diff <= 25.0
                                                    && stats.translucent_within_40 >= 90.0
                                            }
                                            Err(err) => {
                                                eprintln!("AUTOPLAY TEXTURE reference error={err}");
                                                false
                                            }
                                        }
                                    } else {
                                        false
                                    };
                                let pass = atlas_changed
                                    && entity_atlas_pass
                                    && terrain_pass
                                    && entity_pass
                                    && reference_pass;
                                eprintln!(
                                    "AUTOPLAY TEXTURE readback width={} height={} green={} green_sky={} white={} sky={} magenta={} cyan={} atlas_a={} atlas_b={} atlas_changed={} entity_atlas=shared entity_atlas_check={} terrain_check={} entity_check={} reference_check={} check={}",
                                    image.width,
                                    image.height,
                                    green,
                                    green_sky,
                                    white,
                                    sky,
                                    magenta,
                                    cyan,
                                    atlas_a,
                                    atlas_b,
                                    atlas_changed,
                                    if entity_atlas_pass { "PASS" } else { "FAIL" },
                                    if terrain_pass { "PASS" } else { "FAIL" },
                                    if entity_pass { "PASS" } else { "FAIL" },
                                    if reference_pass { "PASS" } else { "FAIL" },
                                    if pass { "PASS" } else { "FAIL" }
                                );
                            }
                            Err(err) => {
                                eprintln!("AUTOPLAY TEXTURE readback error={err} check=FAIL");
                            }
                        }
                        step = 4;
                        timer = 0.0;
                    } else if timer >= 5.0 {
                        eprintln!("AUTOPLAY TEXTURE readback timeout check=FAIL");
                        step = 4;
                        timer = 0.0;
                    }
                }
                _ => {}
            }
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.texture_step = step;
                autoplay.texture_timer = timer;
            }
        }
        if stage == 17 {
            let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1) as f64;
            let mut step = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.camera_step)
                .unwrap_or(0);
            let mut timer = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.camera_timer)
                .unwrap_or(0.0);
            timer += dt as f32;
            if step == 1 {
                self.orbit_goal_yaw += dt * 55.0;
            }
            match step {
                1 => {
                    if timer >= 2.5 {
                        self.orbit_goal_yaw = self.orbit_yaw;
                        self.orbit_goal_pitch = self.orbit_pitch;
                        self.orbit_goal_distance = self.orbit_distance;
                        let eye = self.orbit_eye();
                        eprintln!(
                            "AUTOPLAY CAMERA moved yaw={:.1} eye={:?} settled={}",
                            self.orbit_yaw,
                            eye,
                            self.camera_settled()
                        );
                        step = 2;
                        timer = 0.0;
                    }
                }
                2 => {
                    if timer >= 0.8 && self.camera_settled() {
                        let stats = self
                            .gpu_stats
                            .lock()
                            .map(|stats| stats.clone())
                            .unwrap_or_default();
                        let eye = self.orbit_eye();
                        let before = self
                            .autoplay
                            .as_ref()
                            .map(|autoplay| autoplay.camera_resorts_before)
                            .unwrap_or(0);
                        let after = stats.translucent_resorts;
                        if let Some(autoplay) = &mut self.autoplay {
                            autoplay.camera_resorts_after = after;
                        }
                        eprintln!(
                            "AUTOPLAY CAMERA readback_request yaw={:.1} eye={:?} resorts_before={} resorts_after={} resort_check={}",
                            self.orbit_yaw,
                            eye,
                            before,
                            after,
                            if after > before { "PASS" } else { "FAIL" }
                        );
                        if let Ok(mut readback) = self.gpu_readback.lock() {
                            readback.request();
                        }
                        step = 3;
                        timer = 0.0;
                    } else if timer >= 4.0 {
                        let resorts = self
                            .gpu_stats
                            .lock()
                            .map(|stats| stats.translucent_resorts)
                            .unwrap_or(0);
                        eprintln!(
                            "AUTOPLAY CAMERA readback_request error=camera_not_settled settled={} resorts={} check=FAIL",
                            self.camera_settled(),
                            resorts
                        );
                        step = 4;
                        timer = 0.0;
                    }
                }
                3 => {
                    let result = self
                        .gpu_readback
                        .lock()
                        .ok()
                        .and_then(|mut readback| readback.take_result());
                    if let Some(result) = result {
                        match result {
                            Ok(image) => {
                                let (green, green_sky, _, white, sky, magenta, cyan) =
                                    analyze_gpu_readback(&image);
                                let terrain_pass = magenta <= 500 && cyan <= 500;
                                let entity_pass =
                                    green > 100 && green_sky > 10 && white > 100 && sky > 500;
                                let reference_pass =
                                    if let Some(chunk) = &self.autoplay_entity_chunk {
                                        match compare_gpu_reference(
                                            &image,
                                            chunk,
                                            self.atlas.as_deref(),
                                        ) {
                                            Ok(stats) => {
                                                stats.opaque_pixels > 100
                                                    && stats.opaque_mean_diff <= 12.0
                                                    && stats.opaque_within_25 >= 95.0
                                                    && stats.translucent_pixels > 100
                                                    && stats.translucent_mean_diff <= 25.0
                                                    && stats.translucent_within_40 >= 90.0
                                            }
                                            Err(err) => {
                                                eprintln!("AUTOPLAY CAMERA reference error={err}");
                                                false
                                            }
                                        }
                                    } else {
                                        false
                                    };
                                let (before, after) = self
                                    .autoplay
                                    .as_ref()
                                    .map(|autoplay| {
                                        (
                                            autoplay.camera_resorts_before,
                                            autoplay.camera_resorts_after,
                                        )
                                    })
                                    .unwrap_or((0, 0));
                                let resort_pass = after > before;
                                let pass =
                                    terrain_pass && entity_pass && reference_pass && resort_pass;
                                eprintln!(
                                    "AUTOPLAY CAMERA readback width={} height={} green={} green_sky={} white={} sky={} magenta={} cyan={} yaw={:.1} eye={:?} resorts_before={} resorts_after={} terrain_check={} entity_check={} reference_check={} resort_check={} check={}",
                                    image.width,
                                    image.height,
                                    green,
                                    green_sky,
                                    white,
                                    sky,
                                    magenta,
                                    cyan,
                                    self.orbit_yaw,
                                    self.orbit_eye(),
                                    before,
                                    after,
                                    if terrain_pass { "PASS" } else { "FAIL" },
                                    if entity_pass { "PASS" } else { "FAIL" },
                                    if reference_pass { "PASS" } else { "FAIL" },
                                    if resort_pass { "PASS" } else { "FAIL" },
                                    if pass { "PASS" } else { "FAIL" }
                                );
                            }
                            Err(err) => {
                                eprintln!("AUTOPLAY CAMERA readback error={err} check=FAIL");
                            }
                        }
                        step = 4;
                        timer = 0.0;
                    } else if timer >= 5.0 {
                        eprintln!("AUTOPLAY CAMERA readback timeout check=FAIL");
                        step = 4;
                        timer = 0.0;
                    }
                }
                _ => {}
            }
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.camera_step = step;
                autoplay.camera_timer = timer;
            }
        }
        if stage == 18 {
            let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1);
            let mut step = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.goto_step)
                .unwrap_or(0);
            let mut timer = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.goto_timer)
                .unwrap_or(0.0);
            timer += dt;
            match step {
                1 if timer >= 1.0
                    && self.stream_status.near_loaded > 0
                    && self.stream_status.near_loaded >= self.stream_status.near_total =>
                {
                    self.show_panel(PanelKind::GoTo);
                    self.goto_x = 400.0;
                    self.goto_y = 96.0;
                    self.goto_z = 3008.0;
                    eprintln!(
                        "AUTOPLAY GOTO box panel={} panel_open={} x={:.1} y={:.1} z={:.1} origin={:?} near={}/{}",
                        self.panel_name(),
                        self.panel_open,
                        self.goto_x,
                        self.goto_y,
                        self.goto_z,
                        self.orbit_target,
                        self.stream_status.near_loaded,
                        self.stream_status.near_total
                    );
                    step = 2;
                    timer = 0.0;
                }
                2 if timer >= 0.5 => {
                    self.jump_to_history(
                        GotoHistoryEntry {
                            dimension: self.dimension,
                            x: self.goto_x,
                            y: self.goto_y,
                            z: self.goto_z,
                        },
                        ctx,
                    );
                    self.orbit_goal_distance = 72.0;
                    self.orbit_goal_pitch = 28.0;
                    self.orbit_goal_yaw = 35.0;
                    eprintln!(
                        "AUTOPLAY GOTO jump target={:?} panel_open={} history={:?}",
                        self.orbit_goal_target,
                        self.panel_open,
                        self.goto_history
                            .first()
                            .map(|entry| { (entry.dimension, entry.x, entry.y, entry.z) })
                    );
                    step = 3;
                    timer = 0.0;
                }
                3 if timer >= 1.5
                    && self.stream_status.near_loaded >= 25
                    && (self.orbit_target[0] - 400.5).abs() < 2.0
                    && (self.orbit_target[2] - 3008.5).abs() < 2.0 =>
                {
                    let center = self.focus_chunk();
                    let mut chunks = 0usize;
                    let mut planks = 0usize;
                    let mut stairs = 0usize;
                    let mut logs = 0usize;
                    let mut leaves = 0usize;
                    let mut oak_leaves = 0usize;
                    let mut grass = 0usize;
                    for key in self.streamer.near_chunk_keys() {
                        if (key.pos.x - center.x).abs() > 2 || (key.pos.z - center.z).abs() > 2 {
                            continue;
                        }
                        let Some(data) = self.streamer.chunk_data(&key) else {
                            continue;
                        };
                        chunks += 1;
                        for index in &data.blocks {
                            let Some(block) = data.block_palette.get(*index as usize) else {
                                continue;
                            };
                            match block.name.as_str() {
                                "minecraft:dark_oak_planks" => planks += 1,
                                "minecraft:dark_oak_stairs" => stairs += 1,
                                "minecraft:dark_oak_log" => logs += 1,
                                "minecraft:dark_oak_leaves" => leaves += 1,
                                "minecraft:oak_leaves" => oak_leaves += 1,
                                "minecraft:grass_block" => grass += 1,
                                _ => {}
                            }
                        }
                    }
                    let focus = self.focus_block();
                    let history_ok = self.goto_history.first().is_some_and(|entry| {
                        entry.dimension == Dimension::Overworld
                            && (entry.x - 400.0).abs() < 0.5
                            && (entry.z - 3008.0).abs() < 0.5
                    });
                    let focus_ok =
                        (focus[0] - 400.5).abs() < 2.5 && (focus[2] - 3008.5).abs() < 2.5;
                    let shown = planks > 0 && stairs > 0 && logs > 0 && leaves > 0 && grass > 0;
                    let pass = shown && history_ok && focus_ok && chunks >= 9;
                    eprintln!(
                        "AUTOPLAY GOTO check chunks={} planks={} stairs={} dark_oak_log={} dark_oak_leaves={} oak_leaves={} grass={} focus={:?} history_ok={} focus_ok={} check={}",
                        chunks,
                        planks,
                        stairs,
                        logs,
                        leaves,
                        oak_leaves,
                        grass,
                        focus,
                        history_ok,
                        focus_ok,
                        if pass { "PASS" } else { "FAIL" }
                    );
                    step = 4;
                    timer = 0.0;
                }
                3 if timer >= 9.0 => {
                    eprintln!(
                        "AUTOPLAY GOTO check timeout near={}/{} busy={} target={:?} check=FAIL",
                        self.stream_status.near_loaded,
                        self.stream_status.near_total,
                        self.stream_status.busy,
                        self.orbit_target
                    );
                    step = 4;
                    timer = 0.0;
                }
                4 if timer >= 1.0 => {
                    let before_y = self.orbit_goal_target[1];
                    self.save_camera_bookmark();
                    let bookmarks = self.camera_bookmarks.len();
                    self.cycle_camera_bookmark(ctx);
                    self.nudge_vertical(8.0);
                    let moved = (self.orbit_goal_target[1] - before_y).abs() > 1.0;
                    self.show_player_marker = true;
                    let unloaded_feedback = self.unloaded_region_feedback();
                    let pass = bookmarks > 0 && moved && self.show_player_marker;
                    eprintln!(
                        "AUTOPLAY NAV bookmarks={} moved={} marker={} unloaded_feedback={} check={}",
                        bookmarks,
                        moved,
                        self.show_player_marker,
                        unloaded_feedback,
                        if pass { "PASS" } else { "FAIL" }
                    );
                    self.show_player_marker = false;
                    step = 5;
                    timer = 0.0;
                }
                _ => {}
            }
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.goto_step = step;
                autoplay.goto_timer = timer;
            }
        }
        let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1) as f64;
        match stage {
            8 => {
                self.orbit_goal_yaw += dt * 45.0;
            }
            9 => {
                let forward = self.fly_forward();
                for axis in 0..3 {
                    self.fly_pos[axis] += forward[axis] * self.fly_speed * 0.45 * dt;
                }
                self.fly_yaw += dt * 10.0;
            }
            _ => {}
        }
        ctx.request_repaint();
    }

    fn frame_tick(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let dt = self
            .last_frame
            .map(|last| now.duration_since(last).as_secs_f32())
            .unwrap_or(0.016)
            .clamp(0.0005, 0.25);
        self.last_frame = Some(now);
        self.frame_ms = dt * 1000.0;
        if let Some(autoplay) = &mut self.autoplay {
            autoplay.frames.push(dt);
        }
        if self.world_active && self.continuous {
            self.frame_times.push_back(dt);
            while self.frame_times.len() > 60 {
                self.frame_times.pop_front();
            }
            let avg: f32 =
                self.frame_times.iter().sum::<f32>() / self.frame_times.len().max(1) as f32;
            self.fps = if avg > 0.0 { 1.0 / avg } else { 0.0 };
        } else if self.frame_times.len() > 8 {
            self.frame_times.clear();
            self.fps = 0.0;
        }
        self.tick_camera(ctx, dt as f64);
        if self.world_active {
            let center = self.focus_chunk();
            let cut = self.effective_cut();
            self.stream_status = self.streamer.update(
                center,
                self.view_distance,
                self.lod_enabled,
                cut,
                self.lighting_mode,
            );
            if self.pending_auto_y
                && let Some((seed, dimension)) = self.streamer.active_seed()
            {
                let focus = self.focus_block();
                let key = DataKey {
                    seed: seed.bits(),
                    dimension,
                    pos: center,
                };
                if let Some(chunk) = self.streamer.chunk_data(&key) {
                    let local_x = ((focus[0].floor() as i64) - center.x * 16).clamp(0, 15) as i32;
                    let local_z = ((focus[2].floor() as i64) - center.z * 16).clamp(0, 15) as i32;
                    let surface = chunk.surface_y(local_x, local_z).unwrap_or(chunk.min_y);
                    if dimension == Dimension::Nether {
                        let mut pocket = None;
                        for y in (chunk.min_y + 2..=88).rev() {
                            let air = |offset: i32| {
                                chunk
                                    .block_at(local_x, y + offset, local_z)
                                    .is_some_and(|block| block.air)
                            };
                            let floor = chunk
                                .block_at(local_x, y - 1, local_z)
                                .is_some_and(|block| !block.air && block.fluid == FluidKind::None);
                            if air(0) && air(1) && air(2) && floor {
                                pocket = Some(y);
                                break;
                            }
                        }
                        if let Some(y) = pocket {
                            let target_y = y as f64 + 1.0;
                            self.orbit_target[1] = target_y;
                            self.orbit_goal_target[1] = target_y;
                            self.orbit_distance = self.orbit_distance.min(56.0);
                            self.orbit_goal_distance = self.orbit_goal_distance.min(56.0);
                            self.orbit_goal_pitch = self.orbit_goal_pitch.clamp(8.0, 24.0);
                        }
                    }
                    if surface > chunk.min_y && dimension != Dimension::Nether {
                        let target_y = surface as f64 + 3.0;
                        self.orbit_target[1] = target_y;
                        self.orbit_goal_target[1] = target_y;
                    }
                    self.pending_auto_y = false;
                }
            }
            self.data_origin = Some(self.jar_path().display().to_string());
        }
        if let Some(error) = self.stream_status.last_error.clone() {
            self.load_error = Some(error);
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("MCSEEDR")
                    .size(19.0)
                    .strong()
                    .color(ACCENT),
            );
            ui.add_space(2.0);
            ui.label(egui::RichText::new("World Explorer").size(12.0).color(MUTED));
            ui.add_space(10.0);
            let previous_edition = self.edition;
            ui.selectable_value(&mut self.edition, Edition::Java, "Java")
                .on_hover_text(format!(
                    "Java Edition. Cubiomes maps for supported versions and real Java {} terrain.",
                    terrain_versions_text()
                ));
            ui.selectable_value(&mut self.edition, Edition::Bedrock, "Bedrock")
                .on_hover_text("Bedrock Edition. Overworld biome maps for Bedrock 1.18 to 1.21 use the shared Java biome model from 1.18.30, and slime chunks use the fixed seed-independent Bedrock pattern; terrain, structures and features stay Unsupported.");
            if self.edition != previous_edition {
                self.version_key = match self.edition {
                    Edition::Java => "26.3".to_string(),
                    Edition::Bedrock => "1.21".to_string(),
                };
                self.apply_world_change(ctx, false);
            }
            ui.add_space(6.0);
            let edition = self.edition;
            let selected_label = for_edition(edition)
                .find(|entry| entry.id == self.version_key)
                .map(|entry| format!("{}  ·  {}", entry.id, entry.backend))
                .unwrap_or_else(|| self.version_key.clone());
            let mut new_version: Option<String> = None;
            egui::ComboBox::from_id_salt("version-combo")
                .selected_text(selected_label)
                .width(168.0)
                .show_ui(ui, |ui| {
                    let mut groups: Vec<(&'static str, Vec<&'static VersionEntry>)> = Vec::new();
                    for entry in for_edition(edition) {
                        let group = version_group(entry);
                        if let Some((_, entries)) = groups.iter_mut().find(|(name, _)| *name == group)
                        {
                            entries.push(entry);
                        } else {
                            groups.push((group, vec![entry]));
                        }
                    }
                    groups.sort_by_key(|(group, _)| match *group {
                        "Real terrain" => 0,
                        "Biome and relief maps" => 1,
                        "Biome maps" => 2,
                        _ => 3,
                    });
                    for (index, (group, entries)) in groups.into_iter().enumerate() {
                        if index > 0 {
                            ui.separator();
                        }
                        ui.label(egui::RichText::new(group).strong().color(MUTED).size(11.5));
                        for entry in entries {
                            let label = format!("{}  ·  {}", entry.id, entry.backend);
                            let selected = entry.id == self.version_key;
                            let response = ui
                                .selectable_label(selected, label)
                                .on_hover_text(format!(
                                    "Biomes: {} | Terrain: {} | Structures: {} | Features: {}\n{}",
                                    entry.capability(Aspect::Biomes).label(),
                                    entry.capability(Aspect::Terrain).label(),
                                    entry.capability(Aspect::Structures).label(),
                                    entry.capability(Aspect::Features).label(),
                                    entry.notes
                                ));
                            if response.clicked() {
                                new_version = Some(entry.id.to_string());
                            }
                        }
                    }
                });
            if let Some(version) = new_version
                && version != self.version_key
            {
                let was_terrain = self.is_terrain_version();
                self.version_key = version;
                let now_terrain = self.is_terrain_version();
                self.apply_world_change(ctx, !was_terrain || !now_terrain);
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Seed").color(MUTED));
            let seed_response = ui.add(
                egui::TextEdit::singleline(&mut self.seed_text)
                    .desired_width(170.0)
                    .hint_text("Seed number or text"),
            );
            self.seed_focused = seed_response.has_focus();
            let enter_pressed =
                seed_response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if enter_pressed {
                self.start_load(ctx, true);
            }
            let busy_label = self.downloading || self.textures_loading();
            let load_label = if busy_label { "Loading..." } else { "Load" };
            let load_button = egui::Button::new(
                egui::RichText::new(load_label)
                    .strong()
                    .color(egui::Color32::from_rgb(10, 20, 18)),
            )
            .fill(ACCENT)
            .stroke(egui::Stroke::NONE);
            if ui
                .add_enabled(!busy_label, load_button)
                .on_hover_text("Load this seed with the selected version and dimension. Enter in the seed box does the same.")
                .clicked()
            {
                self.start_load(ctx, true);
            }
            if ui
                .small_button("Copy")
                .on_hover_text("Copy the seed text to the clipboard.")
                .clicked()
            {
                ui.ctx().copy_text(self.seed_text.clone());
                self.copy_message = "Seed copied".to_string();
            }
            if ui
                .small_button("Save seed")
                .on_hover_text("Save this seed with its version, dimension and position to the saved seeds list in the World panel.")
                .clicked()
            {
                self.save_current_seed();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button("Menu", |ui| {
                    if ui
                        .button("Share coordinates")
                        .on_hover_text("Copy the seed, dimension and hovered or focused block coordinates.")
                        .clicked()
                    {
                        let (x, y, z) = if let Some(hover) = &self.hover {
                            (hover.x, hover.y, hover.z)
                        } else {
                            let focus = self.focus_block();
                            (
                                focus[0].floor() as i64,
                                focus[1].floor() as i64,
                                focus[2].floor() as i64,
                            )
                        };
                        let text = format!(
                            "MCSEEDR seed {} at X {} Y {} Z {} ({}) · https://github.com/PatrickJnr/MCSEEDR",
                            self.seed_text.trim(),
                            x,
                            y,
                            z,
                            self.dimension.label()
                        );
                        ui.ctx().copy_text(text);
                        self.copy_message = "Coordinates copied".to_string();
                        ui.close();
                    }
                    if ui
                        .button("About")
                        .on_hover_text("App version, credits, links and update check.")
                        .clicked()
                    {
                        self.about_open = true;
                        ui.close();
                    }
                    if ui
                        .button("Keys")
                        .on_hover_text("Keyboard shortcut help (F1).")
                        .clicked()
                    {
                        self.shortcuts_open = true;
                        ui.close();
                    }
                })
                .response
                .on_hover_text("Share coordinates, About and Keys");
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let previous_dimension = self.dimension;
            for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
                let cap_aspect = match dimension {
                    Dimension::Overworld => Aspect::Overworld,
                    Dimension::Nether => Aspect::Nether,
                    Dimension::End => Aspect::End,
                };
                let level = self
                    .current_entry()
                    .map(|entry| entry.capability(cap_aspect))
                    .unwrap_or(CapabilityLevel::Unsupported);
                let selected = self.dimension == dimension;
                let label = if selected {
                    egui::RichText::new(dimension.label())
                        .strong()
                        .color(ACCENT)
                } else {
                    egui::RichText::new(dimension.label())
                };
                ui.selectable_value(&mut self.dimension, dimension, label)
                    .on_hover_text(format!(
                        "{}: {}. {}",
                        dimension.label(),
                        level.label(),
                        level_explanation(level)
                    ));
            }
            if self.dimension != previous_dimension {
                self.apply_world_change(ctx, true);
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if let Some(entry) = self.current_entry() {
                capability_chip(ui, "Biomes", entry.capability(Aspect::Biomes));
                capability_chip(ui, "Terrain", entry.capability(Aspect::Terrain));
                capability_chip(ui, "Structures", entry.capability(Aspect::Structures));
                capability_chip(ui, "Features", entry.capability(Aspect::Features));
                capability_chip(ui, "Blocks", entry.capability(Aspect::BlockRendering));
            }
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(error) = &self.load_error {
                ui.label(egui::RichText::new("Error").color(ERROR).strong());
                ui.label(egui::RichText::new(error).color(ERROR).size(12.0));
            } else if self.textures_loading() {
                ui.add(egui::Spinner::new().size(12.0).color(ACCENT));
                ui.label(
                    egui::RichText::new("Loading block textures and models...")
                        .color(ACCENT)
                        .size(12.0),
                );
            } else if let Some(message) = &self.download_message {
                ui.label(egui::RichText::new(message).color(WARN).size(12.0));
            } else if self.map.loading {
                ui.add(egui::Spinner::new().size(12.0).color(ACCENT));
                ui.label(
                    egui::RichText::new("Generating biome map...")
                        .color(ACCENT)
                        .size(12.0),
                );
            } else if self.search_loading {
                ui.add(egui::Spinner::new().size(12.0).color(ACCENT));
                ui.label(
                    egui::RichText::new("Searching structures...")
                        .color(ACCENT)
                        .size(12.0),
                );
            } else if self.export_running {
                ui.label(
                    egui::RichText::new(format!("Exporting: {}", self.export_stage))
                        .color(ACCENT)
                        .size(12.0),
                );
            } else if self.jars_downloading {
                ui.add(egui::Spinner::new().size(12.0).color(ACCENT));
                ui.label(
                    egui::RichText::new("Downloading official jars...")
                        .color(ACCENT)
                        .size(12.0),
                );
            }
            if self.world_active {
                if self.stream_status.busy {
                    ui.add(egui::Spinner::new().size(12.0).color(ACCENT));
                    ui.add(
                        egui::ProgressBar::new(self.load_progress_fraction())
                            .desired_width(120.0)
                            .show_percentage(),
                    )
                    .on_hover_text("Near chunks stream first, then far LOD chunks.");
                }
                ui.label(
                    egui::RichText::new(format!(
                        "Near {}/{}  ·  LOD {}/{}",
                        self.stream_status.near_loaded,
                        self.stream_status.near_total,
                        self.stream_status.lod_loaded,
                        self.stream_status.lod_total
                    ))
                    .color(MUTED)
                    .size(11.5),
                );
            }
            if !self.copy_message.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(&self.copy_message)
                            .color(ACCENT)
                            .size(11.5),
                    );
                });
            }
        });
    }

    fn icon_rail(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(8.0);
            for (panel, label) in PANELS {
                let selected = self.panel == panel && self.panel_open;
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::click());
                let fill = if selected {
                    ACCENT_DIM
                } else if response.hovered() {
                    TAB_BG
                } else {
                    egui::Color32::TRANSPARENT
                };
                ui.painter()
                    .rect_filled(rect, egui::CornerRadius::same(4), fill);
                if selected {
                    ui.painter().rect_stroke(
                        rect,
                        egui::CornerRadius::same(4),
                        egui::Stroke::new(1.0, ACCENT),
                        egui::StrokeKind::Inside,
                    );
                }
                let color = if selected {
                    ACCENT
                } else if response.hovered() {
                    egui::Color32::WHITE
                } else {
                    MUTED
                };
                draw_panel_icon(ui.painter(), rect, panel, color);
                if response.on_hover_text(label).clicked() {
                    self.toggle_panel(panel);
                }
                ui.add_space(5.0);
            }
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 22.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                let close = egui::Button::new(egui::RichText::new("×").size(17.0).color(MUTED))
                    .frame(false);
                if ui.add(close).on_hover_text("Close panel").clicked() {
                    self.panel_open = false;
                }
            },
        );
        ui.add_space(2.0);
        ui.separator();
        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.panel {
                PanelKind::World => self.world_panel(ui, ctx),
                PanelKind::Biomes => self.biomes_panel(ui, ctx),
                PanelKind::Structures => self.structures_panel(ui, ctx, false),
                PanelKind::Find => self.structures_panel(ui, ctx, true),
                PanelKind::Compare => self.compare_panel(ui, ctx),
                PanelKind::Pins => self.pins_panel(ui, ctx),
                PanelKind::Display => self.display_panel(ui, ctx),
                PanelKind::GoTo => {}
                PanelKind::Export => self.export_panel(ui, ctx),
                PanelKind::Help => self.help_panel(ui),
            });
    }

    fn world_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("World");
        if let Some(entry) = self.current_entry() {
            card(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!("{} {}", entry.edition.label(), entry.label))
                        .strong(),
                );
                ui.label(egui::RichText::new(format!("Backend: {}", entry.backend)).color(MUTED));
                ui.label(egui::RichText::new(entry.notes).color(MUTED).size(12.0));
            });
            ui.label(egui::RichText::new("Saved seeds").strong());
            if self.saved_seeds.entries.is_empty() {
                ui.label(
                    egui::RichText::new("Press Save seed in the top bar to keep a seed here.")
                        .color(MUTED)
                        .size(12.0),
                );
            }
            let mut edit = self.saved_seed_edit.take();
            let entries = self.saved_seeds.entries.clone();
            let mut load_seed: Option<usize> = None;
            let mut remove_seed: Option<usize> = None;
            let mut start_rename: Option<usize> = None;
            let mut finish_rename: Option<usize> = None;
            let mut cancel_rename = false;
            for (index, entry) in entries.iter().enumerate() {
                ui.add_space(3.0);
                card(ui, |ui| {
                    if let Some((edit_index, edit_text)) = edit.as_mut()
                        && *edit_index == index
                    {
                        ui.horizontal(|ui| {
                            let response =
                                ui.add(egui::TextEdit::singleline(edit_text).desired_width(150.0));
                            if response.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter))
                            {
                                finish_rename = Some(index);
                            }
                            if ui.small_button("Save").clicked() {
                                finish_rename = Some(index);
                            }
                            if ui.small_button("Cancel").clicked() {
                                cancel_rename = true;
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&entry.name).strong().size(12.5));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("Remove").clicked() {
                                        remove_seed = Some(index);
                                    }
                                    if ui.small_button("Rename").clicked() {
                                        start_rename = Some(index);
                                    }
                                    if ui.small_button("Load").clicked() {
                                        load_seed = Some(index);
                                    }
                                },
                            );
                        });
                        ui.label(
                            egui::RichText::new(format!(
                                "Seed {} · {} {} · {}",
                                entry.seed,
                                edition_short(entry.edition),
                                entry.version,
                                entry.dimension.label()
                            ))
                            .color(MUTED)
                            .size(11.5),
                        );
                        if let Some(position) = entry.position {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Position X {:.1} Y {:.1} Z {:.1}",
                                    position[0], position[1], position[2]
                                ))
                                .color(MUTED)
                                .size(11.5),
                            );
                        }
                    }
                });
            }
            if cancel_rename {
                edit = None;
            }
            if let Some(index) = finish_rename
                && let Some((edit_index, text)) = edit.take()
            {
                if edit_index == index && self.saved_seeds.rename(index, &text) {
                    self.persist_saved_seeds();
                } else if edit_index == index {
                    self.saved_seeds_message = "Saved seed name cannot be empty".to_string();
                    edit = Some((edit_index, text));
                }
            }
            if let Some(index) = start_rename
                && let Some(entry) = self.saved_seeds.get(index)
            {
                edit = Some((index, entry.name.clone()));
            }
            if let Some(index) = remove_seed
                && let Some(removed) = self.saved_seeds.remove(index)
            {
                self.persist_saved_seeds();
                self.saved_seeds_message = format!(
                    "Removed {} · saved seeds file: {}",
                    removed.name,
                    self.saved_seeds.path.display()
                );
                if edit
                    .as_ref()
                    .is_some_and(|(edit_index, _)| *edit_index == index)
                {
                    edit = None;
                }
            }
            self.saved_seed_edit = edit;
            if let Some(index) = load_seed {
                self.load_saved_seed(index, ctx);
            }
            if !self.saved_seeds_message.is_empty() {
                ui.label(
                    egui::RichText::new(&self.saved_seeds_message)
                        .color(MUTED)
                        .size(11.5),
                );
            }
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Export / import JSON").strong());
            let mut io_path = self.saved_seeds_io_path.clone();
            let mut export_clicked = false;
            let mut import_clicked = false;
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut io_path)
                        .desired_width(190.0)
                        .hint_text("saved-seeds.json path"),
                );
            });
            ui.horizontal(|ui| {
                if ui
                    .small_button("Export JSON")
                    .on_hover_text("Write the saved seeds list to the JSON file above.")
                    .clicked()
                {
                    export_clicked = true;
                }
                if ui
                    .small_button("Import JSON")
                    .on_hover_text("Merge saved seeds from the JSON file above into this list.")
                    .clicked()
                {
                    import_clicked = true;
                }
            });
            self.saved_seeds_io_path = io_path;
            if export_clicked {
                let path = PathBuf::from(self.saved_seeds_io_path.trim());
                self.saved_seeds_message = match self.saved_seeds.export_to(&path) {
                    Ok(()) => format!(
                        "Exported {} saved seeds to {}",
                        self.saved_seeds.entries.len(),
                        path.display()
                    ),
                    Err(err) => format!("Could not export saved seeds: {err}"),
                };
            }
            if import_clicked {
                let path = PathBuf::from(self.saved_seeds_io_path.trim());
                self.saved_seeds_message = match self.saved_seeds.import_from(&path) {
                    Ok((added, updated)) => {
                        self.persist_saved_seeds();
                        format!(
                            "Imported saved seeds: {added} added, {updated} updated · file: {}",
                            self.saved_seeds.path.display()
                        )
                    }
                    Err(err) => format!("Could not import saved seeds: {err}"),
                };
            }
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Batch export").strong());
            let mut batch_out = self.saved_export_out.clone();
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut batch_out)
                        .desired_width(190.0)
                        .hint_text("PNG + structure output folder"),
                )
                .on_hover_text("Folder for the batch PNGs, per-seed structure JSON files and batch-manifest.json. Empty uses the default export folder.");
            });
            self.saved_export_out = batch_out;
            let batch_clicked = ui
                .add_enabled(
                    !self.saved_export_running,
                    egui::Button::new(if self.saved_export_running {
                        "Exporting..."
                    } else {
                        "Export all PNGs"
                    })
                    .small(),
                )
                .on_hover_text("Export a PNG and a structure list for every Java saved seed using its stored seed, version, dimension and position. Bedrock entries are skipped.")
                .clicked();
            if batch_clicked {
                self.start_saved_batch_export(ctx);
            }
            if !self.saved_export_message.is_empty() {
                let color = if self.saved_export_running {
                    MUTED
                } else if self.saved_export_message.contains("failed")
                    || self.saved_export_message.contains("Could not")
                    || self.saved_export_message.contains("No saved")
                {
                    ERROR
                } else {
                    TEXT
                };
                ui.label(
                    egui::RichText::new(&self.saved_export_message)
                        .color(color)
                        .size(11.5),
                );
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Capability labels").strong());
            ui.label(
                egui::RichText::new("Hover a label to see what it means.")
                    .color(MUTED)
                    .size(12.0),
            );
            ui.add_space(4.0);
            for aspect in ALL_ASPECTS {
                let level = entry.capability(aspect);
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [128.0, 20.0],
                        egui::Label::new(egui::RichText::new(aspect.label()).size(12.5)),
                    );
                    capability_chip(ui, level.label(), level);
                });
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Recent seeds").strong());
            if self.recent_seeds.is_empty() {
                ui.label(
                    egui::RichText::new("Loaded seeds appear here automatically.")
                        .color(MUTED)
                        .size(12.0),
                );
            }
            let mut load_recent: Option<String> = None;
            let mut remove_recent: Option<usize> = None;
            for (index, seed) in self.recent_seeds.iter().enumerate() {
                ui.add_space(3.0);
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(seed).strong().size(12.5));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Remove").clicked() {
                                remove_recent = Some(index);
                            }
                            if ui.small_button("Load").clicked() {
                                load_recent = Some(seed.clone());
                            }
                        });
                    });
                });
            }
            if let Some(index) = remove_recent {
                self.recent_seeds.remove(index);
            }
            if let Some(seed) = load_recent {
                self.seed_text = seed;
                self.start_load(ctx, true);
            }
            ui.add_space(8.0);
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Accuracy notes").strong());
            ui.label(
                egui::RichText::new(format!("Java {} run real terrain, features and jar-derived structures with structure starts, templates and the beardifier from official data. Spawn uses the selected version's spawn search and surface rules, lighting propagates 15-level sky and block light with a toggle, and block entity positions plus entities are captured and render with vanilla entity models and client-jar textures for common mobs, with idle and walk animation, or coloured stand-ins when assets are missing. Viewer block textures load from local Minecraft assets at runtime; registry map colours are used when no assets are found.", terrain_versions_text()))
                    .color(MUTED)
                    .size(12.0),
            );
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Official jars").strong());
            ui.label(
                egui::RichText::new(format!(
                    "Jars are stored in {} as <version>/server-<version>.jar and <version>/client-<version>.jar using the version selector id (for example 1.20 stores jars for Minecraft 1.20.6). Files download from Mojang and are never bundled with MCSEEDR.",
                    default_jars_dir().display()
                ))
                .color(MUTED)
                .size(12.0),
            );
            let jars_clicked = ui
                .add_enabled(
                    !self.jars_downloading,
                    egui::Button::new(
                        egui::RichText::new(if self.jars_downloading {
                            "Downloading official jars..."
                        } else {
                            "Download official jars"
                        })
                        .strong(),
                    )
                    .fill(ACCENT_DIM),
                )
                .on_hover_text(
                    "Fetches every supported official Java server jar that Mojang publishes and every client jar into the local jars folder. Existing valid jars are kept; broken files are replaced.",
                )
                .clicked();
            if jars_clicked && !self.jars_downloading {
                self.jars_downloading = true;
                self.jars_progress = 0.0;
                self.jars_summary = None;
                self.jars_message = "Preparing jar download...".to_string();
                let (tx, rx) = mpsc::channel();
                self.jars_rx = Some(rx);
                thread::spawn(move || {
                    let mut sink = |progress: JarDownloadProgress| {
                        let _ = tx.send(JarsMessage::Progress(progress));
                    };
                    let result =
                        download_all_java_jars(None, &mut sink).map_err(|err| format!("{err:#}"));
                    let _ = tx.send(JarsMessage::Done(result));
                });
            }
            if self.jars_downloading {
                ui.add(egui::ProgressBar::new(self.jars_progress).show_percentage());
            }
            if !self.jars_message.is_empty() {
                ui.label(
                    egui::RichText::new(&self.jars_message)
                        .color(MUTED)
                        .size(11.5),
                );
            }
            if let Some(summary) = &self.jars_summary {
                ui.label(
                    egui::RichText::new(summary)
                        .color(if summary.starts_with("All") {
                            ACCENT
                        } else {
                            WARN
                        })
                        .size(11.5),
                );
            }
            ui.label(
                egui::RichText::new(format!(
                    "Texture source: {}",
                    self.texture_source
                        .as_deref()
                        .unwrap_or("none found, using registry map colours")
                ))
                .color(MUTED)
                .size(12.0),
            );
            if let Some(entry) = self.current_entry()
                && entry.edition == Edition::Java
            {
                let jar_state = if client_jar_candidates(entry.id)
                    .iter()
                    .any(|path| path.is_file())
                {
                    "cached"
                } else {
                    "not cached"
                };
                ui.label(
                    egui::RichText::new(format!(
                        "Java {} client textures: {}",
                        entry.id, jar_state
                    ))
                    .color(MUTED)
                    .size(12.0),
                );
            }
            ui.label(
                egui::RichText::new("Map-only versions never invent block terrain. They show real Cubiomes biome cells, version-appropriate structure finder entries and optional Approximate relief shading from Cubiomes surface-height estimates.")
                    .color(MUTED)
                    .size(12.0),
            );
        }
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Streaming and GPU").strong());
        let gpu = self
            .gpu_stats
            .lock()
            .map(|stats| stats.clone())
            .unwrap_or_default();
        card(ui, |ui| {
            ui.label(format!(
                "GPU chunks: {} · visible: {}",
                gpu.gpu_chunks, gpu.visible_chunks
            ));
            ui.label(format!(
                "Upload queue: {} · uploaded this frame: {}",
                gpu.queued_uploads, gpu.uploaded_this_frame
            ));
            ui.label(format!(
                "Worker threads: {} · avg generate {:.1} ms · avg mesh {:.1} ms",
                self.stream_status.workers,
                self.stream_status.avg_gen_ms,
                self.stream_status.avg_mesh_ms
            ));
            ui.label(format!(
                "Generated: {} · meshed: {}",
                self.stream_status.generated, self.stream_status.meshed
            ));
        });
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Chunk cache").strong());
        card(ui, |ui| {
            let stats = &self.chunk_cache_stats;
            let mib = 1024.0 * 1024.0;
            ui.label(format!(
                "Disk cache: {} files · {:.1} MiB used · {:.0} MiB limit",
                stats.files,
                stats.bytes as f64 / mib,
                DEFAULT_CHUNK_CACHE_BYTES as f64 / mib
            ));
            ui.horizontal(|ui| {
                if ui
                    .button("Clear chunk cache")
                    .on_hover_text("Delete cached chunks and structure results. Saved seeds, waypoints and jars are not touched.")
                    .clicked()
                {
                    let cache = ChunkDiskCache::new(&default_cache_dir(), DEFAULT_CHUNK_CACHE_BYTES);
                    self.copy_message = match cache.clear() {
                        Ok(()) => "Chunk cache cleared".to_string(),
                        Err(error) => format!("Cache clear failed: {error}"),
                    };
                    self.chunk_cache_stats = cache.stats();
                    self.chunk_cache_checked = Some(Instant::now());
                }
                if ui
                    .button("Trim to limit")
                    .on_hover_text("Remove the oldest cached chunks until the cache is under its size limit.")
                    .clicked()
                {
                    let cache = ChunkDiskCache::new(&default_cache_dir(), DEFAULT_CHUNK_CACHE_BYTES);
                    let trimmed = cache.trim();
                    self.copy_message = format!(
                        "Chunk cache trimmed to {} files · {:.1} MiB",
                        trimmed.files,
                        trimmed.bytes as f64 / mib
                    );
                    self.chunk_cache_stats = cache.stats();
                    self.chunk_cache_checked = Some(Instant::now());
                }
            });
            ui.label(
                egui::RichText::new("Chunks, structures and features are cached on disk per version, seed, dimension and jar fingerprint, and invalidated when generator changes. Cache files stay outside the repository.")
                    .color(MUTED)
                    .size(11.5),
            );
        });
        if let Some(origin) = &self.data_origin {
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Worldgen data source").strong());
            ui.label(egui::RichText::new(origin).color(MUTED).size(11.5));
            ui.label(
                egui::RichText::new("The official selected-version jar is read at runtime from the local cache. No game assets are stored in the repository.")
                    .color(MUTED)
                    .size(11.5),
            );
        }
    }

    fn biomes_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("Biomes");
        let entry = self.current_entry();
        let level = entry
            .map(|entry| entry.capability(Aspect::Biomes))
            .unwrap_or(CapabilityLevel::Unsupported);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Biomes").color(MUTED));
            capability_chip(ui, level.label(), level);
        });
        if level == CapabilityLevel::Unsupported {
            unsupported_card(ui, "Biome maps are not available for this selection.");
            return;
        }
        ui.add_space(6.0);
        let size = ui.available_width().clamp(180.0, 300.0);
        let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(
            rect,
            egui::CornerRadius::same(4),
            egui::Color32::from_rgb(10, 13, 18),
        );
        if let Some(texture) = &self.map.texture {
            painter.image(
                texture.id(),
                rect.shrink(1.0),
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        } else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                if self.map.loading {
                    "Computing biome map..."
                } else {
                    "No biome map yet"
                },
                egui::FontId::proportional(13.0),
                MUTED,
            );
        }
        painter.rect_stroke(
            rect,
            egui::CornerRadius::same(4),
            egui::Stroke::new(1.0, BORDER),
            egui::StrokeKind::Inside,
        );
        let center = rect.center();
        let cross = egui::Stroke::new(
            1.5,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 190),
        );
        painter.line_segment(
            [
                egui::pos2(center.x - 7.0, center.y),
                egui::pos2(center.x + 7.0, center.y),
            ],
            cross,
        );
        painter.line_segment(
            [
                egui::pos2(center.x, center.y - 7.0),
                egui::pos2(center.x, center.y + 7.0),
            ],
            cross,
        );
        if let Some(hover) = &self.hover
            && self.map.texture_size[0] > 0
        {
            let span_x = self.map.texture_size[0] as f64 * self.map.blocks_per_pixel;
            let span_z = self.map.texture_size[1] as f64 * self.map.blocks_per_pixel;
            let fx = ((hover.x as f64 + 0.5 - self.map.center_world[0]) / span_x + 0.5) as f32;
            let fz = ((hover.z as f64 + 0.5 - self.map.center_world[1]) / span_z + 0.5) as f32;
            let px = rect.left() + fx * rect.width();
            let py = rect.top() + fz * rect.height();
            if rect.contains(egui::pos2(px, py)) {
                painter.circle_filled(egui::pos2(px, py), 3.5, egui::Color32::WHITE);
            }
        }
        let _ = response;
        ui.add_space(6.0);
        if let Some(error) = &self.map.error {
            ui.colored_label(ERROR, error);
        }
        ui.label(egui::RichText::new(&self.map.note).color(MUTED).size(12.0));
        if entry.is_some_and(|entry| entry.backend == "cubiomes") {
            let changed = ui
                .checkbox(&mut self.map_relief, "Approximate relief shading")
                .on_hover_text(
                    "Shades Cubiomes biome colours by an approximate surface-height estimate. This is not block terrain and it omits caves, features and structures.",
                )
                .changed();
            if changed {
                self.refresh_map_key(ctx);
            }
        }
        let slime_changed = ui
            .checkbox(&mut self.map_slime, "Slime chunk overlay")
            .on_hover_text(if self.edition == Edition::Bedrock {
                "Marks the fixed seed-independent Bedrock slime chunks in green. Bedrock does not mix the world seed into slime chunk placement."
            } else {
                "Marks Java slime chunks in green using the world seed and the Java slime chunk rule."
            })
            .changed();
        if slime_changed {
            self.refresh_map_key(ctx);
        }
        ui.add_space(4.0);
        let total: usize = self
            .map
            .legend
            .iter()
            .map(|(_, _, count)| *count)
            .sum::<usize>()
            .max(1);
        for (name, color, count) in &self.map.legend {
            ui.horizontal(|ui| {
                let (swatch, _) =
                    ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                ui.painter().rect_filled(
                    swatch,
                    egui::CornerRadius::same(3),
                    egui::Color32::from_rgb(color[0], color[1], color[2]),
                );
                ui.label(egui::RichText::new(pretty(name)).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{:.1}%",
                            *count as f64 * 100.0 / total as f64
                        ))
                        .color(MUTED)
                        .size(12.0),
                    );
                });
            });
        }
    }

    fn structures_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, find_mode: bool) {
        ui.heading(if find_mode { "Find" } else { "Structures" });
        let entry = self.current_entry();
        let level = entry
            .map(|entry| entry.capability(Aspect::Structures))
            .unwrap_or(CapabilityLevel::Unsupported);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Structures").color(MUTED));
            capability_chip(ui, level.label(), level);
        });
        if level == CapabilityLevel::Unsupported {
            unsupported_card(
                ui,
                if self.is_terrain_version() {
                    "Structures are Unsupported for this version in this build. Terrain generates without structures; structures are not placed or guessed."
                } else {
                    "Structures are not available for this selection."
                },
            );
            return;
        }
        if self.edition != Edition::Java {
            unsupported_card(ui, "Structure search uses Cubiomes on Java versions.");
            return;
        }
        let (available, inventory_note) = self.available_structures(entry);
        if available.is_empty() {
            unsupported_card(
                ui,
                inventory_note
                    .as_deref()
                    .unwrap_or("No structure finder entries are available for this selection."),
            );
            return;
        }
        let kind_ref = if find_mode {
            &mut self.find_kind
        } else {
            &mut self.struct_kind
        };
        if !available.contains(kind_ref) {
            *kind_ref = available[0];
        }
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Structure").color(MUTED));
        egui::ComboBox::from_id_salt(if find_mode {
            "find-kind"
        } else {
            "structure-kind"
        })
        .selected_text(kind_ref.label())
        .width(240.0)
        .show_ui(ui, |ui| {
            for kind in &available {
                ui.selectable_value(kind_ref, *kind, kind.label());
            }
        });
        let structure_note = inventory_note.unwrap_or_else(|| {
            "This list only includes structure finder entries supported by this Java version."
                .to_string()
        });
        ui.label(egui::RichText::new(structure_note).color(MUTED).size(11.5));
        if kind_ref.is_world_spawn() {
            ui.label(
                egui::RichText::new("World Spawn is the world spawn point, not a structure.")
                    .color(MUTED)
                    .size(11.0),
            );
        }
        let radius_ref = if find_mode {
            &mut self.find_radius
        } else {
            &mut self.struct_radius
        };
        ui.add_space(4.0);
        ui.add(egui::Slider::new(radius_ref, 256.0..=8192.0).text("radius (blocks)"));
        let min_ref = if find_mode {
            &mut self.find_min_distance
        } else {
            &mut self.struct_min_distance
        };
        ui.add(egui::Slider::new(min_ref, 0.0..=8192.0).text("minimum distance (blocks)"));
        let limit_ref = if find_mode {
            &mut self.find_limit
        } else {
            &mut self.struct_limit
        };
        ui.add(egui::Slider::new(limit_ref, 1..=200).text("max results"));
        let sort_ref = if find_mode {
            &mut self.find_sort
        } else {
            &mut self.struct_sort
        };
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Sort").color(MUTED));
            for mode in [
                SortMode::Nearest,
                SortMode::Farthest,
                SortMode::X,
                SortMode::Z,
            ] {
                ui.selectable_value(sort_ref, mode, mode.label());
            }
        });
        if find_mode {
            ui.label(
                egui::RichText::new("Finds the nearest matches around world origin (0, 0).")
                    .color(MUTED)
                    .size(12.0),
            );
        } else {
            ui.label(
                egui::RichText::new("Finds matches around the current camera focus.")
                    .color(MUTED)
                    .size(12.0),
            );
        }
        let button_label = if find_mode {
            "Find nearest to origin"
        } else {
            "Find near camera"
        };
        let clicked = ui
            .add_enabled(
                !self.search_loading,
                egui::Button::new(egui::RichText::new(button_label).strong()).fill(ACCENT_DIM),
            )
            .clicked();
        if clicked {
            self.execute_structure_search(find_mode);
        }
        if self.search_loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    egui::RichText::new("Searching in background...")
                        .color(MUTED)
                        .size(12.0),
                );
            });
        }
        let error = if find_mode {
            &self.find_error
        } else {
            &self.struct_error
        };
        if let Some(error) = error {
            ui.add_space(4.0);
            ui.colored_label(ERROR, error);
        }
        let sort_mode = if find_mode {
            self.find_sort
        } else {
            self.struct_sort
        };
        let min_distance = if find_mode {
            self.find_min_distance
        } else {
            self.struct_min_distance
        };
        let rows = if find_mode {
            &mut self.find_results
        } else {
            &mut self.struct_results
        };
        rows.sort_by(|a, b| sort_mode.compare(a, b));
        let shown = rows
            .iter()
            .filter(|row| row.distance >= min_distance)
            .count();
        let total_rows = rows.len();
        let note = if find_mode {
            &self.find_note
        } else {
            &self.struct_note
        };
        if !note.is_empty() {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(note).color(MUTED).size(12.0));
        }
        if total_rows > 0 {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!(
                    "Showing {shown} of {total_rows} results · sorted by {}",
                    sort_mode.label()
                ))
                .color(MUTED)
                .size(11.5),
            );
        }
        let export_rows: Vec<StructureRow> = rows
            .iter()
            .filter(|row| row.distance >= min_distance)
            .cloned()
            .collect();
        let mut export_message = None;
        if !export_rows.is_empty() {
            ui.horizontal(|ui| {
                for format in ["CSV", "JSON"] {
                    if ui
                        .small_button(format!("Export {format}"))
                        .on_hover_text(
                            "Save the visible structure list to the structures export folder.",
                        )
                        .clicked()
                    {
                        export_message = Some(
                            match export_structure_rows(
                                &export_rows,
                                self.seed_text.trim(),
                                &self.version_key,
                                self.dimension,
                                format,
                            ) {
                                Ok(path) => format!("Structure list saved: {}", path.display()),
                                Err(err) => format!("Structure export failed: {err}"),
                            },
                        );
                    }
                }
            });
        }
        if let Some(message) = &self.structure_export_message {
            ui.label(egui::RichText::new(message).color(MUTED).size(11.5));
        }
        let mut jump: Option<StructureRow> = None;
        let mut pin: Option<StructureRow> = None;
        for (index, row) in rows
            .iter()
            .filter(|row| row.distance >= min_distance)
            .enumerate()
        {
            ui.add_space(3.0);
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{}. {}", index + 1, row.kind.label()))
                            .strong()
                            .size(13.0),
                    );
                    ui.label(
                        egui::RichText::new(format!("{}, {}", row.x, row.z))
                            .color(MUTED)
                            .size(12.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("Go")
                            .on_hover_text(
                                "Move the camera to this position and switch to its dimension.",
                            )
                            .clicked()
                        {
                            jump = Some(row.clone());
                        }
                        if ui
                            .small_button("Waypoint")
                            .on_hover_text("Save this structure as a labelled waypoint.")
                            .clicked()
                        {
                            pin = Some(row.clone());
                        }
                    });
                });
                ui.label(
                    egui::RichText::new(format!(
                        "{} blocks · {} · {}",
                        row.distance.round(),
                        row.status,
                        row.dimension.label()
                    ))
                    .color(MUTED)
                    .size(11.5),
                );
            });
        }
        if let Some(row) = pin {
            let y = self.focus_block()[1].floor() as i64;
            self.pins.push(Pin {
                name: format!("{} ({}, {})", row.kind.label(), row.x, row.z),
                dimension: row.dimension,
                x: row.x,
                y,
                z: row.z,
            });
        }
        if let Some(row) = jump {
            self.jump_to_structure(
                row.dimension,
                row.x as f64 + 0.5,
                row.z as f64 + 0.5,
                row.y,
                ctx,
            );
        }
        if let Some(message) = export_message {
            self.structure_export_message = Some(message);
        }
    }

    fn compare_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("Compare");
        let entry = self.current_entry();
        let level = entry
            .map(|entry| entry.capability(Aspect::Structures))
            .unwrap_or(CapabilityLevel::Unsupported);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Structures").color(MUTED));
            capability_chip(ui, level.label(), level);
        });
        if level == CapabilityLevel::Unsupported {
            unsupported_card(
                ui,
                if self.is_terrain_version() {
                    "Structures are Unsupported for this version in this build. Terrain generates without structures; structures are not placed or guessed."
                } else {
                    "Structures are not available for this selection."
                },
            );
            return;
        }
        if self.edition != Edition::Java {
            unsupported_card(ui, "Seed comparison uses Cubiomes on Java versions.");
            return;
        }
        let (available, inventory_note) = self.available_structures(entry);
        if available.is_empty() {
            unsupported_card(
                ui,
                inventory_note
                    .as_deref()
                    .unwrap_or("No structure finder entries are available for this selection."),
            );
            return;
        }
        if let Some(note) = &inventory_note {
            ui.label(egui::RichText::new(note).color(MUTED).size(11.0));
        }
        if !available.contains(&self.compare_kind) {
            self.compare_kind = available[0];
        }
        ui.label(
            egui::RichText::new("Search the same structure around 0,0 for two seeds and compare the results side by side.")
                .color(MUTED)
                .size(12.0),
        );
        ui.add_space(4.0);
        let current_seed = self.seed_text.trim().to_string();
        ui.label(egui::RichText::new("Seed A").color(MUTED));
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.compare_seed_a)
                    .desired_width(170.0)
                    .hint_text("First seed"),
            );
            if ui.small_button("Use current").clicked() {
                self.compare_seed_a = current_seed.clone();
            }
        });
        ui.label(egui::RichText::new("Seed B").color(MUTED));
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.compare_seed_b)
                    .desired_width(170.0)
                    .hint_text("Second seed"),
            );
            if ui.small_button("Use current").clicked() {
                self.compare_seed_b = current_seed.clone();
            }
        });
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Structure").color(MUTED));
        egui::ComboBox::from_id_salt("compare-kind")
            .selected_text(self.compare_kind.label())
            .width(240.0)
            .show_ui(ui, |ui| {
                for kind in &available {
                    ui.selectable_value(&mut self.compare_kind, *kind, kind.label());
                }
            });
        ui.add_space(4.0);
        ui.add(egui::Slider::new(&mut self.compare_radius, 256.0..=8192.0).text("radius (blocks)"));
        ui.add(egui::Slider::new(&mut self.compare_limit, 1..=50).text("max results per seed"));
        ui.horizontal(|ui| {
            let can_compare = !self.compare_loading
                && !self.compare_seed_a.trim().is_empty()
                && !self.compare_seed_b.trim().is_empty();
            if ui
                .add_enabled(
                    can_compare,
                    egui::Button::new(egui::RichText::new("Compare seeds").strong()),
                )
                .on_hover_text(
                    "Run the same structure search for both seeds around world origin (0, 0).",
                )
                .clicked()
            {
                self.execute_compare();
            }
            if ui
                .add_enabled(
                    !self.compare_loading && (self.compare_a.is_some() || self.compare_b.is_some()),
                    egui::Button::new("Swap sides"),
                )
                .clicked()
            {
                std::mem::swap(&mut self.compare_seed_a, &mut self.compare_seed_b);
                std::mem::swap(&mut self.compare_a, &mut self.compare_b);
            }
            if ui
                .add_enabled(
                    !self.compare_loading
                        && (self.compare_a.is_some()
                            || self.compare_b.is_some()
                            || !self.compare_seed_a.is_empty()
                            || !self.compare_seed_b.is_empty()),
                    egui::Button::new("Clear"),
                )
                .clicked()
            {
                self.compare_a = None;
                self.compare_b = None;
                self.compare_note.clear();
            }
        });
        if self.compare_loading {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(15.0).color(ACCENT));
                ui.label(
                    egui::RichText::new("Comparing both seeds in background...")
                        .color(MUTED)
                        .size(12.0),
                );
            });
        }
        if !self.compare_note.is_empty() {
            ui.label(
                egui::RichText::new(&self.compare_note)
                    .color(MUTED)
                    .size(11.5),
            );
        }
        if self.compare_loading || (self.compare_a.is_none() && self.compare_b.is_none()) {
            return;
        }
        let result_a = self.compare_a.clone();
        let result_b = self.compare_b.clone();
        let seed_a_label = self.compare_seed_a.trim().to_string();
        let seed_b_label = self.compare_seed_b.trim().to_string();
        let sorted =
            |result: &Option<Result<Vec<StructureRow>, String>>| -> Option<Vec<StructureRow>> {
                let rows = result.as_ref()?.as_ref().ok()?;
                let mut rows = rows.clone();
                rows.sort_by(|a, b| SortMode::Nearest.compare(a, b));
                Some(rows)
            };
        let rows_a = sorted(&result_a);
        let rows_b = sorted(&result_b);
        let mut jump: Option<(Dimension, i64, i64)> = None;
        ui.add_space(6.0);
        egui::Grid::new("compare-grid")
            .num_columns(3)
            .striped(true)
            .show(ui, |ui| {
                ui.label(egui::RichText::new("").strong());
                ui.label(
                    egui::RichText::new(format!("A · {seed_a_label}"))
                        .strong()
                        .size(12.0),
                );
                ui.label(
                    egui::RichText::new(format!("B · {seed_b_label}"))
                        .strong()
                        .size(12.0),
                );
                ui.end_row();
                ui.label(egui::RichText::new("Results").color(MUTED).size(11.5));
                ui.label(
                    egui::RichText::new(compare_summary(&result_a))
                        .color(if matches!(result_a, Some(Err(_))) {
                            ERROR
                        } else {
                            TEXT
                        })
                        .size(11.5),
                );
                ui.label(
                    egui::RichText::new(compare_summary(&result_b))
                        .color(if matches!(result_b, Some(Err(_))) {
                            ERROR
                        } else {
                            TEXT
                        })
                        .size(11.5),
                );
                ui.end_row();
                let max_rows = rows_a
                    .as_ref()
                    .map(Vec::len)
                    .unwrap_or(0)
                    .max(rows_b.as_ref().map(Vec::len).unwrap_or(0));
                for index in 0..max_rows {
                    ui.label(
                        egui::RichText::new(format!("{}", index + 1))
                            .color(MUTED)
                            .size(11.0),
                    );
                    for rows in [rows_a.as_ref(), rows_b.as_ref()] {
                        if let Some(row) = rows.and_then(|rows| rows.get(index)) {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{}, {} · {:.0}b",
                                        row.x, row.z, row.distance
                                    ))
                                    .size(11.0),
                                );
                                if ui.small_button("Go").clicked() {
                                    jump = Some((row.dimension, row.x, row.z));
                                }
                            });
                        } else {
                            ui.label(egui::RichText::new("—").color(MUTED).size(11.0));
                        }
                    }
                    ui.end_row();
                }
            });
        if let Some((dimension, x, z)) = jump {
            self.jump_to_structure(dimension, x as f64 + 0.5, z as f64 + 0.5, None, ctx);
        }
    }

    fn execute_compare(&mut self) {
        let seed_a = match Seed::parse(Edition::Java, self.compare_seed_a.trim()) {
            Ok(seed) => seed,
            Err(err) => {
                self.compare_note = format!("Seed A: {err}");
                self.compare_a = None;
                self.compare_b = None;
                return;
            }
        };
        let seed_b = match Seed::parse(Edition::Java, self.compare_seed_b.trim()) {
            Ok(seed) => seed,
            Err(err) => {
                self.compare_note = format!("Seed B: {err}");
                self.compare_a = None;
                self.compare_b = None;
                return;
            }
        };
        let Some(version) = self.current_entry() else {
            return;
        };
        let kind = self.compare_kind;
        let radius = self.compare_radius;
        let limit = self.compare_limit.max(1);
        self.compare_loading = true;
        self.compare_a = None;
        self.compare_b = None;
        self.compare_note = "Comparing...".to_string();
        let (tx, rx) = mpsc::channel();
        self.compare_rx = Some(rx);
        std::thread::spawn(move || {
            let started = Instant::now();
            let (result_a, result_b) = std::thread::scope(|scope| {
                let worker_a = scope.spawn(|| {
                    search_structures(version, seed_a, kind, [0.0, 0.0], radius, 0.0, limit)
                });
                let worker_b = scope.spawn(|| {
                    search_structures(version, seed_b, kind, [0.0, 0.0], radius, 0.0, limit)
                });
                let result_a = worker_a.join().unwrap_or_else(|_| {
                    Err("Seed A search worker stopped unexpectedly".to_string())
                });
                let result_b = worker_b.join().unwrap_or_else(|_| {
                    Err("Seed B search worker stopped unexpectedly".to_string())
                });
                (result_a, result_b)
            });
            let _ = tx.send(CompareDone {
                result_a,
                result_b,
                elapsed_ms: started.elapsed().as_secs_f32() * 1000.0,
            });
        });
    }

    fn execute_structure_search(&mut self, find_mode: bool) {
        let seed = match Seed::parse(Edition::Java, self.seed_text.trim()) {
            Ok(seed) => seed,
            Err(err) => {
                if find_mode {
                    self.find_error = Some(err.to_string());
                } else {
                    self.struct_error = Some(err.to_string());
                }
                return;
            }
        };
        let Some(version) = self.current_entry() else {
            return;
        };
        let (center_x, center_z) = if find_mode {
            (0.0, 0.0)
        } else {
            let focus = self.focus_block();
            (focus[0], focus[2])
        };
        let kind = if find_mode {
            self.find_kind
        } else {
            self.struct_kind
        };
        let radius = if find_mode {
            self.find_radius
        } else {
            self.struct_radius
        };
        let limit = if find_mode {
            self.find_limit.max(1)
        } else {
            self.struct_limit.max(1)
        };
        let min_distance = if find_mode {
            self.find_min_distance
        } else {
            self.struct_min_distance
        };
        let id = self.search_next_id;
        self.search_next_id += 1;
        self.search_active_id = id;
        self.search_loading = true;
        let (tx, rx) = mpsc::channel();
        self.search_rx = Some(rx);
        std::thread::spawn(move || {
            let started = Instant::now();
            let result = search_structures(
                version,
                seed,
                kind,
                [center_x, center_z],
                radius,
                min_distance,
                limit,
            );
            let _ = tx.send(SearchDone {
                id,
                find_mode,
                result,
                elapsed_ms: started.elapsed().as_secs_f32() * 1000.0,
            });
        });
    }

    fn jump_to(&mut self, dimension: Dimension, x: f64, z: f64, ctx: &egui::Context) {
        let y = self.orbit_goal_target[1] - 2.0;
        self.jump_to_history(GotoHistoryEntry { dimension, x, y, z }, ctx);
        self.pending_auto_y = true;
    }

    fn jump_to_structure(
        &mut self,
        dimension: Dimension,
        x: f64,
        z: f64,
        y: Option<i64>,
        ctx: &egui::Context,
    ) {
        let target_y = y
            .map(|value| value as f64)
            .unwrap_or(self.orbit_goal_target[1] - 2.0);
        self.jump_to_history(
            GotoHistoryEntry {
                dimension,
                x,
                y: target_y,
                z,
            },
            ctx,
        );
        self.pending_auto_y = y.is_none();
        if y.is_some() {
            self.orbit_goal_pitch = self.orbit_goal_pitch.clamp(8.0, 62.0);
            self.goto_y = target_y.clamp(-64.0, 320.0);
        }
    }

    fn save_camera_bookmark(&mut self) {
        let position = self.saved_position();
        let entry = GotoHistoryEntry {
            dimension: self.dimension,
            x: position[0],
            y: position[1],
            z: position[2],
        };
        record_goto(&mut self.camera_bookmarks, entry);
        self.camera_bookmarks.truncate(12);
        self.bookmark_index = 0;
    }

    fn cycle_camera_bookmark(&mut self, ctx: &egui::Context) {
        if self.camera_bookmarks.is_empty() {
            return;
        }
        self.bookmark_index = (self.bookmark_index + 1) % self.camera_bookmarks.len();
        let entry = self.camera_bookmarks[self.bookmark_index].clone();
        self.jump_to_history(entry, ctx);
    }

    fn nudge_vertical(&mut self, delta: f64) {
        match self.camera_mode {
            CameraMode::Orbit => {
                self.orbit_goal_target[1] = (self.orbit_goal_target[1] + delta).clamp(-64.0, 320.0);
                self.goto_y = self.orbit_goal_target[1].clamp(-64.0, 320.0);
            }
            CameraMode::Fly => {
                self.fly_pos[1] = (self.fly_pos[1] + delta).clamp(-64.0, 320.0);
            }
            CameraMode::Walk => {
                self.walk_pos[1] = (self.walk_pos[1] + delta).clamp(-64.0, 320.0);
                self.walk_vel_y = 0.0;
            }
        }
    }

    fn unloaded_region_feedback(&self) -> bool {
        self.world_active
            && (self.stream_status.near_loaded < self.stream_status.near_total
                || self.stream_status.queued_jobs > 0)
    }

    fn jump_to_history(&mut self, entry: GotoHistoryEntry, ctx: &egui::Context) {
        record_goto(&mut self.goto_history, entry.clone());
        let dimension_changed = self.dimension != entry.dimension;
        self.dimension = entry.dimension;
        if dimension_changed && self.is_terrain_version() {
            self.apply_world_change(ctx, false);
        }
        self.camera_mode = CameraMode::Orbit;
        self.orbit_goal_target = [entry.x, entry.y + 2.0, entry.z];
        if (entry.x - self.orbit_target[0]).abs() > 32.0
            || (entry.z - self.orbit_target[2]).abs() > 32.0
        {
            self.orbit_target = self.orbit_goal_target;
        }
        self.goto_x = entry.x;
        self.goto_y = entry.y.clamp(-64.0, 320.0);
        self.goto_z = entry.z;
        self.panel_open = false;
        self.refresh_map_key(ctx);
        ctx.request_repaint();
    }

    fn pins_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("Waypoints");
        ui.label(
            egui::RichText::new("Save labelled waypoints and jump back to them.")
                .color(MUTED)
                .size(12.0),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.pin_name)
                    .desired_width(140.0)
                    .hint_text("Waypoint label"),
            );
            if ui.button("Add waypoint").clicked() {
                let name = if self.pin_name.trim().is_empty() {
                    format!("Waypoint {}", self.pins.len() + 1)
                } else {
                    self.pin_name.trim().to_string()
                };
                let position = if let Some(hover) = &self.hover {
                    [hover.x, hover.y, hover.z]
                } else {
                    let focus = self.focus_block();
                    [
                        focus[0].floor() as i64,
                        focus[1].floor() as i64,
                        focus[2].floor() as i64,
                    ]
                };
                self.pins.push(Pin {
                    name,
                    dimension: self.dimension,
                    x: position[0],
                    y: position[1],
                    z: position[2],
                });
                self.pin_name.clear();
            }
        });
        ui.label(
            egui::RichText::new(
                "Adds the hovered block, or the camera focus when nothing is hovered.",
            )
            .color(MUTED)
            .size(11.5),
        );
        ui.add_space(6.0);
        if self.pins.is_empty() {
            card(ui, |ui| {
                ui.label(egui::RichText::new("No waypoints yet.").color(MUTED));
            });
            return;
        }
        let mut remove: Option<usize> = None;
        let mut go: Option<Pin> = None;
        for (index, pin) in self.pins.iter().enumerate() {
            ui.add_space(4.0);
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&pin.name).strong().size(13.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Delete").clicked() {
                            remove = Some(index);
                        }
                        if ui
                            .small_button("Jump")
                            .on_hover_text("Move the camera to this waypoint.")
                            .clicked()
                        {
                            go = Some(pin.clone());
                        }
                    });
                });
                ui.label(
                    egui::RichText::new(format!(
                        "{} · {}, {} / {} / {}",
                        pin.dimension.label(),
                        pin.name,
                        pin.x,
                        pin.y,
                        pin.z
                    ))
                    .color(MUTED)
                    .size(11.5),
                );
            });
        }
        if let Some(index) = remove {
            self.pins.remove(index);
        }
        if let Some(pin) = go {
            record_goto(
                &mut self.goto_history,
                GotoHistoryEntry {
                    dimension: pin.dimension,
                    x: pin.x as f64 + 0.5,
                    y: pin.y as f64,
                    z: pin.z as f64 + 0.5,
                },
            );
            let dimension_changed = self.dimension != pin.dimension;
            self.dimension = pin.dimension;
            if dimension_changed && self.is_terrain_version() {
                self.apply_world_change(ctx, false);
            }
            self.camera_mode = CameraMode::Orbit;
            self.orbit_goal_target = [pin.x as f64 + 0.5, pin.y as f64 + 2.0, pin.z as f64 + 0.5];
            self.orbit_goal_distance = 42.0;
            self.sync_fly_from_orbit();
            self.sync_walk_from_fly();
            ctx.request_repaint();
        }
    }

    fn display_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("Display");
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Terrain").strong());
        ui.add(egui::Slider::new(&mut self.view_distance, 2..=7).text("view distance (chunks)"))
            .on_hover_text("Near detail radius. Chunks stream in and out while the camera moves.");
        ui.checkbox(&mut self.lod_enabled, "Far LOD ring")
            .on_hover_text("Adds a lower-detail ring of real generator samples beyond the near radius, built from surface heights and block colours. It never invents terrain and turns off while slicing underground.");
        ui.checkbox(&mut self.fog_enabled, "Atmospheric fog")
            .on_hover_text("Fades far terrain into the sky colour like Minecraft distance fog.");
        ui.checkbox(&mut self.animations, "Animated plants, fluids and entities")
            .on_hover_text("Sways cross plants, ripples water and lava, and adds idle bob, head bob and leg swing to shaped entities in the shader. PNG export stays static.");
        ui.label(egui::RichText::new("Lighting").strong());
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.lighting_mode, LightingMode::Full15, "Full 15-level")
                .on_hover_text("Propagates 15-level sky light and block light across the 3x3 chunk neighbourhood. Sunlight enters through openings and caves fall dark; torches, lava, glowstone and lanterns glow. Smooth per-corner lighting is baked into vertices.");
            ui.selectable_value(&mut self.lighting_mode, LightingMode::Simple, "Simple baked")
                .on_hover_text("Cheaper preview: column sky exposure plus per-chunk emissive glow. Same blocks and textures, less accurate in caves and overhangs.");
        });
        ui.checkbox(&mut self.continuous, "Continuous rendering")
            .on_hover_text(
                "Renders every frame for a steady frame rate. Turn off to save power while idle.",
            );
        ui.checkbox(&mut self.show_fps, "Frame rate overlay")
            .on_hover_text("Shows FPS, frame time, loaded chunks and triangles in the viewport.");
        ui.checkbox(&mut self.show_player_marker, "Player position marker")
            .on_hover_text(
                "Draws a marker at the current camera or player position in the viewport.",
            );
        ui.add(egui::Slider::new(&mut self.fov, 30.0..=100.0).text("field of view"));
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Camera").strong());
        let previous_mode = self.camera_mode;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.camera_mode, CameraMode::Orbit, "Orbit")
                .on_hover_text("Drag to orbit around the focus point. Right-drag or Shift-drag to pan. Scroll to zoom.");
            ui.selectable_value(&mut self.camera_mode, CameraMode::Fly, "Fly")
                .on_hover_text("Free camera with terrain collision, or turn on Fly no-clip to pass through blocks.");
            ui.selectable_value(&mut self.camera_mode, CameraMode::Walk, "Walk")
                .on_hover_text("First-person walk with gravity, terrain collision and step-up.");
            if self.camera_mode == CameraMode::Fly {
                ui.add(egui::Slider::new(&mut self.fly_speed, 4.0..=160.0).text("speed"));
            }
        });
        if self.camera_mode != previous_mode {
            match (previous_mode, self.camera_mode) {
                (CameraMode::Orbit, CameraMode::Fly) => self.sync_fly_from_orbit(),
                (CameraMode::Orbit, CameraMode::Walk) => self.sync_walk_from_orbit(),
                (CameraMode::Fly, CameraMode::Walk) => self.sync_walk_from_fly(),
                (CameraMode::Fly, CameraMode::Orbit) => self.sync_orbit_from_fly(),
                (CameraMode::Walk, CameraMode::Fly) => self.sync_fly_from_walk(),
                (CameraMode::Walk, CameraMode::Orbit) => self.sync_orbit_from_walk(),
                _ => {}
            }
        }
        if self.camera_mode == CameraMode::Fly {
            ui.checkbox(&mut self.fly_no_clip, "Fly no-clip")
                .on_hover_text(
                    "Off: the fly camera stops at terrain blocks. On: pass through everything.",
                );
        }
        ui.label(
            egui::RichText::new(
                "Orbit: drag orbit · right-drag pan · wheel zoom · F toggles fly · G toggles walk",
            )
            .color(MUTED)
            .size(12.0),
        );
        ui.label(egui::RichText::new("Fly: drag to look · W A S D move · Space up · Ctrl down · Shift boost · wheel speed").color(MUTED).size(12.0));
        ui.label(egui::RichText::new("Walk: drag to look · W A S D walk · Space jump · Shift sprint · gravity, collision and step-up").color(MUTED).size(12.0));
        ui.horizontal(|ui| {
            if ui.button("Reset camera").clicked() {
                self.reset_camera_home();
            }
            let shot_label = if self.screenshot_busy {
                "Saving screenshot..."
            } else {
                "Save screenshot"
            };
            if ui
                .add_enabled(
                    self.world_active && !self.screenshot_busy,
                    egui::Button::new(shot_label),
                )
                .on_hover_text("Save the current view to a PNG in the screenshots folder (F2).")
                .clicked()
            {
                self.request_view_screenshot(ctx);
            }
        });
        if let Some(message) = &self.screenshot_message {
            ui.label(
                egui::RichText::new(message)
                    .color(if message.starts_with("Screenshot saved") {
                        ACCENT
                    } else {
                        MUTED
                    })
                    .size(11.5),
            );
        }
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Rendering").strong());
        ui.label(egui::RichText::new("Real wgpu voxel pipeline: indexed chunk meshes, nearest-neighbour textured atlas, depth buffer, back-face culling, 4x MSAA, ambient occlusion, directional face shading, fog and an origin-relative shader. Shader time animates cross plants, water, lava and shaped entity parts (idle bob, head bob and leg swing) when animation is enabled.").color(MUTED).size(12.0));
        ui.label(egui::RichText::new("Block textures and block models load at runtime from your Minecraft install or the official client jar and are never bundled. Without assets, blocks fall back to registry map colours. Cross plants, cactus, dead bush, grass, flowers, trees, jar-derived structures and non-cube models (slabs, stairs, fences, walls, panes, doors, torches, lanterns, rails, signs, chests and waterlogged blocks) use official data. Full 15-level sky and block light propagation uses a 3x3 chunk neighbourhood with smooth per-corner lighting and falls back to simple baked glow when selected. Block entity positions and entities are captured from worldgen; common mobs render with vanilla box models and entity textures from the client jar with idle, head-bob and leg-swing animation, other entities use coloured stand-ins, and chests, signs and banners use improved block shapes.").color(MUTED).size(12.0));
    }

    fn about_dialog(&mut self, ctx: &egui::Context) {
        let mut open = self.about_open;
        egui::Window::new("About MCSEEDR")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::new()
                    .fill(CARD_BG)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(egui::CornerRadius::same(4))
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(
                    egui::RichText::new("MCSEEDR")
                        .size(22.0)
                        .strong()
                        .color(ACCENT),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "World Explorer · version {}",
                        env!("CARGO_PKG_VERSION")
                    ))
                    .color(MUTED),
                );
                ui.hyperlink_to(
                    "github.com/PatrickJnr/MCSEEDR",
                    "https://github.com/PatrickJnr/MCSEEDR",
                );
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Created by Patrick Jr.").strong());
                ui.label(
                    egui::RichText::new(format!("Third-party credits: Cubiomes (biome, structure and slime-chunk model), chunker-worldgen (Java {} data-driven worldgen and structures), Rust, egui and eframe, wgpu, bytemuck, serde_json, ureq, zip, sha1 and png.", terrain_versions_text()))
                        .color(MUTED)
                        .size(12.0),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(format!("Version list - {}", all_versions_text()))
                        .color(MUTED)
                        .size(12.0),
                );
                ui.label(
                    egui::RichText::new("License: MIT. MCSEEDR does not bundle Minecraft assets or jars. Official jars are downloaded from Mojang at runtime and stay on your computer.")
                        .color(MUTED)
                        .size(12.0),
                );
                ui.add_space(8.0);
                ui.separator();
                ui.label(egui::RichText::new("Updates").strong());
                let launch = ui.checkbox(
                    &mut self.update_on_launch,
                    "Check for updates on launch",
                );
                if launch.changed()
                    && self.update_on_launch
                    && self.update_result.is_none()
                    && !self.update_checking
                {
                    self.start_update_check(false, ctx);
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !self.update_checking,
                            egui::Button::new("Check for updates"),
                        )
                        .clicked()
                    {
                        self.start_update_check(false, ctx);
                    }
                    if self.update_checking {
                        ui.spinner();
                    }
                });
                if let Some(result) = &self.update_result {
                    ui.label(
                        egui::RichText::new(result)
                            .color(if self.update_available { ACCENT } else { MUTED })
                            .size(12.0),
                    );
                }
                if self.update_available && !self.update_checking {
                    ui.hyperlink_to("Open update page", &self.update_url);
                }
            });
        self.about_open = open;
    }

    fn shortcuts_dialog(&mut self, ctx: &egui::Context) {
        let mut open = self.shortcuts_open;
        egui::Window::new("Keyboard shortcuts")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::new()
                    .fill(CARD_BG)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(egui::CornerRadius::same(4))
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.set_width(360.0);
                let rows = [
                    ("F", "Toggle Orbit and Fly camera"),
                    ("G", "Toggle Fly and Walk camera"),
                    ("F2", "Save the current view as a PNG screenshot"),
                    ("F3", "Toggle the frame rate overlay"),
                    ("W A S D", "Move in Fly mode or walk in Walk mode"),
                    ("Space", "Fly up, or jump in Walk mode"),
                    ("Ctrl", "Fly down"),
                    (
                        "Shift",
                        "Boost in Fly mode, sprint in Walk mode, pan in Orbit",
                    ),
                    ("Mouse wheel", "Zoom toward the cursor or change fly speed"),
                    ("Double-click", "Reset the camera"),
                    ("B", "Save the current camera position as a bookmark"),
                    ("V", "Jump to the next camera bookmark"),
                    ("PageUp / PageDown", "Move the camera or focus up or down"),
                    ("F1", "Open or close this shortcut help"),
                    ("Esc", "Close dialogs"),
                ];
                for (key, action) in rows {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [98.0, 20.0],
                            egui::Label::new(
                                egui::RichText::new(key).strong().color(ACCENT).size(12.0),
                            ),
                        );
                        ui.label(egui::RichText::new(action).size(12.0));
                    });
                }
            });
        self.shortcuts_open = open;
    }

    fn goto_dialog(&mut self, ctx: &egui::Context) {
        let mut open = true;
        egui::Window::new("Go to coordinates")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::new()
                    .fill(CARD_BG)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(egui::CornerRadius::same(4))
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.set_width(340.0);
                self.goto_panel(ui, ctx);
            });
        if !open {
            self.panel_open = false;
        }
    }

    fn goto_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(
            egui::RichText::new("Jump the camera to a block or chunk.")
                .color(MUTED)
                .size(12.0),
        );
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Block position").strong());
        ui.horizontal(|ui| {
            ui.label("X");
            ui.add(
                egui::DragValue::new(&mut self.goto_x)
                    .speed(1.0)
                    .range(-30_000_000.0..=30_000_000.0),
            );
            ui.label("Y");
            ui.add(
                egui::DragValue::new(&mut self.goto_y)
                    .speed(1.0)
                    .range(-64.0..=320.0),
            );
            ui.label("Z");
            ui.add(
                egui::DragValue::new(&mut self.goto_z)
                    .speed(1.0)
                    .range(-30_000_000.0..=30_000_000.0),
            );
        });
        if ui.button("Go to position").clicked() {
            self.jump_to_history(
                GotoHistoryEntry {
                    dimension: self.dimension,
                    x: self.goto_x,
                    y: self.goto_y,
                    z: self.goto_z,
                },
                ctx,
            );
        }
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Chunk position").strong());
        ui.horizontal(|ui| {
            ui.label("Chunk X");
            ui.add(egui::DragValue::new(&mut self.goto_cx).range(-100_000_000..=100_000_000));
            ui.label("Chunk Z");
            ui.add(egui::DragValue::new(&mut self.goto_cz).range(-100_000_000..=100_000_000));
        });
        if ui.button("Go to chunk").clicked() {
            self.goto_x = self.goto_cx as f64 * 16.0 + 8.5;
            self.goto_z = self.goto_cz as f64 * 16.0 + 8.5;
            self.jump_to_history(
                GotoHistoryEntry {
                    dimension: self.dimension,
                    x: self.goto_x,
                    y: self.goto_y,
                    z: self.goto_z,
                },
                ctx,
            );
        }
        ui.add_space(8.0);
        let focus = self.focus_block();
        ui.label(
            egui::RichText::new(format!(
                "Camera focus: X {:.1} · Y {:.1} · Z {:.1}",
                focus[0], focus[1], focus[2]
            ))
            .color(MUTED)
            .size(12.0),
        );
        ui.separator();
        if !self.goto_history.is_empty() {
            ui.label(egui::RichText::new("Recent jumps").strong());
            let history = self.goto_history.clone();
            let mut jump = None;
            let mut clear = false;
            for entry in history {
                ui.horizontal(|ui| {
                    if ui
                        .small_button("Jump")
                        .on_hover_text("Jump back to this position.")
                        .clicked()
                    {
                        jump = Some(entry.clone());
                    }
                    ui.label(
                        egui::RichText::new(format!(
                            "{} · X {:.0} · Y {:.0} · Z {:.0}",
                            entry.dimension.label(),
                            entry.x,
                            entry.y,
                            entry.z
                        ))
                        .size(11.5),
                    );
                });
            }
            if ui.small_button("Clear history").clicked() {
                clear = true;
            }
            if let Some(entry) = jump {
                self.jump_to_history(entry, ctx);
            }
            if clear {
                self.goto_history.clear();
            }
            ui.separator();
        }
        if ui.button("Go to origin (0, 0)").clicked() {
            self.jump_to_history(
                GotoHistoryEntry {
                    dimension: self.dimension,
                    x: 0.5,
                    y: self.orbit_goal_target[1] - 2.0,
                    z: 0.5,
                },
                ctx,
            );
        }
        let spawn_supported = self
            .current_entry()
            .map(|entry| entry.capability(Aspect::Spawn).is_supported())
            .unwrap_or(false)
            && self.edition == Edition::Java;
        let real_spawn = self.is_terrain_version() && self.jar_path().is_file();
        let computing = self.spawn_rx.is_some();
        let spawn_button = ui.add_enabled(
            spawn_supported && !computing,
            egui::Button::new(if real_spawn {
                "Go to world spawn"
            } else {
                "Go to world spawn estimate"
            }),
        );
        let hover = if real_spawn {
            "Runs the jar spawn search and surface rules in the background. Compatible with vanilla world spawn."
        } else {
            "Uses the Cubiomes spawn estimate for map-capable Java versions. Approximate, not block-confirmed."
        };
        if spawn_button.on_hover_text(hover).clicked() {
            if real_spawn {
                if let Ok(seed) = Seed::parse(Edition::Java, self.seed_text.trim()) {
                    let cache = default_cache_dir();
                    let jar = self.jar_path();
                    let version_id = self.version_key.clone();
                    let (tx, rx) = mpsc::channel();
                    self.spawn_rx = Some(rx);
                    self.spawn_error = None;
                    thread::spawn(move || {
                        let result = McVersion::parse(&version_id)
                            .ok_or_else(|| {
                                anyhow::anyhow!("unsupported chunker version {version_id}")
                            })
                            .and_then(|version| {
                                Java263Data::open_version(&cache, version, Some(&jar), false, None)
                            })
                            .and_then(|data| data.generator(seed, Dimension::Overworld))
                            .and_then(|generator| generator.world_spawn())
                            .map(|spawn| (spawn.x, spawn.y, spawn.z))
                            .map_err(|err| format!("{err:#}"));
                        let _ = tx.send(result);
                    });
                    ctx.request_repaint();
                }
            } else if let Ok(seed) = Seed::parse(Edition::Java, self.seed_text.trim())
                && let Some(entry) = self.current_entry()
                && let Ok(mut generator) =
                    CubiomesGenerator::new(entry, Dimension::Overworld, seed, GenFlags::NONE)
                && let Ok(spawn) = generator.spawn()
            {
                self.dimension = Dimension::Overworld;
                self.camera_mode = CameraMode::Orbit;
                self.orbit_goal_target = [
                    spawn.x as f64 + 0.5,
                    self.orbit_goal_target[1],
                    spawn.z as f64 + 0.5,
                ];
                self.orbit_goal_distance = 90.0;
                record_goto(
                    &mut self.goto_history,
                    GotoHistoryEntry {
                        dimension: Dimension::Overworld,
                        x: spawn.x as f64 + 0.5,
                        y: self.orbit_goal_target[1] - 2.0,
                        z: spawn.z as f64 + 0.5,
                    },
                );
                self.panel_open = false;
                self.refresh_map_key(ctx);
                ctx.request_repaint();
            }
        }
        if computing {
            ui.label(
                egui::RichText::new("Finding the real world spawn in the background...")
                    .color(MUTED)
                    .size(12.0),
            );
        }
        if let Some(error) = &self.spawn_error {
            ui.colored_label(ERROR, error);
        }
        if !spawn_supported {
            ui.label(
                egui::RichText::new("World spawn is Unsupported for this selection.")
                    .color(MUTED)
                    .size(12.0),
            );
        }
    }

    fn start_export(&mut self, ctx: &egui::Context) {
        if self.export_running {
            return;
        }
        let seed_text = self.export_seed.trim().to_string();
        if let Err(err) = Seed::parse(Edition::Java, &seed_text) {
            self.export_result = Some(Err(format!("Invalid seed: {err}")));
            return;
        }
        let pos = match parse_export_pos(&self.export_pos) {
            Ok(pos) => pos,
            Err(err) => {
                self.export_result = Some(Err(err));
                return;
            }
        };
        if self.export_chunksize == 0 || self.export_chunksize > 512 {
            self.export_result = Some(Err("Chunk size must be between 1 and 512".to_string()));
            return;
        }
        if self.export_version.eq_ignore_ascii_case("all")
            && self.export_dimension != Dimension::Overworld
        {
            self.export_result = Some(Err(
                "All versions exports the Overworld only. Pick a version for Nether or End."
                    .to_string(),
            ));
            return;
        }
        let out_text = self.export_out.trim();
        let out = if out_text.is_empty() {
            default_export_dir()
        } else {
            PathBuf::from(out_text)
        };
        let threads = thread::available_parallelism()
            .map(|value| value.get())
            .unwrap_or(4)
            .clamp(1, 6);
        let config = ExportConfig {
            seed_text,
            version: self.export_version.clone(),
            dimension: self.export_dimension,
            chunksize: self.export_chunksize,
            pos,
            out: Some(out),
            scale: None,
            cache_dir: None,
            jars_dir: None,
            server_jar: None,
            client_jar: None,
            allow_download: true,
            threads: Some(threads),
        };
        let (tx, rx) = mpsc::channel();
        self.export_rx = Some(rx);
        self.export_running = true;
        self.export_progress = 0.0;
        self.export_stage = "start".to_string();
        self.export_message = "Starting export...".to_string();
        self.export_result = None;
        self.export_started = Some(Instant::now());
        let progress_tx = tx.clone();
        let spawn = thread::Builder::new()
            .name("mcseedr-export".to_string())
            .spawn(move || {
                let result = export(&config, |progress| {
                    let _ = progress_tx.send(ExportMessage::Progress(progress));
                })
                .map_err(|err| format!("{err:#}"));
                let _ = tx.send(ExportMessage::Done(result));
            });
        if let Err(err) = spawn {
            self.export_running = false;
            self.export_rx = None;
            self.export_result = Some(Err(format!("Could not start export worker: {err}")));
        }
        ctx.request_repaint();
    }

    fn export_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("Export PNG");
        ui.label(
            egui::RichText::new(
                "Top-down textured world map of the Overworld, Nether or End using the same runtime Minecraft textures, tints, water translucency and cross plants as the viewer. Nether tiles sample below the bedrock roof. Position is in block coordinates; N×N chunks are centred on the chunk that contains the position.",
            )
            .color(MUTED)
            .size(12.0),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.world_active && !self.screenshot_busy,
                    egui::Button::new(if self.screenshot_busy {
                        "Saving screenshot..."
                    } else {
                        "Save current view PNG"
                    }),
                )
                .on_hover_text("Saves the whole window as a PNG in the screenshots folder (F2).")
                .clicked()
            {
                self.request_view_screenshot(ctx);
            }
            if let Some(message) = &self.screenshot_message {
                ui.label(egui::RichText::new(message).color(MUTED).size(11.5));
            }
        });
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Seed").strong());
        ui.add(
            egui::TextEdit::singleline(&mut self.export_seed)
                .desired_width(260.0)
                .hint_text("Seed number or text"),
        );
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Version").strong());
        let export_label_for = |id: &str| -> String {
            if id.eq_ignore_ascii_case("all") {
                return "All versions".to_string();
            }
            let version = find(Edition::Java, id);
            match version.map(|entry| entry.backend) {
                Some("chunker-worldgen") => format!("{id} (textured terrain)"),
                Some("cubiomes") => {
                    format!("{id} (Cubiomes biome + approximate relief map)")
                }
                _ => format!("{id} (Unsupported)"),
            }
        };
        egui::ComboBox::from_id_salt("export-version")
            .selected_text(export_label_for(&self.export_version))
            .width(340.0)
            .show_ui(ui, |ui| {
                for entry in for_edition(Edition::Java) {
                    if entry.backend == "chunker-worldgen" {
                        ui.selectable_value(
                            &mut self.export_version,
                            entry.id.to_string(),
                            format!("{} (textured terrain)", entry.id),
                        );
                    }
                }
                for entry in for_edition(Edition::Java) {
                    if entry.backend == "cubiomes"
                        && entry.capability(Aspect::Biomes).is_supported()
                    {
                        ui.selectable_value(
                            &mut self.export_version,
                            entry.id.to_string(),
                            format!("{} (Cubiomes biome + approximate relief map)", entry.id),
                        );
                    }
                }
                ui.selectable_value(&mut self.export_version, "all".to_string(), "All versions");
            });
        ui.label(
            egui::RichText::new(
                format!("All versions exports {} textured Overworld terrain from the official server jars, plus a Cubiomes biome + approximate relief PNG for every other Java version, and skips Bedrock and unsupported selections in the summary. Approximate relief is a Cubiomes height estimate, not block terrain.", terrain_versions_text()),
            )
            .color(MUTED)
            .size(11.5),
        );
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Dimension").strong());
        ui.horizontal(|ui| {
            for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
                ui.selectable_value(&mut self.export_dimension, dimension, dimension.label());
            }
        });
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Chunk size (N×N chunks)").strong());
        ui.add(
            egui::DragValue::new(&mut self.export_chunksize)
                .range(1..=512)
                .speed(1.0)
                .suffix(" chunks"),
        );
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Position x,z (block coordinates)").strong());
        ui.add(
            egui::TextEdit::singleline(&mut self.export_pos)
                .desired_width(180.0)
                .hint_text("0,0"),
        );
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Output folder").strong());
        ui.add(egui::TextEdit::singleline(&mut self.export_out).desired_width(280.0));
        ui.add_space(4.0);
        let chunksize = self.export_chunksize.max(1);
        let blocks = chunksize * 16;
        let scale = auto_scale(chunksize);
        let width = blocks * scale;
        card(ui, |ui| {
            ui.label(format!(
                "Image: {width}x{width} px · {scale} px/block · {chunksize}x{chunksize} chunks · {blocks}x{blocks} blocks"
            ));
            ui.label(
                egui::RichText::new(format!(
                    "Default file name: mcseedr-<seed>-<version>{}.png",
                    if self.export_dimension == Dimension::Overworld {
                        String::new()
                    } else {
                        format!("-{}", self.export_dimension.id())
                    }
                ))
                .color(MUTED)
                .size(11.5),
            );
        });
        ui.add_space(6.0);
        let mut start_clicked = false;
        let button = egui::Button::new(
            egui::RichText::new(if self.export_running {
                "Exporting..."
            } else {
                "Export PNG"
            })
            .strong()
            .color(egui::Color32::from_rgb(10, 20, 18)),
        )
        .fill(ACCENT)
        .stroke(egui::Stroke::NONE);
        if ui.add_enabled(!self.export_running, button).clicked() {
            start_clicked = true;
        }
        if start_clicked {
            self.start_export(ctx);
        }
        if self.export_running {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    egui::RichText::new(if self.export_stage.is_empty() {
                        "Exporting"
                    } else {
                        self.export_stage.as_str()
                    })
                    .color(ACCENT)
                    .strong(),
                );
            });
            ui.add(egui::ProgressBar::new(self.export_progress).show_percentage());
            if !self.export_message.is_empty() {
                ui.label(
                    egui::RichText::new(&self.export_message)
                        .color(MUTED)
                        .size(12.0),
                );
            }
            if let Some(started) = self.export_started {
                ui.label(
                    egui::RichText::new(format!("Elapsed {:.1}s", started.elapsed().as_secs_f32()))
                        .color(MUTED)
                        .size(11.5),
                );
            }
            ui.label(
                egui::RichText::new(
                    "Export runs on a worker thread; the viewport stays interactive.",
                )
                .color(MUTED)
                .size(11.5),
            );
        }
        let mut open_path: Option<PathBuf> = None;
        if let Some(result) = &self.export_result {
            ui.add_space(6.0);
            match result {
                Ok(summary) => {
                    card(ui, |ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "Export complete: {} exported, {} skipped, {} failed in {:.1}s",
                                summary.exported.len(),
                                summary.skipped.len(),
                                summary.failed.len(),
                                summary.elapsed_ms as f64 / 1000.0
                            ))
                            .strong()
                            .color(EXACT_COLOR),
                        );
                        for file in &summary.exported {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} · {} · {}x{} · {} px/block · {:.1}s · {:.1} MB",
                                    file.version,
                                    file.kind,
                                    file.width,
                                    file.height,
                                    file.scale,
                                    file.elapsed_ms as f64 / 1000.0,
                                    file.bytes as f64 / 1_000_000.0
                                ))
                                .size(12.0),
                            );
                            ui.label(
                                egui::RichText::new(file.path.display().to_string())
                                    .color(MUTED)
                                    .size(11.5),
                            );
                            if ui.small_button("Open folder").clicked() {
                                open_path = Some(file.path.clone());
                            }
                        }
                        if !summary.skipped.is_empty() {
                            let ids: Vec<&str> = summary
                                .skipped
                                .iter()
                                .map(|skip| skip.version.as_str())
                                .collect();
                            ui.label(
                                egui::RichText::new(format!(
                                    "Skipped {} unsupported versions: {}",
                                    summary.skipped.len(),
                                    ids.join(", ")
                                ))
                                .color(MUTED)
                                .size(11.5),
                            );
                        }
                        for failure in &summary.failed {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Failed {}: {}",
                                    failure.version, failure.error
                                ))
                                .color(ERROR)
                                .size(11.5),
                            );
                        }
                    });
                }
                Err(error) => {
                    ui.colored_label(ERROR, format!("Export failed: {error}"));
                }
            }
        }
        if let Some(path) = open_path {
            open_folder(&path);
        }
    }

    fn help_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Help");
        ui.label(egui::RichText::new("Camera controls").strong());
        card(ui, |ui| {
            ui.label("Orbit: drag to orbit, right-drag or Shift-drag to pan, scroll to zoom, double-click to reset.");
            ui.label("Fly (F): look with the mouse and move with W A S D, Space, Ctrl and Shift; Fly stops at terrain unless Fly no-clip is on.");
            ui.label("Walk (G): first-person movement with gravity, collision, jump, sprint and half-block step-up.");
            ui.label("B saves a camera bookmark, V cycles bookmarks, and PageUp or PageDown moves the camera or focus vertically. Display has a player position marker option.");
            ui.label("Hover terrain for block coordinates, biome and block name. F2 saves a screenshot, F3 toggles frame stats, and F1 or Menu > Keys opens the full shortcut list.");
        });
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Capability labels").strong());
        for level in [
            CapabilityLevel::Exact,
            CapabilityLevel::Compatible,
            CapabilityLevel::Approximate,
            CapabilityLevel::Unsupported,
        ] {
            ui.horizontal(|ui| {
                capability_chip(ui, level.label(), level);
            });
            ui.label(
                egui::RichText::new(level_explanation(level))
                    .size(12.0)
                    .color(MUTED),
            );
            ui.add_space(2.0);
        }
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Data and accuracy").strong());
        card(ui, |ui| {
            ui.label(egui::RichText::new(format!("Java {} runs real terrain, features and jar-derived structures from the official server jar in the local cache. Classic Java versions use Cubiomes for biome maps, structure finder entries and Approximate relief shading; they never draw block terrain. Menu > About lists the full version set, credits, links and update check.", terrain_versions_text())).size(12.0).color(MUTED));
            ui.label(egui::RichText::new("Chunks generate and mesh on worker threads, cache to disk per version and seed, and upload to the GPU with a per-frame cap so the camera stays smooth.").size(12.0).color(MUTED));
        });
        ui.add_space(8.0);
        ui.label(egui::RichText::new("First load").strong());
        card(ui, |ui| {
            ui.label(format!("1. Pick Java and {}. 2. Type a seed and press Enter or Load. 3. The first load downloads the official server jar for that version into the local cache if it is missing; use Download official jars in the World panel to cache server and client jars for every supported version. 4. Use the dimension tabs and the Y level slider to explore.", terrain_versions_text()));
        });
    }

    fn viewport_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let available = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(available, egui::Sense::click_and_drag());
        if let Some(error) = &self.load_error
            && self.world_active
        {
            ui.painter().text(
                egui::pos2(rect.left() + 16.0, rect.top() + 16.0),
                egui::Align2::LEFT_TOP,
                error,
                egui::FontId::proportional(13.0),
                ERROR,
            );
        }
        if !self.world_active {
            self.placeholder_overlay(ui, rect, ctx);
            return;
        }
        let scroll = ui.input(|input| input.smooth_scroll_delta.y);
        let shift = ui.input(|input| input.modifiers.shift);
        let dt = ui.input(|input| input.stable_dt).clamp(0.0005, 0.1) as f64;
        if response.dragged_by(egui::PointerButton::Primary) && !shift {
            let delta = response.drag_delta();
            match self.camera_mode {
                CameraMode::Orbit => {
                    self.orbit_goal_yaw -= delta.x as f64 * 0.28;
                    self.orbit_goal_pitch =
                        (self.orbit_goal_pitch - delta.y as f64 * 0.24).clamp(-89.0, 89.0);
                }
                CameraMode::Fly => {
                    self.fly_yaw -= delta.x as f64 * 0.22;
                    self.fly_pitch = (self.fly_pitch - delta.y as f64 * 0.22).clamp(-89.0, 89.0);
                }
                CameraMode::Walk => {
                    self.walk_yaw -= delta.x as f64 * 0.22;
                    self.walk_pitch = (self.walk_pitch - delta.y as f64 * 0.22).clamp(-89.0, 89.0);
                }
            }
        }
        if (response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
            || (shift && response.dragged_by(egui::PointerButton::Primary)))
            && self.camera_mode == CameraMode::Orbit
        {
            let delta = response.drag_delta();
            let (eye, target) = self.camera_eye_target();
            let forward = normalize3([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]]);
            let right = normalize3(cross3(forward, [0.0, 1.0, 0.0]));
            let up = cross3(right, forward);
            let scale = self.orbit_distance * 0.0016;
            for axis in 0..3 {
                self.orbit_goal_target[axis] +=
                    (-right[axis] * delta.x as f64 + up[axis] * delta.y as f64) * scale;
            }
        }
        if response.hovered() && scroll.abs() > 0.0 {
            match self.camera_mode {
                CameraMode::Orbit => {
                    let max_distance = self.orbit_max_distance();
                    let old_distance = self.orbit_goal_distance.max(0.001);
                    let new_distance =
                        (old_distance * (-scroll as f64 * 0.0016).exp()).clamp(4.0, max_distance);
                    if let Some(pointer) = ui.input(|input| input.pointer.hover_pos()) {
                        let (eye, target) = self.camera_eye_target();
                        let forward = normalize3([
                            target[0] - eye[0],
                            target[1] - eye[1],
                            target[2] - eye[2],
                        ]);
                        let right = normalize3(cross3(forward, [0.0, 1.0, 0.0]));
                        let up = cross3(right, forward);
                        let ndc_x = ((pointer.x - rect.left()) / rect.width()) as f64 * 2.0 - 1.0;
                        let ndc_y = 1.0 - ((pointer.y - rect.top()) / rect.height()) as f64 * 2.0;
                        let aspect = (rect.width() / rect.height().max(1.0)).max(0.1) as f64;
                        let tan = (self.fov.to_radians() * 0.5).tan();
                        let dir = normalize3([
                            forward[0] + right[0] * ndc_x * aspect * tan + up[0] * ndc_y * tan,
                            forward[1] + right[1] * ndc_x * aspect * tan + up[1] * ndc_y * tan,
                            forward[2] + right[2] * ndc_x * aspect * tan + up[2] * ndc_y * tan,
                        ]);
                        if dir[1].abs() > 1e-5 {
                            let t = (target[1] - eye[1]) / dir[1];
                            if t > 0.0 {
                                let hit = [
                                    eye[0] + dir[0] * t,
                                    eye[1] + dir[1] * t,
                                    eye[2] + dir[2] * t,
                                ];
                                let pull =
                                    (1.0 - new_distance / old_distance).clamp(-1.0, 1.0) * 0.9;
                                self.orbit_goal_target[0] +=
                                    (hit[0] - self.orbit_goal_target[0]) * pull;
                                self.orbit_goal_target[2] +=
                                    (hit[2] - self.orbit_goal_target[2]) * pull;
                            }
                        }
                    }
                    self.orbit_goal_distance = new_distance;
                }
                CameraMode::Fly => {
                    self.fly_speed =
                        (self.fly_speed * (-scroll as f64 * 0.0012).exp()).clamp(4.0, 200.0);
                }
                CameraMode::Walk => {}
            }
        }
        if response.double_clicked() {
            self.reset_camera_home();
        }
        if !self.seed_focused && ui.input(|input| input.key_pressed(egui::Key::F)) {
            self.camera_mode = match self.camera_mode {
                CameraMode::Orbit => {
                    self.sync_fly_from_orbit();
                    CameraMode::Fly
                }
                CameraMode::Fly => {
                    self.sync_orbit_from_fly();
                    CameraMode::Orbit
                }
                CameraMode::Walk => {
                    self.sync_orbit_from_walk();
                    CameraMode::Orbit
                }
            };
        }
        if !self.seed_focused && ui.input(|input| input.key_pressed(egui::Key::G)) {
            self.camera_mode = match self.camera_mode {
                CameraMode::Fly => {
                    self.sync_walk_from_fly();
                    CameraMode::Walk
                }
                CameraMode::Walk => {
                    self.sync_fly_from_walk();
                    CameraMode::Fly
                }
                CameraMode::Orbit => {
                    self.sync_walk_from_orbit();
                    CameraMode::Walk
                }
            };
        }
        if !self.seed_focused && ui.input(|input| input.key_pressed(egui::Key::B)) {
            self.save_camera_bookmark();
        }
        if !self.seed_focused && ui.input(|input| input.key_pressed(egui::Key::V)) {
            self.cycle_camera_bookmark(ctx);
        }
        if !self.seed_focused && ui.input(|input| input.key_pressed(egui::Key::PageUp)) {
            self.nudge_vertical(8.0);
        }
        if !self.seed_focused && ui.input(|input| input.key_pressed(egui::Key::PageDown)) {
            self.nudge_vertical(-8.0);
        }
        self.tick_camera(ctx, dt);
        let (eye, target) = self.camera_eye_target();
        let target = match self.camera_mode {
            CameraMode::Orbit => target,
            CameraMode::Fly => {
                let forward = self.fly_forward();
                [
                    self.fly_pos[0] + forward[0] * 64.0,
                    self.fly_pos[1] + forward[1] * 64.0,
                    self.fly_pos[2] + forward[2] * 64.0,
                ]
            }
            CameraMode::Walk => {
                let forward = self.walk_forward();
                [
                    eye[0] + forward[0] * 64.0,
                    eye[1] + forward[1] * 64.0,
                    eye[2] + forward[2] * 64.0,
                ]
            }
        };
        let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);
        let far_extent = (self.view_distance * 2 + 4) as f32 * 16.0 * 1.2;
        let near = 0.08f32;
        let far = (far_extent * 6.0 + 256.0).max(512.0);
        let anchor = [eye[0].floor(), eye[1].floor(), eye[2].floor()];
        let eye_rel = [
            (eye[0] - anchor[0]) as f32,
            (eye[1] - anchor[1]) as f32,
            (eye[2] - anchor[2]) as f32,
        ];
        let target_rel = [
            (target[0] - anchor[0]) as f32,
            (target[1] - anchor[1]) as f32,
            (target[2] - anchor[2]) as f32,
        ];
        let view_proj = view_projection_matrix(eye_rel, target_rel, self.fov, aspect, near, far);
        let palette = sky_palette(self.dimension);
        let camera_distance = ((eye[0] - target[0]).powi(2)
            + (eye[1] - target[1]).powi(2)
            + (eye[2] - target[2]).powi(2))
        .sqrt() as f32;
        let zoom_excess = (camera_distance - 96.0).max(0.0);
        let (fog_start, fog_end) = if self.fog_enabled {
            let start = self.view_distance as f32 * 16.0 * 0.72 + zoom_excess * 0.9;
            let end = far_extent * 0.97 + zoom_excess * 1.15;
            (start, end.max(start + 32.0))
        } else {
            (far * 0.9, far)
        };
        let underwater = self.streamer.is_water(
            eye[0].floor() as i32,
            eye[1].floor() as i32,
            eye[2].floor() as i32,
        );
        let globals = FrameGlobals {
            view_proj,
            anchor,
            eye,
            fog_color: palette.2,
            sky_top: palette.0,
            sky_bottom: palette.1,
            fog_start,
            fog_end,
            time: ctx.input(|input| input.time) as f32,
            animate: self.animations,
            underwater,
        };
        let mut render_chunks = self.streamer.render_chunks();
        if self.autoplay_entities
            && let Some(extra) = &self.autoplay_entity_chunk
        {
            render_chunks.push(extra.clone());
        }
        let chunks: Arc<Vec<RenderChunk>> = Arc::new(render_chunks);
        let size_px = [
            ((rect.width() * ctx.pixels_per_point()).round() as u32).max(64),
            ((rect.height() * ctx.pixels_per_point()).round() as u32).max(64),
        ];
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            rect,
            ViewportCallback {
                size_px,
                globals,
                chunks: chunks.clone(),
                stats: self.gpu_stats.clone(),
                atlas_id: self.atlas.as_ref().map(|atlas| atlas.id).unwrap_or(0),
                atlas: self.atlas.clone(),
                readback: self.gpu_readback.clone(),
                camera: Camera::look_at(eye, target, self.fov),
            },
        ));

        let pointer = ui.input(|input| input.pointer.hover_pos());
        if response.hovered()
            && let Some(pointer) = pointer
        {
            let forward = normalize3([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]]);
            let right = normalize3(cross3(forward, [0.0, 1.0, 0.0]));
            let up = cross3(right, forward);
            let ndc_x = ((pointer.x - rect.left()) / rect.width()) as f64 * 2.0 - 1.0;
            let ndc_y = 1.0 - ((pointer.y - rect.top()) / rect.height()) as f64 * 2.0;
            let tan = (self.fov.to_radians() * 0.5).tan();
            let dir = normalize3([
                forward[0] + right[0] * ndc_x * aspect as f64 * tan + up[0] * ndc_y * tan,
                forward[1] + right[1] * ndc_x * aspect as f64 * tan + up[1] * ndc_y * tan,
                forward[2] + right[2] * ndc_x * aspect as f64 * tan + up[2] * ndc_y * tan,
            ]);
            self.hover = self.streamer.raycast(eye, dir, far_extent as f64);
            self.hover_screen = Some(pointer);
        } else {
            self.hover = None;
            self.hover_screen = None;
        }

        let painter = ui.painter_at(rect);
        for (index, pin) in self.pins.iter().enumerate() {
            if pin.dimension != self.dimension {
                continue;
            }
            let rel = [
                (pin.x as f64 - anchor[0]) as f32 + 0.5,
                (pin.y as f64 - anchor[1]) as f32 + 1.5,
                (pin.z as f64 - anchor[2]) as f32 + 0.5,
            ];
            if let Some(ndc) = project_ndc(&view_proj, rel)
                && ndc[0].abs() <= 1.05
                && ndc[1].abs() <= 1.05
            {
                let pos = egui::pos2(
                    rect.left() + (ndc[0] * 0.5 + 0.5) * rect.width(),
                    rect.top() + (0.5 - ndc[1] * 0.5) * rect.height(),
                );
                painter.circle_filled(
                    pos,
                    6.0,
                    egui::Color32::from_rgba_unmultiplied(12, 15, 20, 200),
                );
                painter.circle_filled(pos, 4.5, ACCENT);
                painter.text(
                    pos + egui::vec2(9.0, -15.0),
                    egui::Align2::LEFT_CENTER,
                    format!("{}. {}", index + 1, pin.name),
                    egui::FontId::proportional(12.0),
                    egui::Color32::WHITE,
                );
            }
        }

        let focus = self.focus_block();
        let focus_x = focus[0].floor() as i64;
        let focus_y = focus[1].floor() as i64;
        let focus_z = focus[2].floor() as i64;
        let mut card_x = focus_x;
        let mut card_y = focus_y;
        let mut card_z = focus_z;
        let mut card_biome = match self.dimension {
            Dimension::Overworld => "Overworld".to_string(),
            Dimension::Nether => "Nether".to_string(),
            Dimension::End => "End".to_string(),
        };
        let mut card_block = String::new();
        if let Some(hover) = &self.hover {
            card_x = hover.x;
            card_y = hover.y;
            card_z = hover.z;
            card_biome = pretty(&hover.biome).to_string();
            card_block = pretty(&hover.block).to_string();
        } else if let Some((seed, dimension)) = self.streamer.active_seed() {
            let center = self.focus_chunk();
            let key = DataKey {
                seed: seed.bits(),
                dimension,
                pos: center,
            };
            if let Some(chunk) = self.streamer.chunk_data(&key) {
                let local_x = ((focus_x - center.x * 16).clamp(0, 15)) as i32;
                let local_z = ((focus_z - center.z * 16).clamp(0, 15)) as i32;
                let top = (chunk.min_y + chunk.height - 1) as i64;
                let y = focus_y.clamp(chunk.min_y as i64, top) as i32;
                if let Some(biome) = chunk.biome_at(local_x, y, local_z) {
                    card_biome = pretty(strip_ns(&biome.name)).to_string();
                }
            }
        }
        let mut structure_hint = String::new();
        for row in self.struct_results.iter().chain(self.find_results.iter()) {
            if row.dimension != self.dimension {
                continue;
            }
            let dx = card_x as f64 - row.x as f64;
            let dz = card_z as f64 - row.z as f64;
            if dx * dx + dz * dz <= 96.0 * 96.0 {
                structure_hint = format!("{} nearby at {}, {}", row.kind.label(), row.x, row.z);
                break;
            }
        }
        let card_detail = match (&self.hover, self.effective_cut()) {
            (Some(_), Some(cut)) if !structure_hint.is_empty() => {
                format!("{} · {} · slice at Y {}", card_block, structure_hint, cut)
            }
            (Some(_), None) if !structure_hint.is_empty() => {
                format!("{} · {}", card_block, structure_hint)
            }
            (Some(_), Some(cut)) => format!("{} · slice at Y {}", card_block, cut),
            (Some(_), None) => card_block.clone(),
            (None, Some(cut)) => format!("Slice at Y {} · drag to orbit", cut),
            (None, None) if self.stream_status.near_loaded > 0 => {
                "Drag to orbit · scroll to zoom".to_string()
            }
            (None, None) => "Generating terrain...".to_string(),
        };
        let stats_text = if self.show_fps {
            let gpu = self
                .gpu_stats
                .lock()
                .map(|stats| stats.clone())
                .unwrap_or_default();
            Some(format!(
                "{:.0} FPS  ·  {:.1} ms  ·  {} tris",
                self.fps, self.frame_ms, gpu.triangles_drawn
            ))
        } else {
            None
        };
        let card_coords = format!("X {}   Y {}   Z {}", card_x, card_y, card_z);
        draw_info_card(
            &painter,
            egui::pos2(rect.left() + 14.0, rect.bottom() - 14.0),
            egui::Align2::LEFT_BOTTOM,
            &card_biome,
            &card_coords,
            &card_detail,
            stats_text.as_deref(),
        );
        if self.show_player_marker {
            let player = match self.camera_mode {
                CameraMode::Orbit => self.orbit_target,
                CameraMode::Fly => self.fly_pos,
                CameraMode::Walk => [self.walk_pos[0], self.walk_pos[1] + 1.0, self.walk_pos[2]],
            };
            let rel = [
                (player[0] - anchor[0]) as f32,
                (player[1] - anchor[1]) as f32,
                (player[2] - anchor[2]) as f32,
            ];
            if let Some(ndc) = project_ndc(&view_proj, rel)
                && (-1.0..=1.0).contains(&ndc[0])
                && (-1.0..=1.0).contains(&ndc[1])
            {
                let screen = egui::pos2(
                    rect.left() + (ndc[0] * 0.5 + 0.5) * rect.width(),
                    rect.top() + (0.5 - ndc[1] * 0.5) * rect.height(),
                );
                painter.circle_stroke(screen, 7.0, egui::Stroke::new(2.0, ACCENT));
                painter.line_segment(
                    [
                        screen - egui::vec2(11.0, 0.0),
                        screen + egui::vec2(11.0, 0.0),
                    ],
                    egui::Stroke::new(1.0, ACCENT),
                );
                painter.line_segment(
                    [
                        screen - egui::vec2(0.0, 11.0),
                        screen + egui::vec2(0.0, 11.0),
                    ],
                    egui::Stroke::new(1.0, ACCENT),
                );
            }
        }
        if self.unloaded_region_feedback() {
            draw_pill(
                &painter,
                egui::pos2(rect.right() - 14.0, rect.top() + 14.0),
                egui::Align2::RIGHT_TOP,
                &format!(
                    "Loading region  ·  near {}/{}  ·  queued {}",
                    self.stream_status.near_loaded,
                    self.stream_status.near_total,
                    self.stream_status.queued_jobs
                ),
                WARN,
            );
        }
        if self.camera_mode == CameraMode::Fly {
            let text = if self.fly_no_clip {
                "FLY NO-CLIP  ·  WASD move  ·  Space up  ·  Ctrl down  ·  Shift boost  ·  F orbit  ·  G walk"
            } else {
                "FLY  ·  WASD move  ·  Space up  ·  Ctrl down  ·  Shift boost  ·  F orbit  ·  G walk"
            };
            draw_pill(
                &painter,
                egui::pos2(rect.left() + 14.0, rect.top() + 14.0),
                egui::Align2::LEFT_TOP,
                text,
                ACCENT,
            );
        }
        if self.camera_mode == CameraMode::Walk {
            draw_pill(
                &painter,
                egui::pos2(rect.left() + 14.0, rect.top() + 14.0),
                egui::Align2::LEFT_TOP,
                "WALK  ·  WASD walk  ·  Space jump  ·  Shift sprint  ·  F orbit  ·  G fly",
                ACCENT,
            );
        }
        if self.stream_status.busy
            || self.stream_status.near_loaded < self.stream_status.near_total
            || self.stream_status.lod_loaded < self.stream_status.lod_total
        {
            let progress_y = if self.camera_mode == CameraMode::Orbit {
                rect.top() + 14.0
            } else {
                rect.top() + 50.0
            };
            draw_pill(
                &painter,
                egui::pos2(rect.left() + 14.0, progress_y),
                egui::Align2::LEFT_TOP,
                &format!(
                    "Loading terrain {:.0}%  ·  near {}/{}  ·  LOD {}/{}",
                    self.load_progress_fraction() * 100.0,
                    self.stream_status.near_loaded,
                    self.stream_status.near_total,
                    self.stream_status.lod_loaded,
                    self.stream_status.lod_total
                ),
                ACCENT,
            );
        }

        self.view_controls_overlay(ctx, rect);
    }

    #[allow(deprecated)]
    fn view_controls_overlay(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        let area_pos = egui::pos2(rect.right() - 88.0, rect.top() + 18.0);
        egui::Area::new(egui::Id::new("mcseedr-view-controls"))
            .order(egui::Order::Foreground)
            .fixed_pos(area_pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgba_unmultiplied(14, 19, 27, 238))
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(egui::CornerRadius::same(4))
                    .inner_margin(egui::Margin::symmetric(7, 10))
                    .show(ui, |ui| {
                        ui.set_width(60.0);
                        let range = match self.dimension {
                            Dimension::Overworld => -64..=320,
                            Dimension::Nether | Dimension::End => 0..=256,
                        };
                        self.y_slider = self.y_slider.clamp(*range.start(), *range.end());
                        ui.vertical_centered(|ui| {
                            ui.label(egui::RichText::new("Y").size(12.0).strong().color(ACCENT));
                            let response = ui.add(
                                egui::Slider::new(&mut self.y_slider, range)
                                    .vertical()
                                    .show_value(false)
                                    .trailing_fill(true),
                            );
                            if response.changed() {
                                self.view_mode = ViewMode::Underground;
                            }
                            let apply_now = response.drag_stopped()
                                || (response.changed() && !response.is_pointer_button_down_on());
                            if self.view_mode == ViewMode::Underground && apply_now {
                                self.applied_cut = Some(self.y_slider);
                                self.orbit_goal_target[1] = self.y_slider as f64 + 4.0;
                            }
                            ui.add_space(3.0);
                            ui.label(
                                egui::RichText::new(format!("You are\nat Y {}", self.y_slider))
                                    .size(10.5)
                                    .color(TEXT),
                            );
                            if self.view_mode == ViewMode::Underground {
                                ui.add_space(3.0);
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("Surface").size(10.5),
                                        )
                                        .fill(TAB_BG),
                                    )
                                    .clicked()
                                {
                                    self.view_mode = ViewMode::Surface;
                                    self.applied_cut = None;
                                    self.pending_auto_y = true;
                                }
                            }
                        });
                    });
            });
    }

    fn placeholder_overlay(&mut self, ui: &mut egui::Ui, rect: egui::Rect, ctx: &egui::Context) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(
            rect,
            egui::CornerRadius::ZERO,
            egui::Color32::from_rgb(10, 13, 19),
        );
        let card_size = egui::vec2(
            520.0_f32.min(rect.width() - 40.0),
            250.0_f32.min(rect.height() - 40.0),
        );
        let card_rect = egui::Rect::from_center_size(rect.center(), card_size);
        painter.rect_filled(card_rect, egui::CornerRadius::same(4), CARD_BG);
        painter.rect_stroke(
            card_rect,
            egui::CornerRadius::same(4),
            egui::Stroke::new(1.0, BORDER),
            egui::StrokeKind::Inside,
        );
        let mut content = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(card_rect.shrink(24.0))
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        if self.edition == Edition::Bedrock
            && self.current_entry().is_some_and(|entry| {
                entry.capability(Aspect::Terrain) == CapabilityLevel::Unsupported
            })
        {
            content.label(
                egui::RichText::new("Bedrock Edition · biome maps only")
                    .size(20.0)
                    .strong()
                    .color(TEXT),
            );
            content.add_space(8.0);
            content.label(egui::RichText::new("Bedrock 1.18 to 1.21 share the Java Overworld biome model from 1.18.30, so the Biomes panel shows a real Cubiomes Overworld biome map for the same seed. Block terrain, features, caves, structures, spawn and the Nether and End are Unsupported and nothing is guessed. Slime chunks use the fixed seed-independent Bedrock pattern.").color(MUTED));
            return;
        }
        if let Some(entry) = self.current_entry()
            && !self.is_terrain_version()
        {
            content.label(
                egui::RichText::new(format!("Java {} · {} backend", entry.id, entry.backend))
                    .size(20.0)
                    .strong()
                    .color(TEXT),
            );
            content.add_space(8.0);
            content.label(
                egui::RichText::new("3D block terrain is Unsupported for this version. This version is map-only: open the Biomes or Structures panel to explore real Cubiomes biome data and Approximate relief shading. Relief is a height estimate, not block terrain, and no hills or terrain are invented.")
                    .color(MUTED),
            );
            return;
        }
        let version_label = self
            .current_entry()
            .map(|entry| entry.id.to_string())
            .unwrap_or_else(|| "26.3".to_string());
        content.label(
            egui::RichText::new(format!("Explore a Java {version_label} world"))
                .size(21.0)
                .strong()
                .color(TEXT),
        );
        content.add_space(6.0);
        content.label(
            egui::RichText::new(format!("Type a seed in the top bar and press Enter or Load. Terrain is generated from the official {version_label} server jar in your local cache, in 3D on the GPU."))
                .color(MUTED),
        );
        content.add_space(10.0);
        if self.textures_loading() {
            content.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(18.0).color(ACCENT));
                ui.label(
                    egui::RichText::new(
                        "Loading Minecraft block textures and models in the background...",
                    )
                    .color(ACCENT),
                );
            });
            ctx.request_repaint();
        } else if self.downloading {
            content.label(
                egui::RichText::new(format!("Downloading official {version_label} data..."))
                    .color(WARN),
            );
            ctx.request_repaint();
        } else {
            let label = if self.jar_path().is_file() {
                "Load terrain"
            } else {
                &format!("Download official {version_label} data and load")
            };
            let button = egui::Button::new(
                egui::RichText::new(label)
                    .strong()
                    .color(egui::Color32::from_rgb(10, 20, 18)),
            )
            .fill(ACCENT)
            .min_size(egui::vec2(260.0, 34.0));
            if content.add(button).clicked() {
                self.start_load(ctx, true);
            }
            content.add_space(6.0);
            content.label(
                egui::RichText::new("The first load downloads the official server jar into the local cache. Game assets never go into git.")
                    .color(MUTED)
                    .size(11.5),
            );
        }
        if let Some(error) = &self.load_error {
            content.add_space(6.0);
            content.colored_label(ERROR, error);
        }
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
        if self.poll_structure_inventory() {
            ctx.request_repaint();
        }
        self.frame_tick(&ctx);
        self.autoplay_step(&ctx);
        if ui.input(|input| input.key_pressed(egui::Key::F1)) {
            self.shortcuts_open = !self.shortcuts_open;
        }
        if ui.input(|input| input.key_pressed(egui::Key::F2)) && self.world_active {
            self.request_view_screenshot(&ctx);
        }
        if ui.input(|input| input.key_pressed(egui::Key::F3)) {
            self.show_fps = !self.show_fps;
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
        egui::Panel::top("top-bar")
            .frame(
                egui::Frame::new()
                    .fill(PANEL_BG)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .stroke(egui::Stroke::new(1.0, BORDER)),
            )
            .show(ui, |ui| self.top_bar(ui, &ctx));
        egui::Panel::left("icon-rail")
            .default_size(54.0)
            .min_size(54.0)
            .max_size(54.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(PANEL_BG)
                    .inner_margin(egui::Margin::symmetric(7, 0))
                    .stroke(egui::Stroke::new(1.0, BORDER)),
            )
            .show(ui, |ui| self.icon_rail(ui));
        if self.panel_open && self.panel != PanelKind::GoTo {
            egui::Panel::left("side-panel")
                .default_size(310.0)
                .min_size(250.0)
                .max_size(380.0)
                .resizable(true)
                .frame(
                    egui::Frame::new()
                        .fill(PANEL_BG)
                        .inner_margin(egui::Margin::same(12)),
                )
                .show(ui, |ui| self.side_panel(ui, &ctx));
        }
        egui::Panel::bottom("status-bar")
            .frame(
                egui::Frame::new()
                    .fill(PANEL_BG)
                    .inner_margin(egui::Margin::symmetric(12, 5))
                    .stroke(egui::Stroke::new(1.0, BORDER)),
            )
            .show(ui, |ui| self.status_bar(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG))
            .show(ui, |ui| self.viewport_panel(ui, &ctx));
        if self.panel_open && self.panel == PanelKind::GoTo {
            self.goto_dialog(&ctx);
        }
        if self.about_open {
            self.about_dialog(&ctx);
        }
        if self.shortcuts_open {
            self.shortcuts_dialog(&ctx);
        }
        if self.world_active
            && (self.continuous || self.stream_status.busy || !self.camera_settled())
        {
            ctx.request_repaint();
        }
        if self.map.loading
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

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = PANEL_BG;
    visuals.window_fill = CARD_BG;
    visuals.extreme_bg_color = egui::Color32::from_rgb(10, 13, 18);
    visuals.faint_bg_color = CARD_BG;
    visuals.override_text_color = Some(TEXT);
    visuals.window_stroke = egui::Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = egui::CornerRadius::same(4);
    visuals.selection.bg_fill = egui::Color32::from_rgb(34, 82, 78);
    visuals.selection.stroke = egui::Stroke::new(1.0, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.widgets.noninteractive.bg_fill = PANEL_BG;
    visuals.widgets.noninteractive.weak_bg_fill = PANEL_BG;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, TEXT);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(4);
    visuals.widgets.inactive.bg_fill = TAB_BG;
    visuals.widgets.inactive.weak_bg_fill = TAB_BG;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(4);
    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(36, 45, 60);
    visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(36, 45, 60);
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, ACCENT);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, egui::Color32::WHITE);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(4);
    visuals.widgets.active.bg_fill = ACCENT_DIM;
    visuals.widgets.active.weak_bg_fill = ACCENT_DIM;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, ACCENT);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, ACCENT);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(4);
    visuals.widgets.open.bg_fill = TAB_BG;
    visuals.widgets.open.weak_bg_fill = TAB_BG;
    visuals.widgets.open.corner_radius = egui::CornerRadius::same(4);
    ctx.global_style_mut(|style| {
        style.visuals = visuals.clone();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size = egui::vec2(36.0, 26.0);
        style.spacing.slider_width = 150.0;
        style.spacing.combo_width = 140.0;
        style.spacing.scroll.bar_width = 8.0;
    });
}

fn capability_color(level: CapabilityLevel) -> egui::Color32 {
    match level {
        CapabilityLevel::Exact => EXACT_COLOR,
        CapabilityLevel::Compatible => COMPATIBLE_COLOR,
        CapabilityLevel::Approximate => APPROX_COLOR,
        CapabilityLevel::Unsupported => UNSUPPORTED_COLOR,
    }
}

fn level_explanation(level: CapabilityLevel) -> &'static str {
    match level {
        CapabilityLevel::Exact => "Computed by the exact matching backend from official game data.",
        CapabilityLevel::Compatible => {
            "Closely matches the target version algorithms; small differences are possible."
        }
        CapabilityLevel::Approximate => "A rough estimate that can differ from the real game.",
        CapabilityLevel::Unsupported => "Not available in this build. Nothing is shown or guessed.",
    }
}

fn capability_chip(ui: &mut egui::Ui, label: &str, level: CapabilityLevel) {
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
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(11.0).strong().color(color));
        })
        .response;
    response.on_hover_text(format!("{}: {}", level.label(), level_explanation(level)));
}

fn unsupported_card(ui: &mut egui::Ui, message: &str) {
    ui.add_space(8.0);
    card(ui, |ui| {
        ui.label(
            egui::RichText::new("Unsupported")
                .strong()
                .color(UNSUPPORTED_COLOR),
        );
        ui.label(egui::RichText::new(message).color(MUTED).size(12.5));
    });
}

fn card<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD_BG)
        .stroke(egui::Stroke::new(1.0, BORDER))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::same(9))
        .show(ui, add_contents)
        .inner
}

fn draw_panel_icon(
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

fn draw_info_card(
    painter: &egui::Painter,
    pos: egui::Pos2,
    align: egui::Align2,
    biome: &str,
    coords: &str,
    detail: &str,
    stats: Option<&str>,
) {
    let title = painter.layout_no_wrap(biome.to_string(), egui::FontId::proportional(14.5), TEXT);
    let coords = painter.layout_no_wrap(coords.to_string(), egui::FontId::monospace(12.5), ACCENT);
    let detail =
        painter.layout_no_wrap(detail.to_string(), egui::FontId::proportional(11.5), MUTED);
    let stats = stats
        .map(|line| painter.layout_no_wrap(line.to_string(), egui::FontId::monospace(11.0), MUTED));
    let mut width = title.size().x.max(coords.size().x).max(detail.size().x);
    let mut height = title.size().y + coords.size().y + detail.size().y;
    if let Some(stats) = &stats {
        width = width.max(stats.size().x);
        height += stats.size().y + 2.0;
    }
    let width = width + 24.0;
    let height = height + 24.0;
    let rect = align.anchor_size(pos, egui::vec2(width.max(220.0), height));
    painter.rect_filled(
        rect,
        egui::CornerRadius::same(4),
        egui::Color32::from_rgba_unmultiplied(12, 16, 23, 232),
    );
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.0, BORDER_SOFT),
        egui::StrokeKind::Inside,
    );
    let mut y = rect.min.y + 10.0;
    let x = rect.min.x + 12.0;
    let title_height = title.size().y;
    painter.galley(egui::pos2(x, y), title, TEXT);
    y += title_height + 3.0;
    let coords_height = coords.size().y;
    painter.galley(egui::pos2(x, y), coords, ACCENT);
    y += coords_height + 3.0;
    let detail_height = detail.size().y;
    painter.galley(egui::pos2(x, y), detail, MUTED);
    y += detail_height + 2.0;
    if let Some(stats) = stats {
        painter.galley(egui::pos2(x, y), stats, MUTED);
    }
}

fn draw_pill(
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
    painter.rect_filled(
        rect,
        egui::CornerRadius::same(4),
        egui::Color32::from_rgba_unmultiplied(12, 16, 23, 215),
    );
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.0, BORDER_SOFT),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.min + pad, galley, color);
}

fn normalize3(v: [f64; 3]) -> [f64; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if length < 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        [v[0] / length, v[1] / length, v[2] / length]
    }
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn sky_palette(dimension: Dimension) -> ([f32; 3], [f32; 3], [f32; 3]) {
    match dimension {
        Dimension::Overworld => ([0.22, 0.44, 0.80], [0.54, 0.71, 0.90], [0.40, 0.56, 0.79]),
        Dimension::Nether => ([0.10, 0.05, 0.05], [0.30, 0.12, 0.10], [0.24, 0.10, 0.09]),
        Dimension::End => ([0.05, 0.04, 0.10], [0.13, 0.10, 0.20], [0.10, 0.08, 0.17]),
    }
}

fn strip_ns(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn parse_export_pos(text: &str) -> Result<(i64, i64), String> {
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

fn open_folder(path: &Path) {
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

fn pretty(name: &str) -> String {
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

fn java_biome_color(name: &str) -> [u8; 3] {
    match name {
        "ocean" => [52, 104, 200],
        "deep_ocean" => [36, 76, 162],
        "warm_ocean" => [72, 134, 214],
        "lukewarm_ocean" => [62, 122, 206],
        "cold_ocean" => [58, 112, 190],
        "deep_cold_ocean" => [40, 84, 156],
        "frozen_ocean" | "deep_frozen_ocean" => [126, 160, 212],
        "river" | "frozen_river" => [72, 128, 224],
        "beach" | "snowy_beach" => [236, 220, 160],
        "stony_shore" => [150, 150, 148],
        "plains" => [142, 188, 100],
        "sunflower_plains" => [156, 196, 96],
        "snowy_plains" | "ice_spikes" => [172, 196, 208],
        "desert" => [238, 208, 128],
        "forest" => [62, 138, 68],
        "flower_forest" => [84, 158, 76],
        "birch_forest" | "old_growth_birch_forest" => [96, 154, 84],
        "dark_forest" => [46, 108, 54],
        "jungle" | "sparse_jungle" => [72, 152, 52],
        "bamboo_jungle" => [94, 166, 62],
        "savanna" | "savanna_plateau" | "windswept_savanna" => [190, 186, 102],
        "taiga" | "old_growth_pine_taiga" => [76, 128, 96],
        "old_growth_spruce_taiga" | "snowy_taiga" => [118, 152, 150],
        "swamp" | "mangrove_swamp" => [86, 122, 78],
        "meadow" | "cherry_grove" => [132, 190, 112],
        "windswept_hills"
        | "windswept_gravelly_hills"
        | "windswept_forest"
        | "jagged_peaks"
        | "frozen_peaks"
        | "stony_peaks"
        | "snowy_slopes"
        | "grove" => [170, 178, 186],
        "badlands" | "eroded_badlands" | "wooded_badlands" => [206, 132, 72],
        "mushroom_fields" => [196, 108, 196],
        "nether_wastes" => [164, 52, 44],
        "crimson_forest" => [186, 44, 70],
        "warped_forest" => [46, 142, 130],
        "soul_sand_valley" => [96, 72, 58],
        "basalt_deltas" => [92, 92, 102],
        "the_end" | "end_highlands" | "end_midlands" | "end_barrens" | "small_end_islands" => {
            [226, 226, 166]
        }
        other => {
            let mut hash: u32 = 2_166_136_261;
            for byte in other.bytes() {
                hash ^= byte as u32;
                hash = hash.wrapping_mul(16_777_619);
            }
            [
                96 + (hash & 0x5f) as u8,
                120 + ((hash >> 8) & 0x4f) as u8,
                90 + ((hash >> 16) & 0x5f) as u8,
            ]
        }
    }
}

fn version_group(entry: &VersionEntry) -> &'static str {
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

fn terrain_versions_text() -> String {
    for_edition(Edition::Java)
        .filter(|entry| entry.backend == "chunker-worldgen")
        .map(|entry| entry.id)
        .collect::<Vec<_>>()
        .join(", ")
}

fn all_versions_text() -> String {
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

fn edition_short(edition: Edition) -> &'static str {
    match edition {
        Edition::Java => "Java",
        Edition::Bedrock => "Bedrock",
    }
}

fn blend_slime_color(color: [u8; 3]) -> [u8; 3] {
    let overlay = [64u8, 230, 140];
    [
        ((color[0] as u16 * 72 + overlay[0] as u16 * 28) / 100) as u8,
        ((color[1] as u16 * 72 + overlay[1] as u16 * 28) / 100) as u8,
        ((color[2] as u16 * 72 + overlay[2] as u16 * 28) / 100) as u8,
    ]
}

fn compute_cubiomes_map(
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

fn compare_summary(result: &Option<Result<Vec<StructureRow>, String>>) -> String {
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

fn search_structures(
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

struct FlyKeys {
    forward: bool,
    back: bool,
    left: bool,
    right: bool,
    up: bool,
    down: bool,
    boost: bool,
}

fn ui_keys(ctx: &egui::Context) -> FlyKeys {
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

fn csv_escape(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn structure_rows_csv(rows: &[StructureRow]) -> String {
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

fn structure_rows_json(rows: &[StructureRow]) -> String {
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

fn export_structure_rows(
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

fn sanitize_file_part(value: &str) -> String {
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

fn save_color_image_png(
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

fn load_icon() -> Option<Arc<egui::IconData>> {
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

fn point_is_solid<F>(solid: &F, point: [f64; 3]) -> bool
where
    F: Fn(i32, i32, i32) -> Option<bool>,
{
    solid(
        point[0].floor() as i32,
        point[1].floor() as i32,
        point[2].floor() as i32,
    ) == Some(true)
}

fn fly_move_axis_with<F>(pos: &mut [f64; 3], axis: usize, delta: f64, solid: &F)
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

fn walk_collides_with<F>(pos: [f64; 3], solid: &F) -> bool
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

fn walk_move_axis_with<F>(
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

fn main() -> eframe::Result {
    let shared_stats = Arc::new(Mutex::new(GpuStats::default()));
    let creation_stats = shared_stats.clone();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("MCSEEDR · World Explorer")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([1100.0, 700.0]);
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "MCSEEDR",
        options,
        Box::new(move |cc| {
            apply_theme(&cc.egui_ctx);
            if let Some(render_state) = &cc.wgpu_render_state {
                viewport::install_renderer(render_state);
            }
            Ok(Box::new(McseedrApp::new(creation_stats.clone())))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_ground(_x: i32, y: i32, _z: i32) -> Option<bool> {
        Some(y < 10)
    }

    #[test]
    fn jar_candidates_include_entry_and_manifest_ids() {
        let has = |paths: &[PathBuf], id: &str, prefix: &str| {
            paths.iter().any(|path| {
                path.file_name().and_then(|name| name.to_str())
                    == Some(format!("{prefix}-{id}.jar").as_str())
                    && path
                        .parent()
                        .and_then(|parent| parent.file_name())
                        .and_then(|name| name.to_str())
                        == Some(id)
            })
        };
        let server = server_jar_candidates("1.20");
        assert!(has(&server, "1.20", "server"));
        assert!(has(&server, "1.20.6", "server"));
        let client = client_jar_candidates("1.20");
        assert!(has(&client, "1.20", "client"));
        assert!(has(&client, "1.20.6", "client"));
        let single = server_jar_candidates("1.21.4");
        assert!(has(&single, "1.21.4", "server"));
    }

    #[test]
    fn compare_summary_reports_counts_nearest_and_errors() {
        let rows = vec![
            StructureRow {
                dimension: Dimension::Overworld,
                kind: StructureKind::Village,
                x: 10,
                y: None,
                z: 20,
                distance: 120.0,
                status: "jar structure start",
            },
            StructureRow {
                dimension: Dimension::Overworld,
                kind: StructureKind::Village,
                x: 30,
                y: None,
                z: 40,
                distance: 45.0,
                status: "jar structure start",
            },
        ];
        assert_eq!(
            compare_summary(&Some(Ok(rows))),
            "2 results · nearest 45 blocks"
        );
        assert_eq!(compare_summary(&Some(Ok(Vec::new()))), "0 results");
        assert_eq!(compare_summary(&Some(Err("no jar".to_string()))), "no jar");
        assert_eq!(compare_summary(&None), "No results yet");
    }

    #[test]
    fn goto_history_deduplicates_and_caps() {
        let mut history = Vec::new();
        for index in 0..12 {
            record_goto(
                &mut history,
                GotoHistoryEntry {
                    dimension: Dimension::Overworld,
                    x: index as f64,
                    y: 80.0,
                    z: 0.0,
                },
            );
        }
        assert_eq!(history.len(), GOTO_HISTORY_LIMIT);
        assert_eq!(history[0].x, 11.0);
        assert_eq!(history[9].x, 2.0);
        record_goto(
            &mut history,
            GotoHistoryEntry {
                dimension: Dimension::Overworld,
                x: 5.0,
                y: 80.0,
                z: 0.0,
            },
        );
        assert_eq!(history.len(), GOTO_HISTORY_LIMIT);
        assert_eq!(history[0].x, 5.0);
        assert_eq!(history.iter().filter(|entry| entry.x == 5.0).count(), 1);
        record_goto(
            &mut history,
            GotoHistoryEntry {
                dimension: Dimension::Nether,
                x: 5.0,
                y: 80.0,
                z: 0.0,
            },
        );
        assert_eq!(history[0].dimension, Dimension::Nether);
        assert_eq!(history[1].dimension, Dimension::Overworld);
        assert_eq!(history.len(), GOTO_HISTORY_LIMIT);
    }

    #[test]
    fn version_list_includes_every_registered_entry() {
        let text = all_versions_text();
        assert!(text.starts_with("49 entries: Java 43"));
        assert!(text.contains("Bedrock 6"));
        for entry in for_edition(Edition::Java).chain(for_edition(Edition::Bedrock)) {
            assert!(text.contains(entry.id), "missing {}", entry.id);
        }
        assert_eq!(text.matches(',').count(), 47);
    }

    #[test]
    fn bedrock_map_marks_fixed_slime_chunks() {
        let version = find(Edition::Bedrock, "1.21").expect("Bedrock 1.21");
        let seed = Seed::parse(Edition::Bedrock, "dasboot").expect("seed");
        let plain = compute_cubiomes_map(version, seed, Dimension::Overworld, (0, 0), false, false)
            .expect("plain map");
        let marked = compute_cubiomes_map(version, seed, Dimension::Overworld, (0, 0), false, true)
            .expect("slime map");
        assert!(!plain.note.contains("green overlay"));
        assert!(
            marked
                .note
                .contains("green overlay marks fixed seed-independent Bedrock slime chunks")
        );
        assert!(plain.rgb != marked.rgb);
        let changed = plain
            .rgb
            .as_chunks::<3>()
            .0
            .iter()
            .zip(marked.rgb.as_chunks::<3>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert!(changed > 0);
    }

    #[test]
    fn fly_collision_stops_before_solid_block() {
        let solid =
            |x: i32, y: i32, z: i32| Some((0..3).contains(&x) && y == 10 && (0..5).contains(&z));
        let mut pos = [-0.5, 10.5, 2.5];
        fly_move_axis_with(&mut pos, 0, 3.0, &solid);
        assert!(pos[0] < 0.0);
        assert!(pos[0] > -0.5);
    }

    #[test]
    fn walk_gravity_lands_and_stops() {
        let mut pos = [2.5, 12.0, 2.5];
        let mut vel_y = -5.0;
        let mut on_ground = false;
        walk_move_axis_with(&mut pos, &mut vel_y, &mut on_ground, 1, -5.0, &solid_ground);
        assert!(on_ground);
        assert_eq!(vel_y, 0.0);
        assert!((pos[1] - 10.0).abs() < 0.11);
    }

    #[test]
    fn walk_horizontal_movement_stops_at_wall() {
        let solid =
            |x: i32, y: i32, z: i32| Some(y < 10 || (x == 2 && (10..13).contains(&y) && z == 2));
        let mut pos = [1.5, 10.0, 2.5];
        let mut vel_y = 0.0;
        let mut on_ground = true;
        walk_move_axis_with(&mut pos, &mut vel_y, &mut on_ground, 0, 3.0, &solid);
        assert!(pos[0] < 2.0);
        assert!(pos[0] >= 1.0);
    }

    #[test]
    fn walk_moves_on_open_floor() {
        let mut pos = [0.5, 10.0, 0.5];
        let mut vel_y = 0.0;
        let mut on_ground = true;
        walk_move_axis_with(&mut pos, &mut vel_y, &mut on_ground, 0, 1.5, &solid_ground);
        assert!((pos[0] - 2.0).abs() < 0.01);
    }
}

#[cfg(test)]
mod structure_export_tests {
    use super::*;

    fn sample_rows() -> Vec<StructureRow> {
        vec![
            StructureRow {
                dimension: Dimension::Overworld,
                kind: StructureKind::Village,
                x: 128,
                y: None,
                z: -64,
                distance: 143.108,
                status: "valid",
            },
            StructureRow {
                dimension: Dimension::Overworld,
                kind: StructureKind::Stronghold,
                x: 0,
                y: None,
                z: 0,
                distance: 0.0,
                status: "valid",
            },
        ]
    }

    #[test]
    fn structure_csv_has_header_and_rows() {
        let csv = structure_rows_csv(&sample_rows());
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "kind,x,z,distance,status,dimension");
        assert!(lines[1].contains(",128,-64,143.1,valid,Overworld"));
        assert!(lines[2].contains(",0,0,0.0,valid,Overworld"));
    }

    #[test]
    fn structure_json_round_trips() {
        let json = structure_rows_json(&sample_rows());
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");
        let array = value.as_array().expect("array");
        assert_eq!(array.len(), 2);
        assert_eq!(array[0]["kind"], "Village");
        assert_eq!(array[0]["x"], 128);
        assert_eq!(array[0]["z"], -64);
        assert_eq!(array[1]["dimension"], "Overworld");
    }

    #[test]
    fn csv_escape_quotes_special_values() {
        assert_eq!(csv_escape("plain"), "plain");
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("a\"b"), "\"a\"\"b\"");
    }
}
