use super::*;
use mcseedr_core::{TRAIT_SOLID, VoxelSource};
use mcseedr_renderer::{
    Effects, Lightmap, Line, Motes, RAIN_RADIUS, RainColumn, WaterParams, WaterQuality,
    end_flash_state,
};

const CLEAR_AIR: (f32, f32) = (1.0e6, 2.0e6);
const NEAR_DETAIL: f64 = 128.0;
const PIXELS_PER_CELL: f64 = 8.0;
const SAMPLE_WEIGHTS: [f64; 7] = [0.0, 1.0, 4.0, 6.0, 4.0, 1.0, 0.0];
const END_FLASH_LIGHT: [f32; 3] = [172.0 / 255.0, 96.0 / 255.0, 205.0 / 255.0];
const MOON_PHASES: u32 = 8;

pub(super) struct BiomeShare {
    name: String,
    water: [f32; 3],
    weight: f32,
}

pub(super) struct Grab {
    point: [f64; 3],
    at: Instant,
    pointer: egui::Pos2,
}

fn blocks([x, y, z]: [f64; 3]) -> [i32; 3] {
    [x, y, z].map(|value| value.floor() as i32)
}

fn motes(kind: &str, chance: f32) -> Option<Motes> {
    let (color, size, drift, ticks) = match kind.trim_start_matches("minecraft:") {
        "crimson_spore" => ([0.9, 0.4, 0.5], 0.022, [0.0, 0.0, 0.0], 32.0),
        "warped_spore" => ([0.1, 0.1, 0.3], 0.022, [0.0, -0.5, 0.0], 32.0),
        "ash" => ([0.5, 0.5, 0.5], 0.02, [0.0, -0.4, 0.0], 40.0),
        "white_ash" => ([0.73, 0.69, 0.76], 0.022, [-0.9, -0.5, -0.9], 40.0),
        "underwater" => ([0.4, 0.4, 0.7], 0.016, [0.0, 0.0, 0.0], 32.0),
        _ => return None,
    };
    Some(Motes {
        color,
        size,
        drift,
        count: (chance * ticks * 63.0) as u32,
    })
}

fn block_outline(hit: &HoverHit) -> Vec<Line> {
    const GROW: f64 = 0.002;
    let low = [hit.x, hit.y, hit.z].map(|value| value as f64 - GROW);
    let corner = |bits: usize| -> [f64; 3] {
        std::array::from_fn(|axis| {
            low[axis] + f64::from((bits >> axis) as u8 & 1) * (1.0 + 2.0 * GROW)
        })
    };
    (0..3)
        .flat_map(|axis| {
            (0..8)
                .filter(move |bits| bits >> axis & 1 == 0)
                .map(move |bits| (axis, bits))
        })
        .map(|(axis, bits)| Line {
            from: corner(bits),
            to: corner(bits | 1 << axis),
            color: [0.0, 0.0, 0.0, 0.55],
            width: 2.5,
        })
        .collect()
}

impl McseedrApp {
    pub(super) fn water_params(&self) -> WaterParams {
        let mut params = match WaterQuality::from_label(&self.water_preset) {
            Some(quality) => quality.params(),
            None if self.water_preset == "auto" => self.water_resolved.params(),
            None => WaterParams {
                quality: self.water_resolved,
                reflections: self.water_reflections,
                wave_intensity: self.water_wave_intensity,
                surface_detail: self.water_surface_detail,
                foam: self.water_foam,
            },
        };
        if !self.reflections {
            params.reflections = 0.0;
        }
        params
    }

    fn lens(&self, rect: egui::Rect) -> Lens {
        Lens::new(self.rig.camera(), self.rig.ortho(), rect)
    }

    fn far_terrain(&self) -> bool {
        self.lod_enabled && self.dimension != Dimension::Nether && self.applied_cut.is_none()
    }

