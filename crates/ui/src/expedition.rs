use super::*;
use crate::camera::{EYE_HEIGHT, Feel, clear_view};
use crate::map::{LandPicture, land_picture};
use crate::sound::{Cue, Ground, Scene};
use egui::{Align2, Color32, FontId, Painter, Rect, Shape, Stroke, pos2, vec2};
use mcseedr_core::VoxelFluid;
use rayon::prelude::*;
use std::collections::BTreeMap;

type Picture = (usize, [u32; 2], Vec<u8>);

pub(super) const OFFERED: bool = false;
const STOPS: usize = 5;
const LEGS: [f64; STOPS] = [250.0, 420.0, 600.0, 750.0, 900.0];
const NEAREST_LEG: f64 = 90.0;
const SEARCHED: f64 = 3200.0;
const REACHED: f64 = 26.0;
const FULL: f64 = 100.0;
const BREATH: f64 = 18.0;
const SHOWN: f64 = 6.0;
const BARS: f32 = 0.075;
const DOWN: f64 = 2.6;
const LANDING_REACH: i32 = 14;
const LOST_TIME: f64 = 30.0;
const PICTURE_LINES: u32 = 540;
const KINDS: [StructureKind; 9] = [
    StructureKind::Village,
    StructureKind::DesertPyramid,
    StructureKind::JungleTemple,
    StructureKind::SwampHut,
    StructureKind::Igloo,
    StructureKind::Shipwreck,
    StructureKind::Mansion,
    StructureKind::Outpost,
    StructureKind::RuinedPortal,
];
const PLAY_KEYS: [(&str, &str); 7] = [
    ("W A S D", "Walk, or steer the glider"),
    ("Shift", "Run"),
    ("Space", "Jump, or open and fold the glider"),
    ("F", "Fire a flare"),
    ("C Ctrl", "Dive"),
    ("F2", "Take a picture"),
    ("F11", "Full screen"),
];
const LIGHT: Color32 = Color32::from_rgb(244, 238, 222);
const AMBER: Color32 = Color32::from_rgb(242, 176, 76);
const TEAL: Color32 = Color32::from_rgb(98, 196, 190);
const CORAL: Color32 = Color32::from_rgb(226, 100, 84);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Stop {
    kind: StructureKind,
    at: [f64; 2],
    wide: f64,
}

struct Plan {
    start: [f64; 2],
    stops: Vec<Stop>,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
enum Phase {
    #[default]
    Idle,
    Seeking,
    Arriving,
    Playing,
    Paused,
    Found(f64, f64),
    Down(f64),
    Over,
}

#[derive(Default)]
pub(super) struct Expedition {
    phase: Phase,
    job: Job<(), Plan>,
    plan: Option<Plan>,
    found: usize,
    pictures: Vec<Option<egui::TextureHandle>>,
    incoming: Option<mpsc::Receiver<Picture>>,
    ordered: bool,
    before: Option<Box<UiSettings>>,
    pose: Option<Pose>,
    refuge: Option<Pose>,
    route: Vec<[f64; 2]>,
    seconds: f64,
    in_phase: f64,
    health: f64,
    unhurt: f64,
    breath: f64,
    flash: f32,
    flares: u32,
    falls: u32,
    quiet: f64,
    times: Vec<f64>,
    best: Option<f64>,
    tries: u32,
    land_job: Job<(), LandPicture>,
    land: Option<Land>,
}

struct Land {
    picture: egui::TextureHandle,
    min: [f64; 2],
    size: [f64; 2],
}

impl Expedition {
    pub(super) fn active(&self) -> bool {
        self.phase != Phase::Idle
    }

    pub(super) fn unsettled(&self) -> bool {
        matches!(self.phase, Phase::Seeking | Phase::Arriving)
    }

    pub(super) fn just_found(&self) -> bool {
        matches!(self.phase, Phase::Found(..)) && self.in_phase == 0.0
    }

    pub(super) fn report(&self) -> String {
        format!(
            "{:?} found={} health={:.0}",
            self.phase, self.found, self.health
        )
    }

    fn target(&self) -> Option<Stop> {
        self.plan.as_ref()?.stops.get(self.found).copied()
    }

    fn face_target(&self, pose: &mut Pose) {
        if let Some(stop) = self.target() {
            pose.yaw = 180.0 - bearing([pose.at[0], pose.at[2]], stop.at);
            pose.pitch = 0.0;
        }
    }

    fn enter(&mut self, phase: Phase) {
        self.phase = phase;
        self.in_phase = 0.0;
    }

    fn hurt(&mut self, amount: f64) -> bool {
        if amount <= 0.0 {
            return false;
        }
        self.health = (self.health - amount).max(0.0);
        self.unhurt = 0.0;
        self.flash = self.flash.max((0.4 + amount / 40.0).min(1.0) as f32);
        true
    }
}

fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn chain(start: [f64; 2], mut open: Vec<Stop>, settle: impl Fn(Stop) -> Option<Stop>) -> Vec<Stop> {
    let mut here = start;
    let mut stops: Vec<Stop> = Vec::new();
    while let Some(ideal) = LEGS.get(stops.len()) {
        let cost = |stop: &Stop| {
            let known = stops.iter().filter(|old| old.kind == stop.kind).count();
            (apart(here, stop.at) - *ideal).abs() + known as f64 * 260.0
        };
        let clear = |stop: &Stop| {
            let past = stops.iter().map(|old| old.at).chain([start]);
            past.into_iter().all(|at| apart(at, stop.at) >= NEAREST_LEG)
        };
        let best = open
            .iter()
            .enumerate()
            .filter(|(_, stop)| clear(stop))
            .min_by(|(_, a), (_, b)| cost(a).total_cmp(&cost(b)))
            .map(|(index, _)| index);
        let Some(best) = best else {
            break;
        };
        let Some(stop) = settle(open.swap_remove(best)) else {
            continue;
        };
        here = stop.at;
        stops.push(stop);
    }
    stops
}

fn bearing(from: [f64; 2], to: [f64; 2]) -> f64 {
    (to[0] - from[0])
        .atan2(from[1] - to[1])
        .to_degrees()
        .rem_euclid(360.0)
}

fn heading(yaw: f64) -> f64 {
    (180.0 - yaw).rem_euclid(360.0)
}

fn turn_between(from: f64, to: f64) -> f64 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

fn way(bearing: f64) -> &'static str {
    const WAYS: [&str; 8] = [
        "north",
        "north-east",
        "east",
        "south-east",
        "south",
        "south-west",
        "west",
        "north-west",
    ];
    WAYS[((bearing + 22.5) / 45.0) as usize % 8]
}

fn article(name: &str) -> &'static str {
    if name.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "An"
    } else {
        "A"
    }
}

