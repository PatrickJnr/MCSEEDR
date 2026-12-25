use super::*;

impl McseedrApp {
    pub(super) fn cancel_search(&mut self) {
        self.search_next_id += 1;
        self.search_active_id = self.search_next_id;
        self.search_loading = false;
        self.search_rx = None;
        self.cancel_seed_search();
    }

    pub(super) fn execute_seed_search(&mut self) {
        self.seed_search_error = None;
        let first = match Seed::parse(Edition::Java, self.seed_search_start.trim()) {
            Ok(seed) => seed.signed(),
            Err(err) => {
                self.seed_search_error = Some(err.to_string());
                return;
            }
        };
        let Some(version) = self.current_entry() else {
            self.seed_search_error = Some("No version selected".to_string());
            return;
        };
        let threads = ui_seed_search_threads();
        let request = SeedSearchRequest {
            version,
            kind: self.find_kind,
            first_seed: first,
            count: self.seed_search_count.max(1),
            center: [0.0, 0.0],
            radius: self.find_radius,
            min_distance: self.find_min_distance,
            limit_per_seed: 1,
            ordered: self.seed_search_ordered,
            threads,
        };
        match start_seed_search(request) {
            Ok(handle) => {
                self.seed_search_handle = Some(handle);
                self.seed_search_running = true;
                self.seed_search_rows.clear();
                self.seed_search_progress = (0, request.count);
                self.seed_search_note = format!(
                    "Searching {} seeds near origin on {} threads...",
                    request.count, threads
                );
            }
            Err(message) => {
                self.seed_search_error = Some(message);
                self.seed_search_rows.clear();
                self.seed_search_note.clear();
            }
        }
    }

    pub(super) fn cancel_seed_search(&mut self) {
        if let Some(handle) = &self.seed_search_handle {
            handle.cancel();
        }
    }

    pub(super) fn reset_camera_home(&mut self) {
        let height = if self.dimension == Dimension::End {
            66.0
        } else {
            80.0
        };
        self.rig
            .place(CameraMode::Orbit, Rig::home([0.5, height, 0.5]));
        self.pending_auto_y = true;
    }

    pub(super) fn focus_block(&self) -> [f64; 3] {
        self.rig.goal().at
    }

    pub(super) fn show_panel(&mut self, panel: PanelKind) {
        if self.panel == PanelKind::Player && self.panel != panel {
            self.save_ui_settings();
        }
        self.panel = panel;
        self.panel_open = true;
    }

    pub(super) fn toggle_panel(&mut self, panel: PanelKind) {
        if self.panel == panel && self.panel_open {
            self.panel_open = false;
            if panel == PanelKind::Player {
                self.save_ui_settings();
            }
        } else {
            self.show_panel(panel);
        }
    }

    pub(super) fn execute_hunt_search(&mut self) {
        if self.hunt_running {
            return;
        }
        self.hunt_error = None;
        if self.edition != Edition::Java {
            self.hunt_error =
                Some("Seed hunting is Java only. Bedrock is deferred and not offered.".to_string());
            return;
        }
        let seed = match Seed::parse(Edition::Java, self.hunt_seed.trim()) {
            Ok(seed) => seed,
            Err(err) => {
                self.hunt_error = Some(err.to_string());
                return;
            }
        };
        let Some(version) = self.current_entry() else {
            self.hunt_error = Some("No version selected".to_string());
            return;
        };
        let (available, inventory_note) = self.available_structures(Some(version));
        let offered: Vec<StructureKind> = available
            .into_iter()
            .filter(|kind| !kind.is_world_spawn())
            .collect();
        if offered.is_empty() {
            self.hunt_error = Some(inventory_note.unwrap_or_else(|| {
                "No structure types are available for this version.".to_string()
            }));
            return;
        }
        if !offered.contains(&self.hunt_kind) {
            self.hunt_kind = offered[0];
        }
        let kind = self.hunt_kind;
        let radius = self.hunt_radius.max(256.0);
        let seed_text = self.hunt_seed.trim().to_string();
        let id = self.hunt_next_id;
        self.hunt_next_id += 1;
        self.hunt_running = true;
        self.hunt_note = format!(
            "Searching {} for seed {} around origin in the background...",
            kind.label(),
            seed_text
        );
        let (tx, rx) = mpsc::channel();
        self.hunt_rx = Some(rx);
        std::thread::spawn(move || {
            let started = Instant::now();
            let result = search_structures(version, seed, kind, [0.0, 0.0], radius, 0.0, 24);
            let elapsed_ms = started.elapsed().as_secs_f32() * 1000.0;
            let _ = tx.send(HuntDone {
                id,
                seed: seed_text,
                version,
                kind,
                radius,
                result: result.map(|(_, rows)| rows),
                elapsed_ms,
            });
        });
    }