    fn sight(&self) -> f64 {
        if self.far_terrain() {
            return f64::from(self.lod_range);
        }
        let orbit = if self.rig.mode().at_eye() {
            0.0
        } else {
            self.rig.now().away
        };
        f64::from(self.view_distance * 16) + orbit
    }

    pub(super) fn focus_chunk(&self) -> ChunkPos {
        let [x, _, z] = blocks(self.rig.goal().at);
        ChunkPos::new(i64::from(x.div_euclid(16)), i64::from(z.div_euclid(16)))
    }

    fn stream_view(&self) -> StreamView {
        let camera = self.rig.camera();
        let ahead = self.rig.now().ahead();
        let far = self.far_terrain();
        let mut view = StreamView {
            center: self.focus_chunk(),
            eye: camera.eye,
            ahead,
            radius: self.view_distance,
            far_range: far.then_some(self.lod_range),
            far_detail: NEAR_DETAIL,
            max_y: self.applied_cut,
            smooth_lighting: self.smooth_lighting,
            fade_in: self.chunk_animation,
        };
        if let Some(tall) = self.rig.ortho() {
            let step = PIXELS_PER_CELL * 2.0 * tall / f64::from(self.view_height.max(1.0));
            let [x, _, z] = self.rig.now().at;
            view.eye = [x, 80.0 + step * NEAR_DETAIL / 0.7, z];
            let range = (tall * 5.0).clamp(1024.0, f64::from(LOD_RANGE_MAX));
            view.far_range = far.then_some(range as i32);
        }
        view
    }

    pub(super) fn advance_world(&mut self, keys: &Keys, dt: f64) {
        if !self.world_active {
            return;
        }
        let streamer = &self.streamer;
        self.rig.tick(keys, dt, &|x, y, z| streamer.cell(x, y, z));
        if !keys.idle() {
            self.follow_ground();
        }
        let view = self.stream_view();
        self.stream_status = self.streamer.update(view).clone();
        if let Some(error) = &self.stream_status.error {
            self.load_error = Some(error.clone());
        }
        if self.pending_auto_y {
            self.find_ground();
        }
        self.feel_biomes(dt);
        let rain = f32::from(u8::from(
            self.weather && self.dimension == Dimension::Overworld,
        ));
        let step = dt as f32 * 0.4;
        self.rain += (rain - self.rain).clamp(-step, step);
    }

    fn find_ground(&mut self) {
        let [x, _, z] = self.rig.goal().at;
        if self.dimension != Dimension::Nether {
            if let Some(y) = self.streamer.surface(x, z) {
                self.rig.settle_height(y + 2.0);
                self.pending_auto_y = false;
            }
            return;
        }
        let Some(chunk) = self.streamer.chunk(self.focus_chunk()) else {
            return;
        };
        let [x, _, z] = blocks([x, 0.0, z]).map(|value| value.rem_euclid(16));
        let cell = |y: i32| chunk.cell(x, y, z);
        let pocket = (chunk.min_y + 2..=88).rev().find(|y| {
            (0..3).all(|up| cell(y + up).is_some_and(|cell| cell.air))
                && cell(y - 1).is_some_and(|cell| cell.has(TRAIT_SOLID))
        });
        if let Some(y) = pocket {
            let mut pose = self.rig.goal();
            pose.at[1] = f64::from(y) + 1.0;
            pose.away = pose.away.min(56.0);
            pose.pitch = pose.pitch.clamp(-24.0, -8.0);
            self.rig.place(self.rig.mode(), pose);
        }
        self.pending_auto_y = false;
    }