fn clue(kind: StructureKind, blocks: f64, bearing: f64) -> String {
    let name = kind.label().to_lowercase();
    let step = if blocks > 200.0 { 50.0 } else { 10.0 };
    let about = (blocks / step).round() * step;
    let (article, way) = (article(&name), way(bearing));
    format!("{article} {name}, about {about:.0} m {way}")
}

fn clock(seconds: f64) -> String {
    let whole = seconds as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

fn fall_harm(blocks: f64) -> f64 {
    ((blocks - 4.0) * 6.0).max(0.0)
}

fn crash_harm(speed: f64) -> f64 {
    ((speed - 7.0) * 4.0).max(0.0)
}

fn eased(part: f64) -> f32 {
    let part = part.clamp(0.0, 1.0);
    (part * part * (3.0 - 2.0 * part)) as f32
}

fn words(
    painter: &Painter,
    at: egui::Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    shade: Color32,
) {
    let part = f32::from(shade.a()) / 255.0;
    let dark = |alpha: f32| Color32::from_black_alpha((part.powi(3) * alpha) as u8);
    for (away, alpha) in [(2.4, 26.0), (1.2, 70.0)] {
        for spoke in 0..8 {
            let off = egui::Vec2::angled(spoke as f32 * std::f32::consts::FRAC_PI_4) * away;
            let below = at + off + vec2(0.0, 0.6);
            painter.text(below, align, text, font.clone(), dark(alpha));
        }
    }
    painter.text(at, align, text, font, shade);
}

fn press_in(painter: &Painter, rect: Rect, strength: f32) {
    if strength <= 0.01 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    let shades = [0.0, 0.25, 1.0].map(|part| CORAL.gamma_multiply(part * strength));
    for spot in 0..=48 {
        let turn = spot as f32 / 48.0 * std::f32::consts::TAU;
        let way = vec2(turn.cos(), turn.sin()) * rect.size();
        for (far, shade) in [0.3, 0.5, 0.78].into_iter().zip(shades) {
            mesh.colored_vertex(rect.center() + way * far, shade);
        }
    }
    for spot in 0..48 {
        for ring in [0, 1] {
            let near = spot * 3 + ring;
            mesh.add_triangle(near, near + 1, near + 3);
            mesh.add_triangle(near + 1, near + 3, near + 4);
        }
    }
    painter.add(mesh);
}

fn gauge(painter: &Painter, at: egui::Pos2, part: f32, shade: Color32, label: &str) {
    let room = Rect::from_min_size(at, vec2(190.0, 10.0));
    painter.rect_filled(room.expand(2.0), 7, Color32::from_black_alpha(150));
    let mut full = room;
    full.set_width(room.width() * part.clamp(0.0, 1.0));
    painter.rect_filled(full, 5, shade);
    let font = bold_font(12.0);
    words(
        painter,
        room.left_top() - vec2(0.0, 5.0),
        Align2::LEFT_BOTTOM,
        label,
        font,
        LIGHT,
    );
}

impl McseedrApp {
    pub(super) fn start_expedition(&mut self, ctx: &egui::Context) {
        let ready =
            self.world_ready() && self.dimension == Dimension::Overworld && !self.only_saved_land();
        let world = self.streamer.world().filter(|_| ready).cloned();
        let (Some(world), Some(entry), Some(seed)) = (world, self.entry(), self.seed()) else {
            self.shell.warn(
                "An expedition needs a Java world with the terrain of its seed, in the Overworld.",
            );
            return;
        };
        self.expedition = Expedition {
            phase: Phase::Seeking,
            health: FULL,
            breath: BREATH,
            before: Some(Box::new(self.prefs.clone())),
            pose: Some(self.rig.goal()),
            ..Expedition::default()
        };
        self.shell.tool = None;
        self.shell.stage = Stage::World;
        self.applied_cut = None;
        self.scene_clock = None;
        self.expedition.job.run(ctx, move |_| {
            let spawn = StructureKind::WorldSpawn;
            let start = search_structures(entry, seed, spawn, [0.0, 0.0], 0.0, 0.0, 1)?
                .1
                .first()
                .map_or([0.5, 0.5], |row| [row.x, row.z].map(|v| v as f64 + 0.5));
            let open: Vec<Stop> = KINDS
                .into_par_iter()
                .map(|kind| {
                    search::near_sites(&world, Some(kind), start, SEARCHED).unwrap_or_default()
                })
                .flatten()
                .map(|row| Stop {
                    kind: row.kind,
                    at: [row.x, row.z].map(|v| v as f64 + 0.5),
                    wide: 0.0,
                })
                .collect();
            let generator = world.generator()?;
            let settle = |mut stop: Stop| {
                let [x, z] = stop.at.map(|side| side.floor() as i64);
                let [min, max] = generator.structure_box(stop.kind, x, z)?;
                stop.at = [0, 2].map(|side| f64::from(min[side] + max[side] + 1) * 0.5);
                stop.wide = f64::from((max[0] - min[0]).max(max[2] - min[2]));
                generator
                    .stands_clear(stop.kind, [min, max])
                    .then_some(stop)
            };
            let stops = chain(start, open, settle);
            if stops.len() < STOPS {
                return Err(
                    "This world has too few landmarks near its spawn. Try another seed.".into(),
                );
            }
            Ok(Plan { start, stops })
        });
    }

    fn other_world(&mut self, ctx: &egui::Context, tries: u32) {
        self.end_expedition();
        self.random_world(ctx);
        self.start_expedition(ctx);
        self.expedition.tries = tries;
    }

    fn order_land(&mut self, ctx: &egui::Context) {
        let game = &mut self.expedition;
        let (Some(plan), Some(world)) = (&game.plan, self.streamer.world().cloned()) else {
            return;
        };
        let [low, high] = bounds(plan, &game.route);
        let tall = (high[1] - low[1]).max((high[0] - low[0]) / 3.0).max(200.0) * 0.75;
        let half = [tall * 4.2, tall];
        let middle = [0, 1].map(|axis| (low[axis] + high[axis]) * 0.5);
        let [low, high] =
            [-1.0, 1.0].map(|side| [0, 1].map(|axis| middle[axis] + half[axis] * side));
        game.land_job
            .run(ctx, move |_| land_picture(&world, low, high));
    }

    fn receive_land(&mut self, ctx: &egui::Context) {
        if let Some(Ok(land)) = self.expedition.land_job.poll() {
            let options = egui::TextureOptions::LINEAR;
            self.expedition.land = Some(Land {
                picture: ctx.load_texture("expedition-land", land.image, options),
                min: land.min,
                size: land.size,
            });
        }
    }

    fn keep_time(&mut self) {
        let key = format!("{}/{}", self.version_key, self.loaded_seed);
        self.expedition.best =
            record_time(&mut self.prefs.best_times, key, self.expedition.seconds);
    }

    pub(super) fn end_expedition(&mut self) {
        let old = std::mem::take(&mut self.expedition);
        if let Some(before) = old.before {
            self.prefs.time_of_day = before.time_of_day;
            self.prefs.time_cycle = before.time_cycle;
            self.prefs.weather = before.weather;
            self.prefs.night_vision = before.night_vision;
        }
        self.rig.wings = false;
        self.mouse_look = false;
        if self.rig.mode() == CameraMode::Orbit
            && let Some(pose) = old.pose
        {
            self.rig.place(CameraMode::Orbit, pose);
        }
    }

    pub(super) fn expedition_keys(&mut self, ctx: &egui::Context) {
        use egui::Key;
        let pressed = |key| ctx.input(|input| input.key_pressed(key));
        if pressed(Key::F11) {
            full_screen(ctx);
        }
        if pressed(Key::F2) {
            self.take_picture(ctx);
        }
        let focused = ctx.input(|input| input.focused);
        match self.expedition.phase {
            Phase::Playing if pressed(Key::Escape) || !focused && self.tour.is_none() => {
                self.expedition.phase = Phase::Paused;
            }
            Phase::Paused if pressed(Key::Escape) => self.expedition.phase = Phase::Playing,
            Phase::Seeking | Phase::Arriving if pressed(Key::Escape) => self.end_expedition(),
            Phase::Found(..) if pressed(Key::Space) || pressed(Key::Escape) => {
                if self.expedition.in_phase > 1.5 {
                    self.leave_find();
                }
            }
            Phase::Playing if pressed(Key::F) => self.fire_flare(),
            _ => {}
        }
        self.mouse_look = self.expedition.phase == Phase::Playing;
    }

    pub(super) fn stand_near_landmark(&mut self) {
        if let Some(stop) = self.expedition.target() {
            let pose = Pose {
                at: [stop.at[0] + 30.0, 110.0, stop.at[1]],
                yaw: 270.0,
                pitch: 0.0,
                away: 24.0,
            };
            self.expedition.refuge = Some(pose);
            self.rig.place(CameraMode::Fly, pose);
            self.expedition.enter(Phase::Arriving);
        }
    }

    pub(super) fn expedition_plays(&self) -> bool {
        self.expedition.phase == Phase::Playing
    }

    fn fire_flare(&mut self) {
        if self.expedition.flares > 0 && self.rig.gliding() {
            self.expedition.flares -= 1;
            self.rig.launch(1.8);
            self.sounds.cue(Cue::Launch, 0.8, 0.0);
        }
    }

    fn stand_at(&mut self, pose: Pose) {
        self.rig.place(CameraMode::Walk, pose);
        self.landing = Landing::Done;
    }

    pub(super) fn advance_expedition(&mut self, ctx: &egui::Context, dt: f64) {
        self.expedition.in_phase += dt;
        self.expedition.flash = (self.expedition.flash - dt as f32 * 2.2).max(0.0);
        self.receive_pictures(ctx);
        self.receive_land(ctx);
        match self.expedition.phase {
            Phase::Idle | Phase::Paused | Phase::Over => {}
            Phase::Seeking => match self.expedition.job.poll() {
                Some(Ok(plan)) => {
                    let yaw = 180.0 - bearing(plan.start, plan.stops[0].at);
                    let pose = Pose {
                        at: [plan.start[0], 110.0, plan.start[1]],
                        yaw,
                        pitch: 0.0,
                        away: 24.0,
                    };
                    self.expedition.pictures = plan.stops.iter().map(|_| None).collect();
                    self.expedition.plan = Some(plan);
                    self.rig.place(CameraMode::Fly, pose);
                    self.landing = Landing::Done;
                    self.expedition.refuge = Some(pose);
                    self.prefs.time_of_day = 0.005;
                    self.prefs.time_cycle = false;
                    self.prefs.night_vision = false;
                    self.prefs.weather = false;
                    self.expedition.enter(Phase::Arriving);
                }
                Some(Err(error)) => {
                    let tries = self.expedition.tries;
                    self.end_expedition();
                    if tries > 0 {
                        self.other_world(ctx, tries - 1);
                    } else {
                        self.shell.warn(error);
                    }
                }
                None => {}
            },
            Phase::Arriving => self.touch_down(),
            Phase::Playing => self.play(ctx, dt),
            Phase::Found(..) => self.show_find(ctx),
            Phase::Down(_) => {
                if self.expedition.in_phase >= DOWN {
                    self.expedition.health = FULL;
                    self.expedition.breath = BREATH;
                    self.expedition.seconds += LOST_TIME;
                    if let Some(refuge) = self.expedition.refuge {
                        self.rig.place(CameraMode::Fly, refuge);
                    }
                    self.expedition.enter(Phase::Arriving);
                }
            }
        }
        ctx.request_repaint();
    }

    fn touch_down(&mut self) {
        let Some(mut pose) = self.expedition.refuge else {
            return;
        };
        let [x, _, z] = pose.at.map(|side| side.floor() as i32);
        let near = [(0, 0), (8, 0), (-8, 0), (0, 8), (0, -8)];
        if near
            .iter()
            .any(|(dx, dz)| self.streamer.inside(x + dx, z + dz).is_none())
        {
            return;
        }
        if let Some([x, z]) = self.dry_spot([pose.at[0], pose.at[2]]) {
            (pose.at[0], pose.at[2]) = (x, z);
        }
        if self.streamer.surface(pose.at[0], pose.at[2]).is_some() {
            pose.at[1] = self.water_top(pose.at[0], pose.at[2]) + 0.1 + EYE_HEIGHT;
            self.expedition.face_target(&mut pose);
            self.stand_at(pose);
            self.expedition.enter(Phase::Playing);
        }
    }

    fn play(&mut self, ctx: &egui::Context, dt: f64) {
        let at = self.rig.goal().at;
        let flat = [at[0], at[2]];
        let game = &mut self.expedition;
        game.seconds += dt;
        self.prefs.time_of_day = (self.prefs.time_of_day + (dt / 1200.0) as f32).rem_euclid(1.0);
        self.prefs.weather = (420.0..600.0).contains(&(game.seconds % 1100.0));
        if game
            .route
            .last()
            .is_none_or(|last| apart(*last, flat) > 4.0)
        {
            game.route.push(flat);
        }
        let [x, y, z] = at.map(|side| side.floor() as i32);
        let fluid = |down: i32| self.streamer.cell(x, y - down, z).map(|cell| cell.fluid);
        let submerged = fluid(0) == Some(VoxelFluid::Water);
        let burning = [0, 1]
            .into_iter()
            .any(|down| fluid(down) == Some(VoxelFluid::Lava));
        let mut harm = 0.0;
        if game.in_phase > 1.0 {
            for feel in &self.rig.feels {
                harm += match feel {
                    Feel::Land(blocks) => fall_harm(*blocks),
                    Feel::Crash(speed) => crash_harm(*speed),
                    _ => 0.0,
                };
            }
        }
        let mut cried = game.hurt(harm);
        game.breath = if submerged {
            game.breath - dt
        } else {
            (game.breath + dt * 6.0).min(BREATH)
        };
        if burning {
            cried |= game.hurt(34.0 * dt);
        } else if game.breath < 0.0 {
            cried |= game.hurt(12.0 * dt);
        }
        game.unhurt += dt;
        if game.unhurt > 5.0 {
            game.health = (game.health + 4.0 * dt).min(FULL);
        }
        game.quiet -= dt;
        if cried && game.quiet <= 0.0 {
            game.quiet = 0.45;
            self.sounds.cue(Cue::Hurt, 0.8, 0.0);
        }
        if game.health <= 0.0 {
            game.falls += 1;
            game.enter(Phase::Down(0.0));
            return;
        }
        let Some(stop) = game.target() else {
            return;
        };
        if apart(flat, stop.at) < REACHED && self.streamer.inside(x, z).is_some() {
            let pose = self.rig.goal();
            game.refuge = Some(pose);
            game.ordered = false;
            let angle = self.best_angle(stop, pose.yaw);
            self.expedition.enter(angle);
            if self.expedition.found + 1 == STOPS {
                self.order_land(ctx);
            }
            self.sounds.cue(Cue::Chime, 0.8, 0.0);
        }
    }

    fn find_pose(&self, stop: Stop, yaw: f64, pitch: f64, since: f64) -> Pose {
        let [x, z] = stop.at;
        let ground = self.streamer.surface(x, z).unwrap_or(70.0);
        let sunk = self.water_top(x, z) > ground;
        Pose {
            at: [x, ground + 4.0, z],
            yaw: yaw + 24.0 - since * 7.0,
            pitch,
            away: if sunk {
                34.0
            } else {
                (stop.wide + 26.0).clamp(36.0, 64.0)
            } - since * 1.2,
        }
    }

    fn best_angle(&self, stop: Stop, yaw: f64) -> Phase {
        let world = |x, y, z| self.streamer.cell(x, y, z);
        let turns = [
            0.0, 30.0, -30.0, 60.0, -60.0, 90.0, -90.0, 120.0, -120.0, 150.0, -150.0, 180.0,
        ];
        let mut angles = [-24.0, -34.0, -46.0, -60.0]
            .into_iter()
            .flat_map(|pitch| turns.map(|turn| (yaw + turn, pitch)));
        let clear = angles.find(|(yaw, pitch)| {
            [0.0, 2.0, 4.0, SHOWN]
                .iter()
                .all(|since| clear_view(&world, &self.find_pose(stop, *yaw, *pitch, *since)))
        });
        let (yaw, pitch) = clear.unwrap_or((yaw, -75.0));
        Phase::Found(yaw, pitch)
    }

    fn water_top(&self, x: f64, z: f64) -> f64 {
        let ground = self.streamer.surface(x, z).unwrap_or(70.0);
        let [x, y, z] = [x, ground, z].map(|side| side.floor() as i32);
        let deep = (0..96).take_while(|up| self.streamer.is_water(x, y + up, z));
        ground + deep.count() as f64
    }

    fn dry_spot(&self, at: [f64; 2]) -> Option<[f64; 2]> {
        let spots = (0..=LANDING_REACH).flat_map(|ring| {
            let around = (ring * 6).max(1);
            (0..around).map(move |spot| {
                let turn = f64::from(spot) / f64::from(around) * std::f64::consts::TAU;
                let far = f64::from(ring) * 3.0;
                [
                    at[0] + (turn.sin() * far).round(),
                    at[1] + (turn.cos() * far).round(),
                ]
            })
        });
        let firm = |[x, z]: &[f64; 2]| {
            let Some(top) = self.streamer.surface(*x, *z) else {
                return false;
            };
            let [x, y, z] = [*x, top, *z].map(|side| side.floor() as i32);
            let named = self.streamer.inside(x, z).and_then(|(chunk, x, z)| {
                chunk.block_at(x, y - 1, z).map(|block| block.name.clone())
            });
            let bad = ["leaves", "_log", "lava", "magma", "cactus", "ice", "bamboo"];
            !self.streamer.is_water(x, y, z)
                && !self.streamer.is_water(x, y - 1, z)
                && named.is_some_and(|name| !bad.iter().any(|part| name.contains(part)))
        };
        spots.into_iter().find(firm)
    }

    fn show_find(&mut self, ctx: &egui::Context) {
        let (Phase::Found(yaw, pitch), Some(stop)) =
            (self.expedition.phase, self.expedition.target())
        else {
            return;
        };
        let since = self.expedition.in_phase;
        let pose = self.find_pose(stop, yaw, pitch, since);
        self.rig.place(CameraMode::Orbit, pose);
        self.landing = Landing::Done;
        if !self.expedition.ordered && since > 2.0 {
            self.expedition.ordered = true;
            self.order_picture(ctx);
        }
        if since >= SHOWN {
            self.leave_find();
        }
    }

    fn order_picture(&mut self, ctx: &egui::Context) {
        let (send, receive) = mpsc::channel();
        let (index, ctx) = (self.expedition.found, ctx.clone());
        self.expedition.incoming = Some(receive);
        self.order_photo(PhotoOrder {
            lines: PICTURE_LINES,
            done: Box::new(move |photo| {
                thread::spawn(move || {
                    let Ok(photo) = photo else {
                        return;
                    };
                    let size = photo.size;
                    if let Ok(pixels) = photo.read() {
                        let _ = send.send((index, size, pixels));
                        ctx.request_repaint();
                    }
                });
            }),
        });
    }

    fn receive_pictures(&mut self, ctx: &egui::Context) {
        let incoming = self.expedition.incoming.as_ref();
        let Some((index, size, pixels)) = incoming.and_then(|from| from.try_recv().ok()) else {
            return;
        };
        let size = size.map(|side| side as usize);
        if pixels.len() == size[0] * size[1] * 4 {
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);
            let name = format!("find-{index}");
            let picture = ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
            if let Some(slot) = self.expedition.pictures.get_mut(index) {
                *slot = Some(picture);
            }
        }
    }

    fn leave_find(&mut self) {
        let game = &mut self.expedition;
        game.found += 1;
        game.times.push(game.seconds);
        self.rig.wings = true;
        if game.found > 1 {
            game.flares += 2;
        }
        let pose = game.refuge;
        if game.target().is_none() {
            game.enter(Phase::Over);
            self.keep_time();
            self.sounds.cue(Cue::Finish, 0.9, 0.0);
        } else if let Some(mut pose) = pose {
            game.enter(Phase::Playing);
            game.face_target(&mut pose);
            self.stand_at(pose);
        }
    }

    pub(super) fn hear(&mut self, dt: f64) {
        let feels = std::mem::take(&mut self.rig.feels);
        let paused = matches!(self.expedition.phase, Phase::Paused | Phase::Seeking);
        self.sounds.volume = if self.prefs.sound && !paused {
            self.prefs.sound_volume
        } else {
            0.0
        };
        self.sounds.music = if self.expedition.active() {
            self.prefs.music_volume
        } else {
            0.0
        };
        let at = self.rig.goal().at;
        let [x, y, z] = at.map(|side| side.floor() as i32);
        let feet = (at[1] - EYE_HEIGHT - 0.1).floor() as i32;
        let below = self.streamer.inside(x, z).and_then(|(chunk, x, z)| {
            let named = |y| chunk.block_at(x, y, z).filter(|block| !block.air);
            named(feet).or_else(|| named(feet - 1))
        });
        let ground = below.map_or(Ground::Grass, |block| Ground::of(&block.name));
        for feel in feels {
            match feel {
                Feel::Step => self.sounds.step(ground, 0.32, 1.0),
                Feel::Swim => self.sounds.cue(Cue::Stroke, 0.35, 0.0),
                Feel::Splash(speed) => {
                    let loud = (speed / 14.0).clamp(0.15, 1.0) as f32;
                    self.sounds.cue(Cue::Splash, loud, 0.0);
                }
                Feel::Land(blocks) => {
                    self.sounds
                        .step(ground, (0.3 + blocks * 0.08).min(1.0) as f32, 0.8);
                    if fall_harm(blocks) > 0.0 {
                        self.sounds.cue(Cue::Crash, 0.6, 0.0);
                    }
                }
                Feel::Crash(_) => self.sounds.cue(Cue::Crash, 0.9, 0.0),
                Feel::Spread => self.sounds.cue(Cue::Spread, 0.7, 0.0),
            }
        }
        let quiet = !self.rig.mode().at_eye() && !self.expedition.active() || !self.world_active;
        if quiet {
            self.sounds.advance(Scene::default(), dt as f32);
            return;
        }
        let wet = |x, y, z| {
            let cell = self.streamer.cell(x, y, z);
            cell.is_some_and(|cell| cell.fluid == VoxelFluid::Water)
        };
        let ring = (0..12).filter(|spot| {
            let turn = f64::from(*spot) * std::f64::consts::FRAC_PI_6;
            let far = f64::from(3 + spot % 3 * 4);
            let near = |side: f64| (side * far).round() as i32;
            (-4..=0).any(|dy| wet(x + near(turn.sin()), y + dy, z + near(turn.cos())))
        });
        let shore = ring.count() as f32 / 12.0;
        let under = wet(x, y, z);
        let sky = f32::from(self.streamer.light([x, y, z])[0]) / 15.0;
        let open = if under { 0.0 } else { sky };
        let rush = (self.rig.speed_now() / 32.0).min(1.0) as f32;
        let glide = if self.rig.gliding() { rush } else { 0.0 };
        let high = ((at[1] - 70.0) / 160.0).clamp(0.0, 0.3) as f32;
        let falls = self.streamer.biome_at(x, y, z).is_some_and(|biome| {
            self.environment.biome_precipitates(&biome.name)
                && !self.environment.biome_snows(&biome.name, x, y, z)
        });
        let scene = Scene {
            wind: (0.12 + high) * open + glide,
            rain: if falls { self.rain * open * 0.6 } else { 0.0 },
            water: if under { 0.0 } else { shore * 0.5 },
            under: f32::from(u8::from(under)) * 0.9,
            deep: if under {
                0.0
            } else {
                (1.0 - sky * 2.5).max(0.0) * 0.5
            },
        };
        self.sounds.advance(scene, dt as f32);
        let time = self.prefs.time_of_day;
        let kind = if sky < 0.25 {
            Some((Cue::Drip, 0.16))
        } else if self.rain > 0.3 || under || self.dimension != Dimension::Overworld {
            None
        } else if time < 0.48 || time > 0.97 {
            Some((Cue::Bird, 0.2))
        } else {
            Some((Cue::Cricket, 0.45))
        };
        if let Some((kind, often)) = kind {
            self.sounds.now_and_then(kind, often * dt as f32);
        }
    }

    pub(super) fn draw_expedition(&mut self, ui: &egui::Ui, rect: Rect, ctx: &egui::Context) {
        let painter = ui.painter_at(rect);
        match self.expedition.phase {
            Phase::Idle => {}
            Phase::Seeking | Phase::Arriving => self.draw_opening(&painter, rect),
            Phase::Playing | Phase::Paused => {
                if self.expedition.phase == Phase::Paused {
                    self.pause_menu(&painter, rect, ctx);
                } else {
                    self.draw_hud(&painter, rect);
                }
            }
            Phase::Found(..) => self.draw_find(&painter, rect),
            Phase::Down(_) => {
                let dark = eased(self.expedition.in_phase / 0.9);
                painter.rect_filled(rect, 0, Color32::from_black_alpha((dark * 235.0) as u8));
                let shade = LIGHT.gamma_multiply(dark);
                let at = rect.center();
                words(
                    &painter,
                    at,
                    Align2::CENTER_BOTTOM,
                    "You blacked out",
                    bold_font(34.0),
                    shade,
                );
                let text = match self.expedition.found {
                    0 => "Back to the start. 30 seconds lost.",
                    _ => "Back to the last landmark. 30 seconds lost.",
                };
                let font = FontId::proportional(16.0);
                words(
                    &painter,
                    at + vec2(0.0, 12.0),
                    Align2::CENTER_TOP,
                    text,
                    font,
                    shade,
                );
            }
            Phase::Over => self.end_card(&painter, rect, ctx),
        }
    }

    fn draw_opening(&self, painter: &Painter, rect: Rect) {
        painter.rect_filled(rect, 0, Color32::from_rgb(16, 21, 28));
        let at = rect.center();
        words(
            painter,
            at,
            Align2::CENTER_BOTTOM,
            "Expedition",
            bold_font(44.0),
            LIGHT,
        );
        let text = if self.expedition.phase == Phase::Seeking {
            "Choosing five landmarks"
        } else {
            "Building the ground around you"
        };
        let font = FontId::proportional(17.0);
        words(
            painter,
            at + vec2(0.0, 14.0),
            Align2::CENTER_TOP,
            text,
            font,
            AMBER,
        );
        let time = self.expedition.in_phase as f32;
        for spot in 0..STOPS {
            let x = (spot as f32 - 2.0) * 26.0;
            let glow = 0.35 + 0.65 * (time * 2.4 - spot as f32 * 0.6).sin().max(0.0);
            painter.circle_filled(at + vec2(x, 66.0), 5.0, AMBER.gamma_multiply(glow));
        }
    }

    fn draw_hud(&self, painter: &Painter, rect: Rect) {
        let game = &self.expedition;
        let weak = (1.0 - game.health / (FULL * 0.35)).max(0.0) as f32;
        let pulse = 0.75 + 0.25 * (game.in_phase as f32 * 5.0).sin();
        press_in(painter, rect, (game.flash * 0.8).max(weak * 0.6 * pulse));
        let opening = 1.0 - eased(game.in_phase / 0.8);
        if opening > 0.0 && game.found == 0 {
            painter.rect_filled(rect, 0, Color32::from_black_alpha((opening * 255.0) as u8));
        }
        let pose = self.rig.goal();
        let here = [pose.at[0], pose.at[2]];
        self.draw_compass(painter, rect, here, heading(pose.yaw));
        painter.circle_filled(rect.center(), 2.0, LIGHT.gamma_multiply(0.7));
        let low = rect.left_bottom() + vec2(28.0, -36.0);
        let part = (game.health / FULL) as f32;
        let shade = if part < 0.35 { CORAL } else { AMBER };
        gauge(painter, low, part, shade, "Health");
        if game.breath < BREATH - 0.1 {
            let part = (game.breath / BREATH) as f32;
            gauge(painter, low - vec2(0.0, 38.0), part, TEAL, "Air");
        }
        let right = rect.right_bottom() + vec2(-28.0, -26.0);
        words(
            painter,
            right,
            Align2::RIGHT_BOTTOM,
            &clock(game.seconds),
            bold_font(24.0),
            LIGHT,
        );
        let kit = match (self.rig.wings, game.flares) {
            (false, _) => String::new(),
            (true, 0) => "Glider: Space in the air".to_string(),
            (true, flares) => format!("Glider: Space in the air   Flares: {flares} (F)"),
        };
        let font = FontId::proportional(14.0);
        words(
            painter,
            right - vec2(0.0, 34.0),
            Align2::RIGHT_BOTTOM,
            &kit,
            font.clone(),
            LIGHT,
        );
        if game.found == 0 && game.seconds < 14.0 {
            let fade = 1.0 - eased((game.seconds - 12.0) / 2.0);
            let text = "WASD to walk, Shift to run, Space to jump, Escape to pause";
            let at = rect.center_bottom() - vec2(0.0, 90.0);
            words(
                painter,
                at,
                Align2::CENTER_BOTTOM,
                text,
                font,
                LIGHT.gamma_multiply(fade),
            );
        }
    }

    fn draw_compass(&self, painter: &Painter, rect: Rect, here: [f64; 2], facing: f64) {
        let width = (rect.width() * 0.42).clamp(240.0, 560.0);
        let band = Rect::from_center_size(rect.center_top() + vec2(0.0, 40.0), vec2(width, 30.0));
        painter.rect_filled(band, 15, Color32::from_black_alpha(120));
        let place = |bearing: f64| {
            let off = turn_between(facing, bearing) / 75.0;
            let fade = (1.0 - off.abs().powi(3)).clamp(0.0, 1.0) as f32;
            let x = band.center().x + off as f32 * (width * 0.5 - 18.0);
            (off.abs() < 1.0).then_some((x, fade))
        };
        for step in 0..24 {
            let bearing = f64::from(step) * 15.0;
            let Some((x, fade)) = place(bearing) else {
                continue;
            };
            let shade = LIGHT.gamma_multiply(fade);
            if step % 6 == 0 {
                let name = ["N", "E", "S", "W"][step as usize / 6];
                let at = pos2(x, band.center().y);
                painter.text(at, Align2::CENTER_CENTER, name, bold_font(15.0), shade);
            } else {
                let tall = if step % 3 == 0 { 5.0 } else { 3.0 };
                let middle = band.center().y;
                let stroke = Stroke::new(1.0, shade.gamma_multiply(0.6));
                painter.vline(x, middle - tall..=middle + tall, stroke);
            }
        }
        let Some(stop) = self.expedition.target() else {
            return;
        };
        let to = bearing(here, stop.at);
        let off = (turn_between(facing, to) / 75.0).clamp(-1.0, 1.0) as f32;
        let tip = pos2(
            band.center().x + off * (width * 0.5 - 18.0),
            band.bottom() - 1.0,
        );
        let mark = vec![tip, tip + vec2(7.0, 10.0), tip + vec2(-7.0, 10.0)];
        let rim = Color32::from_black_alpha(130);
        painter.add(Shape::convex_polygon(mark, AMBER, Stroke::new(1.0, rim)));
        let text = clue(stop.kind, apart(here, stop.at), to);
        let at = band.center_bottom() + vec2(0.0, 16.0);
        let wide = painter
            .layout_no_wrap(text.clone(), bold_font(16.0), LIGHT)
            .size()
            .x;
        let plate = Rect::from_min_size(at - vec2(wide * 0.5 + 16.0, 4.0), vec2(wide + 32.0, 48.0));
        painter.rect_filled(plate, 14, Color32::from_black_alpha(105));
        words(
            painter,
            at,
            Align2::CENTER_TOP,
            &text,
            bold_font(16.0),
            LIGHT,
        );
        let stops = self.expedition.pictures.len();
        for spot in 0..stops {
            let along = spot as f32 - (stops as f32 - 1.0) * 0.5;
            let at = band.center_bottom() + vec2(along * 18.0, 48.0);
            painter.circle_filled(at, 7.0, Color32::from_black_alpha(120));
            if spot < self.expedition.found {
                painter.circle_filled(at, 4.0, AMBER);
            } else {
                painter.circle_stroke(at, 4.0, Stroke::new(1.5, LIGHT));
            }
        }
    }

    fn draw_find(&self, painter: &Painter, rect: Rect) {
        let since = self.expedition.in_phase;
        let shown = eased(since / 0.6) * (1.0 - eased((since - SHOWN + 0.5) / 0.5));
        let tall = rect.height() * BARS * shown;
        let bars = [
            Rect::from_min_size(rect.min, vec2(rect.width(), tall)),
            Rect::from_min_max(pos2(rect.left(), rect.bottom() - tall), rect.max),
        ];
        let floor = Rect::from_min_max(
            pos2(rect.left(), rect.bottom() - rect.height() * 0.42),
            rect.max,
        );
        let mut shadow = egui::Mesh::default();
        for (y, alpha) in [(floor.top(), 0.0), (floor.bottom(), 215.0)] {
            for x in [floor.left(), floor.right()] {
                shadow.colored_vertex(pos2(x, y), Color32::from_black_alpha((alpha * shown) as u8));
            }
        }
        shadow.add_triangle(0, 1, 2);
        shadow.add_triangle(1, 2, 3);
        painter.add(shadow);
        for bar in bars {
            painter.rect_filled(bar, 0, Color32::BLACK);
        }
        let Some(stop) = self.expedition.target() else {
            return;
        };
        let shade = eased((since - 0.4) / 0.6) * shown;
        let at = rect.center_bottom() - vec2(0.0, rect.height() * BARS + 64.0);
        let title = stop.kind.label();
        words(
            painter,
            at,
            Align2::CENTER_BOTTOM,
            title,
            bold_font(40.0),
            LIGHT.gamma_multiply(shade),
        );
        let count = format!("Landmark {} of {STOPS}", self.expedition.found + 1);
        let gift = match self.expedition.found {
            0 => "You can glide now. Press Space in the air, steer with A and D.",
            4 => "The last one",
            _ => "Two flares for the glider. Press F while you glide.",
        };
        let font = FontId::proportional(17.0);
        let amber = AMBER.gamma_multiply(shade);
        let light = LIGHT.gamma_multiply(shade);
        words(
            painter,
            at + vec2(0.0, 6.0),
            Align2::CENTER_TOP,
            &count,
            font.clone(),
            amber,
        );
        words(
            painter,
            at + vec2(0.0, 30.0),
            Align2::CENTER_TOP,
            gift,
            font,
            light,
        );
    }

    fn pause_menu(&mut self, painter: &Painter, rect: Rect, ctx: &egui::Context) {
        painter.rect_filled(rect, 0, Color32::from_black_alpha(150));
        let mut choice = None;
        let wide = rect.width() > 760.0;
        egui::Area::new(egui::Id::unique("expedition-pause"))
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                float_frame(24).show(ui, |ui| {
                    ui.set_width(if wide { 660.0 } else { 320.0 });
                    ui.label(bold("Paused", 24.0));
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .max_height(rect.height() - 190.0)
                        .show(ui, |ui| {
                            if wide {
                                ui.columns(2, |sides| {
                                    shell::key_rows(&mut sides[0], &PLAY_KEYS);
                                    settings::feel_controls(&mut sides[1], &mut self.prefs);
                                });
                            } else {
                                shell::key_rows(ui, &PLAY_KEYS);
                                ui.add_space(8.0);
                                settings::feel_controls(ui, &mut self.prefs);
                            }
                        });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if btn("Continue").primary().clicked(ui) {
                            choice = Some(true);
                        }
                        if btn("End expedition").clicked(ui) {
                            choice = Some(false);
                        }
                    });
                });
            });
        match choice {
            Some(true) => self.expedition.phase = Phase::Playing,
            Some(false) => self.end_expedition(),
            None => {}
        }
    }

    fn end_card(&mut self, painter: &Painter, rect: Rect, ctx: &egui::Context) {
        painter.rect_filled(rect, 0, Color32::from_rgb(16, 21, 28));
        let game = &self.expedition;
        let Some(plan) = &game.plan else {
            return;
        };
        let inner = rect.shrink2(vec2(rect.width() * 0.05, rect.height() * 0.06));
        let title = "Expedition complete";
        words(
            painter,
            inner.left_top(),
            Align2::LEFT_TOP,
            title,
            bold_font(34.0),
            LIGHT,
        );
        let walked: f64 = game.route.windows(2).map(|leg| apart(leg[0], leg[1])).sum();
        let facts = format!(
            "Seed {}   Java {}   {}   {}   {:.1} km   {}",
            self.loaded_seed,
            self.version_key,
            clock(game.seconds),
            match game.best {
                Some(best) if best <= game.seconds => format!("best {}", clock(best)),
                Some(best) => format!("new best, {} before", clock(best)),
                None => "first time here".to_string(),
            },
            walked / 1000.0,
            match game.falls {
                0 => "no blackouts".to_string(),
                1 => "1 blackout".to_string(),
                falls => format!("{falls} blackouts"),
            }
        );
        let font = FontId::proportional(16.0);
        words(
            painter,
            inner.left_top() + vec2(0.0, 48.0),
            Align2::LEFT_TOP,
            &facts,
            font,
            AMBER,
        );
        let gap = 14.0;
        let wide = (inner.width() - gap * 4.0) / 5.0;
        let tall = wide * 0.62;
        let top = inner.top() + 90.0;
        for (index, stop) in plan.stops.iter().enumerate() {
            let x = inner.left() + index as f32 * (wide + gap);
            let frame = Rect::from_min_size(pos2(x, top), vec2(wide, tall));
            painter.rect_filled(frame.expand(3.0), 6, LIGHT);
            if let Some(Some(picture)) = game.pictures.get(index) {
                let size = picture.resolution_vec2();
                let share = (frame.aspect_ratio() / size.x * size.y).min(1.0) * 0.5;
                let uv = Rect::from_min_max(pos2(0.5 - share, 0.0), pos2(0.5 + share, 1.0));
                painter.image(picture.id(), frame, uv, Color32::WHITE);
            } else {
                painter.rect_filled(frame, 4, Color32::from_rgb(40, 48, 58));
            }
            let at = frame.center_bottom() + vec2(0.0, 10.0);
            let name = format!("{}  {}", index + 1, stop.kind.label());
            painter.text(at, Align2::CENTER_TOP, name, bold_font(14.0), LIGHT);
            if let Some(time) = game.times.get(index) {
                let at = at + vec2(0.0, 19.0);
                let font = FontId::proportional(13.0);
                painter.text(at, Align2::CENTER_TOP, clock(*time), font, AMBER);
            }
        }
        let map = Rect::from_min_max(
            pos2(inner.left(), top + tall + 58.0),
            pos2(inner.right(), inner.bottom() - 56.0),
        );
        draw_route(painter, map, plan, &game.route, game.land.as_ref());
        let mut choice = 0;
        egui::Area::new(egui::Id::unique("expedition-end"))
            .fixed_pos(pos2(inner.left(), inner.bottom() - 36.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if btn("Back to the world").primary().clicked(ui) {
                        choice = 1;
                    }
                    if btn("Another world").clicked(ui) {
                        choice = 3;
                    }
                    if btn("Save this card").icon(icons::EXPORT).clicked(ui) {
                        choice = 2;
                    }
                });
            });
        match choice {
            1 => self.end_expedition(),
            3 => self.other_world(ctx, 8),
            2 if !self.exports.photo.busy() => self.save_end_card(ctx),
            _ => {}
        }
    }
}

