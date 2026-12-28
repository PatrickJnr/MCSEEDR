#![cfg_attr(not(test), windows_subsystem = "windows")]

mod air;
mod camera;
mod chart;
mod commands;
mod consent;
mod expedition;
mod export;
mod famous;
mod gallery;
mod helpers;
mod jobs;
mod links;
mod map;
mod places;
mod player;
mod pool;
mod prefs;
mod presence;
mod saved_seeds;
mod saves;
mod search;
mod settings;
mod shell;
mod sound;
mod stream;
mod studio;
mod telemetry;
#[cfg(test)]
mod tests;
mod theme;
mod tour;
#[cfg(windows)]
mod uninstall;
mod updates;
mod view;
mod viewport;
mod widgets;
mod world;

use air::Air;
use camera::{CameraMode, EDGE, FARTHEST, Keys, Pose, Rig, SPEED_RANGE, buried};
use chart::*;
use commands::{Palette, full_screen};
use consent::*;
use export::Exports;
use helpers::*;
use jobs::Job;
use links::{Links, link_btn, link_to};
use places::{Pin, Places};
use prefs::*;
use presence::Presence;
use saves::{Opened, SAVES_TAB, Saves, WORLDS_STAY};
use search::Search;
use settings::{DataPage, QUALITIES, light_controls, size_text};
use shell::*;
use telemetry::Telemetry;
use theme::*;
use updates::Updates;
use widgets::*;
use world::*;

use chunker_data::McVersion;
use eframe::egui;
use eframe::egui_wgpu;
use egui_phosphor::regular as icons;
use mcseedr_core::cache as cache_data;
use mcseedr_core::paths::default_user_dir;
use mcseedr_core::version::ALL_ASPECTS;
use mcseedr_core::{
    Aspect, CANDIDATE, CANDIDATE_NOTE, CapabilityLevel, ChunkPos, Dimension, Edition,
    STRUCTURE_START, Seed, StructureKind, VersionEntry, default_cache_dir, default_version, find,
    for_edition, jar_version_ids, manifest_id, snapshot_release,
};
use mcseedr_cubiomes::{
    CubiomesGenerator, GenFlags, SeedSearchEvent, SeedSearchHandle, SeedSearchRequest,
    SeedSearchRow, is_structure_supported, start_seed_search, structure_config, structure_pos,
    supported_structures,
};
use mcseedr_export::{
    ExportConfig, ExportProgress, ExportSummary, JarDownloadProgress, JarDownloadSummary,
    default_export_dir, default_jars_dir, download_all_java_jars, download_version_jars, export,
    list_snapshots, server_jar_ready, stored_jar_ready, structure_rows_for_saved_seed,
    structure_rows_json as batch_structure_rows_json,
};
use mcseedr_java::{
    BlockTextures, CHUNK_CACHE_REVISION, ChunkDiskCache, DEFAULT_CHUNK_CACHE_BYTES,
    EnvironmentColors, Java263Data, SnapshotReport, StructureCacheRequest, jar_fingerprint,
    structure_cache_key,
};
use mcseedr_renderer::{FrameGlobals, Photo, SETUP_THREAD, WaterQuality};
use mcseedr_saves::places::Kind as SpotKind;
use saved_seeds::{SavedSeed, SavedSeeds, default_saved_seeds_path, export_slug, write_whole};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use stream::{HoverHit, LOD_RANGE_MAX, StreamStatus, StreamView, Streamer, WorldSpec};
use viewport::{Lens, PhotoOrder, PhotoSlot, SharedStats, ViewportCallback, photo_size};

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

#[derive(Clone, Copy, PartialEq)]
enum Landing {
    Done,
    Surface,
    Here,
    Spawn,
}

struct McseedrApp {
    tour: Option<tour::Tour>,
    started: bool,
    prefs: UiSettings,
    kept: UiSettings,
    kept_at: Instant,
    shell: Shell,
    palette: Palette,
    links: Links,
    chart: Chart,
    search: Search,
    places: Places,
    exports: Exports,
    expedition: expedition::Expedition,
    sounds: sound::Sounds,
    data: DataPage,
    telemetry: Telemetry,
    presence: Presence,
    settings_written: mpsc::Receiver<()>,
    gallery: gallery::Gallery,
    player: player::Player,
    studio: studio::Studio,