    fn follow_ground(&mut self) {
        if self.rig.mode().at_eye()
            || self.applied_cut.is_some()
            || self.dimension == Dimension::Nether
        {
            return;
        }
        let [x, y, z] = self.rig.goal().at;
        let lowest = [-6.0, 0.0, 6.0]
            .into_iter()
            .flat_map(|dx| [-6.0, 0.0, 6.0].map(|dz| (x + dx, z + dz)))
            .filter_map(|(x, z)| self.streamer.surface(x, z))
            .fold(f64::INFINITY, f64::min);
        if lowest.is_finite() {
            self.rig
                .shift([0.0, y.clamp(lowest, lowest + 32.0) - y, 0.0]);
        }
    }

    fn feel_biomes(&mut self, dt: f64) {
        let eye = blocks(self.rig.camera().eye);
        let at = if self.streamer.cell(eye[0], eye[1], eye[2]).is_some() {
            self.rig.camera().eye
        } else {
            self.rig.now().at
        };
        let place = at.map(|value| value * 0.25 - 0.5);
        let weigh = |axis: usize, index: usize| {
            let part = place[axis] - place[axis].floor();
            SAMPLE_WEIGHTS[index + 1] * (1.0 - part) + SAMPLE_WEIGHTS[index] * part
        };
        let quart = |axis: usize, index: usize| (place[axis].floor() as i32 - 2 + index as i32) * 4;
        let keep = if self.biomes.is_empty() {
            0.0
        } else {
            (-dt * 4.0).exp() as f32
        };
        let mut found: Vec<BiomeShare> = Vec::new();
        for index in 0..216 {
            let [i, j, k] = [index % 6, index / 6 % 6, index / 36];
            let weight = weigh(0, i) * weigh(1, j) * weigh(2, k) / 4096.0;
            let Some(biome) = self
                .streamer
                .biome_at(quart(0, i), quart(1, j), quart(2, k))
            else {
                continue;
            };
            let weight = weight as f32 * (1.0 - keep);
            match found.iter_mut().find(|share| share.name == biome.name) {
                Some(share) => share.weight += weight,
                None => found.push(BiomeShare {
                    name: biome.name.clone(),
                    water: biome.water_tint.map(|value| f32::from(value) / 255.0),
                    weight,
                }),
            }
        }
        if found.is_empty() {
            return;
        }
        for share in &mut self.biomes {
            share.weight *= keep;
        }
        for share in found {
            match self.biomes.iter_mut().find(|old| old.name == share.name) {
                Some(old) => old.weight += share.weight,
                None => self.biomes.push(share),
            }
        }
        self.biomes.retain(|share| share.weight > 0.002);
    }

