use super::*;

impl McseedrApp {
    pub(super) fn build_autoplay_layer_chunk(&self) -> Option<RenderChunk> {
        let atlas = self.atlas.as_ref()?;
        let mapping = atlas.mapping();
        let block = |layer: u8, color: [u8; 3]| VoxelBlock {
            color,
            air: false,
            opaque: false,
            full_cube: false,
            fluid: VoxelFluid::None,
            face_tiles: [0; 6],
            plant_tile: 0,
            tint: [255, 255, 255],
            top_tint: [255, 255, 255],
            cactus: false,
            model_id: 0,
            waterlogged: false,
            emission: 15,
            fluid_tile: 0,
            layer,
            tint_kind: 0,
        };
        let source = AutoplayLayerSource {
            blocks: vec![
                (2, 63, 8, block(1, [20, 5, 35])),
                (5, 63, 8, block(2, [60, 40, 100])),
                (8, 63, 8, block(3, [150, 220, 255])),
                (11, 63, 8, block(4, [65, 160, 220])),
                (14, 63, 8, block(5, [90, 80, 70])),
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
                model_version: Some("26.3"),
                anim_time: None,
            },
        );
        Some(RenderChunk {
            id: u64::MAX - 18,
            origin: [0.0, 0.0, 0.0],
            bounds_min: mesh.bounds_min,
            bounds_max: mesh.bounds_max,
            mesh: Arc::new(mesh),
            fade_in: false,
        })
    }

