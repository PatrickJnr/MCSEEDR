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
        self.iso_target = target;
        self.iso_goal_target = target;
        self.iso_yaw = ISO_DEFAULT_YAW;
        self.iso_goal_yaw = ISO_DEFAULT_YAW;
        self.iso_pitch = ISO_DEFAULT_PITCH;
        self.iso_goal_pitch = ISO_DEFAULT_PITCH;
        self.iso_scale = ISO_DEFAULT_SCALE;
        self.iso_goal_scale = ISO_DEFAULT_SCALE;
        self.camera_mode = CameraMode::Orbit;
        self.pending_auto_y = true;
        self.sync_fly_from_orbit();
        self.sync_walk_from_fly();
    }

    pub(super) fn orbit_max_distance(&self) -> f64 {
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

    pub(super) fn orbit_eye(&self) -> [f64; 3] {
        let yaw = self.orbit_yaw.to_radians();
        let pitch = self.orbit_pitch.clamp(-89.0, 89.0).to_radians();
        let horizontal = self.orbit_distance * pitch.cos();
        [
            self.orbit_target[0] + horizontal * yaw.sin(),
            self.orbit_target[1] + self.orbit_distance * pitch.sin(),
            self.orbit_target[2] + horizontal * yaw.cos(),
        ]
    }

    pub(super) fn iso_forward(&self) -> [f64; 3] {
        let yaw = self.iso_yaw.to_radians();
        let pitch = self.iso_pitch.clamp(-89.0, 89.0).to_radians();
        [
            -pitch.cos() * yaw.sin(),
            -pitch.sin(),
            -pitch.cos() * yaw.cos(),
        ]
    }

    pub(super) fn iso_distance(&self) -> f64 {
        let far_extent = (self.view_distance * 2 + 4) as f64 * 16.0 * 1.2;
        far_extent + 128.0
    }

    pub(super) fn iso_eye(&self) -> [f64; 3] {
        let forward = self.iso_forward();
        let distance = self.iso_distance();
        [
            self.iso_target[0] - forward[0] * distance,
            self.iso_target[1] - forward[1] * distance,
            self.iso_target[2] - forward[2] * distance,
        ]
    }

    pub(super) fn fly_forward(&self) -> [f64; 3] {
        let yaw = self.fly_yaw.to_radians();
        let pitch = self.fly_pitch.to_radians();
        [
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
        ]
    }

    pub(super) fn walk_eye(&self) -> [f64; 3] {
        [self.walk_pos[0], self.walk_pos[1] + 1.62, self.walk_pos[2]]
    }

    pub(super) fn walk_forward(&self) -> [f64; 3] {
        let yaw = self.walk_yaw.to_radians();
        let pitch = self.walk_pitch.to_radians();
        [
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
        ]
    }

    pub(super) fn sync_fly_from_orbit(&mut self) {
        let eye = self.orbit_eye();
        self.fly_pos = eye;
        self.fly_yaw = self.orbit_yaw + 180.0;
        self.fly_pitch = -self.orbit_pitch;
    }

    pub(super) fn sync_orbit_from_fly(&mut self) {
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

    pub(super) fn sync_walk_from_fly(&mut self) {
        self.walk_pos = [self.fly_pos[0], self.fly_pos[1] - 1.62, self.fly_pos[2]];
        self.walk_yaw = self.fly_yaw;
        self.walk_pitch = self.fly_pitch.clamp(-89.0, 89.0);
        self.walk_vel_y = 0.0;
        self.walk_on_ground = false;
    }

    pub(super) fn sync_fly_from_walk(&mut self) {
        self.fly_pos = self.walk_eye();
        self.fly_yaw = self.walk_yaw;
        self.fly_pitch = self.walk_pitch;
    }

    pub(super) fn sync_orbit_from_walk(&mut self) {
        self.sync_fly_from_walk();
        self.sync_orbit_from_fly();
    }

    pub(super) fn sync_walk_from_orbit(&mut self) {
        self.sync_fly_from_orbit();
        self.sync_walk_from_fly();
    }

    pub(super) fn camera_eye_target(&self) -> ([f64; 3], [f64; 3]) {
        if self.iso_enabled {
            return (self.iso_eye(), self.iso_target);
        }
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

    pub(super) fn focus_block(&self) -> [f64; 3] {
        if self.iso_enabled {
            return self.iso_target;
        }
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

    pub(super) fn focus_chunk(&self) -> ChunkPos {
        let focus = self.focus_block();
        ChunkPos::new(
            (focus[0].floor() as i64).div_euclid(16),
            (focus[2].floor() as i64).div_euclid(16),
        )
    }

    pub(super) fn effective_cut(&self) -> Option<i32> {
        self.applied_cut
    }

    pub(super) fn fly_move_axis(&mut self, axis: usize, delta: f64) {
        let mut pos = self.fly_pos;
        fly_move_axis_with(&mut pos, axis, delta, &|x, y, z| {
            self.streamer.is_solid(x, y, z)
        });
        self.fly_pos = pos;
    }

    pub(super) fn walk_move_axis(&mut self, axis: usize, delta: f64) {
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

    pub(super) fn tick_camera(&mut self, ctx: &egui::Context, dt: f64) {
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
        if self.iso_enabled {
            let yaw_delta = ((self.iso_goal_yaw - self.iso_yaw + 540.0) % 360.0) - 180.0;
            self.iso_yaw += yaw_delta * blend;
            self.iso_pitch += (self.iso_goal_pitch - self.iso_pitch) * blend;
            let scale_blend = 1.0 - (-dt * 12.0).exp();
            self.iso_scale += (self.iso_goal_scale - self.iso_scale) * scale_blend;
            for axis in 0..3 {
                self.iso_target[axis] +=
                    (self.iso_goal_target[axis] - self.iso_target[axis]) * blend;
            }
        }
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

    pub(super) fn sync_unused_goals(&mut self) {
        if self.camera_mode == CameraMode::Fly {
            let forward = self.fly_forward();
            self.orbit_target = [
                self.fly_pos[0] + forward[0] * self.orbit_distance,
                self.fly_pos[1] + forward[1] * self.orbit_distance,
                self.fly_pos[2] + forward[2] * self.orbit_distance,
            ];
        }
    }

    pub(super) fn camera_settled(&self) -> bool {
        if self.iso_enabled {
            let yaw_delta = ((self.iso_goal_yaw - self.iso_yaw + 540.0) % 360.0) - 180.0;
            return yaw_delta.abs() < 0.05
                && (self.iso_goal_pitch - self.iso_pitch).abs() < 0.05
                && (self.iso_goal_scale - self.iso_scale).abs() < 0.05
                && (0..3)
                    .all(|axis| (self.iso_goal_target[axis] - self.iso_target[axis]).abs() < 0.05);
        }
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

    pub(super) fn panel_name(&self) -> &'static str {
        PANELS
            .iter()
            .find(|(panel, _)| *panel == self.panel)
            .map(|(_, name)| *name)
            .unwrap_or("?")
    }

    pub(super) fn camera_mode_label(&self) -> &'static str {
        match self.camera_mode {
            CameraMode::Orbit => "Orbit",
            CameraMode::Fly => "Fly",
            CameraMode::Walk => "Walk",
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
            self.orbit_distance = 42.0;
            self.orbit_goal_distance = 42.0;
            self.orbit_yaw = 35.0;
            self.orbit_goal_yaw = 35.0;
            self.orbit_pitch = 28.0;
            self.orbit_goal_pitch = 28.0;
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
        let y = self.orbit_goal_target[1] - 2.0;
        self.jump_to_history(GotoHistoryEntry { dimension, x, y, z }, ctx);
        self.pending_auto_y = true;
    }

    pub(super) fn jump_to_structure(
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

    pub(super) fn save_camera_bookmark(&mut self) {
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

    pub(super) fn cycle_camera_bookmark(&mut self, ctx: &egui::Context) {
        if self.camera_bookmarks.is_empty() {
            return;
        }
        self.bookmark_index = (self.bookmark_index + 1) % self.camera_bookmarks.len();
        let entry = self.camera_bookmarks[self.bookmark_index].clone();
        self.jump_to_history(entry, ctx);
    }

    pub(super) fn nudge_vertical(&mut self, delta: f64) {
        if self.iso_enabled {
            self.iso_goal_target[1] = (self.iso_goal_target[1] + delta).clamp(-64.0, 320.0);
            self.goto_y = self.iso_goal_target[1].clamp(-64.0, 320.0);
            return;
        }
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

    pub(super) fn unloaded_region_feedback(&self) -> bool {
        self.world_active
            && (self.stream_status.near_loaded < self.stream_status.near_total
                || self.stream_status.queued_jobs > 0)
    }

    pub(super) fn jump_to_history(&mut self, entry: GotoHistoryEntry, ctx: &egui::Context) {
        record_goto(&mut self.goto_history, entry.clone());
        let dimension_changed = self.dimension != entry.dimension;
        self.dimension = entry.dimension;
        if dimension_changed && self.is_terrain_version() {
            self.apply_world_change(ctx, false);
        }
        self.camera_mode = CameraMode::Orbit;
        self.orbit_goal_target = [entry.x, entry.y + 2.0, entry.z];
        if self.iso_enabled {
            self.iso_goal_target = [entry.x, entry.y + 2.0, entry.z];
        }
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