    pub(super) fn jump_to_famous(
        &mut self,
        entry_index: usize,
        place_index: usize,
        ctx: &egui::Context,
    ) {
        let Some(entry) = famous::FAMOUS_SEEDS.get(entry_index) else {
            return;
        };
        let Some(place) = entry.places.get(place_index) else {
            return;
        };
        self.edition = Edition::Java;
        self.version_key = entry.driven_version.to_string();
        self.seed_text = entry.seed.to_string();
        self.dimension = place.dimension;
        self.famous_active = Some((entry_index, place_index));
        self.apply_world_change(ctx, false);
        self.jump_to_structure(
            place.dimension,
            place.x,
            place.z,
            place.y.map(|value| value.round() as i64),
            ctx,
        );
        if self.is_terrain_version() {
            self.view_mode = ViewMode::Surface;
            self.applied_cut = None;
            self.show_panel(PanelKind::SeedHunt);
        } else {
            self.map_relief = true;
            self.refresh_map_key(ctx);
            self.show_panel(PanelKind::Biomes);
        }
    }

    pub(super) fn execute_compare(&mut self) {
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

    pub(super) fn execute_structure_search(&mut self, find_mode: bool) {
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

    pub(super) fn jump_to(&mut self, dimension: Dimension, x: f64, z: f64, ctx: &egui::Context) {
        self.jump_to_structure(dimension, x, z, None, ctx);
    }

    pub(super) fn jump_to_structure(
        &mut self,
        dimension: Dimension,
        x: f64,
        z: f64,
        y: Option<i64>,
        ctx: &egui::Context,
    ) {
        let height = y.map_or(self.rig.goal().at[1] - 2.0, |y| y as f64);
        let entry = GotoHistoryEntry {
            dimension,
            x,
            y: height,
            z,
        };
        self.jump_to_history(entry, ctx);
        self.pending_auto_y = y.is_none();
    }

    pub(super) fn save_camera_bookmark(&mut self) {
        let [x, y, z] = self.rig.goal().at;
        let entry = GotoHistoryEntry {
            dimension: self.dimension,
            x,
            y: y - 2.0,
            z,
        };
        record_goto(&mut self.camera_bookmarks, entry);
        self.bookmark_index = 0;
    }

    pub(super) fn cycle_camera_bookmark(&mut self, ctx: &egui::Context) {
        if self.camera_bookmarks.is_empty() {
            return;
        }
        self.bookmark_index = (self.bookmark_index + 1) % self.camera_bookmarks.len();
        let entry = self.camera_bookmarks[self.bookmark_index].clone();
        self.jump_to_history(entry, ctx);
    }

    pub(super) fn jump_to_history(&mut self, entry: GotoHistoryEntry, ctx: &egui::Context) {
        record_goto(&mut self.goto_history, entry.clone());
        let dimension_changed = self.dimension != entry.dimension;
        self.dimension = entry.dimension;
        if dimension_changed && self.is_terrain_version() {
            self.apply_world_change(ctx, false);
        }
        let mode = match self.rig.mode() {
            CameraMode::Map => CameraMode::Map,
            _ => CameraMode::Orbit,
        };
        let goal = self.rig.goal();
        let pose = Pose {
            at: [entry.x, entry.y + 2.0, entry.z],
            yaw: goal.yaw,
            pitch: goal.pitch.clamp(-62.0, -20.0),
            away: 96.0,
        };
        self.rig.glide(mode, pose);
        self.pending_auto_y = false;
        self.goto_x = entry.x;
        self.goto_y = entry.y.clamp(-64.0, 320.0);
        self.goto_z = entry.z;
        self.panel_open = false;
        self.refresh_map_key(ctx);
        ctx.request_repaint();
    }

    pub(super) fn start_export(&mut self, ctx: &egui::Context) {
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
            time: 0.0,
            animate: false,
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
}
