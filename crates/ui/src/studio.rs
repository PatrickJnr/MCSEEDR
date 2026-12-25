use super::*;
use mcseedr_core::{ActorClip, Mob, VoxelSource};
use mcseedr_java::ChunkData;
use mcseedr_renderer::{
    Camera, Effects, GpuMeshOptions, Lightmap, OrbitCamera, PackedMesh, RenderChunk, SolidTiles,
    mesh_gpu_chunk,
};

const ALTITUDE: f64 = 4096.0;
const HEIGHT: i32 = 32;
const GROUND: i32 = 6;
const MIDDLE: f64 = 8.0;
const CHUNK: u64 = u64::MAX;
const FOV: f64 = 30.0;
const SIGHT: f64 = 240.0;
const DAYTIME: f32 = 0.13;
const RADII: [f32; GROUND as usize] = [1.6, 3.4, 5.0, 6.0, 6.6, 6.9];
const POOL: f32 = 4.6;
const CLEARING: f32 = 3.2;
const SPIN: f64 = 14.0;
const BREATHING_ROOM: f64 = 1.3;
const CALM: f64 = 0.15;
const TALLEST: f64 = 24.0;
pub(super) const FACING: f32 = -52.0;
pub(super) const START: (f64, f64) = (30.0, 14.0);
const ROOM_LIGHT: f32 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Home {
    Meadow,
    Desert,
    Snow,
    Cave,
    Shore,
    Nether,
    End,
}

fn scatter(x: i32, z: i32) -> u32 {
    let mixed = (x as u32).wrapping_mul(0x9E37_79B1) ^ (z as u32).wrapping_mul(0x85EB_CA77);
    (mixed ^ mixed >> 15).wrapping_mul(0x2C1B_3C6D) >> 16
}

impl Home {
    #[cfg(test)]
    const ALL: [Self; 7] = [
        Self::Meadow,
        Self::Desert,
        Self::Snow,
        Self::Cave,
        Self::Shore,
        Self::Nether,
        Self::End,
    ];

    fn dimension(self) -> Dimension {
        match self {
            Self::Nether => Dimension::Nether,
            Self::End => Dimension::End,
            _ => Dimension::Overworld,
        }
    }

    fn biome(self) -> &'static str {
        match self {
            Self::Nether => "minecraft:nether_wastes",
            Self::End => "minecraft:the_end",
            _ => "minecraft:plains",
        }
    }

    fn block(self, x: i32, y: i32, z: i32) -> &'static str {
        let away = (x as f32 - 7.5).hypot(z as f32 - 7.5);
        let (chance, back) = (scatter(x, z), z < 8);
        let rough = (chance % 100) as f32 / 100.0;
        if y >= GROUND {
            let open = away > CLEARING && away < 6.2;
            let first = y == GROUND;
            return match (self, chance % 23) {
                _ if !open => "air",
                (Self::Meadow, 0..=8) if first => "short_grass",
                (Self::Meadow, 9) if first => "dandelion",
                (Self::Meadow, 10) if first => "poppy",
                (Self::Meadow, 11) if first => "oxeye_daisy",
                (Self::Desert, 0) if back && y < GROUND + 2 => "cactus",
                (Self::Desert, 1..=2) if first => "dead_bush",
                (Self::Snow, 0..=4) if first => "snow[layers=2]",
                (Self::Snow, 5..=8) if first => "snow",
                (Self::Cave, 0..=2) if first => "moss_carpet",
                (Self::Cave, 3) if back && first => "torch",
                (Self::Nether, 0..=1) if first => "crimson_fungus",
                (Self::Nether, 2..=6) if first => "crimson_roots",
                (Self::End, 0) if back && first => "end_rod",
                _ => "air",
            };
        }
        let deep = GROUND - 1 - y;
        let trim = if deep == 0 { 0.0 } else { rough * 1.1 };
        if away > RADII[y as usize] - trim {
            return "air";
        }
        match (self, deep) {
            (Self::Shore, 0..=1) if away < POOL - deep as f32 * 1.3 => "water",
            (Self::Shore, 1) if rough > 0.8 => "gravel",
            (Self::Shore, 0..=2) => "sand",
            (Self::Shore, 3) => "sandstone",
            (Self::Meadow, 0) => "grass_block",
            (Self::Meadow, 1..=2) => "dirt",
            (Self::Desert, 0..=2) => "sand",
            (Self::Desert, 3) => "sandstone",
            (Self::Snow, 0) => "snow_block",
            (Self::Snow, 1) => "packed_ice",
            (Self::Cave, 0) if rough > 0.7 => "moss_block",
            (Self::Cave, 0..=1) if rough > 0.35 => "cobblestone",
            (Self::Nether, 0) if rough > 0.3 => "crimson_nylium",
            (Self::Nether, 1) if rough > 0.86 => "shroomlight",
            (Self::Nether, _) => "netherrack",
            (Self::End, _) => "end_stone",
            (_, 4..) if rough > 0.6 => "deepslate",
            _ => "stone",
        }
    }
}