    edition: Edition,
    version_key: String,
    seed_text: String,
    loaded_seed: String,
    dimension: Dimension,
    kinds: Vec<StructureKind>,
    kinds_for: &'static str,
    kinds_job: Job<(), (Vec<StructureKind>, Option<SnapshotReport>)>,
    snapshot: Option<SnapshotReport>,
    snapshot_job: Job<(), Vec<String>>,
    snapshot_family: String,
    saved_seeds: SavedSeeds,
    saves: Saves,
    renaming: Option<(usize, String)>,
    recent: Vec<SavedSeed>,

    streamer: Streamer,
    air: Option<Air>,
    stream_status: StreamStatus,
    world_active: bool,
    trouble: Trouble,
    pending_load: bool,
    landing: Landing,
    assets: Job<(), VersionAssets>,
    download: Job<String, ()>,
    updates: Updates,
    picker: Job<(), (Picked, Option<PathBuf>)>,
    textures: Option<Arc<BlockTextures>>,
    textures_version: String,
    environment: EnvironmentColors,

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
    day_counter: u32,
    hover: Option<HoverHit>,
    y_slider: i32,
    applied_cut: Option<i32>,

    gpu_stats: SharedStats,
    water_auto_samples: Vec<f32>,
    water_auto_skip: u32,
    last_frame: Option<Instant>,
    frame_times: VecDeque<f32>,
    fps: f32,
    frame_ms: f32,
}

impl McseedrApp {
    fn new(ctx: &egui::Context, prefs: UiSettings) -> Self {
        let wake = |ctx: &egui::Context| {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        let mut rig = Rig::new(prefs.fov);
        rig.set_mode(prefs.camera_mode, None);
        let (seed_text, version_key) = first_world();
        Self {
            tour: tour::Tour::from_env(),
            started: false,
            kept: prefs.clone(),
            presence: Presence::new(prefs.discord),
            prefs,
            settings_written: mpsc::channel().1,
            kept_at: Instant::now(),
            shell: Shell::default(),
            palette: Palette::default(),
            links: Links::default(),
            chart: Chart::new(ui_stream_threads(), wake(ctx)),
            search: Search::default(),
            places: Places::load(),
            exports: Exports::default(),
            expedition: expedition::Expedition::default(),
            sounds: sound::Sounds::default(),
            data: DataPage::default(),
            telemetry: Telemetry::default(),
            gallery: gallery::Gallery::default(),
            player: player::Player::default(),
            studio: studio::Studio::default(),
            edition: Edition::Java,
            version_key,
            seed_text,
            loaded_seed: String::new(),
            dimension: Dimension::Overworld,
            kinds: Vec::new(),
            kinds_for: "",
            kinds_job: Job::default(),
            snapshot: None,
            snapshot_job: Job::default(),
            snapshot_family: String::new(),
            saved_seeds: SavedSeeds::load(&default_saved_seeds_path()),
            saves: Saves::default(),
            renaming: None,
            recent: Vec::new(),
            streamer: Streamer::new(ui_stream_threads(), wake(ctx)),
            air: None,
            stream_status: StreamStatus::default(),
            world_active: false,
            trouble: Trouble::default(),
            pending_load: false,
            landing: Landing::Done,
            assets: Job::default(),
            download: Job::default(),
            updates: Updates::default(),
            picker: Job::default(),
            textures: None,
            textures_version: String::new(),
            environment: EnvironmentColors::default(),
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
            day_counter: 0,
            hover: None,
            y_slider: 80,
            applied_cut: None,
            gpu_stats: SharedStats::default(),
            water_auto_samples: Vec::new(),
            water_auto_skip: 0,
            last_frame: None,
            frame_times: VecDeque::with_capacity(61),
            fps: 0.0,
            frame_ms: 0.0,
        }
    }
}

impl eframe::App for McseedrApp {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(tour) = &mut self.tour {
            tour.feed(
                raw_input,
                self.expedition.unsettled(),
                self.expedition.just_found(),
            );
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.heed_other_windows();
        self.show_presence();
        self.poll_updates(ctx);
        self.poll_links(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.current_pass_index() == 0 {
            self.shell.open_shutter();
        }
        if !self.started {
            self.started = true;
            self.startup(&ctx);
        }
        self.poll(&ctx);
        self.frame_tick();
        self.tour_step(&ctx);
        if self.expedition.active() {
            self.expedition_keys(&ctx);
        } else {
            self.global_keys(&ctx);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(c_bg()))
            .show(ui, |ui| self.show_stage(ui, &ctx));
        if !self.shell.hidden() && !self.expedition.active() {
            self.show_shell(&ctx);
        }
        self.show_palette(&ctx);
        self.show_notices(&ctx);
        let clicked = |event: &egui::output::OutputEvent| {
            matches!(event, egui::output::OutputEvent::Clicked(_))
        };
        if ctx.output(|output| output.events.iter().any(clicked)) {
            self.sounds.cue(sound::Cue::Click, 0.35, 0.0);
        }
        let moving = self.prefs.continuous
            || !self.stream_status.settled()
            || !self.rig.settled()
            || self.landing != Landing::Done;
        if self.world_active && self.stage() == Stage::World && !self.in_studio() && moving {
            ctx.request_repaint();
        }
    }