    pub(super) fn build_autoplay_entity_chunk(&self) -> Option<RenderChunk> {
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
                    biome: 255,
                    collar: 255,
                    variant: 0,
                    marking: 0,
                    color: 0,
                    flags: 0,
                    strength: 0,
                    equipment: [0; 8],
                    held_items: [0; 2],
                    held_use: [0.0; 2],
                    held_charge: [0; 2],
                    carried: 0,
                    age: 0.0,
                },
                SimpleEntity {
                    kind: "phantom".to_string(),
                    x: 8.5,
                    y: 120.0,
                    z: 8.5,
                    yaw: 0.0,
                    biome: 255,
                    collar: 255,
                    variant: 0,
                    marking: 0,
                    color: 0,
                    flags: 0,
                    strength: 0,
                    equipment: [0; 8],
                    held_items: [0; 2],
                    held_use: [0.0; 2],
                    held_charge: [0; 2],
                    carried: 0,
                    age: 0.0,
                },
                SimpleEntity {
                    kind: "ghast".to_string(),
                    x: 1.5,
                    y: 120.0,
                    z: 8.5,
                    yaw: 0.0,
                    biome: 255,
                    collar: 255,
                    variant: 0,
                    marking: 0,
                    color: 0,
                    flags: 0,
                    strength: 0,
                    equipment: [0; 8],
                    held_items: [0; 2],
                    held_use: [0.0; 2],
                    held_charge: [0; 2],
                    carried: 0,
                    age: 0.0,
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
                model_version: mcseedr_renderer::model_version_key(&self.version_key),
                anim_time: None,
            },
        );
        Some(RenderChunk {
            id: u64::MAX - 17,
            origin: [0.0, 0.0, 0.0],
            bounds_min: mesh.bounds_min,
            bounds_max: mesh.bounds_max,
            mesh: Arc::new(mesh),
            fade_in: false,
        })
    }

    pub(super) fn clear_autoplay_world(&mut self) {
        self.autoplay_entities = false;
        self.autoplay_entity_chunk = None;
    }

    pub(super) fn reset_visual_stage(&mut self) {
        if let Some(autoplay) = &mut self.autoplay {
            autoplay.visual_step = 0;
            autoplay.visual_timer = 0.0;
        }
    }

    pub(super) fn setup_biome_view(
        &mut self,
        ctx: &egui::Context,
        dimension: Dimension,
        target: [f64; 3],
        yaw: f64,
        pitch: f64,
        distance: f64,
    ) {
        if self.dimension != dimension || !self.world_active {
            self.edition = Edition::Java;
            self.version_key = "26.3".to_string();
            self.seed_text = "dasboot".to_string();
            self.dimension = dimension;
            self.apply_world_change(ctx, false);
        }
        self.panel_open = false;
        self.view_mode = ViewMode::Surface;
        self.applied_cut = None;
        self.animations = true;
        self.time_cycle = false;
        self.time_of_day = 0.25;
        self.weather = false;
        self.camera_mode = CameraMode::Orbit;
        self.iso_enabled = false;
        self.autoplay_entities = false;
        self.autoplay_entity_chunk = None;
        self.orbit_target = target;
        self.orbit_goal_target = target;
        self.orbit_yaw = yaw;
        self.orbit_goal_yaw = yaw;
        self.orbit_pitch = pitch;
        self.orbit_goal_pitch = pitch;
        self.orbit_distance = distance;
        self.orbit_goal_distance = distance;
        self.pending_auto_y = true;
        self.reset_visual_stage();
    }

    pub(super) fn autoplay_report(&mut self, stage: usize) {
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
        let p1 = frames[((count as f32 * 0.01) as usize).min(count - 1)];
        let worst = frames[count - 1];
        eprintln!(
            "AUTOPLAY {stage} {name}: frames={count} fps={:.1} avg_ms={:.2} p1_ms={:.2} p50_ms={:.2} p95_ms={:.2} p99_ms={:.2} worst_ms={:.2} near={}/{} lod={}/{} gpu_chunks={} tris={} panel={:?} view={:?} spin={:?} version={} search_rows={} search_ms={:.0} map_loading={}",
            1.0 / avg,
            avg * 1000.0,
            p1 * 1000.0,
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
            "AUTOPLAY {stage} cut={:?} view_mode={:?} queued={} gen={} mesh={} avg_gen_ms={:.1} avg_mesh_ms={:.1} iso={} err={:?}",
            self.applied_cut,
            self.view_mode,
            self.stream_status.queued_jobs,
            self.stream_status.generated,
            self.stream_status.meshed,
            self.stream_status.avg_gen_ms,
            self.stream_status.avg_mesh_ms,
            self.iso_enabled,
            self.stream_status.last_error
        );
    }

    pub(super) fn autoplay_step(&mut self, ctx: &egui::Context) {
        let Some(autoplay) = &self.autoplay else {
            return;
        };
        let start_stage = std::env::var("MCSEEDR_AUTOPLAY_STAGE")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0)
            .min(AUTOPLAY_STAGES.len());
        let offset: f32 = AUTOPLAY_STAGES
            .iter()
            .take(start_stage)
            .map(|entry| entry.1)
            .sum();
        let elapsed = autoplay.start.elapsed().as_secs_f32() + offset + 1.0;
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
                if self.autoplay.is_some() {
                    let _ = std::fs::remove_dir_all(cache_data::autoplay_temp_dir());
                }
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
                    let spot = self.spot_from_location(
                        "Lookout".to_string(),
                        self.dimension,
                        focus[0].floor() as i64,
                        focus[1].floor() as i64,
                        focus[2].floor() as i64,
                    );
                    self.pins.push(spot);
                    self.write_saved_spots();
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
                    self.animations = false;
                    self.orbit_target = [8.5, 120.8, 8.5];
                    self.orbit_goal_target = [8.5, 120.8, 8.5];
                    self.orbit_yaw = 145.0;
                    self.orbit_goal_yaw = 145.0;
                    self.orbit_pitch = 8.0;
                    self.orbit_goal_pitch = 8.0;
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
                    self.animations = false;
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
                        autoplay.visual_step = 0;
                    }
                }
                20 => {
                    self.panel_open = false;
                    self.camera_mode = CameraMode::Orbit;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.animations = true;
                    self.time_cycle = false;
                    self.weather = false;
                    self.time_of_day = 0.25;
                    self.orbit_target = [0.5, 120.0, 0.5];
                    self.orbit_goal_target = [0.5, 120.0, 0.5];
                    self.orbit_yaw = 250.0;
                    self.orbit_goal_yaw = 250.0;
                    self.orbit_pitch = -25.0;
                    self.orbit_goal_pitch = -25.0;
                    self.orbit_distance = 40.0;
                    self.orbit_goal_distance = 40.0;
                    self.reset_visual_stage();
                }
                21 => {
                    self.time_of_day = 0.5;
                    self.weather = false;
                    self.orbit_target = [0.5, 90.0, 0.5];
                    self.orbit_goal_target = [0.5, 90.0, 0.5];
                    self.orbit_yaw = 105.0;
                    self.orbit_goal_yaw = 105.0;
                    self.orbit_pitch = -8.0;
                    self.orbit_goal_pitch = -8.0;
                    self.orbit_distance = 40.0;
                    self.orbit_goal_distance = 40.0;
                    self.reset_visual_stage();
                }
                22 => {
                    self.time_of_day = 0.75;
                    self.weather = false;
                    self.orbit_target = [0.5, 120.0, 0.5];
                    self.orbit_goal_target = [0.5, 120.0, 0.5];
                    self.orbit_yaw = 0.0;
                    self.orbit_goal_yaw = 0.0;
                    self.orbit_pitch = -55.0;
                    self.orbit_goal_pitch = -55.0;
                    self.orbit_distance = 40.0;
                    self.orbit_goal_distance = 40.0;
                    self.reset_visual_stage();
                }
                23 => {
                    self.dimension = Dimension::End;
                    self.apply_world_change(ctx, true);
                    self.time_of_day = 0.4;
                    self.weather = false;
                    self.orbit_target = [0.5, 80.0, 0.5];
                    self.orbit_goal_target = [0.5, 80.0, 0.5];
                    self.orbit_yaw = 180.0;
                    self.orbit_goal_yaw = 180.0;
                    self.orbit_pitch = -15.0;
                    self.orbit_goal_pitch = -15.0;
                    self.orbit_distance = 30.0;
                    self.orbit_goal_distance = 30.0;
                    self.reset_visual_stage();
                }
                24 => {
                    self.dimension = Dimension::Nether;
                    self.apply_world_change(ctx, true);
                    self.weather = false;
                    self.orbit_target = [0.5, 70.0, 0.5];
                    self.orbit_goal_target = [0.5, 70.0, 0.5];
                    self.orbit_yaw = 180.0;
                    self.orbit_goal_yaw = 180.0;
                    self.orbit_pitch = 10.0;
                    self.orbit_goal_pitch = 10.0;
                    self.orbit_distance = 25.0;
                    self.orbit_goal_distance = 25.0;
                    self.reset_visual_stage();
                }
                25 => {
                    self.dimension = Dimension::Overworld;
                    self.apply_world_change(ctx, true);
                    self.time_of_day = 0.4;
                    self.weather = true;
                    self.orbit_target = [0.5, 80.0, 0.5];
                    self.orbit_goal_target = [0.5, 80.0, 0.5];
                    self.orbit_yaw = 180.0;
                    self.orbit_goal_yaw = 180.0;
                    self.orbit_pitch = 0.0;
                    self.orbit_goal_pitch = 0.0;
                    self.orbit_distance = 35.0;
                    self.orbit_goal_distance = 35.0;
                    self.reset_visual_stage();
                }
                26 => {
                    self.time_of_day = 0.4;
                    self.weather = false;
                    self.camera_mode = CameraMode::Orbit;
                    self.view_mode = ViewMode::Underground;
                    self.y_slider = 320;
                    self.applied_cut = Some(320);
                    self.pending_auto_y = false;
                    self.orbit_target = [45.0, 68.0, 150.0];
                    self.orbit_goal_target = [45.0, 68.0, 150.0];
                    self.orbit_yaw = 315.0;
                    self.orbit_goal_yaw = 315.0;
                    self.orbit_pitch = 28.0;
                    self.orbit_goal_pitch = 28.0;
                    self.orbit_distance = 40.0;
                    self.orbit_goal_distance = 40.0;
                    self.reset_visual_stage();
                }
                27 => {
                    self.time_of_day = 0.4;
                    self.weather = false;
                    self.camera_mode = CameraMode::Orbit;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.pending_auto_y = false;
                    self.orbit_target = [-782.5, 62.0, 4320.5];
                    self.orbit_goal_target = [-782.5, 62.0, 4320.5];
                    self.orbit_yaw = 130.0;
                    self.orbit_goal_yaw = 130.0;
                    self.orbit_pitch = 15.0;
                    self.orbit_goal_pitch = 15.0;
                    self.orbit_distance = 24.0;
                    self.orbit_goal_distance = 24.0;
                    self.reset_visual_stage();
                }
                28 => {
                    self.time_of_day = 0.4;
                    self.weather = false;
                    self.camera_mode = CameraMode::Orbit;
                    self.view_mode = ViewMode::Underground;
                    self.y_slider = -30;
                    self.applied_cut = Some(-30);
                    self.pending_auto_y = false;
                    self.orbit_target = [826.5, -47.5, -1716.5];
                    self.orbit_goal_target = [826.5, -47.5, -1716.5];
                    self.orbit_yaw = 130.0;
                    self.orbit_goal_yaw = 130.0;
                    self.orbit_pitch = 62.0;
                    self.orbit_goal_pitch = 62.0;
                    self.orbit_distance = 5.0;
                    self.orbit_goal_distance = 5.0;
                    self.reset_visual_stage();
                }
                29 => {
                    self.dimension = Dimension::End;
                    self.apply_world_change(ctx, true);
                    self.time_of_day = 0.4;
                    self.weather = false;
                    self.camera_mode = CameraMode::Orbit;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.orbit_target = [0.0, 66.0, 0.0];
                    self.orbit_goal_target = [0.0, 66.0, 0.0];
                    self.orbit_yaw = 180.0;
                    self.orbit_goal_yaw = 180.0;
                    self.orbit_pitch = -12.0;
                    self.orbit_goal_pitch = -12.0;
                    self.orbit_distance = 26.0;
                    self.orbit_goal_distance = 26.0;
                    self.reset_visual_stage();
                }
                31 => {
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
                    self.time_of_day = 0.4;
                    self.weather = false;
                    self.orbit_target = [45.0, 64.5, 163.5];
                    self.orbit_goal_target = [45.0, 64.5, 163.5];
                    self.orbit_yaw = 25.0;
                    self.orbit_goal_yaw = 25.0;
                    self.orbit_pitch = 24.0;
                    self.orbit_goal_pitch = 24.0;
                    self.orbit_distance = 11.0;
                    self.orbit_goal_distance = 11.0;
                    self.pending_auto_y = false;
                    self.reset_visual_stage();
                }
                32 => {
                    self.dimension = Dimension::Overworld;
                    self.panel_open = false;
                    self.view_mode = ViewMode::Surface;
                    self.camera_mode = CameraMode::Orbit;
                    self.animations = true;
                    self.time_cycle = false;
                    self.time_of_day = 0.25;
                    self.weather = false;
                    self.iso_enabled = false;
                    self.orbit_target = [0.5, 120.0, 0.5];
                    self.orbit_goal_target = [0.5, 120.0, 0.5];
                    self.orbit_yaw = 250.0;
                    self.orbit_goal_yaw = 250.0;
                    self.orbit_pitch = -85.0;
                    self.orbit_goal_pitch = -85.0;
                    self.orbit_distance = 40.0;
                    self.orbit_goal_distance = 40.0;
                    self.reset_visual_stage();
                }
                33 => {
                    self.time_of_day = 0.5;
                    self.weather = false;
                    self.orbit_target = [0.5, 90.0, 0.5];
                    self.orbit_goal_target = [0.5, 90.0, 0.5];
                    self.orbit_yaw = 105.0;
                    self.orbit_goal_yaw = 105.0;
                    self.orbit_pitch = -8.0;
                    self.orbit_goal_pitch = -8.0;
                    self.orbit_distance = 40.0;
                    self.orbit_goal_distance = 40.0;
                    self.reset_visual_stage();
                }
                34 => {
                    self.time_of_day = 0.75;
                    self.weather = false;
                    self.orbit_target = [0.5, 130.0, 0.5];
                    self.orbit_goal_target = [0.5, 130.0, 0.5];
                    self.orbit_yaw = 250.0;
                    self.orbit_goal_yaw = 250.0;
                    self.orbit_pitch = -70.0;
                    self.orbit_goal_pitch = -70.0;
                    self.orbit_distance = 40.0;
                    self.orbit_goal_distance = 40.0;
                    self.reset_visual_stage();
                }
                35 => {
                    self.time_of_day = 0.0;
                    self.weather = false;
                    self.iso_enabled = false;
                    self.orbit_target = [0.5, 90.0, 0.5];
                    self.orbit_goal_target = [0.5, 90.0, 0.5];
                    self.orbit_yaw = 250.0;
                    self.orbit_goal_yaw = 250.0;
                    self.orbit_pitch = -8.0;
                    self.orbit_goal_pitch = -8.0;
                    self.orbit_distance = 40.0;
                    self.orbit_goal_distance = 40.0;
                    self.reset_visual_stage();
                }
                36 => {
                    if !self.world_active {
                        self.edition = Edition::Java;
                        self.version_key = "26.3".to_string();
                        self.seed_text = "dasboot".to_string();
                        self.dimension = Dimension::Overworld;
                        self.apply_world_change(ctx, false);
                    }
                    self.panel_open = false;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.animations = true;
                    self.time_cycle = false;
                    self.time_of_day = 0.25;
                    self.weather = false;
                    self.camera_mode = CameraMode::Orbit;
                    self.iso_enabled = true;
                    self.iso_target = [35.0, 68.0, 159.0];
                    self.iso_goal_target = [35.0, 68.0, 159.0];
                    self.iso_yaw = ISO_DEFAULT_YAW;
                    self.iso_goal_yaw = ISO_DEFAULT_YAW;
                    self.iso_pitch = ISO_DEFAULT_PITCH;
                    self.iso_goal_pitch = ISO_DEFAULT_PITCH;
                    self.iso_scale = 30.0;
                    self.iso_goal_scale = 30.0;
                    self.reset_visual_stage();
                }
                37 => self.setup_biome_view(
                    ctx,
                    Dimension::Overworld,
                    [-772.5, 78.0, -1940.5],
                    35.0,
                    18.0,
                    32.0,
                ),
                38 => self.setup_biome_view(
                    ctx,
                    Dimension::Overworld,
                    [-1272.5, 64.0, -1784.5],
                    35.0,
                    18.0,
                    32.0,
                ),
                39 => self.setup_biome_view(
                    ctx,
                    Dimension::Overworld,
                    [1940.5, 77.0, -1440.5],
                    130.0,
                    28.0,
                    40.0,
                ),
                40 => self.setup_biome_view(
                    ctx,
                    Dimension::Overworld,
                    [2056.5, 68.0, -2040.5],
                    35.0,
                    18.0,
                    30.0,
                ),
                41 => self.setup_biome_view(
                    ctx,
                    Dimension::Overworld,
                    [-416.5, 69.0, 4212.5],
                    35.0,
                    22.0,
                    38.0,
                ),
                42 => self.setup_biome_view(
                    ctx,
                    Dimension::Overworld,
                    [-3320.5, 66.0, -5880.5],
                    35.0,
                    16.0,
                    30.0,
                ),
                43 => self.setup_biome_view(
                    ctx,
                    Dimension::Overworld,
                    [-56.5, 72.0, 13256.5],
                    35.0,
                    18.0,
                    32.0,
                ),
                44 => {
                    self.setup_biome_view(
                        ctx,
                        Dimension::Nether,
                        [1208.5, 81.0, -1156.5],
                        35.0,
                        8.0,
                        22.0,
                    );
                    self.pending_auto_y = false;
                }
                45 => self.setup_biome_view(
                    ctx,
                    Dimension::End,
                    [-1016.5, 64.0, -1528.5],
                    35.0,
                    18.0,
                    32.0,
                ),
                52 => {
                    self.setup_biome_view(
                        ctx,
                        Dimension::Overworld,
                        [35.0, 66.5, 159.0],
                        25.0,
                        24.0,
                        12.0,
                    );
                    self.pending_auto_y = false;
                }
                53 => {
                    self.setup_biome_view(
                        ctx,
                        Dimension::Overworld,
                        [28.0, 68.0, 186.0],
                        35.0,
                        18.0,
                        12.0,
                    );
                    self.pending_auto_y = false;
                }
                55 => {
                    self.setup_biome_view(
                        ctx,
                        Dimension::Overworld,
                        [164.0, 65.5, 7.0],
                        35.0,
                        24.0,
                        12.0,
                    );
                    self.pending_auto_y = false;
                }
                56 => {
                    self.setup_biome_view(
                        ctx,
                        Dimension::Overworld,
                        [409.0, 93.0, 2993.0],
                        35.0,
                        12.0,
                        6.5,
                    );
                    self.pending_auto_y = false;
                }
                57 => {
                    self.setup_biome_view(
                        ctx,
                        Dimension::Overworld,
                        [389.0, 101.0, 3026.0],
                        35.0,
                        55.0,
                        5.0,
                    );
                    self.view_mode = ViewMode::Underground;
                    self.y_slider = 102;
                    self.applied_cut = Some(102);
                    self.pending_auto_y = false;
                }
                54 => {
                    if !self.world_active {
                        self.edition = Edition::Java;
                        self.version_key = "26.3".to_string();
                        self.seed_text = "dasboot".to_string();
                        self.dimension = Dimension::Overworld;
                        self.apply_world_change(ctx, false);
                    }
                    let dir = cache_data::autoplay_temp_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(dir.join("cache-panel-clear.txt"), vec![0u8; 4096]);
                    let report = cache_data::report();
                    match cache_data::clear_category("autoplay-temp") {
                        Ok(cleaned) => {
                            self.cache_message = format!(
                                "Cleared {} file(s), {:.1} MiB.",
                                cleaned.files,
                                cleaned.bytes as f64 / 1_048_576.0
                            );
                        }
                        Err(err) => self.cache_message = err,
                    }
                    let _ = report;
                    self.cache_report = Some(cache_data::panel_report());
                    self.show_panel(PanelKind::Cache);
                    self.reset_visual_stage();
                }
                46 => {
                    self.chunk_animation = true;
                    self.setup_biome_view(
                        ctx,
                        Dimension::Overworld,
                        [-3600.5, 80.0, 2800.5],
                        35.0,
                        18.0,
                        32.0,
                    );
                    self.pending_auto_y = false;
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.chunk_step = 0;
                        autoplay.chunk_timer = 0.0;
                        autoplay.chunk_ok = 0;
                        autoplay.chunk_min_settle = 1.0;
                    }
                }
                47 => {
                    self.chunk_animation = true;
                    self.setup_biome_view(
                        ctx,
                        Dimension::Overworld,
                        [3500.5, 80.0, -2400.5],
                        35.0,
                        18.0,
                        32.0,
                    );
                    self.pending_auto_y = false;
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.chunk_step = 0;
                        autoplay.chunk_timer = 0.0;
                        autoplay.chunk_on_seen = false;
                        autoplay.chunk_off_animating = 0;
                        autoplay.chunk_samples.clear();
                        autoplay.chunk_on_ms = 0.0;
                        autoplay.chunk_off_ms = 0.0;
                    }
                }
                48 | 49 => {
                    self.panel_open = false;
                    self.camera_mode = CameraMode::Orbit;
                    self.dimension = Dimension::Overworld;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.animations = true;
                    self.time_cycle = false;
                    self.weather = false;
                    self.time_of_day = 0.25;
                    let (target, distance, pitch) = if stage == 48 {
                        ([8.5, 120.8, 8.5], 4.5, 12.0)
                    } else {
                        ([1.5, 120.2, 8.5], 13.0, -16.0)
                    };
                    self.orbit_target = target;
                    self.orbit_goal_target = target;
                    self.orbit_yaw = 145.0;
                    self.orbit_goal_yaw = 145.0;
                    self.orbit_pitch = pitch;
                    self.orbit_goal_pitch = pitch;
                    self.orbit_distance = distance;
                    self.orbit_goal_distance = distance;
                    self.pending_auto_y = false;
                    self.autoplay_entities = true;
                    self.autoplay_entity_chunk = self.build_autoplay_entity_chunk();
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.motion_step = 0;
                        autoplay.motion_timer = 0.0;
                        autoplay.motion_frames = 0;
                        autoplay.motion_ok = 0;
                    }
                }
                50 => {
                    if std::env::var_os("MCSEEDR_UI_PANEL").is_none() {
                        self.panel_open = false;
                    }
                    self.clear_autoplay_world();
                    self.view_distance = 8;
                    self.camera_mode = CameraMode::Fly;
                    self.dimension = Dimension::Overworld;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.animations = true;
                    self.time_cycle = false;
                    self.time_of_day = 0.25;
                    self.weather = true;
                    self.fly_no_clip = true;
                    self.fly_pos = [-1272.5, 150.0, -1784.5];
                    self.fly_yaw = 35.0;
                    self.fly_pitch = -12.0;
                    self.pending_auto_y = false;
                    self.reset_visual_stage();
                    if std::env::var_os("MCSEEDR_CACHE_BENCH").is_some() && !self.world_active {
                        self.start_load(ctx, false);
                        self.camera_mode = CameraMode::Fly;
                        self.fly_no_clip = true;
                        self.fly_pos = [-1272.5, 150.0, -1784.5];
                        self.fly_yaw = 35.0;
                        self.fly_pitch = -12.0;
                        self.pending_auto_y = false;
                    }
                }
                51 => {
                    self.panel_open = false;
                    self.clear_autoplay_world();
                    self.view_distance = 8;
                    self.camera_mode = CameraMode::Orbit;
                    self.dimension = Dimension::Overworld;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.animations = true;
                    self.time_cycle = false;
                    self.time_of_day = 0.25;
                    self.weather = true;
                    self.orbit_target = [45.0, 64.5, 163.5];
                    self.orbit_goal_target = [45.0, 64.5, 163.5];
                    self.orbit_yaw = 25.0;
                    self.orbit_goal_yaw = 25.0;
                    self.orbit_pitch = 18.0;
                    self.orbit_goal_pitch = 18.0;
                    self.orbit_distance = 115.0;
                    self.orbit_goal_distance = 115.0;
                    self.pending_auto_y = false;
                    self.reset_visual_stage();
                }
                30 => {
                    self.dimension = Dimension::End;
                    self.apply_world_change(ctx, true);
                    self.time_of_day = 0.4;
                    self.weather = false;
                    self.camera_mode = CameraMode::Orbit;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.animations = true;
                    self.orbit_target = [8.0, 66.0, 8.0];
                    self.orbit_goal_target = [8.0, 66.0, 8.0];
                    self.orbit_yaw = 180.0;
                    self.orbit_goal_yaw = 180.0;
                    self.orbit_pitch = -4.0;
                    self.orbit_goal_pitch = -4.0;
                    self.orbit_distance = 16.0;
                    self.orbit_goal_distance = 16.0;
                    self.autoplay_entities = true;
                    self.autoplay_entity_chunk = self.build_autoplay_layer_chunk();
                    self.reset_visual_stage();
                }
                58 => {
                    self.panel_open = false;
                    let world_mob = std::env::var_os("MCSEEDR_RAY_WORLD_MOB").is_some();
                    self.dimension = if world_mob {
                        Dimension::Overworld
                    } else {
                        Dimension::End
                    };
                    self.apply_world_change(ctx, true);
                    self.time_of_day = if world_mob { 0.25 } else { 0.4 };
                    self.weather = false;
                    self.camera_mode = CameraMode::Orbit;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.animations = true;
                    self.time_cycle = false;
                    let ray_mobs = std::env::var_os("MCSEEDR_RAY_MOBS").is_some();
                    let target = if world_mob {
                        [
                            env_f32("MCSEEDR_RAY_WORLD_X", 355.5),
                            env_f32("MCSEEDR_RAY_WORLD_Y", 101.5),
                            env_f32("MCSEEDR_RAY_WORLD_Z", 3001.5),
                        ]
                    } else if ray_mobs {
                        [8.0, 67.8, 8.0]
                    } else {
                        [8.0, 64.5, 8.0]
                    };
                    let distance = if world_mob {
                        env_f32("MCSEEDR_RAY_WORLD_DISTANCE", 3.0)
                    } else if ray_mobs {
                        13.0
                    } else {
                        16.0
                    };
                    self.orbit_target = target;
                    self.orbit_goal_target = target;
                    self.orbit_yaw = if world_mob {
                        env_f32("MCSEEDR_RAY_WORLD_YAW", 0.0)
                    } else {
                        180.0
                    };
                    self.orbit_goal_yaw = self.orbit_yaw;
                    self.orbit_pitch = if world_mob {
                        env_f32("MCSEEDR_RAY_WORLD_PITCH", 0.0)
                    } else {
                        10.0
                    };
                    self.orbit_goal_pitch = self.orbit_pitch;
                    self.orbit_distance = distance;
                    self.orbit_goal_distance = distance;
                    self.autoplay_entities = false;
                    self.autoplay_entity_chunk = None;
                    if std::env::var_os("MCSEEDR_END_PORTAL_ROOM").is_some() {
                        self.streamer.set_ray_fixture(Vec::new());
                        if self.apply_end_portal_room_fixture() {
                            self.ray_fixture_applied = true;
                        }
                    } else if world_mob {
                        self.streamer.set_ray_fixture(Vec::new());
                        self.ray_fixture_applied = true;
                    } else {
                        self.apply_ray_autoplay_fixture();
                    }
                    self.reset_visual_stage();
                }
                59 | 60 => {
                    let (yaw, pitch, distance) = if stage == 59 {
                        (94.0, 27.0, 22.0)
                    } else {
                        (-49.4, 0.0, 9.2)
                    };
                    let target = if stage == 59 {
                        [-1002.0, 70.0, -233.0]
                    } else {
                        [-1040.0, 74.0, -225.0]
                    };
                    self.view_distance = 8;
                    self.setup_biome_view(ctx, Dimension::Overworld, target, yaw, pitch, distance);
                    self.panel_open = false;
                }
                61..=63 => {
                    let (time, yaw, pitch, distance) = match stage {
                        61 => (0.25, 35.0, 14.0, 24.0),
                        62 => (0.62, 35.0, 14.0, 24.0),
                        _ => (0.25, 20.0, -4.0, 16.0),
                    };
                    let target = if stage == 62 {
                        [16.0, 68.0, 177.0]
                    } else {
                        [22.0, 71.0, 183.0]
                    };
                    self.view_distance = 8;
                    if !self.world_active || self.dimension != Dimension::Overworld {
                        self.pending_saved_position = Some(target);
                    }
                    self.setup_biome_view(ctx, Dimension::Overworld, target, yaw, pitch, distance);
                    self.time_of_day = time;
                    self.panel_open = false;
                }
                72..=75 => {
                    let (target, yaw, pitch, distance) = match stage {
                        72 | 73 => ([22.0, 71.0, 183.0], 90.0, 10.0, 16.0),
                        _ => ([28.0, 68.0, 186.0], 35.0, 18.0, 12.0),
                    };
                    self.setup_biome_view(ctx, Dimension::Overworld, target, yaw, pitch, distance);
                    self.view_distance = 8;
                    self.time_of_day = std::env::var("MCSEEDR_AUTOPLAY_TIME")
                        .ok()
                        .and_then(|v| v.parse::<f32>().ok())
                        .unwrap_or(0.25);
                    self.time_cycle = false;
                    self.weather = false;
                    self.animations = true;
                    self.panel_open = false;
                }
                76..=83 => {
                    let (target, yaw, pitch, distance) = match stage {
                        76 => ([2070.0, 63.7, -2043.5], 35.0, 26.0, 7.5),
                        77 => ([2070.5, 64.4, -2046.0], 35.0, 20.0, 6.2),
                        78 => ([2069.2, 62.3, -2035.8], 35.0, 18.0, 6.5),
                        79 => ([2068.0, 61.2, -2036.2], 55.0, 10.0, 3.8),
                        81 | 82 => ([2073.0, 65.0, -2045.0], 35.0, 26.0, 7.8),
                        83 => ([2070.5, 64.35, -2046.0], 35.0, 20.0, 4.2),
                        _ => ([2070.0, 63.9, -2044.2], 35.0, 26.0, 7.8),
                    };
                    self.view_distance = 8;
                    self.setup_biome_view(ctx, Dimension::Overworld, target, yaw, pitch, distance);
                    self.time_of_day = std::env::var("MCSEEDR_AUTOPLAY_TIME")
                        .ok()
                        .and_then(|v| v.parse::<f32>().ok())
                        .unwrap_or(0.25);
                    self.time_cycle = false;
                    self.weather = false;
                    self.animations = true;
                    self.pending_auto_y = false;
                    self.apply_round82_fixture();
                    self.show_panel(PanelKind::Display);
                }
                64..=71 => {
                    let (time, yaw, pitch, distance, target) = match stage {
                        64 => (0.62, 35.0, 14.0, 24.0, [16.0, 68.0, 177.0]),
                        65 => (0.25, 90.0, 10.0, 16.0, [22.0, 71.0, 183.0]),
                        66 => (0.50, 90.0, 10.0, 16.0, [22.0, 71.0, 183.0]),
                        67 => (0.62, 90.0, 10.0, 16.0, [22.0, 71.0, 183.0]),
                        68 => (0.74, 90.0, 10.0, 16.0, [22.0, 71.0, 183.0]),
                        69 => (0.25, 0.0, 0.0, 4.0, [30.0, 194.0, 194.0]),
                        70 => (0.25, 20.0, -4.0, 16.0, [22.0, 71.0, 183.0]),
                        _ => (0.25, 35.0, 14.0, 24.0, [22.0, 71.0, 183.0]),
                    };
                    self.view_distance = 8;
                    self.setup_biome_view(ctx, Dimension::Overworld, target, yaw, pitch, distance);
                    self.time_of_day = time;
                    self.time_cycle = false;
                    self.weather = false;
                    self.animations =
                        stage != 69 && std::env::var_os("MCSEEDR_AUTOPLAY_FREEZE").is_none();
                    self.pending_auto_y = false;
                    self.panel_open = false;
                }
                158..=170 => {
                    let (dimension, target, yaw, pitch, distance, time, weather) = match stage {
                        159 => (
                            Dimension::Overworld,
                            [2068.0, 61.0, -2037.0],
                            35.0,
                            4.0,
                            10.0,
                            0.25,
                            false,
                        ),
                        160 => (
                            Dimension::Overworld,
                            [40.5, 63.45, 40.5],
                            35.0,
                            8.0,
                            10.0,
                            0.25,
                            false,
                        ),
                        161 => (
                            Dimension::Overworld,
                            [-3336.5, 63.0, -5896.5],
                            35.0,
                            10.0,
                            8.0,
                            0.25,
                            false,
                        ),
                        162 => (
                            Dimension::Overworld,
                            [-56.5, 63.2, 13128.5],
                            35.0,
                            7.0,
                            11.0,
                            0.25,
                            false,
                        ),
                        170 => (
                            Dimension::Overworld,
                            [-56.5, 62.0, 13128.5],
                            35.0,
                            8.0,
                            10.0,
                            0.25,
                            false,
                        ),
                        163 => (
                            Dimension::End,
                            [-1016.5, 64.0, -1528.5],
                            35.0,
                            18.0,
                            32.0,
                            0.25,
                            false,
                        ),
                        164 => (
                            Dimension::Overworld,
                            [2068.0, 63.45, -2037.0],
                            35.0,
                            8.0,
                            10.0,
                            0.52,
                            false,
                        ),
                        165 => (
                            Dimension::Overworld,
                            [2068.0, 63.45, -2037.0],
                            35.0,
                            8.0,
                            10.0,
                            0.78,
                            false,
                        ),
                        166 => (
                            Dimension::Overworld,
                            [2068.0, 63.45, -2037.0],
                            35.0,
                            8.0,
                            10.0,
                            0.25,
                            true,
                        ),
                        167 => (
                            Dimension::Overworld,
                            [2048.0, 63.1, -2048.0],
                            45.0,
                            7.0,
                            8.0,
                            0.25,
                            false,
                        ),
                        168 | 169 => (
                            Dimension::Overworld,
                            [2069.5, 63.05, -2038.0],
                            30.0,
                            4.0,
                            6.0,
                            0.25,
                            false,
                        ),
                        _ => (
                            Dimension::Overworld,
                            [2068.0, 63.45, -2037.0],
                            32.0,
                            8.0,
                            9.0,
                            0.25,
                            false,
                        ),
                    };
                    self.panel_open = false;
                    self.view_distance = 8;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.time_cycle = false;
                    self.time_of_day = time;
                    self.weather = weather;
                    self.animations = true;
                    self.pending_auto_y = false;
                    if stage == 159 {
                        if !self.world_active || self.dimension != dimension {
                            self.pending_saved_position = Some(target);
                        }
                        self.setup_biome_view(
                            ctx,
                            dimension,
                            [2068.0, 62.0, -2037.0],
                            35.0,
                            4.0,
                            10.0,
                        );
                        self.camera_mode = CameraMode::Fly;
                        self.fly_no_clip = true;
                        self.fly_pos = [2068.0, 62.45, -2035.0];
                        self.fly_yaw = 35.0;
                        self.fly_pitch = 8.0;
                    } else if stage == 170 {
                        if !self.world_active || self.dimension != dimension {
                            self.pending_saved_position = Some(target);
                        }
                        self.setup_biome_view(
                            ctx,
                            dimension,
                            [-56.5, 62.0, 13128.5],
                            35.0,
                            8.0,
                            10.0,
                        );
                        self.camera_mode = CameraMode::Fly;
                        self.fly_no_clip = true;
                        self.fly_pos = [-52.0, 62.45, 13133.0];
                        self.fly_yaw = 35.0;
                        self.fly_pitch = 8.0;
                    } else {
                        if !self.world_active || self.dimension != dimension {
                            self.pending_saved_position = Some(target);
                        }
                        self.setup_biome_view(ctx, dimension, target, yaw, pitch, distance);
                    }
                }
                174 | 175 => {
                    let (target, fly, yaw, pitch) = if stage == 174 {
                        ([40.5, 62.0, 40.5], [40.5, 62.45, 40.5], 35.0, 4.0)
                    } else {
                        (
                            [-3336.5, 62.0, -5896.5],
                            [-3336.5, 62.45, -5896.5],
                            35.0,
                            6.0,
                        )
                    };
                    self.panel_open = false;
                    self.view_distance = 8;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.time_cycle = false;
                    self.time_of_day = 0.25;
                    self.weather = false;
                    self.animations = true;
                    if !self.world_active || self.dimension != Dimension::Overworld {
                        self.pending_saved_position = Some(target);
                    }
                    self.setup_biome_view(ctx, Dimension::Overworld, target, yaw, pitch, 10.0);
                    self.camera_mode = CameraMode::Fly;
                    self.fly_no_clip = true;
                    self.fly_pos = fly;
                    self.fly_yaw = yaw;
                    self.fly_pitch = pitch;
                    self.pending_auto_y = false;
                }
                171 => {
                    self.view_distance = 8;
                    self.lod_enabled = std::env::var_os("MCSEEDR_LOD_OFF").is_none();
                    self.lod_range = std::env::var("MCSEEDR_LOD_RANGE")
                        .ok()
                        .and_then(|value| {
                            let value = value.trim().to_ascii_lowercase();
                            if value == "max" {
                                Some(crate::stream::LOD_RANGE_MAX)
                            } else {
                                value.parse::<i32>().ok()
                            }
                        })
                        .unwrap_or(crate::stream::LOD_RANGE_DEFAULT)
                        .clamp(crate::stream::LOD_RANGE_MIN, crate::stream::LOD_RANGE_MAX);
                    self.setup_biome_view(
                        ctx,
                        Dimension::Overworld,
                        [22.0, 71.0, 183.0],
                        90.0,
                        10.0,
                        16.0,
                    );
                    self.time_of_day = 0.25;
                    self.time_cycle = false;
                    self.weather = false;
                    self.animations = true;
                    self.pending_auto_y = false;
                    self.panel_open = false;
                }
                172 => {
                    self.view_distance = 8;
                    self.lod_enabled = true;
                    self.lod_range = crate::stream::LOD_RANGE_DEFAULT;
                    self.setup_biome_view(
                        ctx,
                        Dimension::Overworld,
                        [22.0, 71.0, 183.0],
                        90.0,
                        12.0,
                        160.0,
                    );
                    self.time_of_day = 0.25;
                    self.time_cycle = false;
                    self.weather = false;
                    self.animations = true;
                    self.pending_auto_y = false;
                    self.panel_open = false;
                }
                173 => {
                    self.view_distance = 8;
                    self.lod_enabled = true;
                    self.lod_range = crate::stream::LOD_RANGE_DEFAULT;
                    self.setup_biome_view(
                        ctx,
                        Dimension::Overworld,
                        [2056.0, 68.0, -2040.0],
                        35.0,
                        12.0,
                        300.0,
                    );
                    self.time_of_day = 0.25;
                    self.time_cycle = false;
                    self.weather = false;
                    self.animations = true;
                    self.panel_open = false;
                }
                176 => {
                    self.view_distance = 8;
                    self.lod_enabled = true;
                    self.lod_range = crate::stream::LOD_RANGE_DEFAULT;
                    self.setup_biome_view(
                        ctx,
                        Dimension::Overworld,
                        [22.0, 100.0, 183.0],
                        90.0,
                        20.0,
                        700.0,
                    );
                    self.time_of_day = 0.25;
                    self.time_cycle = false;
                    self.weather = false;
                    self.animations = true;
                    self.pending_auto_y = false;
                    self.panel_open = false;
                }
                178..=186 => {
                    let (target, yaw, pitch, distance) = match stage {
                        178 => ([35.0, 66.0, 159.0], 33.0, 14.0, 24.0),
                        179 => ([2056.0, 65.0, -2041.0], 35.0, 10.0, 24.0),
                        180 => ([22.0, 71.0, 183.0], 90.0, 12.0, 180.0),
                        181 => ([2056.0, 68.0, -2040.0], 35.0, 14.0, 300.0),
                        182 => ([35.0, 66.0, 159.0], 35.0, 20.0, 150.0),
                        183 => ([22.0, 100.0, 183.0], 90.0, 20.0, 700.0),
                        184 => ([35.0, 66.0, 159.0], 33.0, 8.0, 64.0),
                        185 => ([1950.0, 72.0, -2040.0], 90.0, 8.0, 150.0),
                        _ => ([0.0, 67.0, 0.0], 35.0, 14.0, 24.0),
                    };
                    self.view_distance = 8;
                    self.lod_enabled = true;
                    self.lod_range = crate::stream::LOD_RANGE_DEFAULT;
                    self.setup_biome_view(ctx, Dimension::Overworld, target, yaw, pitch, distance);
                    self.time_of_day = 0.25;
                    self.time_cycle = false;
                    self.weather = false;
                    self.animations = true;
                    self.panel_open = false;
                    self.orbit_target = target;
                    self.orbit_goal_target = target;
                    self.orbit_yaw = yaw;
                    self.orbit_goal_yaw = yaw;
                    self.orbit_pitch = pitch;
                    self.orbit_goal_pitch = pitch;
                    self.orbit_distance = distance;
                    self.orbit_goal_distance = distance;
                    self.pending_auto_y = false;
                }
                148..=150 => {
                    let (time, target, yaw, pitch, distance) = match stage {
                        149 => (0.62, [16.0, 68.0, 177.0], 35.0, 14.0, 24.0),
                        150 => (0.25, [22.0, 193.0, 183.0], 90.0, -6.0, 90.0),
                        _ => (0.25, [22.0, 71.0, 183.0], 90.0, 10.0, 16.0),
                    };
                    self.view_distance = 8;
                    self.setup_biome_view(ctx, Dimension::Overworld, target, yaw, pitch, distance);
                    self.time_of_day = time;
                    self.time_cycle = false;
                    self.weather = false;
                    self.animations = std::env::var_os("MCSEEDR_AUTOPLAY_FREEZE").is_none();
                    self.pending_auto_y = false;
                    self.panel_open = false;
                }
                84 => {
                    if !self.world_active {
                        self.edition = Edition::Java;
                        self.version_key = "26.3".to_string();
                        self.seed_text = "dasboot".to_string();
                        self.dimension = Dimension::Overworld;
                        self.apply_world_change(ctx, false);
                    }
                    self.cache_report = Some(cache_data::panel_report());
                    self.show_panel(PanelKind::Cache);
                }
                85 => {
                    if !self.world_active {
                        self.edition = Edition::Java;
                        self.version_key = "26.3".to_string();
                        self.seed_text = "dasboot".to_string();
                        self.dimension = Dimension::Overworld;
                        self.apply_world_change(ctx, false);
                    }
                    let mut files = 0u64;
                    let mut bytes = 0u64;
                    let mut error = None;
                    for id in ["entity-capture", "atlas-cache"] {
                        match cache_data::clear_panel_category(id) {
                            Ok(cleaned) => {
                                files += cleaned.files;
                                bytes += cleaned.bytes;
                            }
                            Err(err) => error = Some(err),
                        }
                    }
                    self.cache_message = if let Some(err) = error {
                        err
                    } else {
                        format!(
                            "Cleared {} file(s), {:.1} MiB.",
                            files,
                            bytes as f64 / 1_048_576.0
                        )
                    };
                    self.cache_report = Some(cache_data::panel_report());
                    self.show_panel(PanelKind::Cache);
                }
                95..=147 | 154..=157 | 177 => self.setup_round95_stage(ctx, stage),
                91..=94 => {
                    self.panel_open = true;
                    self.edition = Edition::Java;
                    self.version_key = "26.3".to_string();
                    self.seed_text = if stage == 93 {
                        "notdasboot".to_string()
                    } else {
                        "dasboot".to_string()
                    };
                    self.dimension = Dimension::Overworld;
                    if !self.world_active && stage != 93 {
                        self.apply_world_change(ctx, false);
                    }
                    self.view_distance = 8;
                    self.time_cycle = false;
                    if self.pins.is_empty() {
                        self.pins = Self::default_spots();
                    }
                    self.show_panel(PanelKind::Pins);
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.camera_timer = 0.0;
                        autoplay.goto_step = 0;
                        autoplay.camera_resorts_before = 0;
                        autoplay.motion_frames = 0;
                    }
                }
                87..=90 => {
                    self.panel_open = true;
                    self.edition = Edition::Java;
                    self.version_key = "26.3".to_string();
                    self.seed_text = "dasboot".to_string();
                    self.dimension = Dimension::Overworld;
                    if !self.world_active {
                        self.apply_world_change(ctx, false);
                    }
                    self.view_distance = 8;
                    self.time_cycle = false;
                    if self.pins.is_empty() {
                        self.pins = Self::default_spots();
                    }
                    if stage == 89 {
                        self.show_panel(PanelKind::Nearby);
                    } else {
                        self.show_panel(PanelKind::Pins);
                    }
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.camera_timer = 0.0;
                        autoplay.goto_step = 0;
                        autoplay.camera_resorts_before = 0;
                    }
                }
                86 => {
                    if std::env::var_os("MCSEEDR_BENCH_MOBS").is_some() {
                        self.panel_open = false;
                        self.dimension = Dimension::Overworld;
                        self.edition = Edition::Java;
                        self.version_key = "26.3".to_string();
                        self.seed_text = "dasboot".to_string();
                        self.apply_world_change(ctx, false);
                        self.view_distance = 8;
                        self.time_of_day = 0.25;
                        self.time_cycle = false;
                        self.weather = false;
                        self.camera_mode = CameraMode::Orbit;
                        self.view_mode = ViewMode::Surface;
                        self.applied_cut = None;
                        self.animations = true;
                        self.orbit_target = [0.5, 67.0, 0.5];
                        self.orbit_goal_target = [0.5, 67.0, 0.5];
                        self.orbit_yaw = 0.0;
                        self.orbit_goal_yaw = 0.0;
                        self.orbit_pitch = 0.0;
                        self.orbit_goal_pitch = 0.0;
                        self.orbit_distance = 3.0;
                        self.orbit_goal_distance = 3.0;
                        self.streamer.set_ray_fixture(Vec::new());
                        self.ray_fixture_applied = true;
                        self.pending_auto_y = false;
                        let bench_kinds = [
                            "cow",
                            "pig",
                            "sheep",
                            "chicken",
                            "creeper",
                            "zombie",
                            "skeleton",
                            "villager",
                            "horse",
                            "wolf",
                            "cat",
                            "enderman",
                            "spider",
                            "slime",
                            "squid",
                            "rabbit",
                            "fox",
                            "polar_bear",
                            "panda",
                            "iron_golem",
                            "guardian",
                            "axolotl",
                            "bat",
                            "bee",
                            "parrot",
                            "dolphin",
                            "turtle",
                            "frog",
                            "goat",
                            "camel",
                            "armadillo",
                            "blaze",
                            "ghast",
                            "phantom",
                            "warden",
                        ];
                        let walking = std::env::var_os("MCSEEDR_BENCH_WALK").is_some();
                        let mut mobs = Vec::with_capacity(35);
                        for (index, kind) in bench_kinds.iter().enumerate() {
                            let column = index % 7;
                            let row = index / 7;
                            let flags = if walking {
                                mcseedr_core::ENTITY_FLAG_WALKING
                            } else {
                                0
                            };
                            mobs.push(Self::fixture_entity(
                                kind,
                                0.5 + (column as f32 - 3.0) * 1.8,
                                70.0,
                                0.5 + (row as f32 - 2.0) * 1.8,
                                (index as f32 * 37.0) % 360.0,
                                0,
                                0,
                                flags,
                                [0; 8],
                            ));
                        }
                        self.streamer.set_bench_entities(mobs);
                    } else {
                        self.view_distance = 8;
                        self.setup_biome_view(
                            ctx,
                            Dimension::Overworld,
                            [22.0, 71.0, 183.0],
                            90.0,
                            10.0,
                            16.0,
                        );
                        self.time_of_day = 0.25;
                        self.time_cycle = false;
                        self.weather = false;
                        self.animations = true;
                        self.pending_auto_y = false;
                        self.panel_open = false;
                        self.streamer.set_fixture_entities(Vec::new());
                    }
                }
                151..=153 => {
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.hunt_step = 0;
                        autoplay.hunt_timer = 0.0;
                    }
                    self.edition = Edition::Java;
                    self.version_key = if stage == 153 {
                        famous::FAMOUS_SEEDS[0].driven_version.to_string()
                    } else {
                        "26.3".to_string()
                    };
                    self.seed_text = "dasboot".to_string();
                    self.dimension = Dimension::Overworld;
                    self.view_distance = 8;
                    self.time_of_day = 0.25;
                    self.time_cycle = false;
                    self.weather = false;
                    self.animations = true;
                    self.view_mode = ViewMode::Surface;
                    self.applied_cut = None;
                    self.camera_mode = CameraMode::Orbit;
                    self.iso_enabled = false;
                    if stage == 153 {
                        self.seed_text = famous::FAMOUS_SEEDS[0].seed.to_string();
                        self.famous_active = Some((0, 0));
                        self.apply_world_change(ctx, false);
                        self.jump_to_structure(Dimension::Overworld, 116.0, -31.0, None, ctx);
                        self.orbit_distance = 48.0;
                        self.orbit_goal_distance = 48.0;
                        self.orbit_yaw = 35.0;
                        self.orbit_goal_yaw = 35.0;
                        self.orbit_pitch = 28.0;
                        self.orbit_goal_pitch = 28.0;
                        self.view_distance = 10;
                        self.pending_auto_y = true;
                        self.map_relief = true;
                        self.map_contours = false;
                        self.map_markers = true;
                        self.refresh_map_key(ctx);
                        self.panel_open = false;
                        if self.is_terrain_version() {
                            self.show_panel(PanelKind::SeedHunt);
                        } else {
                            self.show_panel(PanelKind::Biomes);
                        }
                    } else {
                        self.apply_world_change(ctx, false);
                        self.show_panel(PanelKind::SeedHunt);
                        self.hunt_seed = "dasboot".to_string();
                        self.hunt_radius = 2048.0;
                        self.hunt_history.clear();
                        self.hunt_note.clear();
                        self.hunt_error = None;
                        self.famous_active = None;
                    }
                    self.reset_visual_stage();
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
            let shot_done = self
                .autoplay
                .as_ref()
                .is_some_and(|autoplay| autoplay.visual_step > 0);
            if !shot_done
                && (timer >= 8.0 || (settled && timer >= 2.0))
                && self.screenshot_rx.is_none()
                && !self.screenshot_busy
            {
                self.request_view_screenshot(ctx);
                if let Some(autoplay) = &mut self.autoplay {
                    autoplay.visual_step = 1;
                }
            }
            let already = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.goto_step)
                .unwrap_or(1);
            let settled = self.stream_status.near_loaded == self.stream_status.near_total
                && self.stream_status.near_total > 0
                && self.stream_status.lod_loaded == self.stream_status.lod_total;
            if ((settled && timer >= 5.0) || timer >= 28.0) && already == 0 {
                let stats = self
                    .gpu_stats
                    .lock()
                    .map(|stats| stats.clone())
                    .unwrap_or_default();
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
                    let normal_entities = self.autoplay_entities;
                    let normal_extra = self.autoplay_entity_chunk.is_some();
                    eprintln!(
                        "AUTOPLAY NORMAL saved_seed_loaded autoplay_entities={} test_chunks={} check={}",
                        normal_entities,
                        normal_extra,
                        if !normal_entities && !normal_extra {
                            "PASS"
                        } else {
                            "FAIL"
                        }
                    );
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
                if self
                    .saved_seeds
                    .entries
                    .first()
                    .is_some_and(|entry| entry.name == "Autoplay Batch")
                {
                    self.saved_seeds.remove(0);
                    self.persist_saved_seeds();
                }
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
                            let slot_count = atlas
                                .entity_mask
                                .iter()
                                .map(|word| word.count_ones())
                                .sum::<u32>();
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
                    } else if timer >= 12.0 {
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
                        && self.stream_status.near_total > 0
                        && self.stream_status.near_loaded >= self.stream_status.near_total
                        && self.stream_status.lod_loaded >= self.stream_status.lod_total
                        && source.contains("26.3");
                    if ready {
                        let atlas_b = self.atlas.as_ref().map(|atlas| atlas.id).unwrap_or(0);
                        let entity_b = self
                            .atlas
                            .as_ref()
                            .map(|atlas| {
                                atlas
                                    .entity_mask
                                    .iter()
                                    .map(|word| word.count_ones())
                                    .sum::<u32>()
                            })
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
                        self.animations = false;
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
                        self.pending_auto_y = false;
                        step = 5;
                        timer = 0.0;
                    } else if timer >= 12.0 {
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
                5 if timer >= 1.0 && self.camera_settled() => {
                    if let Ok(mut readback) = self.gpu_readback.lock() {
                        readback.request();
                    }
                    step = 3;
                    timer = 0.0;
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
        if (20..=45).contains(&stage)
            || matches!(stage, 50..=86)
            || matches!(stage, 148..=153)
            || matches!(stage, 158..=170 | 174 | 175)
            || matches!(stage, 172..=186)
        {
            let name = AUTOPLAY_STAGES[stage].0;
            if matches!(stage, 158..=170 | 174 | 175) && !matches!(stage, 159 | 170 | 174 | 175) {
                let (target, yaw, pitch, distance) = match stage {
                    160 => ([40.5, 63.45, 40.5], 35.0, 8.0, 10.0),
                    161 => ([-3336.5, 63.0, -5896.5], 35.0, 10.0, 8.0),
                    162 => ([-56.5, 63.2, 13128.5], 35.0, 7.0, 11.0),
                    163 => ([-1016.5, 64.0, -1528.5], 35.0, 18.0, 32.0),
                    164 => ([2068.0, 63.45, -2037.0], 35.0, 8.0, 10.0),
                    165 => ([2068.0, 63.45, -2037.0], 35.0, 8.0, 10.0),
                    166 => ([2068.0, 63.45, -2037.0], 35.0, 8.0, 10.0),
                    167 => ([-64.0, 63.3, 13120.0], 40.0, 22.0, 10.0),
                    168 | 169 => ([2069.5, 63.05, -2038.0], 30.0, 4.0, 6.0),
                    _ => ([2068.0, 63.45, -2037.0], 32.0, 8.0, 9.0),
                };
                self.camera_mode = CameraMode::Orbit;
                self.orbit_target = target;
                self.orbit_goal_target = target;
                self.orbit_yaw = yaw;
                self.orbit_goal_yaw = yaw;
                self.orbit_pitch = pitch;
                self.orbit_goal_pitch = pitch;
                self.orbit_distance = distance;
                self.orbit_goal_distance = distance;
                self.pending_auto_y = false;
            }
            if matches!(stage, 164..=166) {
                self.time_of_day = match stage {
                    164 => 0.52,
                    165 => 0.78,
                    _ => 0.25,
                };
                self.weather = stage == 166;
                self.time_cycle = false;
                self.animations = true;
            }
            if stage == 159 {
                self.camera_mode = CameraMode::Fly;
                self.fly_no_clip = true;
                self.fly_pos = [2068.0, 62.45, -2035.0];
                self.fly_yaw = 35.0;
                self.fly_pitch = -3.0;
                self.pending_auto_y = false;
            }
            if stage == 170 {
                self.camera_mode = CameraMode::Fly;
                self.fly_no_clip = true;
                self.fly_pos = [-52.0, 62.45, 13133.0];
                self.fly_yaw = 35.0;
                self.fly_pitch = -3.0;
                self.pending_auto_y = false;
            }
            if stage == 174 {
                self.camera_mode = CameraMode::Fly;
                self.fly_no_clip = true;
                self.fly_pos = [40.5, 62.45, 40.5];
                self.fly_yaw = 35.0;
                self.fly_pitch = -3.0;
                self.pending_auto_y = false;
            }
            if stage == 175 {
                self.camera_mode = CameraMode::Fly;
                self.fly_no_clip = true;
                self.fly_pos = [-3336.5, 62.45, -5896.5];
                self.fly_yaw = 35.0;
                self.fly_pitch = -2.0;
                self.pending_auto_y = false;
            }
            if stage == 50 {
                self.view_distance = 8;
                self.camera_mode = CameraMode::Fly;
                self.fly_no_clip = true;
                self.fly_pos = [-1272.5, 150.0, -1784.5];
                self.fly_yaw = 35.0;
                self.fly_pitch = -12.0;
                self.pending_auto_y = false;
            }
            if stage == 51 {
                self.view_distance = 8;
                self.orbit_target = [45.0, 64.5, 163.5];
                self.orbit_goal_target = [45.0, 64.5, 163.5];
                self.orbit_yaw = 25.0;
                self.orbit_goal_yaw = 25.0;
                self.orbit_pitch = 18.0;
                self.orbit_goal_pitch = 18.0;
                self.orbit_distance = 115.0;
                self.orbit_goal_distance = 115.0;
                self.pending_auto_y = false;
            }
            if stage == 36 {
                self.iso_enabled = true;
                self.iso_target = [35.0, 68.0, 159.0];
                self.iso_goal_target = [35.0, 68.0, 159.0];
                self.iso_yaw = ISO_DEFAULT_YAW;
                self.iso_goal_yaw = ISO_DEFAULT_YAW;
                self.iso_pitch = ISO_DEFAULT_PITCH;
                self.iso_goal_pitch = ISO_DEFAULT_PITCH;
                self.iso_scale = 30.0;
                self.iso_goal_scale = 30.0;
            }
            if stage == 40 {
                self.orbit_target = [2056.5, 68.0, -2040.5];
                self.orbit_goal_target = [2056.5, 68.0, -2040.5];
                self.orbit_yaw = 35.0;
                self.orbit_goal_yaw = 35.0;
                self.orbit_pitch = 18.0;
                self.orbit_goal_pitch = 18.0;
                self.orbit_distance = 30.0;
                self.orbit_goal_distance = 30.0;
                self.pending_auto_y = false;
            }
            if stage == 52 {
                self.orbit_target = [35.0, 66.5, 159.0];
                self.orbit_goal_target = [35.0, 66.5, 159.0];
                self.orbit_yaw = 25.0;
                self.orbit_goal_yaw = 25.0;
                self.orbit_pitch = 24.0;
                self.orbit_goal_pitch = 24.0;
                self.orbit_distance = 12.0;
                self.orbit_goal_distance = 12.0;
                self.pending_auto_y = false;
            }
            if stage == 53 {
                self.orbit_target = [28.0, 68.0, 186.0];
                self.orbit_goal_target = [28.0, 68.0, 186.0];
                self.orbit_yaw = 35.0;
                self.orbit_goal_yaw = 35.0;
                self.orbit_pitch = 18.0;
                self.orbit_goal_pitch = 18.0;
                self.orbit_distance = 12.0;
                self.orbit_goal_distance = 12.0;
                self.pending_auto_y = false;
            }
            if stage == 55 {
                self.orbit_target = [164.0, 65.5, 7.0];
                self.orbit_goal_target = [164.0, 65.5, 7.0];
                self.orbit_yaw = 35.0;
                self.orbit_goal_yaw = 35.0;
                self.orbit_pitch = 24.0;
                self.orbit_goal_pitch = 24.0;
                self.orbit_distance = 12.0;
                self.orbit_goal_distance = 12.0;
                self.pending_auto_y = false;
            }
            if stage == 56 {
                self.orbit_target = [409.0, 93.0, 2993.0];
                self.orbit_goal_target = [409.0, 93.0, 2993.0];
                self.orbit_yaw = 35.0;
                self.orbit_goal_yaw = 35.0;
                self.orbit_pitch = 12.0;
                self.orbit_goal_pitch = 12.0;
                self.orbit_distance = 6.5;
                self.orbit_goal_distance = 6.5;
                self.pending_auto_y = false;
            }
            if stage == 57 {
                self.orbit_target = [389.0, 101.0, 3026.0];
                self.orbit_goal_target = [389.0, 101.0, 3026.0];
                self.orbit_yaw = 35.0;
                self.orbit_goal_yaw = 35.0;
                self.orbit_pitch = 55.0;
                self.orbit_goal_pitch = 55.0;
                self.orbit_distance = 5.0;
                self.orbit_goal_distance = 5.0;
                self.pending_auto_y = false;
            }
            if stage == 31 {
                let target = [45.0, 64.5, 163.5];
                let yaw = 25.0;
                let pitch = 24.0;
                let distance = 11.0;
                self.orbit_target = target;
                self.orbit_goal_target = target;
                self.orbit_yaw = yaw;
                self.orbit_goal_yaw = yaw;
                self.orbit_pitch = pitch;
                self.orbit_goal_pitch = pitch;
                self.orbit_distance = distance;
                self.orbit_goal_distance = distance;
                self.pending_auto_y = false;
            }
            if matches!(stage, 148..=150) {
                let (time, target, yaw, pitch, distance) = match stage {
                    149 => (0.62, [16.0, 68.0, 177.0], 35.0, 14.0, 24.0),
                    150 => (0.25, [22.0, 193.0, 183.0], 90.0, -6.0, 90.0),
                    _ => (0.25, [22.0, 71.0, 183.0], 90.0, 10.0, 16.0),
                };
                if self.pending_auto_y
                    || self.orbit_goal_target != target
                    || self.orbit_goal_yaw != yaw
                    || self.orbit_goal_pitch != pitch
                    || self.orbit_goal_distance != distance
                {
                    self.orbit_target = target;
                    self.orbit_goal_target = target;
                    self.orbit_yaw = yaw;
                    self.orbit_goal_yaw = yaw;
                    self.orbit_pitch = pitch;
                    self.orbit_goal_pitch = pitch;
                    self.orbit_distance = distance;
                    self.orbit_goal_distance = distance;
                    self.pending_auto_y = false;
                }
                if self.time_of_day != time {
                    self.time_of_day = time;
                }
            }
            if matches!(stage, 151..=152) {
                let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1);
                let (mut step, mut timer) = self
                    .autoplay
                    .as_ref()
                    .map(|autoplay| (autoplay.hunt_step, autoplay.hunt_timer))
                    .unwrap_or((0, 0.0));
                timer += dt;
                if step == 0 {
                    let entry = self.current_entry();
                    let (available, _) = self.available_structures(entry);
                    let offered: Vec<StructureKind> = available
                        .into_iter()
                        .filter(|kind| !kind.is_world_spawn())
                        .collect();
                    if !offered.is_empty() {
                        self.hunt_kind = if offered.contains(&StructureKind::Village) {
                            StructureKind::Village
                        } else {
                            offered[0]
                        };
                        self.execute_hunt_search();
                        step = 1;
                        timer = 0.0;
                    }
                }
                if step == 1 && !self.hunt_running && !self.hunt_history.is_empty() {
                    if stage == 152 {
                        let first = self
                            .hunt_history
                            .first()
                            .and_then(|result| result.rows.first())
                            .cloned();
                        if let Some(row) = first {
                            self.jump_to_structure(
                                row.dimension,
                                row.x as f64 + 0.5,
                                row.z as f64 + 0.5,
                                None,
                                ctx,
                            );
                            self.show_panel(PanelKind::SeedHunt);
                            self.orbit_distance = 48.0;
                            self.orbit_goal_distance = 48.0;
                            self.orbit_yaw = 35.0;
                            self.orbit_goal_yaw = 35.0;
                            self.orbit_pitch = 28.0;
                            self.orbit_goal_pitch = 28.0;
                            step = 2;
                            timer = 0.0;
                        } else {
                            step = 3;
                        }
                    } else {
                        step = 3;
                    }
                }
                if step == 2 && timer >= 2.5 {
                    step = 3;
                }
                if let Some(autoplay) = &mut self.autoplay {
                    autoplay.hunt_step = step;
                    autoplay.hunt_timer = timer;
                }
            }
            if stage == 153
                && !self.pending_start_load
                && !self.textures_loading()
                && self.world_active
            {
                let need_jump = (self.orbit_goal_target[0] - 116.0).abs() > 1.0
                    || (self.orbit_goal_target[2] + 31.0).abs() > 1.0;
                if need_jump {
                    self.jump_to_structure(Dimension::Overworld, 116.0, -31.0, None, ctx);
                    self.show_panel(PanelKind::SeedHunt);
                    self.orbit_distance = 48.0;
                    self.orbit_goal_distance = 48.0;
                    self.orbit_yaw = 35.0;
                    self.orbit_goal_yaw = 35.0;
                    self.orbit_pitch = 28.0;
                    self.orbit_goal_pitch = 28.0;
                    self.pending_auto_y = true;
                }
            }
            if stage == 58 {
                let world_mob = std::env::var_os("MCSEEDR_RAY_WORLD_MOB").is_some();
                if !self.ray_fixture_applied {
                    if std::env::var_os("MCSEEDR_END_PORTAL_ROOM").is_some() {
                        self.streamer.set_ray_fixture(Vec::new());
                        if self.apply_end_portal_room_fixture() {
                            self.ray_fixture_applied = true;
                        }
                    } else if world_mob {
                        self.streamer.set_ray_fixture(Vec::new());
                        self.ray_fixture_applied = true;
                    } else {
                        self.apply_ray_autoplay_fixture();
                    }
                }
                if !world_mob && !matches!(self.streamer.active_seed(), Some((_, Dimension::End))) {
                    self.dimension = Dimension::End;
                    self.apply_world_change(ctx, true);
                    self.ray_fixture_applied = false;
                    self.apply_ray_autoplay_fixture();
                }
                let ray_mobs = std::env::var_os("MCSEEDR_RAY_MOBS").is_some();
                let target = if world_mob {
                    [
                        env_f32("MCSEEDR_RAY_WORLD_X", 355.5),
                        env_f32("MCSEEDR_RAY_WORLD_Y", 101.5),
                        env_f32("MCSEEDR_RAY_WORLD_Z", 3001.5),
                    ]
                } else if ray_mobs {
                    [8.0, 67.8, 8.0]
                } else {
                    [8.0, 64.5, 8.0]
                };
                let lichen =
                    std::env::var("MCSEEDR_RAY_EMITTER").ok().as_deref() == Some("glow_lichen");
                let yaw = if world_mob {
                    env_f32("MCSEEDR_RAY_WORLD_YAW", 0.0)
                } else if lichen {
                    135.0
                } else {
                    180.0
                };
                let pitch = if world_mob {
                    env_f32("MCSEEDR_RAY_WORLD_PITCH", 0.0)
                } else if lichen {
                    24.0
                } else {
                    10.0
                };
                let distance = if world_mob {
                    env_f32("MCSEEDR_RAY_WORLD_DISTANCE", 3.0)
                } else if ray_mobs {
                    13.0
                } else {
                    16.0
                };
                self.orbit_target = target;
                self.orbit_goal_target = target;
                self.orbit_yaw = yaw;
                self.orbit_goal_yaw = yaw;
                self.orbit_pitch = pitch;
                self.orbit_goal_pitch = pitch;
                self.orbit_distance = distance;
                self.orbit_goal_distance = distance;
                self.pending_auto_y = false;
            }
            if stage == 59 || stage == 60 {
                let (yaw, pitch, distance) = if stage == 59 {
                    (94.0, 27.0, 22.0)
                } else {
                    (-49.4, 0.0, 9.2)
                };
                let target = if stage == 59 {
                    [-1002.0, 70.0, -233.0]
                } else {
                    [-1040.0, 74.0, -225.0]
                };
                self.view_distance = 8;
                self.orbit_target = target;
                self.orbit_goal_target = target;
                self.orbit_yaw = yaw;
                self.orbit_goal_yaw = yaw;
                self.orbit_pitch = pitch;
                self.orbit_goal_pitch = pitch;
                self.orbit_distance = distance;
                self.orbit_goal_distance = distance;
                self.pending_auto_y = false;
            }
            if matches!(stage, 172 | 173 | 176 | 178..=186) {
                let (target, yaw, pitch, distance) = match stage {
                    173 => ([2056.0, 68.0, -2040.0], 35.0, 12.0, 300.0),
                    176 => ([22.0, 100.0, 183.0], 90.0, 20.0, 700.0),
                    178 => ([35.0, 66.0, 159.0], 33.0, 14.0, 24.0),
                    179 => ([2056.0, 65.0, -2041.0], 35.0, 10.0, 24.0),
                    180 => ([22.0, 71.0, 183.0], 90.0, 12.0, 180.0),
                    181 => ([2056.0, 68.0, -2040.0], 35.0, 14.0, 300.0),
                    182 => ([35.0, 66.0, 159.0], 35.0, 20.0, 150.0),
                    183 => ([22.0, 100.0, 183.0], 90.0, 20.0, 700.0),
                    184 => ([35.0, 66.0, 159.0], 33.0, 8.0, 64.0),
                    185 => ([1950.0, 72.0, -2040.0], 90.0, 8.0, 150.0),
                    186 => ([0.0, 67.0, 0.0], 35.0, 14.0, 24.0),
                    _ => ([22.0, 71.0, 183.0], 90.0, 12.0, 160.0),
                };
                if self.orbit_goal_target[0] != target[0]
                    || self.orbit_goal_target[2] != target[2]
                    || self.orbit_goal_yaw != yaw
                    || self.orbit_goal_pitch != pitch
                    || self.orbit_goal_distance != distance
                {
                    self.view_distance = 8;
                    self.lod_enabled = true;
                    self.orbit_target = target;
                    self.orbit_goal_target = target;
                    self.orbit_yaw = yaw;
                    self.orbit_goal_yaw = yaw;
                    self.orbit_pitch = pitch;
                    self.orbit_goal_pitch = pitch;
                    self.orbit_distance = distance;
                    self.orbit_goal_distance = distance;
                    self.pending_auto_y = stage != 176 && !(178..=186).contains(&stage);
                }
            }
            if (61..=63).contains(&stage) {
                let (time, yaw, pitch, distance) = match stage {
                    61 => (0.25, 35.0, 14.0, 24.0),
                    62 => (0.62, 35.0, 14.0, 24.0),
                    _ => (0.25, 20.0, -4.0, 16.0),
                };
                let target = if stage == 62 {
                    [16.0, 68.0, 177.0]
                } else {
                    [22.0, 71.0, 183.0]
                };
                self.view_distance = 8;
                self.time_of_day = time;
                self.orbit_target = target;
                self.orbit_goal_target = target;
                self.orbit_yaw = yaw;
                self.orbit_goal_yaw = yaw;
                self.orbit_pitch = pitch;
                self.orbit_goal_pitch = pitch;
                self.orbit_distance = distance;
                self.orbit_goal_distance = distance;
                self.pending_auto_y = false;
            }
            if (72..=75).contains(&stage) {
                let (target, yaw, pitch, distance) = match stage {
                    72 | 73 => ([22.0, 71.0, 183.0], 90.0, 10.0, 16.0),
                    _ => ([28.0, 68.0, 186.0], 35.0, 18.0, 12.0),
                };
                self.view_distance = 8;
                self.time_of_day = std::env::var("MCSEEDR_AUTOPLAY_TIME")
                    .ok()
                    .and_then(|v| v.parse::<f32>().ok())
                    .unwrap_or(0.25);
                self.weather = false;
                self.time_cycle = false;
                self.animations = true;
                self.orbit_target = target;
                self.orbit_goal_target = target;
                self.orbit_yaw = yaw;
                self.orbit_goal_yaw = yaw;
                self.orbit_pitch = pitch;
                self.orbit_goal_pitch = pitch;
                self.orbit_distance = distance;
                self.orbit_goal_distance = distance;
                self.pending_auto_y = false;
            }
            if (76..=83).contains(&stage) {
                let (target, yaw, pitch, distance) = match stage {
                    76 => ([2070.0, 63.7, -2043.5], 35.0, 26.0, 7.5),
                    77 => ([2070.5, 64.4, -2046.0], 35.0, 20.0, 6.2),
                    78 => ([2069.2, 62.3, -2035.8], 35.0, 18.0, 6.5),
                    79 => ([2068.0, 61.2, -2036.2], 55.0, 10.0, 3.8),
                    81 | 82 => ([2073.0, 65.0, -2045.0], 35.0, 26.0, 7.8),
                    83 => ([2070.5, 64.35, -2046.0], 35.0, 20.0, 4.2),
                    _ => ([2070.0, 63.9, -2044.2], 35.0, 26.0, 7.8),
                };
                self.view_distance = 8;
                self.time_of_day = std::env::var("MCSEEDR_AUTOPLAY_TIME")
                    .ok()
                    .and_then(|v| v.parse::<f32>().ok())
                    .unwrap_or(0.25);
                self.weather = false;
                self.time_cycle = false;
                self.animations = true;
                self.camera_mode = CameraMode::Orbit;
                self.orbit_target = target;
                self.orbit_goal_target = target;
                self.orbit_yaw = yaw;
                self.orbit_goal_yaw = yaw;
                self.orbit_pitch = pitch;
                self.orbit_goal_pitch = pitch;
                self.orbit_distance = distance;
                self.orbit_goal_distance = distance;
                self.pending_auto_y = false;
            }
            if (64..=71).contains(&stage) {
                let (time, yaw, pitch, distance, target) = match stage {
                    64 => (0.62, 35.0, 14.0, 24.0, [16.0, 68.0, 177.0]),
                    65 => (0.25, 90.0, 10.0, 16.0, [22.0, 71.0, 183.0]),
                    66 => (0.50, 90.0, 10.0, 16.0, [22.0, 71.0, 183.0]),
                    67 => (0.62, 90.0, 10.0, 16.0, [22.0, 71.0, 183.0]),
                    68 => (0.74, 90.0, 10.0, 16.0, [22.0, 71.0, 183.0]),
                    69 => (0.25, 0.0, 0.0, 4.0, [30.0, 194.0, 194.0]),
                    70 => (0.25, 20.0, -4.0, 16.0, [22.0, 71.0, 183.0]),
                    _ => (0.25, 35.0, 14.0, 24.0, [22.0, 71.0, 183.0]),
                };
                self.view_distance = 8;
                self.time_of_day = time;
                self.weather = false;
                self.time_cycle = false;
                self.animations =
                    stage != 69 && std::env::var_os("MCSEEDR_AUTOPLAY_FREEZE").is_none();
                self.orbit_target = target;
                self.orbit_goal_target = target;
                self.orbit_yaw = yaw;
                self.orbit_goal_yaw = yaw;
                self.orbit_pitch = pitch;
                self.orbit_goal_pitch = pitch;
                self.orbit_distance = distance;
                self.orbit_goal_distance = distance;
                self.pending_auto_y = false;
            }
            if matches!(stage, 76..=83) && !self.round82_fixture_applied {
                self.apply_round82_fixture();
            }
            if matches!(stage, 76..=83) {
                self.show_panel(PanelKind::Display);
            }
            let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1);
            let mut step = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.visual_step)
                .unwrap_or(0);
            let mut timer = self
                .autoplay
                .as_ref()
                .map(|autoplay| autoplay.visual_timer)
                .unwrap_or(0.0);
            timer += dt;
            if stage == 50 && std::env::var_os("MCSEEDR_CACHE_BENCH").is_some() {
                timer = 0.0;
            }
            let settled = self.stream_status.near_loaded > 0
                && self.stream_status.near_loaded >= self.stream_status.near_total
                && self.stream_status.lod_loaded >= self.stream_status.lod_total;
            let world_mob = std::env::var_os("MCSEEDR_RAY_WORLD_MOB").is_some();
            let ready = if stage == 58
                && !world_mob
                && !matches!(self.streamer.active_seed(), Some((_, Dimension::End)))
            {
                false
            } else if matches!(stage, 148..=150) {
                (settled && !self.stream_status.busy) || timer >= 30.0
            } else if matches!(stage, 172 | 173 | 176 | 178..=186) {
                (settled && !self.stream_status.busy) || timer >= 90.0
            } else if matches!(stage, 158..=170 | 174 | 175) {
                (settled && !self.stream_status.busy) || timer >= 28.0
            } else if matches!(stage, 151..=153) {
                if stage == 153 && !self.world_active {
                    (!self.map.loading && self.map.texture.is_some()) || timer >= 20.0
                } else {
                    let hunt_done = stage == 153
                        || self
                            .autoplay
                            .as_ref()
                            .is_some_and(|autoplay| autoplay.hunt_step >= 3);
                    (hunt_done && settled && !self.stream_status.busy) || timer >= 75.0
                }
            } else {
                settled
                    || timer
                        >= if stage == 50 {
                            45.0
                        } else if stage == 51 {
                            22.0
                        } else if stage == 54 {
                            140.0
                        } else if matches!(stage, 37..=45) {
                            if self.lod_enabled { 90.0 } else { 18.0 }
                        } else if matches!(
                            stage,
                            72 | 73
                                | 74
                                | 75
                                | 76
                                | 77
                                | 78
                                | 79
                                | 80
                                | 27
                                | 28
                                | 36
                                | 52
                                | 53
                                | 55
                                | 56
                                | 57
                                | 58
                                | 59
                                | 60
                                | 61
                                | 62
                                | 63
                                | 64
                                | 65
                                | 66
                                | 67
                                | 68
                                | 69
                                | 70
                                | 71
                                | 148
                                | 149
                                | 150
                        ) {
                            30.0
                        } else if stage == 25 {
                            10.5
                        } else if stage == 31 {
                            12.0
                        } else {
                            7.5
                        }
            };
            if step == 0
                && timer >= 2.0
                && ready
                && self.screenshot_rx.is_none()
                && !self.screenshot_busy
            {
                self.request_view_screenshot(ctx);
                step = 1;
                timer = 0.0;
            }
            if step == 1 && timer >= 0.4 && self.screenshot_rx.is_none() && !self.screenshot_busy {
                let message = self.screenshot_message.clone().unwrap_or_default();
                let pass = message.starts_with("Screenshot saved:");
                if matches!(stage, 50 | 51)
                    && pass
                    && let Some(autoplay) = &mut self.autoplay
                {
                    autoplay.frames.clear();
                }
                eprintln!(
                    "AUTOPLAY VIEW name={} dim={:?} time={:.2} weather={} view_distance={} near={}/{} lod={}/{} target={:?} yaw={:.0} pitch={:.0} screenshot={:?} check={}",
                    name,
                    self.dimension,
                    self.time_of_day,
                    self.weather,
                    self.view_distance,
                    self.stream_status.near_loaded,
                    self.stream_status.near_total,
                    self.stream_status.lod_loaded,
                    self.stream_status.lod_total,
                    self.orbit_target,
                    self.orbit_yaw,
                    self.orbit_pitch,
                    message,
                    if pass { "PASS" } else { "FAIL" }
                );
                if self.iso_enabled {
                    eprintln!(
                        "AUTOPLAY ISO stage={} enabled={} target={:?} yaw={:.1} pitch={:.1} scale={:.1} eye={:?} ortho=true check={}",
                        stage,
                        self.iso_enabled,
                        self.iso_target,
                        self.iso_yaw,
                        self.iso_pitch,
                        self.iso_scale,
                        self.iso_eye(),
                        if pass { "PASS" } else { "FAIL" }
                    );
                }
                if matches!(stage, 38..=40 | 42)
                    && let Ok(mut readback) = self.gpu_readback.lock()
                {
                    readback.request();
                }
                step = 2;
                timer = 0.0;
            }
            if step == 1 && timer >= 4.0 {
                eprintln!(
                    "AUTOPLAY VIEW name={} screenshot timeout near={}/{} message={:?} check=FAIL",
                    name,
                    self.stream_status.near_loaded,
                    self.stream_status.near_total,
                    self.screenshot_message
                );
                step = 2;
            }
            let ray_motion = stage == 58 && std::env::var_os("MCSEEDR_RAY_MOTION").is_some();
            if (matches!(stage, 76 | 77 | 81) || ray_motion)
                && step == 2
                && timer >= 0.55
                && self.screenshot_rx.is_none()
                && !self.screenshot_busy
            {
                self.request_view_screenshot(ctx);
                step = 3;
                timer = 0.0;
            }
            if (matches!(stage, 76 | 77 | 81) || ray_motion)
                && step == 3
                && timer >= 0.4
                && self.screenshot_rx.is_none()
                && !self.screenshot_busy
            {
                let message = self.screenshot_message.clone().unwrap_or_default();
                let pass = message.starts_with("Screenshot saved:");
                eprintln!(
                    "AUTOPLAY VIEW name={} shot=second screenshot={:?} check={}",
                    name,
                    message,
                    if pass { "PASS" } else { "FAIL" }
                );
                step = 4;
                timer = 0.0;
            }
            if step == 2 && matches!(stage, 38..=40 | 42) {
                let result = self
                    .gpu_readback
                    .lock()
                    .ok()
                    .and_then(|mut readback| readback.take_result());
                if let Some(result) = result {
                    let target = self.orbit_target;
                    let tx = target[0].floor() as i32;
                    let ty = target[1].floor() as i32;
                    let tz = target[2].floor() as i32;
                    let biome = self.streamer.biome_entry_at(tx, ty, tz).map(|entry| {
                        (
                            entry.name.clone(),
                            entry.grass_at(tx, tz),
                            entry.foliage_tint,
                        )
                    });
                    match result {
                        Ok(image) => {
                            if let Some((biome_name, grass, foliage)) = biome {
                                let (pixels, obs_rg, obs_bg) = analyze_biome_tint(&image);
                                let grass_rg = grass[0] as f64 / grass[1].max(1) as f64;
                                let grass_bg = grass[2] as f64 / grass[1].max(1) as f64;
                                let foliage_rg = foliage[0] as f64 / foliage[1].max(1) as f64;
                                let foliage_bg = foliage[2] as f64 / foliage[1].max(1) as f64;
                                let grass_diff =
                                    (obs_rg - grass_rg).abs() + (obs_bg - grass_bg).abs();
                                let foliage_diff =
                                    (obs_rg - foliage_rg).abs() + (obs_bg - foliage_bg).abs();
                                let diff = grass_diff.min(foliage_diff);
                                let pass = pixels > 2000 && diff <= 0.17;
                                let source = if grass_diff <= foliage_diff {
                                    "grass"
                                } else {
                                    "foliage"
                                };
                                eprintln!(
                                    "AUTOPLAY TINT name={} biome={} pixels={} observed_rg={:.3} observed_bg={:.3} grass={:?} foliage={:?} diff={:.3} source={} check={}",
                                    name,
                                    biome_name,
                                    pixels,
                                    obs_rg,
                                    obs_bg,
                                    grass,
                                    foliage,
                                    diff,
                                    source,
                                    if pass { "PASS" } else { "FAIL" }
                                );
                            } else {
                                eprintln!(
                                    "AUTOPLAY TINT name={} biome=unknown pixels=0 check=FAIL",
                                    name
                                );
                            }
                        }
                        Err(err) => {
                            eprintln!(
                                "AUTOPLAY TINT name={} readback_error={err} check=FAIL",
                                name
                            );
                        }
                    }
                    step = 3;
                    timer = 0.0;
                } else if timer >= 4.0 {
                    eprintln!("AUTOPLAY TINT name={} readback_timeout check=FAIL", name);
                    step = 3;
                    timer = 0.0;
                }
            }
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.visual_step = step;
                autoplay.visual_timer = timer;
            }
        }
        if stage == 46 {
            let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1);
            let (mut step, mut timer, mut ok, mut min_seen) = self
                .autoplay
                .as_ref()
                .map(|autoplay| {
                    (
                        autoplay.chunk_step,
                        autoplay.chunk_timer,
                        autoplay.chunk_ok,
                        autoplay.chunk_min_settle,
                    )
                })
                .unwrap_or((5, 0.0, 0, 1.0));
            timer += dt;
            let stats = self
                .gpu_stats
                .lock()
                .map(|stats| stats.clone())
                .unwrap_or_default();
            match step {
                0 => {
                    let enough =
                        stats.animating_chunks >= 4 || (timer >= 8.0 && stats.animating_chunks > 0);
                    if enough {
                        self.request_view_screenshot(ctx);
                        min_seen = min_seen.min(stats.min_settle);
                        eprintln!(
                            "AUTOPLAY CHUNKANIM shot=start animating={} leaving={} min_settle={:.2} near={}/{} screenshot_requested=true",
                            stats.animating_chunks,
                            stats.leaving_chunks,
                            stats.min_settle,
                            self.stream_status.near_loaded,
                            self.stream_status.near_total
                        );
                        step = 1;
                        timer = 0.0;
                    } else if timer >= 14.0 {
                        eprintln!(
                            "AUTOPLAY CHUNKANIM shot=start error=no_animating_chunk check=FAIL"
                        );
                        step = 5;
                    }
                }
                1 => {
                    if timer >= 0.04 && self.screenshot_rx.is_none() && !self.screenshot_busy {
                        let message = self.screenshot_message.clone().unwrap_or_default();
                        let saved = message.starts_with("Screenshot saved:");
                        if ok & 1 == 0 {
                            if saved {
                                ok |= 1;
                            }
                            eprintln!(
                                "AUTOPLAY CHUNKANIM shot=start saved={} message={:?} check={}",
                                saved,
                                message,
                                if saved { "PASS" } else { "FAIL" }
                            );
                        }
                        if stats.animating_chunks >= 4 && stats.min_settle < 0.9 && timer >= 0.08 {
                            self.request_view_screenshot(ctx);
                            min_seen = min_seen.min(stats.min_settle);
                            ok |= 2;
                            eprintln!(
                                "AUTOPLAY CHUNKANIM shot=motion animating={} leaving={} min_settle={:.2} near={}/{} screenshot_requested=true",
                                stats.animating_chunks,
                                stats.leaving_chunks,
                                stats.min_settle,
                                self.stream_status.near_loaded,
                                self.stream_status.near_total
                            );
                            step = 2;
                            timer = 0.0;
                        } else if timer >= 1.5 {
                            eprintln!(
                                "AUTOPLAY CHUNKANIM shot=motion error=no_motion animating={} min_settle={:.2} check=FAIL",
                                stats.animating_chunks, stats.min_settle
                            );
                            step = 3;
                            timer = 0.0;
                        }
                    } else if timer >= 4.0 {
                        eprintln!("AUTOPLAY CHUNKANIM shot=start error=timeout check=FAIL");
                        step = 5;
                    }
                }
                2 => {
                    if self.screenshot_rx.is_none() && !self.screenshot_busy {
                        let message = self.screenshot_message.clone().unwrap_or_default();
                        let saved = message.starts_with("Screenshot saved:");
                        if saved {
                            ok |= 4;
                        }
                        eprintln!(
                            "AUTOPLAY CHUNKANIM shot=motion saved={} message={:?} check={}",
                            saved,
                            message,
                            if saved { "PASS" } else { "FAIL" }
                        );
                        step = 3;
                        timer = 0.0;
                    } else if timer >= 4.0 {
                        eprintln!("AUTOPLAY CHUNKANIM shot=motion error=timeout check=FAIL");
                        step = 5;
                    }
                }
                3 => {
                    let streamed = self.stream_status.near_loaded == self.stream_status.near_total
                        && self.stream_status.near_total > 0;
                    let quiet = stats.animating_chunks == 0
                        && stats.leaving_chunks == 0
                        && stats.gpu_chunks > 0;
                    if timer >= 0.4 && streamed && quiet {
                        self.request_view_screenshot(ctx);
                        eprintln!(
                            "AUTOPLAY CHUNKANIM shot=settled animating={} leaving={} min_settle={:.2} near={}/{} screenshot_requested=true",
                            stats.animating_chunks,
                            stats.leaving_chunks,
                            stats.min_settle,
                            self.stream_status.near_loaded,
                            self.stream_status.near_total
                        );
                        step = 4;
                        timer = 0.0;
                    } else if timer >= 18.0 {
                        eprintln!(
                            "AUTOPLAY CHUNKANIM shot=settled error=not_settled animating={} leaving={} near={}/{} check=FAIL",
                            stats.animating_chunks,
                            stats.leaving_chunks,
                            self.stream_status.near_loaded,
                            self.stream_status.near_total
                        );
                        step = 5;
                    }
                }
                4 => {
                    if self.screenshot_rx.is_none() && !self.screenshot_busy {
                        let message = self.screenshot_message.clone().unwrap_or_default();
                        let saved = message.starts_with("Screenshot saved:");
                        if saved {
                            ok |= 8;
                        }
                        let pass = ok == 15 && min_seen < 0.95;
                        eprintln!(
                            "AUTOPLAY CHUNKANIM shot=settled saved={} message={:?} ok={} min_settle_seen={:.2} result=start,motion,settled check={}",
                            saved,
                            message,
                            ok,
                            min_seen,
                            if pass { "PASS" } else { "FAIL" }
                        );
                        step = 5;
                        timer = 0.0;
                    } else if timer >= 4.0 {
                        eprintln!("AUTOPLAY CHUNKANIM shot=settled error=timeout check=FAIL");
                        step = 5;
                    }
                }
                _ => {}
            }
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.chunk_step = step;
                autoplay.chunk_timer = timer;
                autoplay.chunk_ok = ok;
                autoplay.chunk_min_settle = min_seen;
            }
        }
        if stage == 47 {
            let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1);
            let frame_ms = self.frame_ms;
            let (mut step, mut timer, mut on_seen, mut off_animating, mut on_ms, mut off_ms) = self
                .autoplay
                .as_ref()
                .map(|autoplay| {
                    (
                        autoplay.chunk_step,
                        autoplay.chunk_timer,
                        autoplay.chunk_on_seen,
                        autoplay.chunk_off_animating,
                        autoplay.chunk_on_ms,
                        autoplay.chunk_off_ms,
                    )
                })
                .unwrap_or((5, 0.0, false, 0, 0.0, 0.0));
            timer += dt;
            let stats = self
                .gpu_stats
                .lock()
                .map(|stats| stats.clone())
                .unwrap_or_default();
            match step {
                0 => {
                    if stats.animating_chunks >= 4 {
                        on_seen = true;
                        if let Some(autoplay) = &mut self.autoplay {
                            autoplay.chunk_samples.clear();
                        }
                        step = 1;
                        timer = 0.0;
                    } else if timer >= 10.0 {
                        eprintln!(
                            "AUTOPLAY CHUNKFRAME phase=on error=no_upload animating={} near={}/{} check=FAIL",
                            stats.animating_chunks,
                            self.stream_status.near_loaded,
                            self.stream_status.near_total
                        );
                        step = 4;
                    }
                }
                1 => {
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.chunk_samples.push(frame_ms);
                    }
                    if stats.animating_chunks > 0 {
                        on_seen = true;
                    }
                    if timer >= 1.4 {
                        let (on_frames, median) = self
                            .autoplay
                            .as_mut()
                            .map(|autoplay| {
                                let count = autoplay.chunk_samples.len();
                                (
                                    count,
                                    median_ms(std::mem::take(&mut autoplay.chunk_samples)),
                                )
                            })
                            .unwrap_or((0, 0.0));
                        on_ms = median;
                        eprintln!(
                            "AUTOPLAY CHUNKFRAME phase=on frames={} median_ms={:.2} animating_seen={} animating={} leaving={} near={}/{}",
                            on_frames,
                            on_ms,
                            on_seen,
                            stats.animating_chunks,
                            stats.leaving_chunks,
                            self.stream_status.near_loaded,
                            self.stream_status.near_total
                        );
                        self.chunk_animation = false;
                        self.orbit_target = [3920.5, 80.0, -2040.5];
                        self.orbit_goal_target = [3920.5, 80.0, -2040.5];
                        self.pending_auto_y = false;
                        if let Some(autoplay) = &mut self.autoplay {
                            autoplay.chunk_samples.clear();
                        }
                        step = 2;
                        timer = 0.0;
                    }
                }
                2 => {
                    let started =
                        timer >= 0.2 && stats.gpu_chunks > 0 && self.stream_status.near_loaded > 0;
                    if started {
                        if let Some(autoplay) = &mut self.autoplay {
                            autoplay.chunk_samples.clear();
                        }
                        step = 3;
                        timer = 0.0;
                    } else if timer >= 10.0 {
                        eprintln!(
                            "AUTOPLAY CHUNKFRAME phase=off error=no_upload gpu_chunks={} near={}/{} check=FAIL",
                            stats.gpu_chunks,
                            self.stream_status.near_loaded,
                            self.stream_status.near_total
                        );
                        step = 4;
                    }
                }
                3 => {
                    if let Some(autoplay) = &mut self.autoplay {
                        autoplay.chunk_samples.push(frame_ms);
                    }
                    if stats.animating_chunks > 0 || stats.leaving_chunks > 0 {
                        off_animating += 1;
                    }
                    if timer >= 1.4 {
                        let (off_frames, median) = self
                            .autoplay
                            .as_mut()
                            .map(|autoplay| {
                                let count = autoplay.chunk_samples.len();
                                (
                                    count,
                                    median_ms(std::mem::take(&mut autoplay.chunk_samples)),
                                )
                            })
                            .unwrap_or((0, 0.0));
                        off_ms = median;
                        let delta = (on_ms - off_ms) * 100.0 / off_ms.max(0.001);
                        let pass = on_seen
                            && off_animating == 0
                            && on_ms > 0.0
                            && off_ms > 0.0
                            && on_ms <= off_ms * 1.12 + 0.35;
                        eprintln!(
                            "AUTOPLAY CHUNKFRAME on_ms={:.2} off_ms={:.2} delta_pct={:.1} off_frames={} on_animating_seen={} off_animating_frames={} off_near={}/{} check={}",
                            on_ms,
                            off_ms,
                            delta,
                            off_frames,
                            on_seen,
                            off_animating,
                            self.stream_status.near_loaded,
                            self.stream_status.near_total,
                            if pass { "PASS" } else { "FAIL" }
                        );
                        step = 4;
                        timer = 0.0;
                    }
                }
                _ => {}
            }
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.chunk_step = step;
                autoplay.chunk_timer = timer;
                autoplay.chunk_on_seen = on_seen;
                autoplay.chunk_off_animating = off_animating;
                autoplay.chunk_on_ms = on_ms;
                autoplay.chunk_off_ms = off_ms;
            }
        }
        if stage == 48 || stage == 49 {
            let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1);
            let (mut step, mut timer, mut frames, mut ok) = self
                .autoplay
                .as_ref()
                .map(|autoplay| {
                    (
                        autoplay.motion_step,
                        autoplay.motion_timer,
                        autoplay.motion_frames,
                        autoplay.motion_ok,
                    )
                })
                .unwrap_or((9, 0.0, 0, 0));
            timer += dt;
            let label = if stage == 48 { "phantom" } else { "ghast" };
            match step {
                0 => {
                    if self.autoplay_entity_chunk.is_none() && self.textures_ready() {
                        self.autoplay_entity_chunk = self.build_autoplay_entity_chunk();
                    }
                    if timer >= 3.0 && self.textures_ready() && self.autoplay_entity_chunk.is_some()
                    {
                        self.request_view_screenshot(ctx);
                        eprintln!(
                            "AUTOPLAY MOTION entity={} frame={} requested=true time={:.3}",
                            label, frames, self.time_of_day
                        );
                        step = 1;
                        timer = 0.0;
                    }
                }
                1 => {
                    if self.screenshot_rx.is_none() && !self.screenshot_busy && timer >= 0.05 {
                        let message = self.screenshot_message.clone().unwrap_or_default();
                        let saved = message.starts_with("Screenshot saved:");
                        if saved {
                            ok |= 1 << frames.min(3);
                        }
                        eprintln!(
                            "AUTOPLAY MOTION entity={} frame={} saved={} message={:?}",
                            label, frames, saved, message
                        );
                        frames += 1;
                        if frames >= 4 {
                            let pass = ok == 15;
                            eprintln!(
                                "AUTOPLAY MOTION entity={} frames={} result=sequence check={}",
                                label,
                                frames,
                                if pass { "PASS" } else { "FAIL" }
                            );
                            step = 3;
                        } else {
                            step = 2;
                        }
                        timer = 0.0;
                    } else if timer >= 4.0 {
                        eprintln!(
                            "AUTOPLAY MOTION entity={} frame={} error=screenshot_timeout check=FAIL",
                            label, frames
                        );
                        step = 3;
                        timer = 0.0;
                    }
                }
                2 if timer >= 0.25 => {
                    self.request_view_screenshot(ctx);
                    eprintln!(
                        "AUTOPLAY MOTION entity={} frame={} requested=true",
                        label, frames
                    );
                    step = 1;
                    timer = 0.0;
                }
                _ => {}
            }
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.motion_step = step;
                autoplay.motion_timer = timer;
                autoplay.motion_frames = frames;
                autoplay.motion_ok = ok;
            }
        }
        let dt = (self.frame_ms / 1000.0).clamp(0.0005, 0.1) as f64;
        if ((95..=147).contains(&stage) || matches!(stage, 154..=157 | 177))
            && self.orbit_target[0].abs() < 1.0
        {
            self.setup_round95_stage(ctx, stage);
        }
        if ((91..=94).contains(&stage)
            || (95..=147).contains(&stage)
            || matches!(stage, 154..=157 | 177))
            && let Some(autoplay) = &mut self.autoplay
        {
            autoplay.camera_timer += dt as f32;
        }
        if ((95..=147).contains(&stage) || matches!(stage, 154..=156 | 177))
            && self
                .autoplay
                .as_ref()
                .is_some_and(|a| a.camera_timer > 5.0 && a.motion_frames == 0)
            && self.screenshot_message.is_none()
            && (if matches!(stage, 141..=143) || stage == 146 || matches!(stage, 154..=156 | 177) {
                self.gallery.frame_ready()
            } else if stage == 98 || stage == 99 {
                true
            } else if stage == 130 {
                self.streamer
                    .fixture_entities_front_present(25.0, 198.0, 6.0)
            } else {
                self.streamer.fixture_entities_present()
            })
        {
            if let Some(a) = &mut self.autoplay {
                a.motion_frames = 1;
            }
            eprintln!(
                "AUTOPLAY ROUND95 SHOT stage={} timer={:.1} entities={:?}",
                stage,
                self.autoplay
                    .as_ref()
                    .map(|a| a.camera_timer)
                    .unwrap_or(0.0),
                self.streamer.fixture_entity_summary()
            );
            self.request_view_screenshot(ctx);
        }
        if stage == 91
            && self
                .autoplay
                .as_ref()
                .is_some_and(|a| a.goto_step == 0 && a.camera_timer > 0.8)
        {
            if let Some(pin) = self.pins.iter_mut().find(|p| p.name == "Taiga Lake") {
                pin.name = "Taiga Lake View".to_string();
            }
            self.write_saved_spots();
            self.pin_message = "Spot renamed to Taiga Lake View".to_string();
            if let Some(a) = &mut self.autoplay {
                a.goto_step = 1;
            }
        }
        if stage == 92
            && self
                .autoplay
                .as_ref()
                .is_some_and(|a| a.goto_step == 0 && a.camera_timer > 0.8)
        {
            if let Some(index) = self.pins.iter().position(|p| p.name == "Desert Village") {
                self.pins.remove(index);
            }
            self.write_saved_spots();
            self.pin_message = "Desert Village spot deleted".to_string();
            if let Some(a) = &mut self.autoplay {
                a.goto_step = 1;
            }
        }
        if stage == 93
            && self
                .autoplay
                .as_ref()
                .is_some_and(|a| a.goto_step == 0 && a.camera_timer > 0.8)
        {
            if let Some(spot) = self.pins.iter().find(|p| p.name == "Fire").cloned() {
                self.jump_to_spot(spot, ctx);
            }
            if let Some(a) = &mut self.autoplay {
                a.goto_step = 1;
            }
        }
        if stage == 94
            && self
                .autoplay
                .as_ref()
                .is_some_and(|a| a.goto_step == 0 && a.camera_timer > 2.5)
        {
            self.export_spot_index = self
                .pins
                .iter()
                .position(|p| p.name == "Taiga Lake" || p.name == "Taiga Lake View")
                .unwrap_or(0);
            self.export_res_index =
                match std::env::var("MCSEEDR_AUTOPLAY_EXPORT_RES").ok().as_deref() {
                    Some("1080") => 0,
                    Some("1440") => 1,
                    Some("2160") => 2,
                    Some("4320") => 3,
                    _ => 2,
                };
            self.start_spot_export(ctx);
            if let Some(a) = &mut self.autoplay {
                a.goto_step = 1;
            }
        }
        if (91..=93).contains(&stage)
            && self.autoplay.as_ref().is_some_and(|a| a.camera_timer > 2.0)
            && self.autoplay.as_ref().is_some_and(|a| a.motion_frames == 0)
            && self.screenshot_message.is_none()
        {
            if let Some(a) = &mut self.autoplay {
                a.motion_frames = 1;
            }
            self.request_view_screenshot(ctx);
        }
        if stage == 94
            && (self.photo.is_some() || !self.export_photo_message.is_empty())
            && self
                .autoplay
                .as_ref()
                .is_some_and(|a| a.camera_timer > 3.0 && a.motion_frames == 0)
            && self.screenshot_message.is_none()
        {
            if let Some(a) = &mut self.autoplay {
                a.motion_frames = 1;
            }
            self.request_view_screenshot(ctx);
        }
        if (87..=90).contains(&stage)
            && let Some(autoplay) = &mut self.autoplay
        {
            autoplay.camera_timer += dt as f32;
        }
        if stage == 88 {
            let step = self.autoplay.as_ref().map(|a| a.goto_step).unwrap_or(0);
            if step == 0 && self.autoplay.as_ref().is_some_and(|a| a.camera_timer > 2.0) {
                if let Some(spot) = self.pins.iter().find(|p| p.name == "Fire").cloned() {
                    self.jump_to_spot(spot, ctx);
                }
                if let Some(autoplay) = &mut self.autoplay {
                    autoplay.goto_step = 1;
                }
            }
        }
        if stage == 89 {
            let step = self.autoplay.as_ref().map(|a| a.goto_step).unwrap_or(0);
            if step == 0 && self.autoplay.as_ref().is_some_and(|a| a.camera_timer > 0.3) {
                self.start_nearby_scan();
                if let Some(autoplay) = &mut self.autoplay {
                    autoplay.goto_step = 1;
                }
            }
        }
        if (87..=90).contains(&stage)
            && self.autoplay.as_ref().is_some_and(|a| match stage {
                88 => a.camera_timer > 6.5,
                89 => a.camera_timer > 3.0,
                90 => a.camera_timer > 1.2,
                _ => a.camera_timer > 2.0,
            })
            && !(stage == 89 && self.nearby_loading)
            && self.nearby_rx.is_none()
            && self
                .autoplay
                .as_ref()
                .is_some_and(|a| a.camera_resorts_before == 0)
            && self.screenshot_message.is_none()
        {
            if let Some(autoplay) = &mut self.autoplay {
                autoplay.camera_resorts_before = 1;
            }
            eprintln!(
                "AUTOPLAY 91 stage={} spots={} biome={} nearby_rows={}",
                stage,
                self.pins.len(),
                self.nearby_biome,
                self.nearby_rows.len()
            );
            self.request_view_screenshot(ctx);
        }
        if stage == 86 && std::env::var_os("MCSEEDR_BENCH_MOBS").is_some() {
            self.orbit_target = [0.5, 67.0, 0.5];
            self.orbit_goal_target = [0.5, 67.0, 0.5];
            self.orbit_yaw = 0.0;
            self.orbit_goal_yaw = 0.0;
            self.orbit_pitch = 0.0;
            self.orbit_goal_pitch = 0.0;
            self.orbit_distance = 3.0;
            self.orbit_goal_distance = 3.0;
            self.pending_auto_y = false;
            if std::env::var_os("MCSEEDR_BENCH_WALK").is_some() {
                self.orbit_goal_yaw += dt * 20.0;
            }
        }
        if stage == 86
            && std::env::var_os("MCSEEDR_BENCH_SHOT").is_some()
            && self.screenshot_message.is_none()
            && self
                .autoplay
                .as_ref()
                .is_some_and(|autoplay| autoplay.start.elapsed().as_secs_f32() > 12.0)
        {
            self.request_view_screenshot(ctx);
        }
        if stage == 86 && std::env::var_os("MCSEEDR_STREAM_PROFILE").is_some() {
            let gpu = self
                .gpu_stats
                .lock()
                .map(|stats| stats.clone())
                .unwrap_or_default();
            let st = self.stream_status.clone();
            if let Some(autoplay) = &mut self.autoplay {
                let started = st.started.saturating_sub(autoplay.profile_started);
                let finished_total = st.generated + st.meshed;
                let finished = finished_total.saturating_sub(autoplay.profile_finished);
                let uploaded = gpu.uploaded_total.saturating_sub(autoplay.profile_uploaded);
                autoplay.profile_started = st.started;
                autoplay.profile_finished = finished_total;
                autoplay.profile_uploaded = gpu.uploaded_total;
                eprintln!(
                    "STREAM_PROFILE frame_ms={:.2} started={} finished={} uploaded={} bytes={} mesh_ms={:.2} upload_ms={:.2} render_ms={:.2} queued_jobs={} queued_uploads={} near={}/{} lod={}/{}",
                    self.frame_ms,
                    started,
                    finished,
                    uploaded,
                    gpu.uploaded_bytes_this_frame,
                    st.mesh_ms_total,
                    gpu.upload_ms_last,
                    gpu.last_render_us / 1000.0,
                    st.queued_jobs,
                    gpu.queued_uploads,
                    st.near_loaded,
                    st.near_total,
                    st.lod_loaded,
                    st.lod_total
                );
            }
        }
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
}