pub(super) struct Subject {
    pub(super) home: Home,
    pub(super) look: Arc<str>,
    pub(super) clip: Option<Arc<ActorClip>>,
    pub(super) lift: f32,
}

#[derive(Clone, Copy)]
struct Aim {
    yaw: f64,
    pitch: f64,
    zoom: f64,
    center: [f64; 3],
    reach: f64,
}

impl Aim {
    fn toward(&mut self, goal: &Self, part: f64) -> bool {
        let mut moving = false;
        let mut ease = |now: &mut f64, goal: f64| {
            let step = goal - *now;
            moving |= step.abs() > 1.0e-4;
            *now = if step.abs() < 1.0e-5 {
                goal
            } else {
                *now + step * part
            };
        };
        ease(&mut self.yaw, goal.yaw);
        ease(&mut self.pitch, goal.pitch);
        ease(&mut self.zoom, goal.zoom);
        ease(&mut self.reach, goal.reach);
        for (now, goal) in self.center.iter_mut().zip(goal.center) {
            ease(now, goal);
        }
        moving
    }
}

pub(super) struct Studio {
    goal: Aim,
    now: Aim,
    solid: Option<(u64, SolidTiles)>,
    stand: Option<(Home, ChunkData)>,
    shown: Option<(Home, Arc<str>, f32)>,
    framed: bool,
    mesh: Option<Arc<PackedMesh>>,
    clock: f64,
    pub(super) dock: f32,
}

impl Default for Studio {
    fn default() -> Self {
        let aim = Aim {
            yaw: START.0,
            pitch: START.1,
            zoom: 1.0,
            center: [0.0, 1.0, 0.0],
            reach: 1.3,
        };
        Self {
            goal: aim,
            now: aim,
            solid: None,
            stand: None,
            shown: None,
            framed: false,
            mesh: None,
            clock: 0.0,
            dock: 0.0,
        }
    }
}

fn length(way: [f64; 3]) -> f64 {
    way.iter().map(|part| part * part).sum::<f64>().sqrt()
}

impl Studio {
    pub(super) fn aim(&mut self, yaw: f64, pitch: f64) {
        let turns = ((self.goal.yaw - yaw) / 360.0).round() * 360.0;
        (self.goal.yaw, self.goal.pitch, self.goal.zoom) = (yaw + turns, pitch, 1.0);
    }

    pub(super) fn settle(&mut self) {
        self.framed = false;
        (self.goal.yaw, self.goal.pitch, self.goal.zoom) = (START.0, START.1, 1.0);
        self.now = self.goal;
    }

    pub(super) fn angles(&self) -> (f64, f64) {
        (self.now.yaw, self.now.pitch)
    }

    pub(super) fn clock(&self) -> f32 {
        self.clock as f32
    }

