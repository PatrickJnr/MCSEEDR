use super::*;
use mcseedr_core::{Cell, TRAIT_SOLID};
use mcseedr_renderer::{
    Effects, Lightmap, Line, RAIN_RADIUS, RainColumn, WaterParams, WaterQuality, end_flash_state,
};

const CLEAR_AIR: (f32, f32) = (1.0e6, 2.0e6);
const NEAR_DETAIL: f64 = 128.0;
const NETHER_RANGE: i32 = 768;
const PIXELS_PER_CELL: f64 = 8.0;
const SAMPLE_WEIGHTS: [f64; 7] = [0.0, 1.0, 4.0, 6.0, 4.0, 1.0, 0.0];
const END_FLASH_LIGHT: [f32; 3] = [172.0 / 255.0, 96.0 / 255.0, 205.0 / 255.0];
const MOON_PHASES: u32 = 8;
const CUT_BELOW: f64 = 24.0;
const CUT_ABOVE: f64 = 12.0;
const SPOT_REACH: f64 = 256.0;
const SPOT_SPREAD: f64 = 0.06;
const CAVE_REACH: i32 = 8;
const CAVE_VIEW: f64 = 56.0;
const NIGHT_VISION: f32 = 0.6;
const MARK_LIFT: f64 = 9.0;

pub(super) struct BiomeShare {
    pub(super) name: String,
    water: [f32; 3],
    pub(super) weight: f32,
}

pub(super) struct Grab {
    point: [f64; 3],
    at: Instant,
    pointer: egui::Pos2,
}

