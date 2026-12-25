use super::*;

impl McseedrApp {
    pub(super) fn jar_path_for(version_id: &str) -> PathBuf {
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

    pub(super) fn jar_path(&self) -> PathBuf {
        Self::jar_path_for(&self.version_key)
    }

    pub(super) fn current_entry(&self) -> Option<&'static VersionEntry> {
        find(self.edition, &self.version_key)
    }

    pub(super) fn is_terrain_version(&self) -> bool {
        self.edition == Edition::Java
            && self
                .current_entry()
                .is_some_and(|entry| entry.backend == "chunker-worldgen")
    }

    pub(super) fn poll_structure_inventory(&mut self) -> bool {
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

    pub(super) fn available_structures(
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

    pub(super) fn textures_loading(&self) -> bool {
        self.textures_rx.is_some()
    }

    pub(super) fn load_progress_fraction(&self) -> f32 {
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

    pub(super) fn textures_ready(&self) -> bool {
        self.textures_tried
            && !self.textures_failed
            && self.textures_rx.is_none()
            && self.textures_version.as_deref() == Some(self.version_key.as_str())
    }

    pub(super) fn client_jar_path_for(version_id: &str) -> Option<PathBuf> {
        client_jar_ready(version_id)
    }

    pub(super) fn begin_texture_load(&mut self, ctx: &egui::Context) {
        if self.textures_rx.is_some() {
            return;
        }
        let live_edition = self.edition;
        let version_id = self.version_key.clone();
        let client_jar = if live_edition == Edition::Java {
            Self::client_jar_path_for(&version_id)
        } else {
            None
        };
        let retry = self.textures_failed
            && self.textures_version.as_deref() == Some(version_id.as_str())
            && (live_edition != Edition::Java || client_jar.is_some());
        if self.textures_tried
            && self.textures_version.as_deref() == Some(version_id.as_str())
            && !retry
        {
            return;
        }
        self.textures_tried = true;
        self.textures_failed = false;
        self.textures_version = Some(version_id.clone());
        let (tx, rx) = mpsc::channel();
        self.textures_rx = Some(rx);
        let _ = thread::Builder::new()
            .name("mcseedr-textures".to_string())
            .spawn(move || {
                let loaded = client_jar
                    .as_deref()
                    .and_then(BlockTextures::load_from_client_jar)
                    .or_else(BlockTextures::load);
                if let Some(textures) = loaded.as_ref() {
                    cache_data::store_atlas_cache(&version_id, &textures.atlas);
                }
                let _ = tx.send(loaded);
            });
        ctx.request_repaint();
    }

    pub(super) fn load_environment_colors(&mut self) {
        let version = self.version_key.clone();
        let server = server_jar_ready(&version);
        let mut colors = server
            .as_deref()
            .and_then(EnvironmentColors::load_server_jar)
            .unwrap_or_default();
        if let Some(mc_version) = McVersion::parse(&version) {
            colors.load_generated_worldgen(mc_version);
        }
        let mut timeline = false;
        if let Some(client) = Self::client_jar_path_for(&version) {
            timeline = colors.load_timeline_from_client_jar(&client);
        }
        let base = if server.is_some() || !colors.source.starts_with("built-in") {
            colors.source.clone()
        } else {
            format!("built-in defaults ({version} server jar not cached)")
        };
        self.environment_source = if timeline {
            format!("{base} + day.json timeline")
        } else {
            format!("{base} (day.json timeline missing)")
        };
        self.environment = colors;
    }

    pub(super) fn apply_textures(&mut self, textures: Option<Arc<BlockTextures>>) {
        match textures {
            Some(textures) => {
                let previous = self.atlas.as_ref().map(|atlas| atlas.id);
                let next = Arc::new(textures.atlas.clone());
                let changed = previous != Some(next.id);
                self.atlas = Some(next);
                self.texture_source = Some(textures.source.clone());
                self.textures = Some(textures);
                self.textures_failed = false;
                if changed {
                    self.streamer.invalidate_meshes();
                }
                self.load_environment_colors();
            }
            None => {
                self.textures_failed = true;
                if self.atlas.is_some() {
                    self.atlas = None;
                    self.textures = None;
                    self.texture_source = None;
                    self.streamer.invalidate_meshes();
                }
            }
        }
        self.apply_default_player_skin();
    }

    pub(super) fn request_view_screenshot(&mut self, ctx: &egui::Context) {
        let gallery_open = self.panel == PanelKind::Gallery && self.panel_open;
        let map_open = self.panel == PanelKind::Biomes && self.panel_open;
        let player_open = self.panel == PanelKind::Player && self.panel_open;
        if self.screenshot_busy
            || (!self.world_active && !gallery_open && !map_open && !player_open)
        {
            return;
        }
        self.screenshot_busy = true;
        self.screenshot_message = Some("Saving screenshot...".to_string());
        let dir = if self.autoplay.is_some() {
            std::env::temp_dir().join("mcseedr-autoplay-screens")
        } else {
            default_export_dir().join("screenshots")
        };
        let seed = self.seed_text.trim().to_string();
        let version = self.version_key.clone();
        let repaint = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.screenshot_rx = Some(rx);
        ctx.request_screenshot(move |image| {
            let message = match save_color_image_png(&image, &dir, &seed, &version) {
                Ok(path) => {
                    if let Ok(out) = std::env::var("MCSEEDR_SHOT_OUTPUT") {
                        match std::fs::copy(&path, &out) {
                            Ok(_) => {
                                eprintln!("SHOT SAVED {out}");
                                std::process::exit(0);
                            }
                            Err(err) => {
                                eprintln!("SHOT FAILED copy {out}: {err}");
                                std::process::exit(3);
                            }
                        }
                    }
                    format!("Screenshot saved: {}", path.display())
                }
                Err(err) => {
                    if std::env::var_os("MCSEEDR_SHOT_OUTPUT").is_some() {
                        eprintln!("SHOT FAILED save: {err}");
                        std::process::exit(3);
                    }
                    format!("Screenshot failed: {err}")
                }
            };
            let _ = tx.send(message);
            repaint.request_repaint();
        });
        ctx.request_repaint();
    }

    pub(super) fn start_update_check(&mut self, silent: bool, ctx: &egui::Context) {
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        self.update_silent = silent;
        if !silent {
            self.update_result = Some("Checking GitHub for updates...".to_string());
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

    pub(super) fn cache_trace_tick(&mut self, ctx: &egui::Context) {
        if !self.world_active || !self.streamer.trace_enabled() {
            return;
        }
        let gpu = self
            .gpu_stats
            .lock()
            .map(|stats| stats.clone())
            .unwrap_or_default();
        let uploaded_delta = gpu.uploaded_total.saturating_sub(self.trace_upload_base);
        if !self.trace_draw_logged
            && self.stream_status.near_loaded > 0
            && uploaded_delta > 0
            && gpu.gpu_chunks > 0
        {
            eprintln!(
                "CACHE TRACE first_draw_ms={:.1} uploaded={} gpu_chunks={}",
                self.streamer.load_elapsed_ms(),
                uploaded_delta,
                gpu.gpu_chunks
            );
            self.trace_draw_logged = true;
        }
        let settled = self.stream_status.near_total > 0
            && self.stream_status.near_loaded >= self.stream_status.near_total
            && self.stream_status.lod_loaded >= self.stream_status.lod_total
            && !self.stream_status.busy;
        if settled && !self.trace_full_logged && uploaded_delta > 0 && gpu.queued_uploads == 0 {
            self.trace_full_logged = true;
            eprintln!(
                "CACHE TRACE full_render_ms={:.1} upload_ms_total={:.1} upload_ms_last={:.1} uploaded={} gpu_chunks={}",
                self.streamer.load_elapsed_ms(),
                gpu.upload_ms_total,
                gpu.upload_ms_last,
                uploaded_delta,
                gpu.gpu_chunks
            );
            if self.bench_reloaded
                && std::env::var_os("MCSEEDR_CACHE_WARM_SHOT").is_some()
                && self.screenshot_rx.is_none()
                && !self.screenshot_busy
            {
                self.request_view_screenshot(ctx);
            }
            if std::env::var_os("MCSEEDR_CACHE_RELOAD").is_some() && !self.bench_reloaded {
                self.bench_reloaded = true;
                self.start_load(ctx, false);
                self.camera_mode = CameraMode::Fly;
                self.fly_no_clip = true;
                self.fly_pos = [-1272.5, 150.0, -1784.5];
                self.fly_yaw = 35.0;
                self.fly_pitch = -12.0;
                self.pending_auto_y = false;
                self.trace_draw_logged = false;
                self.trace_full_logged = false;
            }
        }
    }

    pub(super) fn startup(&mut self, ctx: &egui::Context) {
        apply_theme(ctx, self.theme);
        if let Ok(version) = std::env::var("MCSEEDR_VERSION")
            && find(self.edition, &version).is_some()
        {
            self.version_key = version;
        }
        let panel_env = std::env::var("MCSEEDR_UI_PANEL")
            .unwrap_or_default()
            .to_ascii_lowercase();
        if std::env::var_os("MCSEEDR_SEED_SEARCH").is_some() {
            self.panel = PanelKind::Find;
            self.panel_open = true;
            self.execute_seed_search();
        } else if panel_env == "structures" {
            self.execute_structure_search(false);
        } else if panel_env == "find" {
            self.execute_structure_search(true);
        }
        if self.chunk_cache_checked.is_none() {
            let cache = ChunkDiskCache::new(&default_cache_dir(), DEFAULT_CHUNK_CACHE_BYTES);
            let _ = cache.prune_stale();
            let _ = cache.trim();
            self.chunk_cache_stats = cache.stats();
            self.chunk_cache_checked = Some(Instant::now());
        }
        if self.update_on_launch {
            self.start_update_check(true, ctx);
        }
        if std::env::var_os("MCSEEDR_CACHE_BENCH").is_some() || self.tour.is_some() {
        } else if self.is_terrain_version() && jar_file_ready(&self.jar_path()) {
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
        if std::env::var_os("MCSEEDR_START_WATER").is_some() && self.world_active {
            self.camera_mode = CameraMode::Orbit;
            self.orbit_target = [2068.0, 63.5, -2037.0];
            self.orbit_goal_target = [2068.0, 63.5, -2037.0];
            self.orbit_yaw = 35.0;
            self.orbit_goal_yaw = 35.0;
            self.orbit_pitch = 18.0;
            self.orbit_goal_pitch = 18.0;
            self.orbit_distance = 22.0;
            self.orbit_goal_distance = 22.0;
            self.time_of_day = 0.25;
            self.time_cycle = false;
            self.weather = false;
            self.pending_auto_y = false;
        }
        self.refresh_map_key(ctx);
    }

    pub(super) fn saved_position(&self) -> [f64; 3] {
        if self.iso_enabled {
            return self.iso_target;
        }
        match self.camera_mode {
            CameraMode::Orbit => self.orbit_goal_target,
            CameraMode::Fly => self.fly_pos,
            CameraMode::Walk => self.walk_pos,
        }
    }

    pub(super) fn start_saved_batch_export(&mut self, ctx: &egui::Context) {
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

    pub(super) fn current_ui_settings(&self) -> UiSettings {
        UiSettings {
            theme: self.theme,
            view_distance: self.view_distance,
            lod_enabled: self.lod_enabled,
            lod_range: self.lod_range,
            fog_enabled: self.fog_enabled,
            animations: self.animations,
            chunk_animation: self.chunk_animation,
            lighting_full: self.lighting_mode == LightingMode::Full15,
            time_of_day: self.time_of_day,
            time_cycle: self.time_cycle,
            weather: self.weather,
            continuous: self.continuous,
            show_fps: self.show_fps,
            show_player_marker: self.show_player_marker,
            fov: self.fov,
            iso_enabled: self.iso_enabled,
            visual_effects: self.visual_effects,
            visual_effects_bloom: self.visual_effects_bloom,
            shadows: self.shadows,
            ambient_occlusion: self.ambient_occlusion,
            reflections: self.reflections,
            water_preset: self.water_preset.clone(),
            water_resolved: self.water_resolved.label().to_string(),
            water_reflection_steps: self.water_reflection_steps,
            water_reflection_rays: self.water_reflection_rays,
            water_refraction_taps: self.water_refraction_taps,
            water_wave_layers: self.water_wave_layers,
            water_wave_intensity: self.water_wave_intensity,
            water_surface_detail: self.water_surface_detail,
            water_foam: self.water_foam,
            water_underwater: self.water_underwater,
            water_distance: self.water_distance,
            water_roughness: self.water_roughness,
            raymarch: self.raymarch,
            ray_query: self.ray_query,
            player_slim: self.player_slim,
            player_turntable: self.player_turntable,
            player_idle: self.player_idle,
            player_walk: self.player_walk,
            player_cape_visible: self.player_cape_visible,
            player_username: self.player_username.clone(),
            player_skin_path: self.player_skin_path.clone(),
            player_yaw: self.player_yaw,
            player_pitch: self.player_pitch,
            player_distance: self.player_distance,
            player_target: self.player_target,
            player_yaw_angle: self.player_yaw_angle,
        }
    }

    pub(super) fn save_ui_settings(&mut self) {
        let mut settings = self.current_ui_settings();
        settings.sanitize();
        self.settings_message = match settings.save(&default_ui_settings_path()) {
            Ok(()) => format!("Settings saved to {}", default_ui_settings_path().display()),
            Err(err) => err,
        };
    }

    pub(super) fn select_theme(&mut self, theme: Theme, ctx: &egui::Context) {
        if self.theme != theme {
            self.theme = theme;
            apply_theme(ctx, theme);
            self.save_ui_settings();
        }
    }

    pub(super) fn persist_saved_seeds(&mut self) {
        self.saved_seeds_message = match self.saved_seeds.save() {
            Ok(()) => format!("Saved seeds file: {}", self.saved_seeds.path.display()),
            Err(err) => format!("Could not write saved seeds file: {err}"),
        };
    }

    pub(super) fn save_current_seed(&mut self) {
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

    pub(super) fn load_saved_seed(&mut self, index: usize, ctx: &egui::Context) {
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

    pub(super) fn start_load(&mut self, ctx: &egui::Context, allow_download: bool) {
        self.clear_autoplay_world();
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
                self.trace_draw_logged = false;
                self.trace_full_logged = false;
                self.trace_upload_base = self
                    .gpu_stats
                    .lock()
                    .map(|stats| stats.uploaded_total)
                    .unwrap_or(0);
                self.streamer.begin(
                    seed,
                    self.dimension,
                    self.version_key.clone(),
                    cache,
                    self.jar_path(),
                    self.textures.clone(),
                );
                self.world_active = true;
                self.water_auto_skip = 0;
                self.water_auto_samples.clear();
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

    pub(super) fn apply_world_change(&mut self, ctx: &egui::Context, reset_camera: bool) {
        self.clear_autoplay_world();
        self.load_environment_colors();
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
                    self.trace_draw_logged = false;
                    self.trace_full_logged = false;
                    self.trace_upload_base = self
                        .gpu_stats
                        .lock()
                        .map(|stats| stats.uploaded_total)
                        .unwrap_or(0);
                    self.streamer.begin(
                        seed,
                        self.dimension,
                        self.version_key.clone(),
                        cache,
                        self.jar_path(),
                        self.textures.clone(),
                    );
                    self.world_active = true;
                    self.water_auto_skip = 0;
                    self.water_auto_samples.clear();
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

    pub(super) fn finish_pending_texture_load(&mut self, ctx: &egui::Context) {
        if self.pending_start_load {
            self.pending_start_load = false;
            self.pending_apply_world = None;
            self.start_load(ctx, false);
        } else if let Some(reset) = self.pending_apply_world.take() {
            self.apply_world_change(ctx, reset);
        }
        ctx.request_repaint();
    }

    pub(super) fn poll_background(&mut self, ctx: &egui::Context) {
        if let Some(rx) = self.screenshot_rx.take() {
            match rx.try_recv() {
                Ok(message) => {
                    self.screenshot_busy = false;
                    if self.streamer.trace_enabled() {
                        eprintln!("CACHE TRACE screenshot={message}");
                    }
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
                            let text =
                                update_result_text(env!("CARGO_PKG_VERSION"), &Ok(info.clone()));
                            self.update_available = info.newer;
                            self.update_url = info.url;
                            self.update_result = Some(text);
                        }
                        Err(message) => {
                            if !self.update_silent {
                                self.update_result = Some(update_result_text(
                                    env!("CARGO_PKG_VERSION"),
                                    &Err(message),
                                ));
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
        if self.seed_search_handle.is_some() {
            let mut events = Vec::new();
            let mut disconnected = false;
            if let Some(handle) = &self.seed_search_handle {
                loop {
                    match handle.receiver().try_recv() {
                        Ok(event) => events.push(event),
                        Err(crossbeam_channel::TryRecvError::Empty) => break,
                        Err(crossbeam_channel::TryRecvError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
            }
            let mut finished = false;
            for event in events {
                match event {
                    SeedSearchEvent::Progress { completed, total } => {
                        self.seed_search_progress = (completed, total);
                    }
                    SeedSearchEvent::Match(row) => {
                        if self.seed_search_rows.len() < 500 {
                            self.seed_search_rows.push(row);
                        }
                    }
                    SeedSearchEvent::Failed(message) => {
                        self.seed_search_error = Some(message);
                    }
                    SeedSearchEvent::Finished(summary) => {
                        finished = true;
                        self.seed_search_running = false;
                        self.seed_search_progress = (
                            summary.searched,
                            self.seed_search_progress.1.max(summary.searched),
                        );
                        self.seed_search_note = format!(
                            "{} {} from {} seeds in {:.0} ms on {} threads{}{}",
                            summary.matches,
                            if summary.matches == 1 {
                                "match"
                            } else {
                                "matches"
                            },
                            summary.searched,
                            summary.elapsed_ms,
                            ui_seed_search_threads(),
                            if summary.cancelled {
                                " · cancelled"
                            } else {
                                ""
                            },
                            if summary.matches > 500 {
                                " · showing first 500"
                            } else {
                                ""
                            }
                        );
                    }
                }
            }
            if finished || disconnected {
                self.seed_search_handle = None;
                self.seed_search_running = false;
            }
            ctx.request_repaint();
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
        if let Some(rx) = &self.hunt_rx {
            match rx.try_recv() {
                Ok(done) => {
                    self.hunt_rx = None;
                    self.hunt_running = false;
                    match done.result {
                        Ok(rows) => {
                            let count = rows.len();
                            self.hunt_note = format!(
                                "{} {} for {} in {:.0} ms · {} · radius {:.0}",
                                count,
                                if count == 1 { "result" } else { "results" },
                                done.kind.label(),
                                done.elapsed_ms,
                                done.version.label,
                                done.radius
                            );
                            self.hunt_error = None;
                            self.hunt_history.insert(
                                0,
                                HuntResult {
                                    id: done.id,
                                    seed: done.seed,
                                    version_id: done.version.id,
                                    version_label: done.version.label,
                                    kind: done.kind,
                                    radius: done.radius,
                                    rows,
                                    elapsed_ms: done.elapsed_ms,
                                },
                            );
                            self.hunt_history.truncate(8);
                        }
                        Err(message) => {
                            self.hunt_error = Some(message);
                            self.hunt_note.clear();
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.hunt_rx = None;
                    self.hunt_running = false;
                    self.hunt_error = Some("Seed hunt worker stopped unexpectedly".to_string());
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

    pub(super) fn apply_map_payload(&mut self, payload: MapPayload, ctx: &egui::Context) {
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
        self.map.markers = payload.markers;
    }

    pub(super) fn desired_map_key(&self) -> MapKey {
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
            contours: self.map_contours,
            markers: self.map_markers,
        }
    }

    pub(super) fn refresh_map_key(&mut self, ctx: &egui::Context) {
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
        let contours = key.contours;
        let markers = key.markers;
        let _ = thread::spawn(move || {
            let result = compute_cubiomes_map(
                version, seed, dimension, center, relief, slime, contours, markers,
            );
            let _ = tx.send((key, result));
        });
    }

    pub(super) fn build_java_surface_map(&mut self, ctx: &egui::Context) {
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
                        let biome = chunk.biome_at(lx, sample_y, lz);
                        let biome_name = biome
                            .map(|biome| strip_ns(&biome.name).to_string())
                            .unwrap_or_else(|| "unknown".to_string());
                        let wx = chunk.position.block_x() as i32 + lx;
                        let wz = chunk.position.block_z() as i32 + lz;
                        let mut color = if dimension == Dimension::Overworld {
                            let mut sum = [0u32; 3];
                            let mut total = 0u32;
                            for dz in -2..=2i32 {
                                for dx in -2..=2i32 {
                                    let nwx = wx + dx;
                                    let nwz = wz + dz;
                                    let ncx = nwx.div_euclid(16) as i64;
                                    let ncz = nwz.div_euclid(16) as i64;
                                    let Some(nchunk) = chunks.get(&(ncx, ncz)) else {
                                        continue;
                                    };
                                    let nlx = nwx.rem_euclid(16);
                                    let nlz = nwz.rem_euclid(16);
                                    let Some(nbiome) = nchunk.biome_at(nlx, sample_y, nlz) else {
                                        continue;
                                    };
                                    let ncolor = biome_map_color(
                                        nbiome,
                                        &self.environment,
                                        dimension,
                                        strip_ns(&nbiome.name),
                                        nwx,
                                        nwz,
                                    );
                                    sum[0] += ncolor[0] as u32;
                                    sum[1] += ncolor[1] as u32;
                                    sum[2] += ncolor[2] as u32;
                                    total += 1;
                                }
                            }
                            match (
                                sum[0].checked_div(total),
                                sum[1].checked_div(total),
                                sum[2].checked_div(total),
                            ) {
                                (Some(r), Some(g), Some(b)) => [r as u8, g as u8, b as u8],
                                _ => [128, 128, 128],
                            }
                        } else {
                            biome
                                .map(|biome| {
                                    biome_map_color(
                                        biome,
                                        &self.environment,
                                        dimension,
                                        &biome_name,
                                        wx,
                                        wz,
                                    )
                                })
                                .unwrap_or([128, 128, 128])
                        };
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
            markers: Vec::new(),
        };
        self.apply_map_payload(payload, ctx);
    }

    pub(super) fn frame_tick(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let dt = self
            .last_frame
            .map(|last| now.duration_since(last).as_secs_f32())
            .unwrap_or(0.016)
            .clamp(0.0005, 0.25);
        self.last_frame = Some(now);
        self.frame_ms = dt * 1000.0;
        let auto_probe = std::env::var_os("MCSEEDR_AUTO_PROBE").is_some();
        if self.water_preset == "auto"
            && self.world_active
            && (self.autoplay.is_none() || auto_probe)
        {
            if auto_probe && !self.bench_reloaded {
                self.bench_reloaded = true;
                eprintln!(
                    "WATER AUTO start preset={} resolved={}",
                    self.water_preset,
                    self.water_resolved.label()
                );
            }
            let settled = self.stream_status.near_total > 0
                && self.stream_status.near_loaded >= self.stream_status.near_total
                && self.stream_status.lod_loaded >= self.stream_status.lod_total
                && !self.stream_status.busy;
            if self.water_auto_skip < mcseedr_renderer::AUTO_WARMUP_FRAMES {
                self.water_auto_skip += 1;
                if auto_probe && self.water_auto_skip == mcseedr_renderer::AUTO_WARMUP_FRAMES {
                    eprintln!(
                        "WATER AUTO warmup_done frames={} resolved={}",
                        self.water_auto_skip,
                        self.water_resolved.label()
                    );
                }
            } else if settled {
                self.water_auto_samples.push_back(self.frame_ms);
            } else {
                self.water_auto_samples.clear();
            }
            if self.water_auto_samples.len() >= 180 {
                let mut samples: Vec<f32> = self.water_auto_samples.drain(..).collect();
                samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let p95 = samples[((samples.len() as f32 * 0.95) as usize).min(samples.len() - 1)];
                let chosen = mcseedr_renderer::auto_preset_for_p95(p95, self.water_resolved);
                if auto_probe {
                    eprintln!(
                        "WATER AUTO p95_ms={:.2} before={} chosen={}",
                        p95,
                        self.water_resolved.label(),
                        chosen.label()
                    );
                }
                if chosen != self.water_resolved || auto_probe {
                    self.water_resolved = chosen;
                    self.save_ui_settings();
                    if auto_probe {
                        eprintln!("WATER AUTO saved resolved={}", self.water_resolved.label());
                    }
                }
            }
        }
        if self.time_cycle && self.animations && self.autoplay.is_none() {
            let previous = self.time_of_day;
            self.time_of_day = (self.time_of_day + dt / 1200.0).rem_euclid(1.0);
            if self.time_of_day < previous {
                self.day_counter = self.day_counter.wrapping_add(1);
            }
        }
        if let Some(autoplay) = &mut self.autoplay {
            if autoplay.stage == 171 {
                let loaded = self.stream_status.near_total > 0
                    && self.stream_status.near_loaded >= self.stream_status.near_total
                    && self.stream_status.lod_loaded >= self.stream_status.lod_total;
                if loaded {
                    autoplay.lod_bench_loaded += dt;
                    if autoplay.lod_bench_loaded > 2.0 {
                        autoplay.frames.push(dt);
                    }
                } else {
                    autoplay.lod_bench_loaded = 0.0;
                    autoplay.frames.clear();
                }
            } else {
                let warming = autoplay.stage == 86 && autoplay.start.elapsed().as_secs_f32() < 7.0;
                if !warming {
                    autoplay.frames.push(dt);
                }
            }
        }
        if self
            .autoplay
            .as_ref()
            .is_some_and(|autoplay| autoplay.stage == 171 && autoplay.frames.len() >= 480)
        {
            self.autoplay_report(171);
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.stage = AUTOPLAY_STAGES.len() + 1;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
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
                self.lod_range,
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
                        if self.iso_enabled {
                            self.iso_target[1] = target_y;
                            self.iso_goal_target[1] = target_y;
                        }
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
}

pub(super) struct SavedExportSummary {
    exported: usize,
    skipped: usize,
    failed: usize,
    structure_lists: usize,
    manifest: String,
}

pub(super) enum SavedExportEvent {
    Progress { done: usize, total: usize },
    Done(Result<SavedExportSummary, String>),
}

pub(super) fn batch_export_saved(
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
            time: 0.0,
            animate: false,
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