    fn scene(&self, ctx: &egui::Context, rect: egui::Rect, lens: &Lens) -> FrameGlobals {
        let pixels = rect.size() * ctx.pixels_per_point();
        let time = ctx.input(|input| input.time);
        let dimension = self.dimension;
        let colors = &self.environment;
        let state = |biome: &str| colors.sky_state(dimension, biome, self.time_of_day, self.rain);
        let fallback = BiomeShare {
            name: match dimension {
                Dimension::Overworld => "minecraft:plains",
                Dimension::Nether => "minecraft:nether_wastes",
                Dimension::End => "minecraft:the_end",
            }
            .to_string(),
            water: [63.0 / 255.0, 118.0 / 255.0, 228.0 / 255.0],
            weight: 1.0,
        };
        let shares = if self.biomes.is_empty() {
            std::slice::from_ref(&fallback)
        } else {
            &self.biomes[..]
        };
        let main = shares
            .iter()
            .max_by(|a, b| a.weight.total_cmp(&b.weight))
            .unwrap_or(&fallback);
        let mut sky = state(&main.name);
        let mut water_fog = colors.water_fog_color(dimension, &main.name);
        let mut water_range = colors.water_fog_range(dimension, &main.name);
        let mut water_tint = main.water;
        let mut total = main.weight;
        for share in shares.iter().filter(|share| share.name != main.name) {
            total += share.weight;
            let part = share.weight / total;
            let toward = |from: f32, to: f32| from + (to - from) * part;
            let fog = colors.water_fog_color(dimension, &share.name);
            let range = colors.water_fog_range(dimension, &share.name);
            sky = sky.mixed(&state(&share.name), part);
            water_fog = std::array::from_fn(|index| toward(water_fog[index], fog[index]));
            water_tint = std::array::from_fn(|index| toward(water_tint[index], share.water[index]));
            water_range = (
                toward(water_range.0, range.0),
                toward(water_range.1, range.1),
            );
        }

        let eye = blocks(lens.camera.eye);
        let is_water = |y: i32| self.streamer.is_water(eye[0], y, eye[2]);
        let water_surface = is_water(eye[1]).then(|| {
            let top = (eye[1]..).find(|y| !is_water(y + 1)).unwrap_or(eye[1]);
            f64::from(top) + 0.889
        });
        let reach = self.sight() as f32;
        let mut air = colors.fog_range(dimension).unwrap_or(CLEAR_AIR);
        let mut edge = (reach - (reach / 10.0).clamp(4.0, 64.0), reach);
        if !self.fog_enabled || lens.ortho.is_some() {
            (air, edge) = (CLEAR_AIR, CLEAR_AIR);
        }
        if water_surface.is_some() {
            air = water_range;
        }
        let ticks = if self.animations { time * 20.0 } else { 0.0 };
        let mut end_flash = [0.0; 3];
        if dimension == Dimension::End && colors.end_flashes {
            let (strength, x, y) = end_flash_state(ticks.floor() as i64, ticks.fract() as f32);
            end_flash = [strength, x, y];
            for (light, flash) in sky.sky_light.iter_mut().zip(END_FLASH_LIGHT) {
                *light += flash * strength;
            }
        }
        let floating = if water_surface.is_some() {
            motes("underwater", 0.1)
        } else {
            colors
                .ambient_particle(&main.name)
                .and_then(|(kind, chance)| motes(kind, chance))
        };
        let back = self
            .rig
            .ortho()
            .map_or(0.0, |_| lens.camera.eye[1] - self.rig.now().at[1]);
        FrameGlobals {
            size: [pixels.x, pixels.y].map(|value| (value.round() as u32).max(64)),
            camera: lens.camera,
            ortho_half_height: lens.ortho,
            near: if lens.ortho.is_some() { 1.0 } else { 0.08 },
            far: match lens.ortho {
                Some(_) => back.abs() * 4.0 + 2000.0,
                None => f64::from(reach).max(512.0) * 2.0,
            },
            time: self.scene_clock.unwrap_or(time),
            animate: self.animations,
            chunk_animation: self.chunk_animation,
            dimension,
            effects: Effects {
                enabled: self.visual_effects,
                bloom: self.visual_effects_bloom,
                shadows: self.shadows,
                ambient_occlusion: self.ambient_occlusion,
                light_shafts: self.light_shafts,
                ray_tracing: false,
            },
            water: self.water_params(),
            water_tint,
            water_fog_color: water_fog,
            water_surface,
            sky_color: sky.sky_color,
            fog_color: sky.fog_color,
            fog: [air.0, air.1, edge.0, edge.1],
            sky_fog_end: reach.min(512.0),
            sunrise_color: sky.sunrise_color,
            sun_angle: sky.sun_angle.to_radians(),
            moon_angle: sky.moon_angle.to_radians(),
            star_angle: sky.star_angle.to_radians(),
            star_brightness: sky.star_brightness,
            moon_phase: (self.day_counter % MOON_PHASES) as u8,
            cloud_color: [
                sky.cloud_color[0],
                sky.cloud_color[1],
                sky.cloud_color[2],
                if lens.ortho.is_some() {
                    0.0
                } else {
                    sky.cloud_alpha
                },
            ],
            cloud_height: f64::from(colors.cloud_height()),
            light: Lightmap {
                ambient: sky.ambient_light,
                sky: sky.sky_light,
                block_tint: sky.block_light_tint,
            },
            rain: self.rain,
            rain_columns: self.rain_columns(eye),
            end_flash,
            motes: floating.filter(|_| lens.ortho.is_none()),
            lines: match &self.hover {
                Some(hit) if !hit.block.is_empty() && !self.export_clean => block_outline(hit),
                _ => Vec::new(),
            },
        }
    }