fn blocks([x, y, z]: [f64; 3]) -> [i32; 3] {
    [x, y, z].map(|value| value.floor() as i32)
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
        let mut params = match WaterQuality::from_label(&self.prefs.water_preset) {
            Some(quality) => quality.params(),
            None if self.prefs.water_preset == "auto" => self.water_choice().params(),
            None => WaterParams {
                quality: self.water_choice(),
                reflections: self.prefs.water_reflections,
                wave_intensity: self.prefs.water_wave_intensity,
                surface_detail: self.prefs.water_surface_detail,
                foam: self.prefs.water_foam,
            },
        };
        if !self.prefs.reflections {
            params.reflections = 0.0;
        }
        params
    }

    fn lens(&self, rect: egui::Rect) -> Lens {
        Lens::new(self.rig.camera(), self.rig.ortho(), rect)
    }

    fn far_terrain(&self) -> Option<i32> {
        let limit = match self.dimension {
            Dimension::Nether => NETHER_RANGE,
            _ => LOD_RANGE_MAX,
        };
        let shown = self.prefs.lod_enabled && self.applied_cut.is_none();
        shown.then(|| self.prefs.lod_range.min(limit))
    }

    fn sight(&self) -> f64 {
        if let Some(range) = self.far_terrain() {
            return f64::from(range);
        }
        let orbit = if self.rig.mode().at_eye() {
            0.0
        } else {
            self.rig.now().away
        };
        f64::from(self.prefs.view_distance * 16) + orbit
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
            radius: self.prefs.view_distance,
            far_range: far,
            far_detail: NEAR_DETAIL,
            max_y: self.applied_cut,
            smooth_lighting: self.prefs.smooth_lighting,
        };
        if let Some(tall) = self.rig.ortho() {
            let step = PIXELS_PER_CELL * 2.0 * tall / f64::from(self.view_height.max(1.0));
            let [x, _, z] = self.rig.now().at;
            view.eye = [x, 80.0 + step * NEAR_DETAIL / 0.7, z];
            let range = (tall * 5.0).clamp(1024.0, f64::from(LOD_RANGE_MAX));
            let nether = self.dimension == Dimension::Nether;
            view.far_range = far.map(|_| if nether { NETHER_RANGE } else { range as i32 });
        }
        view
    }

    pub(super) fn advance_world(&mut self, keys: &Keys, dt: f64) {
        if !self.world_active {
            return;
        }
        let streamer = &self.streamer;
        let gliding = self.rig.gliding();
        self.rig.tick(keys, dt, &|x, y, z| {
            streamer.cell(x, y, z).or_else(|| {
                let top = streamer.surface(f64::from(x), f64::from(z))?;
                (gliding && f64::from(y) > top).then_some(Cell::AIR)
            })
        });
        if !keys.idle() {
            self.follow_ground();
        }
        let view = self.stream_view();
        self.stream_status = self.streamer.update(view).clone();
        if let Some(error) = &self.stream_status.error {
            self.trouble.report(error);
        }
        self.land_here();
        let cut = self.applied_cut.unwrap_or(i32::MAX);
        let streamer = &self.streamer;
        let world = |x, y, z| {
            if y > cut {
                Some(Cell::AIR)
            } else {
                streamer.cell(x, y, z)
            }
        };
        let indoors = self.dimension == Dimension::Nether && self.applied_cut.is_none();
        self.rig.keep_clear(indoors, dt, &world);
        self.feel_biomes(dt);
        let rain = f32::from(u8::from(
            self.prefs.weather && self.dimension == Dimension::Overworld,
        ));
        let step = dt as f32 * 0.4;
        self.rain += (rain - self.rain).clamp(-step, step);
        self.advance_particles(dt);
    }

    pub(super) fn land(&mut self) {
        self.landing = if self.rig.mode().at_eye() {
            Landing::Done
        } else {
            Landing::Surface
        };
    }

    fn land_here(&mut self) {
        if matches!(self.landing, Landing::Done | Landing::Spawn) {
            return;
        }
        let nether = self.dimension == Dimension::Nether;
        let at = self.rig.goal().at;
        if self.landing == Landing::Surface && !nether {
            let [x, _, z] = blocks(at);
            match self.streamer.surface(at[0], at[2]) {
                Some(y) => self.rig.settle_height(y + 2.0),
                None if self.streamer.inside(x, z).is_some() => {}
                None => return,
            }
            self.landing = Landing::Done;
            return;
        }
        let [x, _, z] = blocks(at);
        let loaded = |dx: i32, dz: i32| self.streamer.cell(x + dx, 64, z + dz).is_some();
        let reach = CAVE_REACH;
        let corners = [
            (-reach, -reach),
            (reach, -reach),
            (-reach, reach),
            (reach, reach),
        ];
        if self.rig.flying() || !corners.into_iter().all(|(dx, dz)| loaded(dx, dz)) {
            return;
        }
        self.landing = Landing::Done;
        let streamer = &self.streamer;
        let world = |x, y, z| streamer.cell(x, y, z);
        let open = self.applied_cut.is_some() || self.rig.mode() != CameraMode::Orbit;
        if open || !nether && !buried(&world, at) {
            return;
        }
        if let Some(at) = self.cave_floor(at) {
            let goal = self.rig.goal();
            let pose = Pose {
                at,
                away: goal.away.min(CAVE_VIEW),
                pitch: goal.pitch.clamp(-24.0, -8.0),
                ..goal
            };
            self.rig.place(CameraMode::Orbit, pose);
            self.rig.look_far(&world);
            if !nether && !self.prefs.night_vision {
                self.shell.say("Too dark? Press L for night vision");
            }
        }
    }

    fn cave_floor(&self, at: [f64; 3]) -> Option<[f64; 3]> {
        let [x, y, z] = blocks(at);
        let around = -CAVE_REACH..=CAVE_REACH;
        let columns = around
            .clone()
            .flat_map(|dx| around.clone().map(move |dz| (dx, dz)));
        let mut best: Option<(i32, [i32; 3])> = None;
        for (dx, dz) in columns {
            let mut open = 0;
            for level in (y - 48..y + 48).rev() {
                let Some(cell) = self.streamer.cell(x + dx, level, z + dz) else {
                    open = 0;
                    continue;
                };
                if cell.air {
                    open += 1;
                    continue;
                }
                let floor = level + 1;
                let cost = (floor - y).abs() + 2 * (dx.abs() + dz.abs()) - open.min(16);
                if open >= 3 && cell.has(TRAIT_SOLID) && best.is_none_or(|(least, _)| cost < least)
                {
                    best = Some((cost, [x + dx, floor, z + dz]));
                }
                open = 0;
            }
        }
        best.map(|(_, spot)| {
            let [x, y, z] = spot.map(f64::from);
            [x + 0.5, y + 1.5, z + 0.5]
        })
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
        let time = self
            .scene_clock
            .unwrap_or_else(|| ctx.input(|input| input.time));
        let dimension = self.dimension;
        let colors = &self.environment;
        let state =
            |biome: &str| colors.sky_state(dimension, biome, self.prefs.time_of_day, self.rain);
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
        if !self.prefs.fog_enabled || lens.ortho.is_some() {
            (air, edge) = (CLEAR_AIR, CLEAR_AIR);
        } else if self.applied_cut.is_some_and(|cut| eye[1] > cut) {
            air = CLEAR_AIR;
        }
        if water_surface.is_some() {
            air = water_range;
        }
        let ticks = if self.prefs.animations {
            time * 20.0
        } else {
            0.0
        };
        let mut end_flash = [0.0; 3];
        if dimension == Dimension::End && colors.end_flashes {
            let (strength, x, y) = end_flash_state(ticks.floor() as i64, ticks.fract() as f32);
            end_flash = [strength, x, y];
            for (light, flash) in sky.sky_light.iter_mut().zip(END_FLASH_LIGHT) {
                *light += flash * strength;
            }
        }
        let back = self
            .rig
            .ortho()
            .map_or(0.0, |_| lens.camera.eye[1] - self.rig.now().at[1]);
        FrameGlobals {
            size: [pixels.x, pixels.y].map(|value| (value.round() as u32).max(64)),
            exact: false,
            camera: lens.camera,
            ortho_half_height: lens.ortho,
            near: if lens.ortho.is_some() { 1.0 } else { 0.08 },
            far: match lens.ortho {
                Some(_) => back.abs() * 4.0 + 2000.0,
                None => f64::from(reach).max(512.0) * 2.0,
            },
            time,
            animate: self.prefs.animations,
            chunk_animation: self.prefs.chunk_animation,
            dimension,
            effects: Effects {
                enabled: self.prefs.visual_effects,
                bloom: self.prefs.visual_effects_bloom,
                shadows: self.prefs.shadows,
                ambient_occlusion: self.prefs.ambient_occlusion,
                light_shafts: self.prefs.light_shafts,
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
                ambient: if self.prefs.night_vision {
                    sky.ambient_light.map(|light| light.max(NIGHT_VISION))
                } else {
                    sky.ambient_light
                },
                sky: sky.sky_light,
                block_tint: sky.block_light_tint,
                brightness: self.prefs.brightness,
            },
            rain: self.rain,
            rain_columns: self.rain_columns(eye),
            patch: None,
            end_flash,
            particles: self.shown_particles(),
            lines: match &self.hover {
                Some(hit)
                    if !hit.block.is_empty()
                        && !self.shell.hidden()
                        && !self.expedition.active() =>
                {
                    block_outline(hit)
                }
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
                let height = self.streamer.rain_top(x, z)?;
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
                    block: f32::from(self.streamer.light([x, height.max(eye[1]), z])[1]) / 15.0,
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
        let reach = orbit + f64::from(self.prefs.view_distance * 16) * 1.5;
        self.streamer
            .raycast(origin, dir, reach, self.applied_cut)
            .or_else(|| {
                let range = if self.far_terrain().is_some() {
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
        let roofed = self.dimension == Dimension::Nether && self.applied_cut.is_none();
        if mode == CameraMode::Map && roofed {
            self.y_slider = (self.rig.goal().at[1] + CUT_ABOVE).round() as i32;
            self.applied_cut = Some(self.y_slider);
        }
        self.release_mouse = true;
        self.shell.hint();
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
            let speed = if at_eye { self.prefs.mouse_speed } else { 1.0 };
            let flip = if at_eye && self.prefs.mouse_flip {
                -speed
            } else {
                speed
            };
            self.rig
                .turn(f64::from(delta.x) * speed, f64::from(delta.y) * flip);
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
            self.go_home();
        }
        for (key, by) in [(Key::PageUp, 8.0), (Key::PageDown, -8.0)] {
            if pressed(key) {
                self.rig.shift([0.0, by, 0.0]);
            }
        }
    }

    pub(super) fn set_slice(&mut self, on: bool) {
        if !on {
            self.applied_cut = None;
            self.land();
            return;
        }
        if self.applied_cut.is_none() {
            let under = self.rig.goal().at[1] - CUT_BELOW;
            self.y_slider = under.round().clamp(-60.0, 300.0) as i32;
        }
        self.applied_cut = Some(self.y_slider);
        self.rig.settle_height(f64::from(self.y_slider) + 4.0);
    }

    pub(super) fn show_stage(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let playing = self.expedition.active();
        let dt = match self.tour.as_mut().filter(|_| playing) {
            Some(tour) => tour.pace(),
            None => f64::from(ctx.input(|input| input.stable_dt)).clamp(0.0005, 0.1),
        };
        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let subject = self.in_studio();
        let map = self.stage() == Stage::Map && self.chart.atlas.source().is_some();
        if subject || map || !self.world_active {
            self.hold_mouse(ctx, false);
            self.streamer.rest();
            self.grab = None;
            self.hover = None;
            if subject || !map {
                self.chart.atlas.rest();
            }
            if subject {
                self.studio(ui, rect, &response, dt);
            } else if map {
                self.map_stage(ui, rect, &response);
            } else {
                self.welcome(ui, ctx);
            }
            return;
        }
        self.view_height = rect.height() * ctx.pixels_per_point();
        let game = self.expedition.active();
        let marks = if game { Vec::new() } else { self.scene_marks() };
        let aimed = response
            .hover_pos()
            .filter(|_| !self.mouse_look)
            .and_then(|pointer| self.mark_under(&marks, &self.lens(rect), pointer));
        let typing = ctx.egui_wants_keyboard_input();
        if let Some(mark) = aimed.filter(|_| response.clicked()) {
            self.visit(&marks[mark], self.dimension, ctx);
        } else if game && !self.expedition_plays() {
            self.hold_mouse(ctx, false);
        } else {
            self.handle_pointer(ui, rect, &response);
        }
        if !typing && !game {
            self.handle_shortcuts(ctx);
        }
        let keys = if typing || game && !self.expedition_plays() {
            Keys::default()
        } else {
            Keys::read(ctx)
        };
        self.rig.bobbing = self.prefs.bobbing;
        self.advance_world(&keys, dt);
        if game {
            self.advance_expedition(ctx, dt);
        }
        self.kick_up();
        self.hear(dt);
        let lens = self.lens(rect);
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            rect,
            ViewportCallback {
                ctx: ctx.clone(),
                globals: self.scene(ctx, rect, &lens),
                chunks: self.streamer.render_chunks(),
                textures: self.textures.clone(),
                player: None,
                stats: self.gpu_stats.clone(),
                photo: self.photo_slot(),
            },
        ));
        if self.expedition.active() {
            self.draw_expedition(ui, rect, ctx);
            return;
        }
        if self.shell.hidden() {
            return;
        }
        let painter = ui.painter_at(rect);
        self.draw_scene_marks(&painter, &lens, &marks, aimed);
        self.draw_focus(&painter, rect, &lens);
    }

    fn scene_marks(&self) -> Vec<Mark> {
        let sites = if self.prefs.markers {
            self.near_sites()
        } else {
            Vec::new()
        };
        let mut marks = self.marks(sites);
        let [x, _, z] = self.rig.now().at;
        marks.retain(|mark| {
            !matches!(mark.look, Look::Spot(_)) || (mark.x - x).hypot(mark.z - z) < SPOT_REACH
        });
        let eye = self.rig.camera().eye;
        let mut marks = thin(marks, false, |mark| {
            let up = mark.y.unwrap_or(eye[1]) - eye[1];
            (mark.x - eye[0]).hypot(mark.z - eye[2]).hypot(up) * SPOT_SPREAD
        });
        if let Some(cut) = self.applied_cut {
            let cut = f64::from(cut);
            marks.retain(|mark| mark.y.is_none_or(|y| y <= cut + MARK_LIFT));
            for mark in &mut marks {
                mark.y.get_or_insert(cut);
            }
            return marks;
        }
        let open = self.dimension != Dimension::Nether;
        for mark in &mut marks {
            let ground = self.streamer.surface(mark.x, mark.z).filter(|_| open);
            let own = mark.y.unwrap_or(64.0);
            mark.y = Some(ground.map_or(own, |ground| ground.max(own)));
        }
        marks
    }

    fn mark_spot(lens: &Lens, mark: &Mark) -> Option<egui::Pos2> {
        lens.place([mark.x, mark.y? + MARK_LIFT, mark.z])
    }

    fn mark_under(&self, marks: &[Mark], lens: &Lens, pointer: egui::Pos2) -> Option<usize> {
        if self.shell.hidden() {
            return None;
        }
        marks.iter().rposition(|mark| {
            Self::mark_spot(lens, mark).is_some_and(|at| (at - pointer).abs().max_elem() < 14.0)
        })
    }

    fn draw_scene_marks(
        &self,
        painter: &egui::Painter,
        lens: &Lens,
        marks: &[Mark],
        aimed: Option<usize>,
    ) {
        let eye = lens.camera.eye;
        let away = |mark: &Mark| (mark.x - eye[0]).hypot(mark.z - eye[2]);
        let mut order: Vec<usize> = (0..marks.len()).collect();
        order.sort_by(|a, b| away(&marks[*b]).total_cmp(&away(&marks[*a])));
        for &index in &order {
            let mark = &marks[index];
            let Some(at) = Self::mark_spot(lens, mark) else {
                continue;
            };
            if let Some(foot) = lens.place([mark.x, mark.y.unwrap_or(64.0), mark.z]) {
                let line = egui::Stroke::new(1.5, egui::Color32::from_white_alpha(90));
                painter.line_segment([at, foot], line);
            }
            let size = if aimed == Some(index) { 21.0 } else { 16.0 };
            self.chart.draw_mark(painter, mark, at, size);
        }
        let named = |index: &usize| marks[*index].look == Look::Place;
        let near_first = order.iter().rev().copied().filter(named);
        let free = self.free_rect(painter.clip_rect());
        let mut taken: Vec<egui::Rect> = Vec::new();
        for index in aimed.into_iter().chain(near_first) {
            let mark = &marks[index];
            let Some(at) = Self::mark_spot(lens, mark) else {
                continue;
            };
            if !free.contains(at) {
                continue;
            }
            let mut at = at - egui::vec2(0.0, 18.0);
            let text = format!("{}  ·  {:.0} m", mark.name, away(mark));
            let rect = pill_rect(painter, at, egui::Align2::CENTER_BOTTOM, &text);
            let aside =
                (free.left() - rect.left()).max(0.0) - (rect.right() - free.right()).max(0.0);
            at.x += aside;
            let rect = rect.translate(egui::vec2(aside, 0.0));
            if !taken.iter().any(|other| other.intersects(rect)) {
                draw_pill(painter, at, egui::Align2::CENTER_BOTTOM, &text, c_text());
                taken.push(rect);
            }
        }
    }

    fn draw_focus(&self, painter: &egui::Painter, rect: egui::Rect, lens: &Lens) {
        let mark = |at: egui::Pos2, arm: f32, stroke: egui::Stroke| {
            for along in [egui::vec2(arm, 0.0), egui::vec2(0.0, arm)] {
                painter.line_segment([at - along, at + along], stroke);
            }
        };
        if self.rig.mode().at_eye() {
            let shade = egui::Stroke::new(3.0, egui::Color32::from_black_alpha(110));
            mark(rect.center(), 7.0, shade);
            let bright = egui::Stroke::new(1.0, egui::Color32::from_white_alpha(220));
            mark(rect.center(), 6.0, bright);
        } else if self.prefs.show_player_marker
            && let Some(at) = lens.place(self.rig.now().at)
        {
            painter.circle_stroke(at, 7.0, egui::Stroke::new(2.0, c_accent()));
            mark(at, 11.0, egui::Stroke::new(1.0, c_accent()));
        }
    }
}