fn record_time(times: &mut BTreeMap<String, f64>, key: String, seconds: f64) -> Option<f64> {
    let before = times.get(&key).copied();
    if before.is_none_or(|best| seconds < best) {
        times.insert(key, seconds);
    }
    before
}

fn bounds(plan: &Plan, route: &[[f64; 2]]) -> [[f64; 2]; 2] {
    let marks = plan.stops.iter().map(|stop| stop.at).chain([plan.start]);
    let mut low = [f64::MAX; 2];
    let mut high = [f64::MIN; 2];
    for at in marks.chain(route.iter().copied()) {
        for axis in [0, 1] {
            low[axis] = low[axis].min(at[axis]);
            high[axis] = high[axis].max(at[axis]);
        }
    }
    [low, high]
}

fn draw_route(painter: &Painter, map: Rect, plan: &Plan, route: &[[f64; 2]], land: Option<&Land>) {
    painter.rect_filled(map, 10, Color32::from_rgb(24, 31, 40));
    let [low, high] = bounds(plan, route);
    let inner = map.shrink(28.0);
    let size = [0, 1].map(|axis| (high[axis] - low[axis]).max(1.0) as f32);
    let scale = (inner.width() / size[0]).min(inner.height() / size[1]);
    let place = |at: [f64; 2]| {
        let off = [0, 1].map(|axis| (at[axis] - (low[axis] + high[axis]) * 0.5) as f32 * scale);
        inner.center() + vec2(off[0], off[1])
    };
    let dark = Color32::from_rgb(24, 31, 40);
    if let Some(land) = land {
        let part = |at: egui::Pos2| {
            let off = (at - inner.center()) / scale;
            let share = [(0, off.x), (1, off.y)].map(|(axis, off)| {
                let middle = (low[axis] + high[axis]) * 0.5 + f64::from(off);
                ((middle - land.min[axis]) / land.size[axis]) as f32
            });
            pos2(share[0], share[1])
        };
        let uv = Rect::from_min_max(part(map.min), part(map.max));
        let shape = egui::epaint::RectShape::filled(map, 10, Color32::from_gray(215));
        painter.add(shape.with_texture(land.picture.id(), uv));
    }
    let line: Vec<_> = route.iter().map(|at| place(*at)).collect();
    painter.add(Shape::line(line.clone(), Stroke::new(6.0, dark)));
    painter.add(Shape::line(line, Stroke::new(3.0, LIGHT)));
    painter.circle(place(plan.start), 7.0, LIGHT, Stroke::new(3.0, dark));
    for (index, stop) in plan.stops.iter().enumerate() {
        let at = place(stop.at);
        painter.circle(at, 11.0, AMBER, Stroke::new(3.0, dark));
        painter.text(at, Align2::CENTER_CENTER, index + 1, bold_font(12.0), dark);
    }
}