    fn on_exit(&mut self) {
        self.end_expedition();
        self.keep_settings();
        self.keep_session();
        self.exports.finish_picture();
        self.presence.leave();
    }
}

fn window_size() -> Option<[f32; 2]> {
    let value = std::env::var("MCSEEDR_WINDOW_SIZE").ok()?;
    let (width, height) = value.split_once('x')?;
    let [width, height] = [width, height].map(|side| side.trim().parse::<f32>().ok());
    let (width, height) = (width?, height?);
    (width.is_finite() && height.is_finite())
        .then(|| [width.clamp(760.0, 4096.0), height.clamp(600.0, 2160.0)])
}

fn main() -> eframe::Result {
    let link = links::asked(std::env::args_os().skip(1));
    let mut updated = false;
    if std::env::args_os().all(|word| word.to_str().is_some()) {
        let start = velopack::VelopackApp::build()
            .set_auto_apply_on_startup(false)
            .on_restarted(|_| updated = true);
        #[cfg(windows)]
        let start = start
            .on_after_install_fast_callback(|_| links::on_install())
            .on_after_update_fast_callback(|_| uninstall::claim())
            .on_before_uninstall_fast_callback(|_| links::on_uninstall());
        let mut start = start;
        start.run();
    }
    let touring = std::env::var_os("MCSEEDR_TOUR").is_some();
    let door = match touring {
        true => None,
        false => match links::enter(&links::folder(), link.as_deref()) {
            Some(door) => door,
            None => return Ok(()),
        },
    };
    watch_for_crashes();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("MCSEEDR · World Explorer")
        .with_inner_size(window_size().unwrap_or([1440.0, 900.0]))
        .with_min_inner_size([760.0, 600.0]);
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }
    let prefs = UiSettings::load(&default_ui_settings_path());
    let mut wgpu_options = egui_wgpu::WgpuConfiguration::default();
    if touring {
        wgpu_options.surface.present_mode = wgpu::PresentMode::AutoNoVsync;
    }
    if let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut wgpu_options.wgpu_setup {
        let previous = setup.device_descriptor.clone();
        setup.device_descriptor = Arc::new(move |adapter| {
            let mut descriptor = previous(adapter);
            descriptor.required_features |= adapter.features() & mcseedr_renderer::GPU_FEATURES;
            descriptor.memory_hints = wgpu::MemoryHints::MemoryUsage;
            let limits = adapter.limits();
            let wanted = &mut descriptor.required_limits;
            wanted.max_buffer_size = limits.max_buffer_size.min(1 << 30);
            wanted.max_storage_buffers_per_shader_stage =
                limits.max_storage_buffers_per_shader_stage.min(8);
            descriptor
        });
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        ..Default::default()
    };
    let ended = eframe::run_native(
        "MCSEEDR",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            apply_theme(&cc.egui_ctx, prefs.theme);
            if let Some(render_state) = &cc.wgpu_render_state {
                viewport::install_renderer(render_state);
            }
            let mut app = McseedrApp::new(&cc.egui_ctx, prefs);
            if updated {
                app.welcome_new_version();
            }
            if !touring {
                app.links = Links::listen(&cc.egui_ctx, links::folder(), link, door);
            }
            Ok(Box::new(app))
        }),
    );
    if let Err(error) = &ended {
        report_failed_start(error);
    }
    ended
}
