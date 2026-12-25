use super::*;

const GPU_SAMPLES: usize = 180;

pub(super) struct VersionAssets {
    textures: Option<Arc<BlockTextures>>,
    environment: EnvironmentColors,
}

pub(super) enum DownloadMessage {
    Progress(String),
    Done(Result<(), String>),
}

impl McseedrApp {
    pub(super) fn jar_path(&self) -> PathBuf {
        let candidates = server_jar_candidates(&self.version_key);
        let found = candidates.iter().find(|path| path.exists());
        found.unwrap_or(&candidates[0]).clone()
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

    pub(super) fn assets_loading(&self) -> bool {
        self.assets_rx.is_some()
    }

    pub(super) fn assets_ready(&self) -> bool {
        self.assets_rx.is_none() && self.textures_version.as_ref() == Some(&self.version_key)
    }

    pub(super) fn begin_asset_load(&mut self, ctx: &egui::Context) {
        if self.assets_loading() || self.assets_ready() {
            return;
        }
        let version = self.version_key.clone();
        self.textures_version = Some(version.clone());
        self.textures_failed = false;
        let (tx, rx) = mpsc::channel();
        self.assets_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let server = server_jar_ready(&version);
            let client = client_jar_ready(&version);
            let textures = client
                .as_deref()
                .and_then(BlockTextures::load_from_client_jar)
                .or_else(BlockTextures::load);
            let environment = McVersion::parse(&version)
                .map(|version| {
                    EnvironmentColors::open(version, server.as_deref(), client.as_deref())
                })
                .unwrap_or_default();
            let _ = tx.send(VersionAssets {
                textures,
                environment,
            });
            repaint.request_repaint();
        });
    }

    fn poll_assets(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.assets_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(assets) => {
                self.textures_failed = assets.textures.is_none();
                self.textures = assets.textures;
                self.environment = assets.environment;
                self.apply_default_player_skin();
            }
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => self.textures_failed = true,
        }
        self.assets_rx = None;
        if std::mem::take(&mut self.pending_load) {
            self.load_world(ctx, false);
        }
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

    pub(super) fn startup(&mut self, ctx: &egui::Context) {
        thread::spawn(|| {
            let cache = ChunkDiskCache::new(&default_cache_dir(), DEFAULT_CHUNK_CACHE_BYTES);
            let _ = cache.prune_stale();
            let _ = cache.trim();
        });
        if self.tour.is_some() {
            return;
        }
        if self.update_on_launch {
            self.start_update_check(true, ctx);
        }
        let mode = self.rig.mode();
        self.start_load(ctx, false);
        self.rig.set_mode(mode, None);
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
            smooth_lighting: self.smooth_lighting,
            time_of_day: self.time_of_day,
            time_cycle: self.time_cycle,
            weather: self.weather,
            continuous: self.continuous,
            show_fps: self.show_fps,
            show_player_marker: self.show_player_marker,
            fov: self.rig.fov,
            camera_mode: self.rig.mode(),
            visual_effects: self.visual_effects,
            visual_effects_bloom: self.visual_effects_bloom,
            shadows: self.shadows,
            ambient_occlusion: self.ambient_occlusion,
            light_shafts: self.light_shafts,
            reflections: self.reflections,
            water_preset: self.water_preset.clone(),
            water_resolved: self.water_resolved.label().to_string(),
            water_reflections: self.water_reflections,
            water_wave_intensity: self.water_wave_intensity,
            water_surface_detail: self.water_surface_detail,
            water_foam: self.water_foam,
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
            ..UiSettings::default()
        }
    }

    pub(super) fn save_ui_settings(&mut self) {
        if self.tour.is_some() {
            return;
        }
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
            position: Some(self.rig.goal().at),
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
        self.start_load(ctx, true);
        if let Some(position) = entry.position {
            self.rig.place(CameraMode::Orbit, Rig::home(position));
            self.pending_auto_y = false;
        }
        self.copy_message = format!("Loaded saved seed {}", entry.name);
    }

    pub(super) fn start_load(&mut self, ctx: &egui::Context, allow_download: bool) {
        let seed = self.seed_text.trim().to_string();
        if !seed.is_empty() {
            self.recent_seeds.retain(|existing| existing != &seed);
            self.recent_seeds.insert(0, seed);
            self.recent_seeds.truncate(12);
        }
        self.reset_camera_home();
        self.load_world(ctx, allow_download);
    }

    pub(super) fn apply_world_change(&mut self, ctx: &egui::Context, reset_camera: bool) {
        if reset_camera {
            self.reset_camera_home();
        }
        self.load_world(ctx, false);
    }

    fn close_world(&mut self, ctx: &egui::Context) {
        self.streamer.stop();
        self.world_active = false;
        self.stream_status = StreamStatus::default();
        self.refresh_map_key(ctx);
    }

    fn load_world(&mut self, ctx: &egui::Context, allow_download: bool) {
        self.load_error = None;
        self.download_message = None;
        self.cancel_search();
        self.struct_results.clear();
        self.find_results.clear();
        self.struct_note.clear();
        self.find_note.clear();
        self.hover = None;
        self.biomes.clear();
        ctx.request_repaint();
        let seed = match Seed::parse(self.edition, self.seed_text.trim()) {
            Ok(seed) => seed,
            Err(err) => {
                self.load_error = Some(err.to_string());
                return;
            }
        };
        if !self.is_terrain_version() {
            self.close_world(ctx);
            return;
        }
        let server = server_jar_ready(&self.version_key);
        if allow_download && (server.is_none() || client_jar_ready(&self.version_key).is_none()) {
            self.close_world(ctx);
            self.download_jars(ctx);
            return;
        }
        let Some(jar_path) = server else {
            self.close_world(ctx);
            self.load_error = Some(missing_jar_message(&self.version_key, &self.jar_path()));
            return;
        };
        if !self.assets_ready() {
            self.close_world(ctx);
            self.begin_asset_load(ctx);
            self.pending_load = true;
            return;
        }
        self.streamer.begin(WorldSpec {
            seed,
            dimension: self.dimension,
            version_id: self.version_key.clone(),
            cache_dir: default_cache_dir(),
            jar_path,
            textures: self.textures.clone(),
        });
        self.world_active = true;
        self.water_auto_skip = 0;
        self.water_auto_samples.clear();
        self.refresh_map_key(ctx);
    }

    fn download_jars(&mut self, ctx: &egui::Context) {
        if self.download_rx.is_some() {
            return;
        }
        let version = self.version_key.clone();
        self.downloading = true;
        self.download_message = Some(format!("Downloading official Java {version} jars..."));
        let (tx, rx) = mpsc::channel();
        self.download_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = download_version_jars(
                &version,
                server_jar_ready(&version),
                client_jar_ready(&version),
                |progress| {
                    let _ = tx.send(DownloadMessage::Progress(progress.message));
                    repaint.request_repaint();
                },
            );
            let result = result.map_err(|err| format!("{err:#}"));
            let _ = tx.send(DownloadMessage::Done(result));
            repaint.request_repaint();
        });
    }

    fn poll_download(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.download_rx.take() else {
            return;
        };
        let result = loop {
            match rx.try_recv() {
                Ok(DownloadMessage::Progress(message)) => self.download_message = Some(message),
                Ok(DownloadMessage::Done(result)) => break result,
                Err(mpsc::TryRecvError::Empty) => {
                    self.download_rx = Some(rx);
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    break Err("the download stopped unexpectedly".to_string());
                }
            }
        };
        self.downloading = false;
        self.textures_version = None;
        self.load_world(ctx, false);
        if let Err(message) = result {
            self.load_error = Some(format!(
                "Could not download the official {} jars from Mojang. Check your internet connection and press Load again. Details: {message}",
                self.version_key
            ));
        }
    }

    pub(super) fn poll_background(&mut self, ctx: &egui::Context) {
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
        self.poll_assets(ctx);
        self.poll_download(ctx);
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
                                if self.is_terrain_version() && !self.world_active {
                                    self.start_load(ctx, false);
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
        if let Some(rx) = &self.spawn_rx {
            match rx.try_recv() {
                Ok(result) => {
                    self.spawn_rx = None;
                    match result {
                        Ok((x, y, z)) => {
                            self.spawn_error = None;
                            let entry = GotoHistoryEntry {
                                dimension: Dimension::Overworld,
                                x: f64::from(x) + 0.5,
                                y: f64::from(y),
                                z: f64::from(z) + 0.5,
                            };
                            self.jump_to_history(entry, ctx);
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
            terrain_version: match (self.is_terrain_version(), self.stream_status.settled()) {
                (false, _) => 0,
                (true, true) => u64::MAX,
                (true, false) => self.stream_status.near_loaded as u64 / 32,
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
        let seed = Seed::parse(self.edition, self.seed_text.trim());
        let (true, Ok(seed)) = (self.world_active, seed) else {
            self.map.legend.clear();
            self.map.texture = None;
            self.map.error = Some(format!(
                "Load Java {} terrain to build the biome map.",
                self.version_key
            ));
            return;
        };
        let dimension = self.dimension;
        let radius = self.view_distance.clamp(1, 8);
        let side = (radius * 2 + 1) as usize;
        let center = self.focus_chunk();
        let min_cx = center.x - radius as i64;
        let min_cz = center.z - radius as i64;
        let width = side * 16;
        let height = side * 16;
        let mut rgb = vec![0u8; width * height * 3];
        let mut counts: HashMap<String, (usize, [u8; 3])> = HashMap::new();
        let chunk_at = |x: i64, z: i64| self.streamer.chunk(ChunkPos::new(x, z));
        for cz_off in 0..side {
            for cx_off in 0..side {
                let cx = min_cx + cx_off as i64;
                let cz = min_cz + cz_off as i64;
                let Some(chunk) = chunk_at(cx, cz) else {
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
                                    let Some(nchunk) = chunk_at(ncx, ncz) else {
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

    pub(super) fn frame_tick(&mut self) {
        let now = Instant::now();
        let dt = self
            .last_frame
            .map(|last| now.duration_since(last).as_secs_f32())
            .unwrap_or(0.016)
            .clamp(0.0005, 0.25);
        self.last_frame = Some(now);
        self.frame_ms = dt * 1000.0;
        self.tune_water();
        if self.time_cycle && self.animations {
            let previous = self.time_of_day;
            self.time_of_day = (self.time_of_day + dt / 1200.0).rem_euclid(1.0);
            if self.time_of_day < previous {
                self.day_counter = self.day_counter.wrapping_add(1);
            }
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
    }

    fn tune_water(&mut self) {
        if self.water_preset != "auto" || !self.world_active || !self.stream_status.settled() {
            self.water_auto_samples.clear();
            return;
        }
        if self.water_auto_skip < mcseedr_renderer::AUTO_WARMUP_FRAMES {
            self.water_auto_skip += 1;
            return;
        }
        let gpu_ms: f32 = self
            .gpu_stats
            .read()
            .passes
            .iter()
            .map(|(_, millis)| millis)
            .sum();
        if gpu_ms <= 0.0 {
            return;
        }
        self.water_auto_samples.push_back(gpu_ms);
        if self.water_auto_samples.len() < GPU_SAMPLES {
            return;
        }
        let mut samples: Vec<f32> = self.water_auto_samples.drain(..).collect();
        samples.sort_by(f32::total_cmp);
        let p95 = samples[samples.len() * 95 / 100];
        let chosen = mcseedr_renderer::auto_preset_for_p95(p95, self.water_resolved);
        if chosen != self.water_resolved {
            self.water_resolved = chosen;
            self.save_ui_settings();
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