#[cfg(test)]
mod expedition_tests {
    use super::*;

    fn stop(kind: StructureKind, x: f64, z: f64) -> Stop {
        Stop {
            kind,
            at: [x, z],
            wide: 0.0,
        }
    }

    #[test]
    fn the_route_keeps_its_distances_and_varies_its_landmarks() {
        let open = (0..12)
            .flat_map(|east| (0..12).map(move |south| (east, south)))
            .map(|(east, south)| {
                let kind = KINDS[(east * 5 + south) as usize % KINDS.len()];
                stop(
                    kind,
                    f64::from(east) * 230.0 - 1200.0,
                    f64::from(south) * 230.0 - 1200.0,
                )
            })
            .collect();
        let stops = chain([0.0, 0.0], open, Some);
        assert_eq!(stops.len(), STOPS);
        let mut kinds: Vec<_> = stops.iter().map(|stop| stop.kind.label()).collect();
        kinds.sort_unstable();
        kinds.dedup();
        assert!(kinds.len() >= 4, "{kinds:?}");
        for (index, one) in stops.iter().enumerate() {
            assert!(apart(one.at, [0.0, 0.0]) >= NEAREST_LEG);
            assert!(
                stops[..index]
                    .iter()
                    .all(|old| apart(old.at, one.at) >= NEAREST_LEG)
            );
        }
    }