    fn rain_columns(&self, eye: [i32; 3]) -> Vec<RainColumn> {
        if self.rain <= 0.0 || self.rig.ortho().is_some() {
            return Vec::new();
        }
        let around = |middle: i32| middle - RAIN_RADIUS..=middle + RAIN_RADIUS;
        around(eye[0])
            .flat_map(|x| around(eye[2]).map(move |z| (x, z)))
            .filter_map(|(x, z)| {
                let top = self.streamer.surface(f64::from(x), f64::from(z))? as i32;
                let height = (top - 24..top)
                    .rev()
                    .find(|y| {
                        self.streamer.cell(x, *y, z).is_some_and(|cell| {
                            cell.has(TRAIT_SOLID) || cell.fluid != VoxelFluid::None
                        })
                    })
                    .map_or(top, |y| y + 1);
                let biome = &self.streamer.biome_at(x, height.max(eye[1]), z)?.name;
                if !self.environment.biome_precipitates(biome) {
                    return None;
                }
                Some(RainColumn {
                    x,
                    z,
                    bottom: f64::from(height.max(eye[1] - RAIN_RADIUS)),
                    top: f64::from(height.max(eye[1] + RAIN_RADIUS)),
                    sky: 1.0,
                    block: 0.0,
                    snow: self
                        .environment
                        .biome_snows(biome, x, height.max(eye[1]), z),
                })
            })
            .collect()
    }

    fn look_from(&self, origin: [f64; 3], dir: [f64; 3]) -> Option<HoverHit> {
        let orbit = match self.rig.mode() {
            CameraMode::Orbit => self.rig.now().away,
            CameraMode::Map => {
                let eye = self.rig.camera().eye;
                (0..3)
                    .map(|axis| (eye[axis] - self.rig.now().at[axis]).abs())
                    .sum()
            }
            CameraMode::Fly | CameraMode::Walk => 0.0,
        };
        let reach = orbit + f64::from(self.view_distance * 16) * 1.5;
        self.streamer
            .raycast(origin, dir, reach, self.applied_cut)
            .or_else(|| {
                let range = if self.far_terrain() {
                    self.sight() + orbit
                } else {
                    0.0
                };
                let point = self.streamer.raycast_far(origin, dir, range)?;
                let [x, y, z] = blocks(point).map(i64::from);
                Some(HoverHit {
                    point,
                    x,
                    y,
                    z,
                    biome: String::new(),
                    block: String::new(),
                })
            })
    }

    pub(super) fn set_camera_mode(&mut self, mode: CameraMode) {
        let in_view = self.rig.mode().at_eye().then(|| {
            let eye = self.rig.camera().eye;
            self.look_from(eye, self.rig.now().ahead())
                .map_or(48.0, |hit| {
                    (0..3)
                        .map(|axis| (hit.point[axis] - eye[axis]).powi(2))
                        .sum::<f64>()
                        .sqrt()
                })
        });
        self.rig.set_mode(mode, in_view.map(|away| away.min(600.0)));
        self.release_mouse = true;
    }

    fn plane_hit(lens: &Lens, pointer: egui::Pos2, height: f64) -> Option<[f64; 3]> {
        let (origin, dir) = lens.ray(pointer);
        let away = (height - origin[1]) / dir[1];
        (away.is_finite() && away > 0.0 && away < FARTHEST * 2.0)
            .then(|| std::array::from_fn(|axis| origin[axis] + dir[axis] * away))
    }