    fn show(
        &mut self,
        version: McVersion,
        textures: &BlockTextures,
        subject: &Subject,
    ) -> Result<(), String> {
        let atlas = &textures.atlas;
        if self.solid.as_ref().is_none_or(|(id, _)| *id != atlas.id) {
            self.solid = Some((atlas.id, SolidTiles::of(atlas)));
            (self.stand, self.mesh, self.shown) = (None, None, None);
        }
        if let Some(clip) = &subject.clip {
            self.frame(clip, subject.lift);
        }
        let waiting = subject.clip.is_none() && textures.clips_pending();
        let shown = (subject.home, subject.look.clone(), subject.lift);
        if self.shown.as_ref() == Some(&shown) || waiting && self.shown.is_some() {
            return Ok(());
        }
        if self
            .stand
            .as_ref()
            .is_none_or(|(home, _)| *home != subject.home)
        {
            let home = subject.home;
            let blocks = |x, y, z| home.block(x, y, z);
            let (textures, dimension) = (Some(textures), home.dimension());
            let stand = ChunkData::display(version, textures, dimension, HEIGHT, blocks);
            self.stand = Some((home, stand.map_err(|err| format!("{err:#}"))?));
        }
        let (Some((_, solid)), Some((_, stand))) = (&self.solid, &mut self.stand) else {
            return Ok(());
        };
        stand.mobs = vec![Mob {
            look: subject.look.clone(),
            at: [MIDDLE as f32, GROUND as f32 + subject.lift, MIDDLE as f32],
            yaw: FACING,
        }];
        let mut sources: [Option<&dyn VoxelSource>; 9] = [None; 9];
        sources[4] = Some(stand);
        let options = GpuMeshOptions {
            mapping: Some(atlas.mapping()),
            smooth_lighting: true,
            ..GpuMeshOptions::default()
        };
        let mut mesh = PackedMesh::new(&mesh_gpu_chunk(&sources, &options), solid);
        mesh.origin = [0.0, ALTITUDE, 0.0];
        mesh.bounds_min = [-16.0, 0.0, -16.0];
        mesh.bounds_max = [32.0, HEIGHT as f32, 32.0];
        self.mesh = Some(Arc::new(mesh));
        self.shown = Some(shown);
        Ok(())
    }

    fn frame(&mut self, clip: &ActorClip, lift: f32) {
        let (sin, cos) = f64::from(-FACING).to_radians().sin_cos();
        let [mut low, mut high] = [clip.low, clip.high].map(|at| at.map(f64::from));
        if high[1] - low[1] > TALLEST {
            let side = TALLEST * 0.5;
            (low, high) = ([-side, low[1], -side], [side, low[1] + TALLEST, side]);
        }
        let [x, y, z] = std::array::from_fn(|axis| (low[axis] + high[axis]) * 0.5);
        let center = [
            MIDDLE + x * cos + z * sin,
            f64::from(GROUND) + f64::from(lift) + y,
            MIDDLE - x * sin + z * cos,
        ];
        let size = std::array::from_fn(|axis| high[axis] - low[axis]);
        let reach = (length(size) * 0.5).max(0.3);
        let old = self.goal;
        let off = length(std::array::from_fn(|axis| center[axis] - old.center[axis]));
        if self.framed && off < reach * CALM && (reach / old.reach - 1.0).abs() < CALM {
            return;
        }
        (self.goal.center, self.goal.reach) = (center, reach);
        if !std::mem::replace(&mut self.framed, true) {
            self.now = self.goal;
        }
    }

    fn camera(&self, window: egui::Rect, free: egui::Rect) -> Camera {
        let half = (FOV * 0.5).to_radians().tan();
        let tall = f64::from(window.height().max(1.0));
        let room = f64::from(free.width().min(free.height()).max(60.0)) / tall;
        let away = self.now.reach * BREATHING_ROOM / half / room * self.now.zoom;
        let target = std::array::from_fn(|axis| {
            self.now.center[axis] + if axis == 1 { ALTITUDE } else { 0.0 }
        });
        let orbit = OrbitCamera {
            target,
            yaw_deg: self.now.yaw,
            pitch_deg: self.now.pitch,
            distance: away,
            fov_y_deg: FOV,
        };
        let camera = orbit.camera();
        let shift = (free.center() - window.center()) * 2.0 * (half * away / tall) as f32;
        let slide = Lens::new(camera, None, window).slide(f64::from(-shift.x), f64::from(shift.y));
        Camera {
            eye: std::array::from_fn(|axis| camera.eye[axis] + slide[axis]),
            target: std::array::from_fn(|axis| camera.target[axis] + slide[axis]),
            ..camera
        }
    }
}

