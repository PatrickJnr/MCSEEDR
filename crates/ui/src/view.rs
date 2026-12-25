use super::*;

impl McseedrApp {
    pub(super) fn water_params(&self) -> mcseedr_renderer::WaterParams {
        if let Some(quality) = mcseedr_renderer::WaterQuality::from_label(&self.water_preset) {
            quality.params()
        } else if self.water_preset == "auto" {
            self.water_resolved.params()
        } else {
            mcseedr_renderer::water_params_from_fields(
                self.water_resolved,
                self.water_reflection_steps,
                self.water_reflection_rays,
                self.water_refraction_taps,
                self.water_wave_layers,
                self.water_wave_intensity,
                self.water_surface_detail,
                self.water_foam,
                self.water_underwater,
                self.water_distance,
                self.water_roughness,
            )
        }
    }

    pub(super) fn scroll_camera(
        &mut self,
        scroll: f32,
        rect: egui::Rect,
        pointer: Option<egui::Pos2>,
    ) {
        match self.camera_mode {
            CameraMode::Orbit => {
                let max_distance = self.orbit_max_distance();
                let old_distance = self.orbit_goal_distance.max(0.001);
                let new_distance =
                    (old_distance * (-scroll as f64 * 0.0016).exp()).clamp(4.0, max_distance);
                if let Some(pointer) = pointer {
                    let (eye, target) = self.camera_eye_target();
                    let forward =
                        normalize3([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]]);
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
                            let pull = (1.0 - new_distance / old_distance).clamp(-1.0, 1.0) * 0.9;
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

    pub(super) fn pointer_ray(
        &self,
        eye: [f64; 3],
        target: [f64; 3],
        rect: egui::Rect,
        pointer: egui::Pos2,
        aspect: f32,
    ) -> ([f64; 3], [f64; 3]) {
        let forward = normalize3([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]]);
        let right = normalize3(cross3(forward, [0.0, 1.0, 0.0]));
        let up = cross3(right, forward);
        let ndc_x = ((pointer.x - rect.left()) / rect.width()) as f64 * 2.0 - 1.0;
        let ndc_y = 1.0 - ((pointer.y - rect.top()) / rect.height()) as f64 * 2.0;
        if self.iso_enabled {
            let half = self.iso_scale;
            let back = self.iso_distance().min(96.0);
            let origin = [
                target[0] - forward[0] * back
                    + right[0] * ndc_x * aspect as f64 * half
                    + up[0] * ndc_y * half,
                target[1] - forward[1] * back
                    + right[1] * ndc_x * aspect as f64 * half
                    + up[1] * ndc_y * half,
                target[2] - forward[2] * back
                    + right[2] * ndc_x * aspect as f64 * half
                    + up[2] * ndc_y * half,
            ];
            (origin, forward)
        } else {
            let tan = (self.fov.to_radians() * 0.5).tan();
            let dir = normalize3([
                forward[0] + right[0] * ndc_x * aspect as f64 * tan + up[0] * ndc_y * tan,
                forward[1] + right[1] * ndc_x * aspect as f64 * tan + up[1] * ndc_y * tan,
                forward[2] + right[2] * ndc_x * aspect as f64 * tan + up[2] * ndc_y * tan,
            ]);
            (eye, dir)
        }
    }

    pub(super) fn viewport_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.panel == PanelKind::Player && self.panel_open {
            self.player_viewport(ui, ctx);
            return;
        }
        if self.panel == PanelKind::Gallery && self.panel_open {
            self.gallery_viewport(ui, ctx);
            return;
        }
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
                c_error(),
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
                    if self.iso_enabled {
                        self.iso_goal_yaw -= delta.x as f64 * 0.28;
                        self.iso_goal_pitch =
                            (self.iso_goal_pitch - delta.y as f64 * 0.24).clamp(-89.0, 89.0);
                    } else {
                        self.orbit_goal_yaw -= delta.x as f64 * 0.28;
                        self.orbit_goal_pitch =
                            (self.orbit_goal_pitch - delta.y as f64 * 0.24).clamp(-89.0, 89.0);
                    }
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
        if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
            || (shift && response.dragged_by(egui::PointerButton::Primary))
        {
            let delta = response.drag_delta();
            if self.iso_enabled {
                let forward = self.iso_forward();
                let right = normalize3(cross3(forward, [0.0, 1.0, 0.0]));
                let flat = normalize3([forward[0], 0.0, forward[2]]);
                let units = self.iso_scale * 2.0 / rect.height().max(1.0) as f64;
                for axis in 0..3 {
                    self.iso_goal_target[axis] +=
                        (-right[axis] * delta.x as f64 + flat[axis] * delta.y as f64) * units;
                }
            } else if self.camera_mode == CameraMode::Orbit {
                let (eye, target) = self.camera_eye_target();
                let forward =
                    normalize3([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]]);
                let right = normalize3(cross3(forward, [0.0, 1.0, 0.0]));
                let up = cross3(right, forward);
                let scale = self.orbit_distance * 0.0016;
                for axis in 0..3 {
                    self.orbit_goal_target[axis] +=
                        (-right[axis] * delta.x as f64 + up[axis] * delta.y as f64) * scale;
                }
            }
        }
        if response.hovered() && scroll.abs() > 0.0 {
            if self.iso_enabled {
                let factor = (-scroll as f64 * 0.0016).exp();
                let old_scale = self.iso_goal_scale.max(0.001);
                let new_scale = (old_scale * factor).clamp(4.0, 400.0);
                if let Some(pointer) = ui.input(|input| input.pointer.hover_pos()) {
                    let (eye, target) = self.camera_eye_target();
                    let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);
                    let (origin, dir) = self.pointer_ray(eye, target, rect, pointer, aspect);
                    if dir[1].abs() > 1e-5 {
                        let t = (self.iso_goal_target[1] - origin[1]) / dir[1];
                        if t > 0.0 {
                            let hit = [
                                origin[0] + dir[0] * t,
                                origin[1] + dir[1] * t,
                                origin[2] + dir[2] * t,
                            ];
                            let ratio = new_scale / old_scale;
                            self.iso_goal_target[0] =
                                hit[0] + (self.iso_goal_target[0] - hit[0]) * ratio;
                            self.iso_goal_target[2] =
                                hit[2] + (self.iso_goal_target[2] - hit[2]) * ratio;
                        }
                    }
                }
                self.iso_goal_scale = new_scale;
            } else {
                let pointer = ui.input(|input| input.pointer.hover_pos());
                self.scroll_camera(scroll, rect, pointer);
            }
        }
        if response.double_clicked() {
            self.reset_camera_home();
        }
        if !self.seed_focused && ui.input(|input| input.key_pressed(egui::Key::O)) {
            let focus = self.focus_block();
            self.iso_enabled = !self.iso_enabled;
            if self.iso_enabled {
                self.iso_target = focus;
                self.iso_goal_target = focus;
            }
        }
        if !self.iso_enabled
            && !self.seed_focused
            && ui.input(|input| input.key_pressed(egui::Key::F))
        {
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
        if !self.iso_enabled
            && !self.seed_focused
            && ui.input(|input| input.key_pressed(egui::Key::G))
        {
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
        let target = if self.iso_enabled {
            target
        } else {
            match self.camera_mode {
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
            }
        };
        let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);
        let far_extent = (self.view_distance * 2 + 4) as f32 * 16.0 * 1.2;
        let lod_range_blocks = self
            .lod_range
            .clamp(crate::stream::LOD_RANGE_MIN, crate::stream::LOD_RANGE_MAX)
            as f32;
        let lod_extends = self.lod_enabled && lod_range_blocks > far_extent;
        let iso_distance = self.iso_distance() as f32;
        let near = if self.iso_enabled { 1.0f32 } else { 0.08f32 };
        let lod_far = if self.lod_enabled {
            lod_range_blocks * 1.6 + 512.0
        } else {
            0.0
        };
        let far = if self.iso_enabled {
            (iso_distance + far_extent * 2.0 + 512.0).max(iso_distance + lod_far)
        } else {
            (far_extent * 6.0 + 256.0).max(512.0).max(lod_far)
        };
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
        let view_proj = if self.iso_enabled {
            orthographic_view_projection(
                eye_rel,
                target_rel,
                self.iso_scale.max(4.0) as f32,
                aspect,
                near,
                far,
            )
        } else {
            view_projection_matrix(eye_rel, target_rel, self.fov, aspect, near, far)
        };
        let default_biome = match self.dimension {
            Dimension::Overworld => "plains",
            Dimension::Nether => "nether_wastes",
            Dimension::End => "the_end",
        };
        let biome = self
            .streamer
            .biome_name_at(
                target[0].floor() as i32,
                target[1].floor() as i32,
                target[2].floor() as i32,
            )
            .unwrap_or_else(|| default_biome.to_string());
        let sky_state = self
            .environment
            .sky_state(self.dimension, &biome, self.time_of_day);
        let underwater = self.streamer.is_water(
            eye[0].floor() as i32,
            eye[1].floor() as i32,
            eye[2].floor() as i32,
        );
        let sky = sky_state.sky_color;
        let water_fog_color = self.environment.water_fog_color(self.dimension, &biome);
        let fog_color = if underwater {
            water_fog_color
        } else {
            sky_state.fog_color
        };
        let water_probe = if underwater {
            [
                eye[0].floor() as i32,
                eye[1].floor() as i32,
                eye[2].floor() as i32,
            ]
        } else {
            [
                target[0].floor() as i32,
                target[1].floor() as i32,
                target[2].floor() as i32,
            ]
        };
        let water_tint = self
            .streamer
            .biome_entry_at(water_probe[0], water_probe[1], water_probe[2])
            .map(|entry| {
                [
                    entry.water_tint[0] as f32 / 255.0,
                    entry.water_tint[1] as f32 / 255.0,
                    entry.water_tint[2] as f32 / 255.0,
                ]
            })
            .unwrap_or([63.0 / 255.0, 118.0 / 255.0, 228.0 / 255.0]);
        let palette = match self.dimension {
            Dimension::Overworld => (sky, fog_color, fog_color),
            Dimension::Nether => (fog_color, fog_color, fog_color),
            Dimension::End => ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], fog_color),
        };
        let forward_raw = [target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]];
        let forward_len = (forward_raw[0] * forward_raw[0]
            + forward_raw[1] * forward_raw[1]
            + forward_raw[2] * forward_raw[2])
            .sqrt()
            .max(1e-6);
        let camera_forward = [
            (forward_raw[0] / forward_len) as f32,
            (forward_raw[1] / forward_len) as f32,
            (forward_raw[2] / forward_len) as f32,
        ];
        let (camera_right, camera_up) = camera_axes(camera_forward);
        let tile_id = |name: &str| -> f32 {
            self.textures
                .as_ref()
                .and_then(|textures| textures.tile(name))
                .unwrap_or(0) as f32
        };
        let moon_names = [
            "env_moon_full_moon",
            "env_moon_waning_gibbous",
            "env_moon_third_quarter",
            "env_moon_waning_crescent",
            "env_moon_new_moon",
            "env_moon_waxing_crescent",
            "env_moon_first_quarter",
            "env_moon_waxing_gibbous",
        ];
        let moon_index = (self.day_counter % 8) as usize;
        let target_block = [
            target[0].floor() as i32,
            target[1].floor() as i32,
            target[2].floor() as i32,
        ];
        let ambient_particle = self
            .environment
            .ambient_particle(&biome)
            .map(|(kind, probability)| {
                let id = match kind {
                    "minecraft:crimson_spore" | "crimson_spore" => 1.0,
                    "minecraft:warped_spore" | "warped_spore" => 2.0,
                    "minecraft:ash" | "ash" => 3.0,
                    _ => 0.0,
                };
                [1.0, probability, id, 0.0]
            })
            .unwrap_or([0.0; 4]);
        let precipitates = self.environment.biome_precipitates(&biome);
        let weather = self.weather && precipitates;
        let weather_snow =
            self.environment
                .biome_snows(&biome, target_block[0], target_block[1], target_block[2]);
        let camera_distance = ((eye[0] - target[0]).powi(2)
            + (eye[1] - target[1]).powi(2)
            + (eye[2] - target[2]).powi(2))
        .sqrt() as f32;
        let zoom_excess = (camera_distance - 96.0).max(0.0);
        let (fog_start, fog_end) = if self.fog_enabled {
            if underwater {
                self.environment.water_fog_range(self.dimension, &biome)
            } else if lod_extends {
                let start = self.view_distance as f32 * 16.0 * 0.72;
                let end = (lod_range_blocks + camera_distance - 48.0).max(start + 64.0);
                (start, end.max(start + 64.0))
            } else if let Some((start, end)) = self.environment.fog_range(self.dimension) {
                let offset = if self.iso_enabled { iso_distance } else { 0.0 };
                (start + offset, end + offset)
            } else if self.iso_enabled {
                let start =
                    (self.view_distance as f32 * 16.0 * 0.72).max(self.iso_scale as f32 * 1.15);
                let end = (far_extent * 0.97).max(start + 32.0);
                (iso_distance + start, iso_distance + end)
            } else {
                let start = self.view_distance as f32 * 16.0 * 0.72 + zoom_excess * 0.9;
                let end = far_extent * 0.97 + zoom_excess * 1.15;
                (start, end.max(start + 32.0))
            }
        } else {
            (far * 0.9, far)
        };
        let frame_time = ctx.input(|input| input.time) as f32;
        if self.animations {
            self.streamer.advance_fixture_animation(frame_time);
        }
        let flash_time = if self.animations {
            frame_time as f64 * 20.0
        } else {
            0.0
        };
        let flash_ticks = flash_time.floor() as i64;
        let flash_partial = (flash_time - flash_ticks as f64) as f32;
        let (end_flash_intensity, end_flash_x, end_flash_y) =
            end_flash_state(flash_ticks, flash_partial);
        let sky_fog_end = if self.fog_enabled {
            if self.lod_enabled {
                (lod_range_blocks * 0.35).clamp(128.0, 1024.0)
            } else {
                (self.view_distance as f32 * 16.0).min(512.0)
            }
        } else {
            512.0
        };
        let globals = FrameGlobals {
            view_proj,
            anchor,
            eye,
            fog_color: palette.2,
            ambient_particle,
            sky_top: palette.0,
            sky_bottom: palette.1,
            sky_fog_end,
            fog_start,
            fog_end,
            time: frame_time,
            animate: self.animations,
            chunk_animation: self.chunk_animation,
            underwater,
            dark_disc: eye[1] < 63.0 && !underwater,
            camera_forward,
            camera_right,
            camera_up,
            tan_half_fov: (self.fov.to_radians() * 0.5).tan() as f32,
            aspect,
            time_of_day: self.time_of_day,
            weather,
            weather_snow,
            dimension_id: match self.dimension {
                Dimension::Overworld => 0.0,
                Dimension::Nether => 1.0,
                Dimension::End => 2.0,
            },
            cloud_height: self.environment.cloud_height(),
            sun_tile: tile_id("env_sun"),
            moon_tile: tile_id(moon_names[moon_index]),
            end_sky_tile: tile_id("env_end_sky"),
            weather_tile: tile_id(if weather_snow { "env_snow" } else { "env_rain" }),
            cloud_tile: tile_id("env_clouds"),
            layer_tiles: [
                tile_id("env_end_gateway_beam"),
                tile_id("env_beacon_beam"),
                tile_id("env_conduit_wind"),
                tile_id("env_smoke"),
            ],
            end_flash_tile: tile_id("env_end_flash"),
            end_flash_intensity,
            end_flash_x,
            end_flash_y,
            sunrise_color: sky_state.sunrise_color,
            cloud_color: sky_state.cloud_color,
            cloud_alpha: sky_state.cloud_alpha,
            star_angle: sky_state.star_angle,
            star_brightness: sky_state.star_brightness,
            sky_light_factor: sky_state.sky_light_factor,
            sky_light_level: sky_state.sky_light_level,
            sky_light_color: sky_state.sky_light_color,
            moon_phase: moon_index as f32,
            sun_angle: sky_state.sun_angle,
            moon_angle: sky_state.moon_angle,
            cloud_speed: mcseedr_renderer::CLOUD_BLOCKS_PER_SECOND,
            cloud_cell: mcseedr_renderer::CLOUD_CELL_SIZE,
            cloud_thickness: mcseedr_renderer::CLOUD_THICKNESS,
            ortho: self.iso_enabled,
            visual_effects: self.visual_effects,
            bloom: self.visual_effects_bloom,
            shadows: self.shadows,
            ssao: self.ambient_occlusion,
            reflections: self.reflections,
            water: self.water_params(),
            water_tint,
            water_fog_color,
            water_clock: std::env::var("MCSEEDR_WATER_CLOCK")
                .ok()
                .and_then(|value| value.parse::<f32>().ok())
                .unwrap_or(frame_time),
            raymarch: self.raymarch,
        };
        let raymarch_world = if self.raymarch {
            Some(
                self.streamer
                    .raymarch_world(self.effective_cut(), frame_time),
            )
        } else {
            None
        };
        let mut render_chunks = self.streamer.render_chunks();
        if self.autoplay.is_some()
            && self.autoplay_entities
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
                raymarch_world,
                ray_query: self.ray_query,
                stats: self.gpu_stats.clone(),
                atlas_id: self.atlas.as_ref().map(|atlas| atlas.id).unwrap_or(0),
                atlas: self.atlas.clone(),
                readback: self.gpu_readback.clone(),
                camera: Camera::look_at(eye, target, self.fov),
            },
        ));
        if self.export_clean {
            return;
        }

        let pointer = ui.input(|input| input.pointer.hover_pos());
        if response.hovered()
            && let Some(pointer) = pointer
        {
            let (origin, dir) = self.pointer_ray(eye, target, rect, pointer, aspect);
            let max_distance = if self.iso_enabled {
                self.iso_distance() + far_extent as f64 * 1.5
            } else {
                far_extent as f64
            };
            self.hover = self.streamer.raycast(origin, dir, max_distance);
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
                (pin.x - anchor[0]) as f32 + 0.5,
                (pin.y - anchor[1]) as f32 + 1.5,
                (pin.z - anchor[2]) as f32 + 0.5,
            ];
            if let Some(ndc) = project_ndc(&view_proj, rel)
                && ndc[0].abs() <= 1.05
                && ndc[1].abs() <= 1.05
            {
                let pos = egui::pos2(
                    rect.left() + (ndc[0] * 0.5 + 0.5) * rect.width(),
                    rect.top() + (0.5 - ndc[1] * 0.5) * rect.height(),
                );
                painter.circle_filled(pos, 6.0, c_overlay());
                painter.circle_filled(pos, 4.5, c_accent());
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
                if self.iso_enabled {
                    "Drag to rotate · right-drag to pan · scroll to zoom".to_string()
                } else {
                    "Drag to orbit · scroll to zoom".to_string()
                }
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
            (rect.width() - 28.0).max(180.0),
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
                painter.circle_stroke(screen, 7.0, egui::Stroke::new(2.0, c_accent()));
                painter.line_segment(
                    [
                        screen - egui::vec2(11.0, 0.0),
                        screen + egui::vec2(11.0, 0.0),
                    ],
                    egui::Stroke::new(1.0, c_accent()),
                );
                painter.line_segment(
                    [
                        screen - egui::vec2(0.0, 11.0),
                        screen + egui::vec2(0.0, 11.0),
                    ],
                    egui::Stroke::new(1.0, c_accent()),
                );
            }
        }
        let compact_overlay = rect.width() < 960.0;
        let state_text = if self.iso_enabled {
            if compact_overlay {
                "ISOMETRIC · drag rotate · wheel zoom · O perspective"
            } else {
                "ISOMETRIC · drag rotate · right-drag pan · wheel zoom · O perspective"
            }
        } else {
            match self.camera_mode {
                CameraMode::Orbit => {
                    if compact_overlay {
                        "ORBIT · drag orbit · scroll zoom · F fly · G walk"
                    } else {
                        "ORBIT · drag orbit · right-drag pan · scroll zoom · double-click reset · F fly · G walk · O isometric"
                    }
                }
                CameraMode::Fly => {
                    if self.fly_no_clip {
                        "FLY NO-CLIP · WASD move · Space/Ctrl up/down · Shift boost · F orbit · G walk"
                    } else if compact_overlay {
                        "FLY · WASD move · Space/Ctrl up/down · F orbit · G walk"
                    } else {
                        "FLY · WASD move · Space up · Ctrl down · Shift boost · F orbit · G walk"
                    }
                }
                CameraMode::Walk => {
                    if compact_overlay {
                        "WALK · WASD walk · Space jump · Shift sprint · G fly"
                    } else {
                        "WALK · WASD walk · Space jump · Shift sprint · F orbit · G fly"
                    }
                }
            }
        };
        draw_pill(
            &painter,
            egui::pos2(rect.left() + 14.0, rect.top() + 14.0),
            egui::Align2::LEFT_TOP,
            state_text,
            c_accent(),
        );
        let loading_terrain = self.stream_status.busy
            || self.stream_status.near_loaded < self.stream_status.near_total
            || self.stream_status.lod_loaded < self.stream_status.lod_total;
        if loading_terrain || self.unloaded_region_feedback() {
            let (text, color) = if self.unloaded_region_feedback() {
                (
                    format!(
                        "Loading region · near {}/{} · queued {}",
                        self.stream_status.near_loaded,
                        self.stream_status.near_total,
                        self.stream_status.queued_jobs
                    ),
                    c_warn(),
                )
            } else {
                (
                    format!(
                        "Loading terrain {:.0}% · near {}/{} · LOD {}/{}",
                        self.load_progress_fraction() * 100.0,
                        self.stream_status.near_loaded,
                        self.stream_status.near_total,
                        self.stream_status.lod_loaded,
                        self.stream_status.lod_total
                    ),
                    c_accent(),
                )
            };
            draw_pill(
                &painter,
                egui::pos2(rect.left() + 14.0, rect.top() + 48.0),
                egui::Align2::LEFT_TOP,
                &text,
                color,
            );
        }

        self.view_controls_overlay(ctx, rect);
    }

    #[allow(deprecated)]
    pub(super) fn view_controls_overlay(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        let area_pos = egui::pos2(rect.right() - 96.0, rect.top() + 16.0);
        egui::Area::new(egui::Id::new("mcseedr-view-controls"))
            .order(egui::Order::Foreground)
            .fixed_pos(area_pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(c_overlay())
                    .stroke(egui::Stroke::new(1.0, c_border_soft()))
                    .corner_radius(egui::CornerRadius::same(RADIUS))
                    .inner_margin(egui::Margin::symmetric(8, 10))
                    .show(ui, |ui| {
                        ui.set_width(64.0);
                        ui.spacing_mut().slider_width = 128.0;
                        let range = match self.dimension {
                            Dimension::Overworld => -64..=320,
                            Dimension::Nether | Dimension::End => 0..=256,
                        };
                        self.y_slider = self.y_slider.clamp(*range.start(), *range.end());
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new("Y")
                                    .size(12.0)
                                    .strong()
                                    .color(c_accent()),
                            );
                            let response = with_focus_ring(
                                ui.add(
                                    egui::Slider::new(&mut self.y_slider, range)
                                        .vertical()
                                        .show_value(false)
                                        .trailing_fill(true),
                                ),
                                RADIUS_SMALL,
                            )
                            .on_hover_text("Drag to slice terrain at this Y level.");
                            if response.changed() {
                                self.view_mode = ViewMode::Underground;
                            }
                            let apply_now = response.drag_stopped()
                                || (response.changed() && !response.is_pointer_button_down_on());
                            if self.view_mode == ViewMode::Underground && apply_now {
                                self.applied_cut = Some(self.y_slider);
                                self.orbit_goal_target[1] = self.y_slider as f64 + 4.0;
                                if self.iso_enabled {
                                    self.iso_goal_target[1] = self.y_slider as f64 + 4.0;
                                }
                            }
                            ui.add_space(5.0);
                            let (mode_text, mode_color) = if self.view_mode == ViewMode::Underground
                            {
                                ("SLICE", c_accent())
                            } else {
                                ("SURFACE", c_muted())
                            };
                            ui.label(
                                egui::RichText::new(mode_text)
                                    .size(9.0)
                                    .strong()
                                    .color(mode_color),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                egui::RichText::new(format!("You are\nat Y {}", self.y_slider))
                                    .size(10.5)
                                    .color(c_text()),
                            );
                            if self.view_mode == ViewMode::Underground {
                                ui.add_space(5.0);
                                if compact_button(ui, "Surface")
                                    .on_hover_text("Restore full terrain and clear the Y slice.")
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

    pub(super) fn placeholder_overlay(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        ctx: &egui::Context,
    ) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, egui::CornerRadius::ZERO, c_placeholder());
        let card_size = egui::vec2(
            520.0_f32.min(rect.width() - 32.0),
            260.0_f32.min(rect.height() - 32.0),
        );
        let card_rect = egui::Rect::from_center_size(rect.center(), card_size);
        painter.rect_filled(card_rect, egui::CornerRadius::same(RADIUS), c_card());
        painter.rect_stroke(
            card_rect,
            egui::CornerRadius::same(RADIUS),
            egui::Stroke::new(1.0, c_border()),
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
                    .color(c_text()),
            );
            content.add_space(8.0);
            content.label(egui::RichText::new("Bedrock 1.18 to 1.21 share the Java Overworld biome model from 1.18.30, so the Biomes panel shows a real Cubiomes Overworld biome map for the same seed. Block terrain, features, caves, structures, spawn and the Nether and End are Unsupported and nothing is guessed. Slime chunks use the fixed seed-independent Bedrock pattern.").color(c_muted()));
            return;
        }
        if let Some(entry) = self.current_entry()
            && !self.is_terrain_version()
        {
            content.label(
                egui::RichText::new(format!("Java {} · {} backend", entry.id, entry.backend))
                    .size(20.0)
                    .strong()
                    .color(c_text()),
            );
            content.add_space(8.0);
            content.label(
                egui::RichText::new("3D block terrain is Unsupported for this version. This version is map-only: open the Biomes or Structures panel to explore real Cubiomes biome data and Approximate relief shading. Relief is a height estimate, not block terrain, and no hills or terrain are invented.")
                    .color(c_muted()),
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
                .color(c_text()),
        );
        content.add_space(6.0);
        content.label(
            egui::RichText::new(format!("Type a seed in the top bar and press Enter or Load. Terrain is generated from the official {version_label} server jar in your local cache, in 3D on the GPU."))
                .color(c_muted()),
        );
        content.add_space(10.0);
        if self.textures_loading() {
            content.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(18.0).color(c_accent()));
                ui.label(
                    egui::RichText::new(
                        "Loading Minecraft block textures and models in the background...",
                    )
                    .color(c_accent()),
                );
            });
            ctx.request_repaint();
        } else if self.downloading {
            content.label(
                egui::RichText::new(format!("Downloading official {version_label} data..."))
                    .color(c_warn()),
            );
            ctx.request_repaint();
        } else {
            let label = if self.jar_path().is_file() {
                "Load terrain".to_string()
            } else {
                format!("Download official {version_label} data and load")
            };
            if primary_button_sized(&mut content, &label, true, 260.0).clicked() {
                self.start_load(ctx, true);
            }
            content.add_space(6.0);
            content.label(
                egui::RichText::new("The first load downloads the official server jar into the local cache. Game assets never go into git.")
                    .color(c_muted())
                    .size(11.5),
            );
        }
        if let Some(error) = &self.load_error {
            content.add_space(6.0);
            content.colored_label(c_error(), error);
        }
    }
}