    fn handle_pointer(&mut self, ui: &egui::Ui, rect: egui::Rect, response: &egui::Response) {
        use egui::PointerButton::{Middle, Primary, Secondary};
        let (pointer, motion, scroll, shift) = ui.input(|input| {
            (
                input.pointer.hover_pos(),
                input.pointer.motion(),
                f64::from(input.smooth_scroll_delta.y),
                input.modifiers.shift,
            )
        });
        let at_eye = self.rig.mode().at_eye();
        let dragged = |button| response.dragged_by(button);
        if at_eye && response.clicked() {
            self.mouse_look = !self.mouse_look;
        }
        let looks = if at_eye {
            self.mouse_look || dragged(Primary) || dragged(Secondary)
        } else {
            dragged(Primary) && !shift
        };
        let pulls =
            !at_eye && !looks && (dragged(Primary) || dragged(Secondary) || dragged(Middle));
        if looks {
            let delta = match motion {
                Some(motion) if at_eye => motion,
                _ => response.drag_delta(),
            };
            self.rig.turn(f64::from(delta.x), f64::from(delta.y));
        }
        self.hold_mouse(ui.ctx(), at_eye && looks);

        let under_pointer = self.hover.as_ref().map(|hit| hit.point);
        let held = under_pointer.unwrap_or(self.rig.goal().at);
        let anchor = |now: egui::Pos2| Grab {
            point: held,
            at: Instant::now(),
            pointer: now,
        };
        if pulls && let Some(pointer) = response.interact_pointer_pos() {
            let grab = self.grab.take().unwrap_or_else(|| anchor(pointer));
            let lens = Lens::new(self.rig.goal_camera(), self.rig.goal_ortho(), rect);
            let most = self.rig.goal().away;
            if let Some(hit) = Self::plane_hit(&lens, pointer, grab.point[1]) {
                let pull = |axis: usize| (grab.point[axis] - hit[axis]).clamp(-most, most);
                self.rig.shift([pull(0), 0.0, pull(2)]);
                self.follow_ground();
            }
            self.grab = Some(grab);
        } else {
            self.grab = None;
        }
        if response.hovered() && scroll != 0.0 {
            let now = pointer.unwrap_or(rect.center());
            let hold = match self.zoom_anchor.take() {
                Some(old) if old.pointer == now && old.at.elapsed().as_secs_f32() < 0.4 => Grab {
                    at: Instant::now(),
                    ..old
                },
                _ => anchor(now),
            };
            self.rig.zoom(scroll, hold.point);
            self.zoom_anchor = Some(hold);
        }
        if response.double_clicked()
            && !at_eye
            && let Some(point) = under_pointer
        {
            let goal = self.rig.goal();
            let pose = Pose {
                at: [point[0], point[1] + 1.0, point[2]],
                away: (goal.away * 0.5).clamp(24.0, 480.0),
                ..goal
            };
            self.rig.glide(self.rig.mode(), pose);
        }
        self.hover = if response.hovered() || self.mouse_look {
            let lens = self.lens(rect);
            let at = pointer.filter(|_| !self.mouse_look);
            let (origin, dir) = lens.ray(at.unwrap_or(rect.center()));
            self.look_from(origin, dir)
        } else {
            None
        };
    }