    #[test]
    fn too_few_landmarks_end_the_route_early() {
        let close = stop(StructureKind::Village, 20.0, 0.0);
        let far = stop(StructureKind::Igloo, 300.0, 0.0);
        assert_eq!(chain([0.0, 0.0], vec![close, far], Some), vec![far]);
    }

    #[test]
    fn directions_agree_with_the_camera() {
        assert_eq!(way(bearing([0.0, 0.0], [0.0, -10.0])), "north");
        assert_eq!(way(bearing([0.0, 0.0], [10.0, 0.0])), "east");
        assert_eq!(way(bearing([0.0, 0.0], [-10.0, 10.0])), "south-west");
        assert_eq!(way(bearing([0.0, 0.0], [-1.0, -100.0])), "north");
        assert_eq!(heading(90.0), 90.0);
        assert_eq!(heading(180.0), 0.0);
        assert_eq!(turn_between(350.0, 10.0), 20.0);
        assert_eq!(turn_between(10.0, 350.0), -20.0);
    }

    #[test]
    fn small_drops_are_safe_and_high_ones_are_not() {
        assert_eq!(fall_harm(3.9), 0.0);
        assert!(fall_harm(12.0) < FULL);
        assert!(fall_harm(24.0) > FULL);
        assert_eq!(crash_harm(6.0), 0.0);
    }

    #[test]
    fn only_a_faster_run_replaces_the_best_time() {
        let mut times = BTreeMap::new();
        let mut run = |seconds| record_time(&mut times, "26.3/1".into(), seconds);
        assert_eq!(run(90.0), None);
        assert_eq!(run(120.0), Some(90.0));
        assert_eq!(run(80.0), Some(90.0));
        assert_eq!(run(85.0), Some(80.0));
    }

    #[test]
    fn the_map_holds_the_whole_route() {
        let plan = Plan {
            start: [0.0, 10.0],
            stops: vec![stop(StructureKind::Igloo, 300.0, -40.0)],
        };
        let held = bounds(&plan, &[[-70.0, 20.0], [100.0, 90.0]]);
        assert_eq!(held, [[-70.0, -40.0], [300.0, 90.0]]);
    }

    #[test]
    fn clues_read_well() {
        let text = clue(StructureKind::Igloo, 512.0, 44.0);
        assert_eq!(text, "An igloo, about 500 m north-east");
        assert_eq!(clock(605.9), "10:05");
    }
}