impl McseedrApp {
    pub(super) fn in_studio(&self) -> bool {
        matches!(self.shell.tool, Some(Tool::Mobs | Tool::Player))
    }

    pub(super) fn studio(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        response: &egui::Response,
        dt: f64,
    ) {
        let ctx = ui.ctx().clone();
        let mut free = self.free_rect(rect);
        free.max.y -= self.dock_height();
        let Some(textures) = self.textures.clone() else {
            self.studio_without_textures(ui, free, &ctx);
            return;
        };
        self.studio.clock += dt;
        let (subject, patch) = if self.shell.tool == Some(Tool::Player) {
            self.player_subject()
        } else {
            (self.mob_subject(&textures), None)
        };
        let version = McVersion::parse(&self.textures_version).unwrap_or(McVersion::LATEST);
        if let Err(error) = self.studio.show(version, &textures, &subject) {
            let error = egui::RichText::new(error).color(c_error());
            ui.put(free, egui::Label::new(error).wrap());
            return;
        }
        self.turn_studio(ui, response, dt);
        let part = 1.0 - (-dt * 11.0).exp();
        let goal = self.studio.goal;
        let moving = self.studio.now.toward(&goal, part);
        let camera = self.studio.camera(rect, free.shrink(14.0));
        let mut chunks = self.streamer.render_chunks().as_ref().clone();
        chunks.extend(self.studio.mesh.clone().map(|mesh| RenderChunk {
            id: CHUNK,
            mesh,
            fade_in: false,
        }));
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            rect,
            ViewportCallback {
                ctx: ctx.clone(),
                player: subject.clip.filter(|_| patch.is_some()),
                globals: FrameGlobals {
                    patch,
                    ..self.studio_light(rect.size() * ctx.pixels_per_point(), camera)
                },
                chunks: Arc::new(chunks),
                textures: Some(textures),
                stats: self.gpu_stats.clone(),
                photo: self.photo_slot(),
            },
        ));
        if self.prefs.animations || self.prefs.turntable || moving || !self.gpu_stats.read().ready {
            ctx.request_repaint();
        }
    }

    fn studio_light(&self, pixels: egui::Vec2, camera: Camera) -> FrameGlobals {
        let home = self.studio.shown.as_ref().map(|(home, ..)| *home);
        let home = home.unwrap_or(Home::Meadow);
        let (dimension, biome) = (home.dimension(), home.biome());
        let colors = &self.environment;
        let sky = colors.sky_state(dimension, biome, DAYTIME, 0.0);
        let lit = |color: [f32; 3], least: f32| color.map(|value| value.max(least));
        let least = if dimension == Dimension::Overworld {
            0.0
        } else {
            ROOM_LIGHT
        };
        FrameGlobals {
            size: [pixels.x, pixels.y].map(|value| (value.round() as u32).max(64)),
            camera,
            near: 0.05,
            far: SIGHT,
            time: self.studio.clock,
            animate: self.prefs.animations,
            dimension,
            effects: Effects {
                enabled: self.prefs.visual_effects,
                bloom: self.prefs.visual_effects_bloom,
                shadows: self.prefs.shadows,
                ambient_occlusion: self.prefs.ambient_occlusion,
                light_shafts: false,
            },
            water: self.water_params(),
            sky_color: sky.sky_color,
            fog_color: sky.fog_color,
            sunrise_color: sky.sunrise_color,
            sun_angle: sky.sun_angle.to_radians(),
            moon_angle: sky.moon_angle.to_radians(),
            star_angle: sky.star_angle.to_radians(),
            star_brightness: sky.star_brightness,
            cloud_color: [0.0; 4],
            light: Lightmap {
                ambient: lit(sky.ambient_light, least),
                sky: sky.sky_light,
                block_tint: sky.block_light_tint,
                ..Lightmap::default()
            },
            ..FrameGlobals::default()
        }
    }

    fn turn_studio(&mut self, ui: &egui::Ui, response: &egui::Response, dt: f64) {
        let goal = &mut self.studio.goal;
        if response.dragged() {
            let delta = response.drag_delta();
            goal.yaw -= f64::from(delta.x) * 0.4;
            goal.pitch = (goal.pitch + f64::from(delta.y) * 0.32).clamp(-35.0, 85.0);
            self.prefs.turntable = false;
        } else if self.prefs.turntable {
            goal.yaw += dt * SPIN;
        }
        if response.hovered() {
            let scroll = f64::from(ui.input(|input| input.smooth_scroll_delta.y));
            goal.zoom = (goal.zoom * (-scroll * 0.0022).exp()).clamp(0.2, 3.0);
            let icon = if response.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            };
            ui.ctx().set_cursor_icon(icon);
        }
        if response.double_clicked() {
            self.studio.aim(START.0, START.1);
        }
    }

    fn studio_without_textures(
        &mut self,
        ui: &mut egui::Ui,
        free: egui::Rect,
        ctx: &egui::Context,
    ) {
        self.read_assets(ctx);
        let reading = self.assets.busy() || self.download.busy();
        let area = egui::Rect::from_center_size(free.center(), egui::vec2(320.0, 170.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            if reading {
                empty_state(
                    ui,
                    icons::PAW_PRINT,
                    "Reading the game's models and textures…",
                );
                progress_bar(ui, None, 4.0);
                return;
            }
            let text = "Models and textures come from the Minecraft client. \
                        It is not on this computer yet.";
            empty_state(ui, icons::DOWNLOAD_SIMPLE, text);
            ui.vertical_centered(|ui| {
                let label = format!("Download Minecraft {}", self.model_version());
                if btn(&label).primary().clicked(ui) {
                    self.fetch_jars(ctx);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_home_is_an_island_of_known_blocks() {
        let versions = [McVersion::LATEST, McVersion::ALL[0]];
        for (home, version) in Home::ALL
            .into_iter()
            .flat_map(|home| versions.map(|at| (home, at)))
        {
            let blocks = |x, y, z| home.block(x, y, z);
            let stand = ChunkData::display(version, None, home.dimension(), HEIGHT, blocks);
            let stand = stand.expect("every block exists in the game");
            for side in 0..16 {
                for y in 0..HEIGHT {
                    for (x, z) in [(0, side), (15, side), (side, 0), (side, 15)] {
                        assert_eq!(home.block(x, y, z), "air", "{home:?} touches the edge");
                    }
                }
            }
            for (x, z) in [(7, 7), (8, 8), (7, 8), (8, 7)] {
                assert_eq!(stand.surface_y(x, z), Some(GROUND - 1), "{home:?}");
            }
        }
    }

    #[test]
    fn the_subject_sits_in_the_free_part_of_the_window() {
        let mut studio = Studio::default();
        studio.now.center = [8.0, 7.0, 8.0];
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
        let free = egui::Rect::from_min_max(egui::pos2(500.0, 60.0), egui::pos2(1580.0, 820.0));
        let lens = Lens::new(studio.camera(window, free), None, window);
        let at = lens.place([8.0, 7.0 + ALTITUDE, 8.0]).expect("in view");
        assert!((at - free.center()).length() < 1.0, "{at:?}");
        let mut now = studio.now;
        let goal = Aim { zoom: 2.0, ..now };
        for _ in 0..200 {
            now.toward(&goal, 0.2);
        }
        assert!(!now.toward(&goal, 0.2));
    }
}