    fn hold_mouse(&mut self, ctx: &egui::Context, hold: bool) {
        let hold = hold && !std::mem::take(&mut self.release_mouse);
        if !hold {
            self.mouse_look = false;
        }
        if hold == self.mouse_held {
            return;
        }
        self.mouse_held = hold;
        let grab = if hold {
            egui::CursorGrab::Locked
        } else {
            egui::CursorGrab::None
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(grab));
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(!hold));
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::Key;
        let pressed = |key: Key| ctx.input(|input| input.key_pressed(key));
        for (key, mode) in [
            (Key::O, CameraMode::Map),
            (Key::F, CameraMode::Fly),
            (Key::G, CameraMode::Walk),
        ] {
            if pressed(key) {
                self.set_camera_mode(if self.rig.mode() == mode {
                    CameraMode::Orbit
                } else {
                    mode
                });
            }
        }
        if pressed(Key::Home) {
            self.reset_camera_home();
        }
        if pressed(Key::B) {
            self.save_camera_bookmark();
        }
        if pressed(Key::V) {
            self.cycle_camera_bookmark(ctx);
        }
        for (key, by) in [(Key::PageUp, 8.0), (Key::PageDown, -8.0)] {
            if pressed(key) {
                self.rig.shift([0.0, by, 0.0]);
            }
        }
        if pressed(Key::Escape) {
            self.release_mouse = true;
        }
    }

    pub(super) fn viewport_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let dt = f64::from(ctx.input(|input| input.stable_dt)).clamp(0.0005, 0.1);
        if self.panel_open && matches!(self.panel, PanelKind::Player | PanelKind::Gallery) {
            self.advance_world(&Keys::default(), dt);
            if self.panel == PanelKind::Player {
                self.player_viewport(ui, ctx);
            } else {
                self.gallery_viewport(ui, ctx);
            }
            return;
        }
        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        if !self.world_active {
            self.placeholder_overlay(ui, rect, ctx);
            return;
        }
        self.view_height = rect.height() * ctx.pixels_per_point();
        let typing = ctx.egui_wants_keyboard_input();
        self.handle_pointer(ui, rect, &response);
        if !typing {
            self.handle_shortcuts(ctx);
        }
        let keys = if typing {
            Keys::default()
        } else {
            Keys::read(ctx)
        };
        self.advance_world(&keys, dt);
        let lens = self.lens(rect);
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            rect,
            ViewportCallback {
                globals: self.scene(ctx, rect, &lens),
                chunks: self.streamer.render_chunks(),
                textures: self.textures.clone(),
                stats: self.gpu_stats.clone(),
            },
        ));
        if self.export_clean {
            return;
        }
        let painter = ui.painter_at(rect);
        self.draw_spots(&painter, &lens);
        self.draw_place_card(&painter, rect);
        self.draw_view_hints(&painter, rect, &lens);
        self.view_controls_overlay(ctx, rect);
    }

    fn draw_spots(&self, painter: &egui::Painter, lens: &Lens) {
        let shown = self.pins.iter().enumerate().filter(|(_, pin)| {
            pin.dimension == self.dimension && pin.seed.eq_ignore_ascii_case(self.seed_text.trim())
        });
        for (index, pin) in shown {
            let Some(at) = lens.place([pin.x, pin.y + 1.5, pin.z]) else {
                continue;
            };
            painter.circle_filled(at, 6.0, c_overlay());
            painter.circle_filled(at, 4.5, c_accent());
            draw_pill(
                painter,
                at + egui::vec2(10.0, 0.0),
                egui::Align2::LEFT_CENTER,
                &format!("{}. {}", index + 1, pin.name),
                egui::Color32::WHITE,
            );
        }
    }

    fn draw_place_card(&self, painter: &egui::Painter, rect: egui::Rect) {
        let focus = blocks(self.rig.now().at);
        let [mut x, mut y, mut z] = focus.map(i64::from);
        let mut biome = self
            .streamer
            .biome_at(focus[0], focus[1], focus[2])
            .map_or_else(
                || self.dimension.label().to_string(),
                |biome| pretty(strip_ns(&biome.name)),
            );
        let mut details: Vec<String> = Vec::new();
        if let Some(hit) = &self.hover {
            (x, y, z) = (hit.x, hit.y, hit.z);
            if hit.block.is_empty() {
                biome = self.dimension.label().to_string();
                details.push("Far terrain · double-click to go there".to_string());
            } else {
                biome = pretty(strip_ns(&hit.biome));
                details.push(pretty(strip_ns(&hit.block)));
            }
        }
        let near = self
            .struct_results
            .iter()
            .chain(&self.find_results)
            .find(|row| {
                row.dimension == self.dimension
                    && ((x - row.x) as f64).hypot((z - row.z) as f64) <= 96.0
            });
        if let Some(row) = near {
            details.push(format!("{} at {}, {}", row.kind.label(), row.x, row.z));
        }
        if let Some(cut) = self.applied_cut {
            details.push(format!("slice at Y {cut}"));
        }
        let stats = self.show_fps.then(|| {
            let gpu = self.gpu_stats.read();
            let millis: f32 = gpu.passes.iter().map(|(_, millis)| millis).sum();
            format!(
                "{:.0} FPS  ·  GPU {millis:.1} ms  ·  {:.1} M triangles",
                self.fps,
                gpu.triangles as f64 / 1.0e6
            )
        });
        draw_info_card(
            painter,
            rect.left_bottom() + egui::vec2(14.0, -14.0),
            egui::Align2::LEFT_BOTTOM,
            (rect.width() - 28.0).max(180.0),
            &biome,
            &format!("X {x}   Y {y}   Z {z}"),
            &details.join(" · "),
            stats.as_deref(),
        );
    }

    fn draw_view_hints(&self, painter: &egui::Painter, rect: egui::Rect, lens: &Lens) {
        let mark = |at: egui::Pos2, arm: f32, stroke: egui::Stroke| {
            for along in [egui::vec2(arm, 0.0), egui::vec2(0.0, arm)] {
                painter.line_segment([at - along, at + along], stroke);
            }
        };
        if self.rig.mode().at_eye() {
            mark(
                rect.center(),
                7.0,
                egui::Stroke::new(3.0, egui::Color32::from_black_alpha(110)),
            );
            mark(
                rect.center(),
                6.0,
                egui::Stroke::new(1.0, egui::Color32::from_white_alpha(220)),
            );
        } else if self.show_player_marker
            && let Some(at) = lens.place(self.rig.now().at)
        {
            painter.circle_stroke(at, 7.0, egui::Stroke::new(2.0, c_accent()));
            mark(at, 11.0, egui::Stroke::new(1.0, c_accent()));
        }
        let hint = match self.rig.mode() {
            CameraMode::Orbit => "ORBIT · drag to turn · right-drag to move · wheel to zoom",
            CameraMode::Map => "ISOMETRIC · drag to turn · right-drag to move · wheel to zoom",
            CameraMode::Fly if self.mouse_look => {
                "FLY · W A S D · Space up · C down · wheel speed · Esc frees the mouse"
            }
            CameraMode::Fly => "FLY · click to look around · W A S D · Space up · C down",
            CameraMode::Walk if self.mouse_look => {
                "WALK · W A S D · Space jumps · Shift runs · Esc frees the mouse"
            }
            CameraMode::Walk => "WALK · click to look around · W A S D · Space jumps",
        };
        let corner = rect.left_top() + egui::vec2(14.0, 14.0);
        draw_pill(painter, corner, egui::Align2::LEFT_TOP, hint, c_accent());
        let second = corner + egui::vec2(0.0, 34.0);
        if let Some(error) = &self.load_error {
            draw_pill(painter, second, egui::Align2::LEFT_TOP, error, c_error());
        } else if !self.stream_status.settled() {
            let text = format!(
                "Building terrain {:.0}%",
                self.stream_status.progress() * 100.0
            );
            draw_pill(painter, second, egui::Align2::LEFT_TOP, &text, c_accent());
        }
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
                                self.rig.settle_height(f64::from(self.y_slider) + 4.0);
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
        if self.assets_loading() {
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
            let message = self.download_message.as_deref().unwrap_or_default();
            content.label(egui::RichText::new(message).color(c_warn()));
            ctx.request_repaint();
        } else {
            let label =
                if self.jar_path().is_file() && client_jar_ready(&self.version_key).is_some() {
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