pub(super) struct GpuReferenceStats {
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

pub(super) fn compare_gpu_reference(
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
        chunk_settle: 1.0,
        cull_back: true,
        sort_translucent: false,
        underwater: false,
        underwater_fog: [5, 5, 51],
        ambient_particle: [0.0; 4],
        exposure: 1.0,
        lift: 0.0,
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

pub(super) fn analyze_biome_tint(image: &ReadbackImage) -> (usize, f64, f64) {
    let mut pixels = 0usize;
    let mut r_sum = 0u64;
    let mut g_sum = 0u64;
    let mut b_sum = 0u64;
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
            if b > r.saturating_add(15) && b > 140 {
                continue;
            }
            if g <= b.saturating_add(8) || g <= 40 || g + 10 < r {
                continue;
            }
            pixels += 1;
            r_sum += r as u64;
            g_sum += g as u64;
            b_sum += b as u64;
        }
    }
    if pixels == 0 || g_sum == 0 {
        return (pixels, 0.0, 0.0);
    }
    (
        pixels,
        r_sum as f64 / g_sum as f64,
        b_sum as f64 / g_sum as f64,
    )
}

pub(super) fn analyze_gpu_readback(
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

fn ray_fixture_block(color: [u8; 3], opaque: bool, full_cube: bool, layer: u8) -> VoxelBlock {
    VoxelBlock {
        color,
        air: false,
        opaque,
        full_cube,
        fluid: VoxelFluid::None,
        face_tiles: [0; 6],
        plant_tile: 0,
        tint: [255, 255, 255],
        top_tint: [255, 255, 255],
        cactus: false,
        model_id: 0,
        waterlogged: false,
        emission: if layer != 0 { 15 } else { 0 },
        fluid_tile: 0,
        layer,
        tint_kind: 0,
    }
}

impl McseedrApp {
    pub(super) fn setup_round95_stage(&mut self, ctx: &egui::Context, stage: usize) {
        let (target, yaw, pitch, distance) = match stage {
            95 | 96 => ([2073.5, 66.0, -2045.0], 35.0, 12.0, 4.2),
            97 => ([2073.5, 66.0, -2045.0], -35.0, 12.0, 4.2),
            98 => ([2071.0, 63.8, -2046.0], 0.0, 2.0, 6.5),
            99 => ([2070.0, 64.8, -2047.0], 30.0, 0.0, 4.2),
            100 => ([2074.0, 65.3, -2045.0], 0.0, 2.0, 4.8),
            109..=111 => ([2073.5, 66.4, -2045.0], 15.0, 28.0, 3.0),
            113..=118 => ([2073.5, 66.0, -2045.0], -25.0, 10.0, 3.4),
            119..=120 => ([2073.5, 66.0, -2045.0], -25.0, 10.0, 3.4),
            121 => ([2072.75, 66.2, -2045.0], 0.0, 10.0, 5.6),
            123 => ([2072.65, 66.0, -2045.0], 0.0, 8.0, 5.2),
            130 => ([25.0, 74.0, 198.0], 0.0, 14.0, 15.0),
            131 => ([2073.5, 65.6, -2045.0], 0.0, 10.0, 11.0),
            133 => ([2073.8, 65.5, -2045.0], 0.0, 8.0, 7.0),
            134 => ([2073.8, 65.6, -2045.0], -20.0, 12.0, 5.5),
            135 => ([2073.6, 67.4, -2044.0], 0.0, 22.0, 2.5),
            136 => ([2073.5, 65.3, -2045.0], 25.0, 10.0, 3.4),
            137 => ([2073.5, 67.2, -2044.5], 10.0, 24.0, 4.0),
            138 => ([2073.6, 65.8, -2045.0], 0.0, 14.0, 3.4),
            139 => ([2073.5, 65.9, -2045.0], 0.0, 14.0, 3.6),
            132 => ([25.0, 73.0, 198.0], 30.0, 14.0, 14.0),
            140 => ([25.2, 71.3, 198.0], 22.0, 8.0, 5.6),
            144 => ([22.95, 71.05, 198.0], 0.0, 4.0, 4.2),
            145 => ([25.0, 70.95, 198.0], 55.0, 4.0, 2.4),
            146 => ([25.0, 71.3, 198.0], 22.0, 8.0, 5.6),
            147 => ([25.0, 71.2, 198.0], 35.0, 9.0, 8.5),
            124 => ([2073.5, 66.0, -2045.0], -25.0, 10.0, 3.4),
            122 => ([2073.5, 66.0, -2045.0], -25.0, 10.0, 3.4),
            106..=112 => ([2073.5, 66.0, -2045.0], 35.0, 12.0, 4.2),
            102 => ([2073.5, 65.4, -2045.0], 0.0, 2.0, 6.5),
            103 => ([2073.5, 65.4, -2045.0], 0.0, 2.0, 3.4),
            104 => ([2073.5, 65.7, -2045.0], 25.0, 10.0, 4.8),
            105 => ([2073.5, 65.7, -2045.0], 20.0, 10.0, 5.0),
            _ => ([2073.5, 65.6, -2045.0], 20.0, 12.0, 7.0),
        };
        self.view_distance = 8;
        self.setup_biome_view(ctx, Dimension::Overworld, target, yaw, pitch, distance);
        self.pending_auto_y = false;
        self.time_of_day = if stage == 99 { 0.5 } else { 0.25 };
        self.time_cycle = false;
        self.weather = false;
        self.animations = true;
        self.panel_open = false;
        self.apply_round82_fixture();
        self.streamer.set_render_fixture(Vec::new());
        if stage == 98 {
            self.setup_fire_pair_fixture();
        }
        if stage == 99 {
            self.setup_soul_fire_fixture();
        }
        let mut ground = 69.0f32;
        if matches!(stage, 130 | 140 | 144 | 145 | 147) {
            if let Some(surface) = self.streamer.surface_y(25, 198) {
                ground = surface as f32;
            }
            if let Some(textures) = self.textures.clone() {
                let mut blocks = Vec::new();
                for x in 15..34 {
                    for z in 195..202 {
                        let (entry, model) = round82_entry(
                            &textures,
                            "stone",
                            &[],
                            FluidKind::None,
                            false,
                            0,
                            [125, 125, 125],
                        );
                        blocks.push(crate::stream::RenderFixtureBlock {
                            x,
                            y: ground as i32,
                            z,
                            entry,
                            model,
                        });
                    }
                }
                self.streamer.set_render_fixture(blocks);
            }
        }
        let mut entities = match stage {
            95 => vec![Self::fixture_entity(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                0,
                0,
                0,
                [0, 0, 0, 0, 60, 0, 0, 0],
            )],
            96 => vec![Self::fixture_entity(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                0,
                0,
                0,
                [0, 0, 0, 0, 63, 0, 0, 0],
            )],
            97 => vec![Self::fixture_entity(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                0,
                0,
                0,
                [0, 0, 0, 0, 63, 60, 0, 0],
            )],
            100 => (0..=2u8)
                .map(|variant| {
                    Self::fixture_entity(
                        "panda",
                        2072.5 + f32::from(variant) * 1.4,
                        65.0,
                        -2045.0,
                        180.0,
                        variant,
                        0,
                        0,
                        [0; 8],
                    )
                })
                .collect(),
            101 => vec![
                Self::fixture_entity(
                    "llama",
                    2072.0,
                    65.0,
                    -2045.0,
                    180.0,
                    1,
                    4,
                    0,
                    [0, 0, 0, 0, 0, 0, 16 + 14, 0],
                ),
                Self::fixture_entity(
                    "llama",
                    2075.0,
                    65.0,
                    -2045.0,
                    180.0,
                    1,
                    4,
                    8,
                    [0, 0, 0, 0, 0, 0, 0, 0],
                ),
            ],
            102 => (0..=5u8)
                .map(|variant| {
                    Self::fixture_entity(
                        "panda",
                        2070.875 + f32::from(variant) * 1.05,
                        65.0,
                        -2045.0,
                        180.0,
                        variant,
                        0,
                        0,
                        [0; 8],
                    )
                })
                .collect(),
            103 => vec![Self::fixture_entity(
                "panda", 2073.5, 65.0, -2045.0, 180.0, 6, 0, 0, [0; 8],
            )],
            104 => vec![Self::fixture_entity(
                "llama", 2073.5, 65.0, -2045.0, 180.0, 1, 4, 8, [0; 8],
            )],
            105 => vec![Self::fixture_entity(
                "llama",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                1,
                4,
                0,
                [0, 0, 0, 0, 0, 0, 30, 0],
            )],
            106 => vec![Self::fixture_entity(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                0,
                0,
                0,
                [0, 0, 0, 0, 69, 0, 0, 0],
            )],
            107 => vec![Self::fixture_entity(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                0,
                0,
                0,
                [0, 0, 0, 0, 70, 71, 0, 0],
            )],
            108 => vec![Self::fixture_entity(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                0,
                0,
                0,
                [0, 0, 0, 0, 14, 0, 0, 0],
            )],
            109 => vec![Self::fixture_items(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                "bucket",
                "",
            )],
            110 => vec![Self::fixture_items(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                "carrot",
                "",
            )],
            111 => vec![Self::fixture_items(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                "shield",
                "",
            )],
            112 => vec![Self::fixture_items(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                "iron_sword",
                "",
            )],
            113 => vec![Self::fixture_items(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                "trident",
                "",
            )],
            114 => {
                let mut entity =
                    Self::fixture_items("vindicator", 2073.5, 65.0, -2045.0, 180.0, "shield", "");
                entity.held_use[0] = 1.0;
                vec![entity]
            }
            115 => {
                let mut entity =
                    Self::fixture_items("vindicator", 2073.5, 65.0, -2045.0, 180.0, "bow", "");
                entity.held_use[0] = 1.0;
                vec![entity]
            }
            116 => vec![Self::fixture_items(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                "diamond_pickaxe",
                "",
            )],
            117 => vec![Self::fixture_items(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                "torch",
                "",
            )],
            118 => vec![Self::fixture_items(
                "vindicator",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                "iron_sword",
                "",
            )],
            119 => {
                let mut entity =
                    Self::fixture_items("vindicator", 2073.5, 65.0, -2045.0, 180.0, "bow", "");
                entity.held_use[0] = 0.7;
                vec![entity]
            }
            120 => {
                let mut entity =
                    Self::fixture_items("vindicator", 2073.5, 65.0, -2045.0, 180.0, "crossbow", "");
                entity.held_charge[0] = 1;
                vec![entity]
            }
            121 => [
                ("iron_sword", 2070.8),
                ("diamond_pickaxe", 2072.1),
                ("torch", 2073.4),
                ("trident", 2074.7),
            ]
            .into_iter()
            .map(|(item, x)| Self::fixture_items("vindicator", x, 65.0, -2045.0, 180.0, item, ""))
            .collect(),
            122 => {
                let mut entity = Self::fixture_items(
                    "vindicator",
                    2073.5,
                    65.0,
                    -2045.0,
                    180.0,
                    "fishing_rod",
                    "",
                );
                entity.held_use[0] = 1.0;
                vec![entity]
            }
            123 => [
                ("cave_spider", 2070.2),
                ("armor_stand", 2071.8),
                ("illusioner", 2073.4),
                ("zoglin", 2075.0),
            ]
            .into_iter()
            .map(|(kind, x)| Self::fixture_entity(kind, x, 65.0, -2045.0, 180.0, 0, 0, 0, [0; 8]))
            .collect(),
            124 => vec![Self::fixture_entity(
                "illusioner",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                0,
                0,
                0,
                [0; 8],
            )],
            125 => vec![Self::fixture_entity(
                "zombified_piglin",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                0,
                0,
                0,
                [0; 8],
            )],
            126 => vec![
                Self::fixture_entity("cow", 2071.5, 65.0, -2045.3, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity(
                    "cow",
                    2074.0,
                    65.0,
                    -2043.3,
                    180.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_BABY,
                    [0; 8],
                ),
            ],
            127 => vec![Self::fixture_entity(
                "mooshroom",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                0,
                0,
                0,
                [0; 8],
            )],
            128 => vec![Self::fixture_entity(
                "shulker", 2073.5, 65.0, -2045.0, 180.0, 0, 0, 0, [0; 8],
            )],
            140 => vec![
                Self::fixture_entity("mooshroom", 23.2, 74.0, 198.0, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity(
                    "strider",
                    25.4,
                    74.0,
                    198.0,
                    180.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_SADDLE,
                    [0; 8],
                ),
                Self::fixture_entity("shulker", 27.2, 74.0, 198.0, 180.0, 0, 0, 0, [0; 8]),
            ],
            129 => vec![Self::fixture_entity(
                "strider",
                2073.5,
                65.0,
                -2045.0,
                180.0,
                0,
                0,
                mcseedr_core::ENTITY_FLAG_SADDLE,
                [0; 8],
            )],
            130 => vec![
                Self::fixture_entity("cave_spider", 17.5, 70.0, 198.0, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity("armor_stand", 19.5, 70.0, 198.0, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity("illusioner", 21.5, 70.0, 198.0, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity("zoglin", 23.5, 70.0, 198.0, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity("giant", 25.5, 70.0, 188.0, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity(
                    "zombie_nautilus",
                    2078.4,
                    65.0,
                    -2045.0,
                    180.0,
                    0,
                    0,
                    0,
                    [0; 8],
                ),
                Self::fixture_entity("cow", 29.5, 70.0, 198.0, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity(
                    "cow",
                    2081.6,
                    65.0,
                    -2045.0,
                    180.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_BABY,
                    [0; 8],
                ),
            ],
            135 => vec![
                Self::fixture_entity("arrow", 2072.9, 66.6, -2044.0, 0.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity("arrow", 2074.3, 66.6, -2044.0, 35.0, 0, 0, 0, [0; 8]),
            ],
            136 => vec![Self::fixture_entity(
                "minecart", 2073.5, 65.0, -2045.0, 35.0, 0, 0, 0, [0; 8],
            )],
            137 => vec![Self::fixture_entity(
                "boat", 2073.5, 65.0, -2045.0, 25.0, 0, 0, 0, [0; 8],
            )],
            138 => {
                let mut sword =
                    Self::fixture_entity("item", 2072.5, 65.0, -2045.0, 0.0, 0, 0, 0, [0; 8]);
                sword.carried = mcseedr_core::item_model_code("diamond_sword");
                sword.age = 15.0;
                let mut torch =
                    Self::fixture_entity("item", 2073.8, 65.0, -2045.0, 0.0, 0, 0, 0, [0; 8]);
                torch.carried = mcseedr_core::item_model_code("torch");
                let mut sand = Self::fixture_entity(
                    "falling_block",
                    2075.2,
                    65.0,
                    -2045.0,
                    0.0,
                    0,
                    0,
                    0,
                    [0; 8],
                );
                sand.carried = mcseedr_core::block_model_code("sand");
                vec![sword, torch, sand]
            }
            139 => [(2072.7, 15.0), (2074.3, 47.0)]
                .into_iter()
                .map(|(x, age)| {
                    let mut sword =
                        Self::fixture_entity("item", x, 65.0, -2045.0, 0.0, 0, 0, 0, [0; 8]);
                    sword.carried = mcseedr_core::item_model_code("diamond_sword");
                    sword.age = age;
                    sword
                })
                .collect(),
            134 => vec![
                Self::fixture_entity("arrow", 2072.8, 66.6, -2044.8, 35.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity("arrow", 2073.8, 65.7, -2044.8, 120.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity("minecart", 2075.2, 65.0, -2045.2, 180.0, 0, 0, 0, [0; 8]),
            ],
            133 => vec![
                Self::fixture_entity("pig", 2070.6, 65.0, -2045.2, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity(
                    "pig",
                    2072.1,
                    65.0,
                    -2044.0,
                    180.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_BABY,
                    [0; 8],
                ),
                Self::fixture_entity("sheep", 2073.8, 65.0, -2045.2, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity(
                    "sheep",
                    2075.3,
                    65.0,
                    -2044.0,
                    180.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_BABY,
                    [0; 8],
                ),
                Self::fixture_entity("wolf", 2077.0, 65.0, -2045.2, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity(
                    "wolf",
                    2078.5,
                    65.0,
                    -2044.0,
                    180.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_BABY,
                    [0; 8],
                ),
            ],
            131 => vec![
                Self::fixture_entity("cow", 2066.5, 65.0, -2045.0, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity(
                    "cow",
                    2068.5,
                    65.0,
                    -2045.0,
                    180.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_BABY,
                    [0; 8],
                ),
                Self::fixture_entity("pig", 2070.2, 65.0, -2045.0, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity(
                    "pig",
                    2071.8,
                    65.0,
                    -2045.0,
                    180.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_BABY,
                    [0; 8],
                ),
                Self::fixture_entity("sheep", 2073.5, 65.0, -2045.0, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity(
                    "sheep",
                    2075.3,
                    65.0,
                    -2045.0,
                    180.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_BABY,
                    [0; 8],
                ),
                Self::fixture_entity("wolf", 2077.0, 65.0, -2045.0, 180.0, 0, 0, 0, [0; 8]),
                Self::fixture_entity(
                    "wolf",
                    2078.8,
                    65.0,
                    -2045.0,
                    180.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_BABY,
                    [0; 8],
                ),
            ],
            132 => vec![Self::fixture_entity(
                "armor_stand",
                25.0,
                69.0,
                198.0,
                0.0,
                0,
                0,
                0,
                [0; 8],
            )],
            144 => vec![
                Self::fixture_entity(
                    "cow",
                    22.931,
                    74.0,
                    198.0,
                    90.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_WALKING,
                    [0; 8],
                ),
                Self::fixture_entity(
                    "pig",
                    28.2,
                    74.0,
                    200.4,
                    90.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_WALKING,
                    [0; 8],
                ),
            ],
            145 => vec![Self::fixture_entity(
                "chicken", 25.0, 74.0, 198.0, 180.0, 0, 0, 0, [0; 8],
            )],
            147 => vec![
                Self::fixture_entity(
                    "cow",
                    24.4,
                    74.0,
                    198.4,
                    90.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_WALKING,
                    [0; 8],
                ),
                Self::fixture_entity(
                    "pig",
                    26.3,
                    74.0,
                    197.2,
                    120.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_WALKING,
                    [0; 8],
                ),
                Self::fixture_entity(
                    "zombie",
                    27.4,
                    74.0,
                    199.0,
                    150.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_WALKING,
                    [0; 8],
                ),
                Self::fixture_entity(
                    "spider",
                    22.9,
                    74.0,
                    199.3,
                    60.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_WALKING,
                    [0; 8],
                ),
                Self::fixture_entity(
                    "chicken",
                    28.2,
                    74.0,
                    197.4,
                    200.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_WALKING,
                    [0; 8],
                ),
                Self::fixture_entity(
                    "bat",
                    25.4,
                    73.2,
                    198.0,
                    180.0,
                    0,
                    0,
                    mcseedr_core::ENTITY_FLAG_WALKING,
                    [0; 8],
                ),
            ],
            _ => Vec::new(),
        };
        if matches!(stage, 130 | 140 | 144 | 145 | 147) {
            for entity in &mut entities {
                if entity.kind != "bat" {
                    entity.y = ground + 1.0;
                }
            }
        }
        self.streamer.set_fixture_entities(entities);
        if matches!(stage, 141..=143) || stage == 146 || matches!(stage, 154..=157 | 177) {
            self.show_panel(PanelKind::Gallery);
            self.gallery.apply_stage(stage);
        }
        if let Some(a) = &mut self.autoplay {
            a.camera_timer = 0.0;
            a.motion_frames = 0;
        }
    }

    pub(super) fn apply_round82_fixture(&mut self) -> bool {
        if self.round82_fixture_applied {
            return true;
        }
        let Some(textures) = self.textures.clone() else {
            return false;
        };
        let mut blocks = Vec::new();
        let mut push = |x: i32,
                        y: i32,
                        z: i32,
                        path: &str,
                        props: &[(&str, &str)],
                        fluid: FluidKind,
                        waterlogged: bool,
                        emission: u8,
                        color: [u8; 3]| {
            let (entry, model) =
                round82_entry(&textures, path, props, fluid, waterlogged, emission, color);
            blocks.push(crate::stream::RenderFixtureBlock {
                x,
                y,
                z,
                entry,
                model,
            });
        };
        let fence = [
            ("north", "false"),
            ("east", "false"),
            ("south", "false"),
            ("west", "false"),
            ("waterlogged", "true"),
        ];
        let stairs = [
            ("facing", "east"),
            ("half", "bottom"),
            ("shape", "straight"),
            ("waterlogged", "true"),
        ];
        let slab = [("type", "bottom"), ("waterlogged", "true")];
        push(
            2068,
            62,
            -2035,
            "oak_fence",
            &fence,
            FluidKind::None,
            true,
            0,
            [162, 131, 78],
        );
        push(
            2069,
            62,
            -2035,
            "oak_stairs",
            &stairs,
            FluidKind::None,
            true,
            0,
            [162, 131, 78],
        );
        push(
            2070,
            62,
            -2035,
            "oak_slab",
            &slab,
            FluidKind::None,
            true,
            0,
            [162, 131, 78],
        );
        push(
            2068,
            61,
            -2035,
            "seagrass",
            &[],
            FluidKind::Water,
            false,
            0,
            [64, 140, 64],
        );
        push(
            2067,
            61,
            -2036,
            "seagrass",
            &[],
            FluidKind::Water,
            false,
            0,
            [64, 140, 64],
        );
        push(
            2070,
            61,
            -2035,
            "kelp",
            &[],
            FluidKind::Water,
            false,
            0,
            [64, 128, 62],
        );
        push(
            2071,
            61,
            -2034,
            "kelp",
            &[],
            FluidKind::Water,
            false,
            0,
            [64, 128, 62],
        );
        for x in [2069, 2070, 2071] {
            for z in [-2044, -2043] {
                push(
                    x,
                    63,
                    z,
                    "lava",
                    &[],
                    FluidKind::Lava,
                    false,
                    15,
                    [235, 110, 25],
                );
            }
        }
        push(
            2069,
            63,
            -2046,
            "stone",
            &[],
            FluidKind::None,
            false,
            0,
            [125, 125, 125],
        );
        push(
            2073,
            63,
            -2046,
            "stone",
            &[],
            FluidKind::None,
            false,
            0,
            [125, 125, 125],
        );
        push(
            2070,
            63,
            -2047,
            "soul_soil",
            &[],
            FluidKind::None,
            false,
            0,
            [82, 63, 51],
        );
        let fire_props = [
            ("age", "0"),
            ("east", "false"),
            ("north", "false"),
            ("south", "false"),
            ("up", "false"),
            ("west", "false"),
        ];
        push(
            2069,
            64,
            -2046,
            "fire",
            &fire_props,
            FluidKind::None,
            false,
            15,
            [255, 150, 40],
        );
        push(
            2073,
            64,
            -2046,
            "fire",
            &fire_props,
            FluidKind::None,
            false,
            15,
            [255, 150, 40],
        );
        self.streamer.set_render_fixture(blocks);
        self.round82_fixture_applied = true;
        true
    }

    fn setup_fire_pair_fixture(&mut self) {
        let Some(textures) = self.textures.clone() else {
            return;
        };
        let mut blocks = Vec::new();
        let fire_props = [
            ("age", "0"),
            ("east", "false"),
            ("north", "false"),
            ("south", "false"),
            ("up", "false"),
            ("west", "false"),
        ];
        for (x, y, z, path, props) in [
            (2069, 63, -2046, "stone", Vec::new()),
            (2073, 63, -2046, "stone", Vec::new()),
            (2069, 64, -2046, "fire", fire_props.to_vec()),
            (2073, 64, -2046, "fire", fire_props.to_vec()),
        ] {
            let (entry, model) = round82_entry(
                &textures,
                path,
                &props,
                FluidKind::None,
                false,
                if path == "fire" { 15 } else { 0 },
                if path == "fire" {
                    [255, 150, 40]
                } else {
                    [125, 125, 125]
                },
            );
            blocks.push(crate::stream::RenderFixtureBlock {
                x,
                y,
                z,
                entry,
                model,
            });
        }
        self.streamer.set_render_fixture(blocks);
    }

    fn setup_soul_fire_fixture(&mut self) {
        let Some(textures) = self.textures.clone() else {
            return;
        };
        let mut blocks = Vec::new();
        for (x, y, z, path, props, emission, color) in [
            (
                2070,
                63,
                -2047,
                "soul_soil",
                Vec::new(),
                0u8,
                [82u8, 63, 51],
            ),
            (2070, 64, -2047, "soul_fire", Vec::new(), 10, [90, 190, 220]),
        ] {
            let (entry, model) = round82_entry(
                &textures,
                path,
                &props,
                FluidKind::None,
                false,
                emission,
                color,
            );
            blocks.push(crate::stream::RenderFixtureBlock {
                x,
                y,
                z,
                entry,
                model,
            });
        }
        self.streamer.set_render_fixture(blocks);
        self.streamer.set_fixture_entities(Vec::new());
    }

    #[allow(clippy::too_many_arguments)]
    fn fixture_items(
        kind: &str,
        x: f32,
        y: f32,
        z: f32,
        yaw: f32,
        main: &str,
        offhand: &str,
    ) -> SimpleEntity {
        let mut entity = Self::fixture_entity(kind, x, y, z, yaw, 0, 0, 0, [0; 8]);
        entity.held_items = [
            mcseedr_core::item_model_code(main),
            mcseedr_core::item_model_code(offhand),
        ];
        entity
    }

    #[allow(clippy::too_many_arguments)]
    fn fixture_entity(
        kind: &str,
        x: f32,
        y: f32,
        z: f32,
        yaw: f32,
        variant: u8,
        strength: u8,
        flags: u8,
        equipment: [u8; 8],
    ) -> SimpleEntity {
        let mut entity = SimpleEntity::new(kind, x, y, z, yaw);
        entity.variant = variant;
        entity.strength = strength;
        entity.flags = flags;
        entity.equipment = equipment;
        entity
    }

    pub(super) fn apply_ray_autoplay_fixture(&mut self) {
        let emitter = std::env::var("MCSEEDR_RAY_EMITTER")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if std::env::var_os("MCSEEDR_RAY_MOBS").is_some() {
            self.streamer
                .set_ray_fixture_boxes(build_ray_mobs_fixture());
            self.ray_fixture_applied = true;
            return;
        }
        if let Some(name) = emitter {
            let Some(textures) = self.textures.clone() else {
                return;
            };
            let blocks = build_ray_emitter_fixture(&name, &textures);
            self.streamer.set_ray_fixture_boxes(blocks);
        } else {
            self.streamer
                .set_ray_fixture(build_ray_end_portal_fixture());
        }
        self.ray_fixture_applied = true;
    }

    pub(super) fn apply_end_portal_room_fixture(&mut self) -> bool {
        let Some(textures) = self.textures.clone() else {
            return false;
        };
        let mut blocks = Vec::new();
        let frames = [
            (824, -1716, "south"),
            (825, -1716, "south"),
            (826, -1716, "south"),
            (823, -1715, "east"),
            (823, -1714, "east"),
            (823, -1713, "east"),
            (827, -1715, "west"),
            (827, -1714, "west"),
            (827, -1713, "west"),
            (824, -1712, "north"),
            (825, -1712, "north"),
            (826, -1712, "north"),
        ];
        for (x, z, facing) in frames {
            let (entry, model) = round82_entry(
                &textures,
                "end_portal_frame",
                &[("eye", "true"), ("facing", facing)],
                FluidKind::None,
                false,
                0,
                [128, 160, 128],
            );
            blocks.push(crate::stream::RenderFixtureBlock {
                x,
                y: -48,
                z,
                entry,
                model,
            });
        }
        let portal_entry = mcseedr_java::BlockEntry {
            state: 0,
            name: "minecraft:end_portal".to_string(),
            color: [20, 5, 35],
            air: false,
            opaque: false,
            full_cube: false,
            fluid: FluidKind::None,
            face_tiles: [0; 6],
            plant_tile: 0,
            cactus: false,
            model_id: 0,
            waterlogged: false,
            emission: 0,
            fluid_tile: 0,
            layer: 1,
            tint_kind: 0,
            fixed_tint: [255, 255, 255],
        };
        for x in 824..=826 {
            for z in -1715..=-1713 {
                blocks.push(crate::stream::RenderFixtureBlock {
                    x,
                    y: -48,
                    z,
                    entry: portal_entry.clone(),
                    model: None,
                });
            }
        }
        for x in 824..=826 {
            for z in -1722..=-1720 {
                blocks.push(crate::stream::RenderFixtureBlock {
                    x,
                    y: -48,
                    z,
                    entry: portal_entry.clone(),
                    model: None,
                });
            }
        }
        for (x, z, facing) in [
            (823, -1723, "south"),
            (824, -1723, "south"),
            (825, -1723, "south"),
            (826, -1723, "south"),
            (827, -1723, "south"),
            (823, -1722, "east"),
            (823, -1721, "east"),
            (823, -1720, "east"),
            (823, -1719, "east"),
            (827, -1722, "west"),
            (827, -1721, "west"),
            (827, -1720, "west"),
            (827, -1719, "west"),
            (823, -1719, "north"),
            (824, -1719, "north"),
            (825, -1719, "north"),
            (826, -1719, "north"),
            (827, -1719, "north"),
        ] {
            let (entry, model) = round82_entry(
                &textures,
                "end_portal_frame",
                &[("eye", "true"), ("facing", facing)],
                FluidKind::None,
                false,
                0,
                [128, 160, 128],
            );
            blocks.push(crate::stream::RenderFixtureBlock {
                x,
                y: -48,
                z,
                entry,
                model,
            });
        }
        self.streamer.set_render_fixture(blocks);
        true
    }
}

fn env_f32(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .unwrap_or(default)
}

fn round82_entry(
    textures: &BlockTextures,
    path: &str,
    props: &[(&str, &str)],
    fluid: FluidKind,
    waterlogged: bool,
    emission: u8,
    color: [u8; 3],
) -> (
    mcseedr_java::BlockEntry,
    Option<Arc<mcseedr_core::BlockModel>>,
) {
    let appearance = textures.appearance_state(path, props);
    let plant = appearance.plant_tile != 0;
    let full_cube =
        fluid == FluidKind::None && !plant && appearance.cube && appearance.model.is_none();
    let fluid_tile = match fluid {
        FluidKind::Water => textures.tile("water_still").unwrap_or(0),
        FluidKind::Lava => textures.tile("lava_still").unwrap_or(0),
        FluidKind::None => 0,
    };
    let entry = mcseedr_java::BlockEntry {
        state: 0,
        name: format!("minecraft:{path}"),
        color,
        air: false,
        opaque: full_cube,
        full_cube,
        fluid,
        face_tiles: if plant { [0; 6] } else { appearance.face_tiles },
        plant_tile: if plant { appearance.plant_tile } else { 0 },
        cactus: false,
        model_id: 0,
        waterlogged,
        emission,
        fluid_tile,
        layer: 0,
        tint_kind: if fluid == FluidKind::Water { 6 } else { 0 },
        fixed_tint: [255, 255, 255],
    };
    (entry, appearance.model.clone())
}

fn build_ray_mobs_fixture() -> Vec<RayFixtureEntry> {
    let mut blocks = Vec::new();
    let mobs = [
        ("ghast", 42, 4.8f32, 68.85f32, 8.8f32),
        ("phantom", 48, 8.2f32, 67.4f32, 7.6f32),
        ("sheep", 2, 8.2f32, 65.0f32, 9.2f32),
        ("villager", 7, 10.6f32, 65.0f32, 8.4f32),
    ];
    let mut used = std::collections::HashSet::new();
    for (kind, slot, x, y, z) in mobs {
        let quads = mcseedr_renderer::entity_ray_quads(kind, slot, x, y, z, 0.0);
        if quads.is_empty() {
            continue;
        }
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for quad in &quads {
            for corner in [quad.c0, quad.c1, quad.c2, quad.c3] {
                for axis in 0..3 {
                    min[axis] = min[axis].min(corner[axis]);
                    max[axis] = max[axis].max(corner[axis]);
                }
            }
        }
        let mut cell = ray_fixture_block([255, 255, 255], false, false, 0);
        cell.emission = 15;
        let lo = [
            (min[0] + 0.001).floor() as i32,
            (min[1] + 0.001).floor() as i32,
            (min[2] + 0.001).floor() as i32,
        ];
        let hi = [
            (max[0] - 0.001).ceil() as i32 - 1,
            (max[1] - 0.001).ceil() as i32 - 1,
            (max[2] - 0.001).ceil() as i32 - 1,
        ];
        for cx in lo[0]..=hi[0] {
            for cy in lo[1]..=hi[1] {
                for cz in lo[2]..=hi[2] {
                    if used.insert((cx, cy, cz)) {
                        let local: Vec<_> = quads
                            .iter()
                            .map(|quad| {
                                let mut copy = *quad;
                                for corner in
                                    [&mut copy.c0, &mut copy.c1, &mut copy.c2, &mut copy.c3]
                                {
                                    corner[0] -= cx as f32;
                                    corner[1] -= cy as f32;
                                    corner[2] -= cz as f32;
                                }
                                copy
                            })
                            .collect();
                        blocks.push((cx, cy, cz, cell, Vec::new(), [0, 0], local));
                    }
                }
            }
        }
    }
    blocks
}

fn build_ray_emitter_fixture(name: &str, textures: &BlockTextures) -> Vec<RayFixtureEntry> {
    let mut blocks = Vec::new();
    let floor = ray_fixture_block([15, 13, 24], true, true, 0);
    for x in 5..=11 {
        for z in 5..=11 {
            blocks.push((x, 63, z, floor, Vec::new(), [0, 0], Vec::new()));
        }
    }
    let mut push_emitter = |path: &str,
                            props: &[(&str, &str)],
                            emission: u8,
                            color: [u8; 3],
                            layer: u8,
                            cube: bool,
                            fallback_tile: &str| {
        let appearance = textures.appearance_state(path, props);
        let fallback = textures.tile(fallback_tile).unwrap_or(0);
        let mut face_tiles = appearance.face_tiles;
        for tile in &mut face_tiles {
            if *tile == 0 {
                *tile = fallback;
            }
        }
        let (boxes, uvs, quads) = if cube {
            (Vec::new(), [0, 0], Vec::new())
        } else if let Some(quads) = emitter_quads(path, appearance.model.as_deref()) {
            (Vec::new(), [0, 0], quads)
        } else {
            (
                emitter_boxes(path, appearance.model.as_deref()),
                emitter_uvs(appearance.model.as_deref()),
                Vec::new(),
            )
        };
        eprintln!(
            "AUTOPLAY EMITTER name={path} boxes={} quads={} model={} tiles={:?} fallback_tile={fallback}",
            boxes.len(),
            quads.len(),
            appearance.model.is_some(),
            face_tiles
        );
        let block = VoxelBlock {
            color,
            air: false,
            opaque: cube,
            full_cube: cube,
            fluid: VoxelFluid::None,
            face_tiles,
            plant_tile: 0,
            tint: [255, 255, 255],
            top_tint: [255, 255, 255],
            cactus: false,
            model_id: 0,
            waterlogged: false,
            emission,
            fluid_tile: 0,
            layer,
            tint_kind: 0,
        };
        blocks.push((8, 64, 8, block, boxes, uvs, quads));
    };
    match name {
        "lava" => {
            let block = VoxelBlock {
                color: [255, 120, 30],
                air: false,
                opaque: false,
                full_cube: false,
                fluid: VoxelFluid::Lava,
                face_tiles: [0; 6],
                plant_tile: 0,
                tint: [255, 255, 255],
                top_tint: [255, 255, 255],
                cactus: false,
                model_id: 0,
                waterlogged: false,
                emission: 15,
                fluid_tile: textures.tile("lava_still").unwrap_or(0),
                layer: 0,
                tint_kind: 0,
            };
            eprintln!("AUTOPLAY EMITTER name=lava fluid_tile={}", block.fluid_tile);
            blocks.push((8, 64, 8, block, Vec::new(), [0, 0], Vec::new()));
        }
        "glowstone" => push_emitter("glowstone", &[], 15, [255, 220, 140], 0, true, "glowstone"),
        "magma_block" => push_emitter("magma_block", &[], 3, [180, 80, 20], 0, true, "magma"),
        "sea_lantern" => push_emitter(
            "sea_lantern",
            &[],
            15,
            [190, 240, 230],
            0,
            true,
            "sea_lantern",
        ),
        "shroomlight" => push_emitter(
            "shroomlight",
            &[],
            15,
            [255, 190, 80],
            0,
            true,
            "shroomlight",
        ),
        "jack_o_lantern" => push_emitter(
            "jack_o_lantern",
            &[("facing", "south")],
            15,
            [220, 140, 50],
            0,
            true,
            "jack_o_lantern",
        ),
        "fire" => push_emitter(
            "fire",
            &[
                ("age", "0"),
                ("east", "false"),
                ("north", "false"),
                ("south", "false"),
                ("up", "false"),
                ("west", "false"),
            ],
            15,
            [255, 150, 40],
            0,
            false,
            "fire_0",
        ),
        "fire_up" => push_emitter(
            "fire",
            &[
                ("age", "0"),
                ("east", "false"),
                ("north", "false"),
                ("south", "false"),
                ("up", "true"),
                ("west", "false"),
            ],
            15,
            [255, 150, 40],
            0,
            false,
            "fire_0",
        ),
        "soul_fire" => push_emitter(
            "soul_fire",
            &[
                ("age", "0"),
                ("east", "false"),
                ("north", "false"),
                ("south", "false"),
                ("up", "false"),
                ("west", "false"),
            ],
            10,
            [80, 190, 255],
            0,
            false,
            "soul_fire_0",
        ),
        "campfire" => push_emitter(
            "campfire",
            &[
                ("facing", "south"),
                ("lit", "true"),
                ("signal_fire", "false"),
                ("waterlogged", "false"),
            ],
            15,
            [255, 140, 40],
            5,
            false,
            "campfire_log_lit",
        ),
        "soul_campfire" => push_emitter(
            "soul_campfire",
            &[
                ("facing", "south"),
                ("lit", "true"),
                ("signal_fire", "false"),
                ("waterlogged", "false"),
            ],
            10,
            [90, 200, 255],
            5,
            false,
            "soul_campfire_log_lit",
        ),
        "torch" => push_emitter("torch", &[], 14, [255, 200, 90], 0, false, "torch"),
        "soul_torch" => push_emitter(
            "soul_torch",
            &[],
            10,
            [120, 210, 255],
            0,
            false,
            "soul_torch",
        ),
        "wall_torch" => push_emitter(
            "wall_torch",
            &[("facing", "south")],
            14,
            [255, 200, 90],
            0,
            false,
            "torch",
        ),
        "soul_wall_torch" => push_emitter(
            "soul_wall_torch",
            &[("facing", "south")],
            10,
            [120, 210, 255],
            0,
            false,
            "soul_torch",
        ),
        "lantern" => push_emitter(
            "lantern",
            &[("hanging", "false"), ("waterlogged", "false")],
            15,
            [255, 190, 90],
            0,
            false,
            "lantern",
        ),
        "soul_lantern" => push_emitter(
            "soul_lantern",
            &[("hanging", "false"), ("waterlogged", "false")],
            10,
            [140, 210, 255],
            0,
            false,
            "soul_lantern",
        ),
        "candle" => push_emitter(
            "candle",
            &[("candles", "1"), ("lit", "true"), ("waterlogged", "false")],
            3,
            [255, 210, 130],
            0,
            false,
            "candle_lit",
        ),
        "end_rod" => push_emitter(
            "end_rod",
            &[("facing", "up")],
            14,
            [240, 230, 220],
            0,
            false,
            "end_rod",
        ),
        "redstone_torch" => push_emitter(
            "redstone_torch",
            &[("lit", "true")],
            7,
            [255, 50, 30],
            0,
            false,
            "redstone_torch",
        ),
        "redstone_wall_torch" => push_emitter(
            "redstone_wall_torch",
            &[("facing", "south"), ("lit", "true")],
            7,
            [255, 50, 30],
            0,
            false,
            "redstone_torch",
        ),
        "glow_lichen" => push_emitter(
            "glow_lichen",
            &[
                ("down", "true"),
                ("east", "true"),
                ("north", "true"),
                ("south", "true"),
                ("up", "true"),
                ("west", "true"),
            ],
            7,
            [130, 190, 170],
            0,
            false,
            "glow_lichen",
        ),
        other => eprintln!("AUTOPLAY EMITTER unknown name={other}"),
    }
    blocks
}

fn build_ray_end_portal_fixture() -> Vec<(i32, i32, i32, VoxelBlock)> {
    let mut blocks = Vec::new();
    let floor = ray_fixture_block([15, 13, 24], true, true, 0);
    for x in 5..=11 {
        for z in 5..=11 {
            blocks.push((x, 63, z, floor));
        }
    }
    let frame = ray_fixture_block([52, 118, 96], true, true, 0);
    for x in 7..=9 {
        for z in [6, 10] {
            blocks.push((x, 64, z, frame));
        }
    }
    for z in 7..=9 {
        for x in [6, 10] {
            blocks.push((x, 64, z, frame));
        }
    }
    let portal = ray_fixture_block([20, 5, 35], false, false, 1);
    for x in 7..=9 {
        for z in 7..=9 {
            blocks.push((x, 64, z, portal));
        }
    }
    blocks
}

pub(super) struct AutoplayLayerSource {
    blocks: Vec<(i32, i32, i32, VoxelBlock)>,
}

impl VoxelSource for AutoplayLayerSource {
    fn chunk_origin(&self) -> (i64, i64) {
        (0, 0)
    }

    fn min_y(&self) -> i32 {
        60
    }

    fn height(&self) -> i32 {
        64
    }

    fn voxel(&self, local_x: i32, y: i32, local_z: i32) -> Option<VoxelBlock> {
        self.blocks
            .iter()
            .find(|(x, by, z, _)| *x == local_x && *by == y && *z == local_z)
            .map(|(_, _, _, block)| *block)
    }

    fn entities(&self) -> &[SimpleEntity] {
        &[]
    }
}

pub(super) struct AutoplayEntitySource {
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
