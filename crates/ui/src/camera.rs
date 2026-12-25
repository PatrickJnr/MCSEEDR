use eframe::egui;
use mcseedr_core::{Cell, TRAIT_SOLID, VoxelFluid};
use mcseedr_renderer::Camera;
use serde::{Deserialize, Serialize};

pub const NEAREST: f64 = 3.0;
pub const FARTHEST: f64 = 12_000.0;
pub const EDGE: f64 = 30_000_000.0;
pub const SPEED_RANGE: std::ops::RangeInclusive<f64> = 2.0..=1000.0;

const EYE_HEIGHT: f64 = 1.62;
const BODY_HEIGHT: f64 = 1.8;
const BODY_RADIUS: f64 = 0.3;
const GRAVITY: f64 = 28.0;
const JUMP: f64 = 8.6;
const LONGEST_FLIGHT: f64 = 14_000.0;
const WORLD_FLOOR: f64 = -64.0;
const WORLD_ROOF: f64 = 320.0;
const OPAQUE: u8 = 15;
const ROOF_BLOCKS: usize = 3;
const LONGEST_INDOORS: f64 = 160.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CameraMode {
    #[default]
    Orbit,
    Map,
    Fly,
    Walk,
}

impl CameraMode {
    pub const ALL: [Self; 4] = [Self::Orbit, Self::Map, Self::Fly, Self::Walk];

    pub fn label(self) -> &'static str {
        match self {
            Self::Orbit => "Orbit",
            Self::Map => "Isometric",
            Self::Fly => "Fly",
            Self::Walk => "Walk",
        }
    }

    pub fn at_eye(self) -> bool {
        matches!(self, Self::Fly | Self::Walk)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub at: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    pub away: f64,
}

fn gap(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

fn turned(from: f64, to: f64) -> f64 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

impl Pose {
    pub fn ahead(&self) -> [f64; 3] {
        let (yaw, pitch) = (self.yaw.to_radians(), self.pitch.to_radians());
        [
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
        ]
    }

    fn along(&self, distance: f64) -> [f64; 3] {
        let ahead = self.ahead();
        std::array::from_fn(|axis| self.at[axis] + ahead[axis] * distance)
    }

    fn mixed(&self, goal: &Self, share: f64) -> Self {
        Self {
            at: std::array::from_fn(|i| self.at[i] + (goal.at[i] - self.at[i]) * share),
            yaw: self.yaw + turned(self.yaw, goal.yaw) * share,
            pitch: self.pitch + (goal.pitch - self.pitch) * share,
            away: self.away * (goal.away / self.away).powf(share),
        }
    }

    fn near(&self, other: &Self) -> bool {
        gap(self.at, other.at) < 0.02
            && turned(self.yaw, other.yaw).abs() < 0.02
            && (self.pitch - other.pitch).abs() < 0.02
            && (self.away / other.away - 1.0).abs() < 0.001
    }
}

#[derive(Clone, Copy, Debug)]
struct Flight {
    from: Pose,
    to: Pose,
    time: f64,
    seconds: f64,
}

impl Flight {
    const ZOOM_SHARE: f64 = 2.0;

    fn curve(&self) -> (f64, f64, f64) {
        let (start, end, far) = (
            self.from.away,
            self.to.away,
            gap(self.from.at, self.to.at).max(1e-6),
        );
        let squared = Self::ZOOM_SHARE;
        let lift = squared * squared * far * far;
        let bend = |sign: f64, width: f64| {
            let slope = (end * end - start * start + sign * lift) / (2.0 * width * squared * far);
            (-slope).asinh()
        };
        let (first, last) = (bend(1.0, start), bend(-1.0, end));
        (first, (last - first) / squared.sqrt(), far)
    }

    fn new(from: Pose, to: Pose) -> Self {
        let mut flight = Self {
            from,
            to,
            time: 0.0,
            seconds: 0.0,
        };
        let length = flight.curve().1;
        flight.seconds = (length * 0.55).clamp(0.45, 2.6);
        flight
    }

    fn pose(&self) -> Pose {
        let part = (self.time / self.seconds).clamp(0.0, 1.0);
        let eased = part * part * (3.0 - 2.0 * part);
        if eased >= 1.0 {
            return self.to;
        }
        let (first, length, far) = self.curve();
        let squared = Self::ZOOM_SHARE;
        let angle = squared.sqrt() * length * eased + first;
        let moved = self.from.away / squared * (first.cosh() * angle.tanh() - first.sinh());
        Pose {
            away: self.from.away * first.cosh() / angle.cosh(),
            at: self.from.mixed(&self.to, (moved / far).clamp(0.0, 1.0)).at,
            ..self.from.mixed(&self.to, eased)
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Keys {
    pub ahead: f64,
    pub right: f64,
    pub up: f64,
    pub turn: f64,
    pub fast: bool,
}

impl Keys {
    pub fn read(ctx: &egui::Context) -> Self {
        use egui::Key;
        ctx.input(|input| {
            let axis = |plus: &[Key], minus: &[Key]| {
                let held =
                    |keys: &[Key]| f64::from(u8::from(keys.iter().any(|k| input.key_down(*k))));
                held(plus) - held(minus)
            };
            let sink = f64::from(u8::from(input.modifiers.ctrl));
            Self {
                ahead: axis(&[Key::W, Key::ArrowUp], &[Key::S, Key::ArrowDown]),
                right: axis(&[Key::D, Key::ArrowRight], &[Key::A, Key::ArrowLeft]),
                up: (axis(&[Key::Space], &[Key::C]) - sink).max(-1.0),
                turn: axis(&[Key::E], &[Key::Q]),
                fast: input.modifiers.shift,
            }
        })
    }

    pub fn idle(&self) -> bool {
        self.ahead == 0.0 && self.right == 0.0 && self.up == 0.0 && self.turn == 0.0
    }
}

pub struct Rig {
    mode: CameraMode,
    now: Pose,
    goal: Pose,
    flight: Option<Flight>,
    pub fov: f64,
    pub speed: f64,
    pub no_clip: bool,
    drift: [f64; 3],
    lag: [f64; 3],
    fall: f64,
    grounded: bool,
    room: f64,
    widening: bool,
    indoors: bool,
}

pub type World<'a> = &'a dyn Fn(i32, i32, i32) -> Option<Cell>;

fn cell(world: World, at: [f64; 3]) -> Option<Cell> {
    let [x, y, z] = at.map(|value| value.floor() as i32);
    world(x, y, z)
}

fn solid(world: World, at: [f64; 3]) -> bool {
    cell(world, at).is_some_and(|cell| cell.has(TRAIT_SOLID))
}

fn rock(world: World, at: [f64; 3]) -> bool {
    cell(world, at).is_some_and(|cell| cell.traits.dampening >= OPAQUE)
}

pub fn buried(world: World, [x, y, z]: [f64; 3]) -> bool {
    let above = (1..48).filter(|up| rock(world, [x, y + f64::from(*up), z]));
    rock(world, [x, y, z]) || above.take(ROOF_BLOCKS).count() == ROOF_BLOCKS
}

fn free_way(world: World, pose: &Pose) -> f64 {
    const STEP: f64 = 0.25;
    let blocked = |away: &f64| {
        let at = pose.along(-away);
        rock(world, at)
            || (0..6).any(|side| {
                let mut near = at;
                near[side / 2] += [-0.2, 0.2][side % 2];
                rock(world, near)
            })
    };
    let count = (pose.away / STEP) as u32;
    let mut steps = (0..count).map(|step| f64::from(step) * STEP);
    let Some(open) = steps.by_ref().take(48).find(|away| !blocked(away)) else {
        return pose.away;
    };
    let wall = steps.find(blocked);
    wall.map_or(pose.away, |wall| (wall - STEP).max(open))
}

fn body_hits(world: World, eye: [f64; 3]) -> bool {
    let feet = eye[1] - EYE_HEIGHT;
    let span = |middle: f64, less: f64, more: f64| {
        (middle - less).floor() as i32..=(middle + more).floor() as i32
    };
    span(feet, 0.0, BODY_HEIGHT).any(|y| {
        span(eye[0], BODY_RADIUS, BODY_RADIUS).any(|x| {
            span(eye[2], BODY_RADIUS, BODY_RADIUS)
                .any(|z| world(x, y, z).is_some_and(|cell| cell.has(TRAIT_SOLID)))
        })
    })
}

fn march(
    at: &mut [f64; 3],
    axis: usize,
    delta: f64,
    step: f64,
    blocked: impl Fn([f64; 3]) -> bool,
) -> bool {
    let steps = (delta.abs() / step).ceil();
    for _ in 0..steps as u32 {
        let mut next = *at;
        next[axis] += delta / steps;
        if blocked(next) {
            return true;
        }
        *at = next;
    }
    false
}

impl Rig {
    pub fn new(fov: f64) -> Self {
        let home = Self::home([0.5, 80.0, 0.5]);
        Self {
            mode: CameraMode::Orbit,
            now: home,
            goal: home,
            flight: None,
            fov,
            speed: 32.0,
            no_clip: false,
            drift: [0.0; 3],
            lag: [0.0; 3],
            fall: 0.0,
            grounded: false,
            room: f64::INFINITY,
            widening: false,
            indoors: false,
        }
    }

    pub fn home(at: [f64; 3]) -> Pose {
        Pose {
            at,
            yaw: 215.0,
            pitch: -34.0,
            away: 150.0,
        }
    }

    pub fn mode(&self) -> CameraMode {
        self.mode
    }

    pub fn now(&self) -> Pose {
        self.now
    }

    pub fn goal(&self) -> Pose {
        self.flight.map_or(self.goal, |flight| flight.to)
    }

    pub fn place(&mut self, mode: CameraMode, pose: Pose) {
        self.mode = mode;
        self.flight = None;
        self.goal = Pose {
            pitch: pose.pitch.clamp(-89.0, 89.0),
            away: pose.away.clamp(NEAREST, FARTHEST),
            ..pose
        };
        self.now = self.goal;
        self.room = f64::INFINITY;
        self.stand_still();
    }

    pub fn flying(&self) -> bool {
        self.flight.is_some()
    }

    pub fn glide(&mut self, mode: CameraMode, pose: Pose) {
        if self.mode != mode {
            self.set_mode(mode, None);
        }
        if gap(self.now.at, pose.at) > LONGEST_FLIGHT {
            self.place(mode, pose);
            self.now.away *= 1.8;
        } else {
            self.goal = pose;
            self.flight = Some(Flight::new(self.now, pose));
        }
    }

    pub fn settle_height(&mut self, y: f64) {
        self.goal.at[1] = y;
        if let Some(flight) = &mut self.flight {
            flight.to.at[1] = y;
        }
    }

    fn stand_still(&mut self) {
        self.drift = [0.0; 3];
        self.lag = [0.0; 3];
        self.fall = 0.0;
        self.grounded = false;
    }

    fn hold(&mut self) {
        if self.flight.take().is_some() {
            self.goal = self.now;
        }
    }

    pub fn set_mode(&mut self, mode: CameraMode, in_view: Option<f64>) {
        if mode == self.mode {
            return;
        }
        self.hold();
        self.stand_still();
        let tall = (self.fov.to_radians() * 0.5).tan();
        if self.mode == CameraMode::Map {
            self.goal.away /= tall;
            self.now.away /= tall;
        } else if self.mode.at_eye() && !mode.at_eye() {
            let away = in_view.unwrap_or(48.0).clamp(NEAREST, FARTHEST);
            self.now.away = away;
            self.now.at = self.now.along(away);
            self.goal = self.now;
        }
        if mode == CameraMode::Map {
            self.goal.away *= tall;
            self.now.away *= tall;
            self.goal.yaw = ((self.goal.yaw - 45.0) / 90.0).round() * 90.0 + 45.0;
            self.goal.pitch = -0.5_f64.sqrt().atan().to_degrees();
        } else if mode.at_eye() && !self.mode.at_eye() {
            let eye = self.now.along(-self.now.away.min(self.room));
            if mode == CameraMode::Walk {
                self.now.pitch = self.now.pitch.max(-20.0);
                self.now.at[1] += EYE_HEIGHT;
                self.lag = std::array::from_fn(|axis| eye[axis] - self.now.at[axis]);
            } else {
                self.now.at = eye;
            }
            self.goal = self.now;
        }
        self.mode = mode;
    }

    fn view_of(&self, pose: &Pose) -> Camera {
        let back = match self.mode {
            CameraMode::Orbit => pose.away.min(self.room),
            CameraMode::Map => 320.0 + pose.away * 4.0,
            CameraMode::Fly | CameraMode::Walk => 0.0,
        };
        let eye = pose.along(-back);
        let target = pose.along(if back == 0.0 { 1.0 } else { 0.0 });
        Camera::look_at(eye, target, self.fov)
    }

    pub fn camera(&self) -> Camera {
        self.view_of(&self.now)
    }

    pub fn goal_camera(&self) -> Camera {
        self.view_of(&self.goal)
    }

    pub fn ortho(&self) -> Option<f64> {
        (self.mode == CameraMode::Map).then_some(self.now.away)
    }

    pub fn goal_ortho(&self) -> Option<f64> {
        (self.mode == CameraMode::Map).then_some(self.goal.away)
    }

    pub fn turn(&mut self, right: f64, down: f64) {
        self.hold();
        let pace = if self.mode.at_eye() {
            0.2 * (self.fov / 70.0)
        } else {
            0.28
        };
        self.goal.yaw -= right * pace;
        let highest = if self.mode == CameraMode::Map {
            -15.0
        } else {
            89.0
        };
        self.goal.pitch = (self.goal.pitch - down * pace).clamp(-89.0, highest);
        if self.mode.at_eye() {
            (self.now.yaw, self.now.pitch) = (self.goal.yaw, self.goal.pitch);
        }
    }

    pub fn shift(&mut self, by: [f64; 3]) {
        self.hold();
        for (at, by) in self.goal.at.iter_mut().zip(by) {
            *at += by;
        }
        if self.mode.at_eye() {
            self.now.at = self.goal.at;
            self.stand_still();
        } else {
            self.goal.at[1] = self.goal.at[1].clamp(WORLD_FLOOR, WORLD_ROOF);
        }
    }

    pub fn zoom(&mut self, scroll: f64, anchor: [f64; 3]) {
        if self.mode.at_eye() {
            self.speed = (self.speed * (scroll * 0.004).exp())
                .clamp(*SPEED_RANGE.start(), *SPEED_RANGE.end());
            return;
        }
        self.hold();
        if scroll > 0.0 {
            let room = self.room.max(NEAREST);
            self.goal.away = self.goal.away.min(room);
            self.now.away = self.now.away.min(room);
        }
        let farthest = if self.indoors {
            LONGEST_INDOORS
        } else {
            FARTHEST
        };
        let away = (self.goal.away * (-scroll * 0.004).exp()).clamp(NEAREST, farthest);
        let share = away / self.goal.away;
        self.goal.away = away;
        for (at, anchor) in self.goal.at.iter_mut().zip(anchor) {
            *at = anchor + (*at - anchor) * share;
        }
        self.goal.at[1] = self.goal.at[1].clamp(WORLD_FLOOR, WORLD_ROOF);
    }

    pub fn settled(&self) -> bool {
        self.flight.is_none()
            && !self.widening
            && self.now.near(&self.goal)
            && self.drift.iter().all(|value| value.abs() < 0.01)
            && (self.mode != CameraMode::Walk || self.grounded)
    }

    pub fn tick(&mut self, keys: &Keys, dt: f64, world: World) {
        if !keys.idle() {
            self.hold();
        }
        if let Some(flight) = &mut self.flight {
            flight.time += dt;
            self.now = flight.pose();
            if flight.time >= flight.seconds {
                self.now = self.goal;
                self.flight = None;
            }
            return;
        }
        match self.mode {
            CameraMode::Orbit | CameraMode::Map => self.tick_around(keys, dt),
            CameraMode::Fly => self.tick_fly(keys, dt, world),
            CameraMode::Walk => self.tick_walk(keys, dt, world),
        }
        for at in [&mut self.goal.at, &mut self.now.at] {
            at[0] = at[0].clamp(-EDGE, EDGE);
            at[2] = at[2].clamp(-EDGE, EDGE);
        }
    }

    pub fn keep_clear(&mut self, indoors: bool, dt: f64, world: World) {
        self.indoors = indoors && self.mode == CameraMode::Orbit;
        let away = self.now.away;
        let orbits = self.mode == CameraMode::Orbit && self.flight.is_none();
        let shut = orbits && (indoors || buried(world, self.now.along(-away)));
        let free = if shut {
            free_way(world, &self.now)
        } else {
            away
        };
        let room = self.room.min(away);
        let next = if free < room {
            free
        } else {
            room + (free - room) * (1.0 - (-dt * 6.0).exp())
        };
        self.widening = next < free - 0.05;
        self.room = if next < away - 0.05 {
            next
        } else {
            f64::INFINITY
        };
    }

    pub fn look_far(&mut self, world: World) {
        let mut pose = self.goal;
        let far = |turn: i32| {
            let yaw = pose.yaw + f64::from(turn) * 30.0;
            (yaw, free_way(world, &Pose { yaw, ..pose }))
        };
        let wide = [0, 1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6].map(far);
        let widest = wide.iter().map(|(_, free)| *free).fold(0.0, f64::max);
        if let Some((yaw, _)) = wide.iter().find(|(_, free)| *free >= widest * 0.8) {
            pose.yaw = *yaw;
            self.place(self.mode, pose);
        }
    }

    fn wish(&self, keys: &Keys) -> [f64; 3] {
        let yaw = self.goal.yaw.to_radians();
        let (ahead, right) = ([yaw.sin(), yaw.cos()], [-yaw.cos(), yaw.sin()]);
        let flat = [0, 1].map(|i| ahead[i] * keys.ahead + right[i] * keys.right);
        let length = flat[0].hypot(flat[1]).max(1.0);
        [flat[0] / length, keys.up, flat[1] / length]
    }

    fn tick_around(&mut self, keys: &Keys, dt: f64) {
        let pace = self.goal.away * if keys.fast { 3.0 } else { 1.1 } * dt;
        let wish = self.wish(keys);
        for (at, wish) in self.goal.at.iter_mut().zip(wish) {
            *at += wish * pace;
        }
        self.goal.at[1] = self.goal.at[1].clamp(WORLD_FLOOR, WORLD_ROOF);
        self.goal.yaw -= keys.turn * 80.0 * dt;
        self.now = self.now.mixed(&self.goal, 1.0 - (-dt * 15.0).exp());
        if self.now.near(&self.goal) {
            self.now = self.goal;
        }
    }

    fn tick_fly(&mut self, keys: &Keys, dt: f64, world: World) {
        let speed = self.speed * if keys.fast { 4.0 } else { 1.0 };
        let wish = self.wish(keys);
        let share = 1.0 - (-dt * 9.0).exp();
        for (axis, wish) in wish.into_iter().enumerate() {
            self.drift[axis] += (wish * speed - self.drift[axis]) * share;
            let delta = self.drift[axis] * dt;
            let free = self.no_clip || solid(world, self.goal.at);
            if march(&mut self.goal.at, axis, delta, 0.25, |at| {
                !free && solid(world, at)
            }) {
                self.drift[axis] = 0.0;
            }
        }
        self.now = self.goal;
    }

    fn tick_walk(&mut self, keys: &Keys, dt: f64, world: World) {
        let inside = |drop: f64| {
            let [x, y, z] = self.goal.at;
            cell(world, [x, y - drop, z])
        };
        let (Some(feet), chest) = (inside(EYE_HEIGHT - 0.1), inside(0.4)) else {
            return;
        };
        let wet = |cell: Cell| cell.fluid != VoxelFluid::None;
        let swims = chest.is_some_and(wet);
        if body_hits(world, self.goal.at) {
            self.goal.at[1] += 1.0;
            self.lag[1] -= 1.0;
        }
        let speed = match (wet(feet), keys.fast) {
            (true, _) => 2.6,
            (false, true) => 5.6,
            (false, false) => 4.317,
        };
        let wish = self.wish(keys);
        for axis in [0, 2] {
            self.stride(axis, wish[axis] * speed * dt, world);
        }
        if swims {
            let wanted = keys.up * 3.4 - 0.4;
            self.fall += (wanted - self.fall) * (1.0 - (-dt * 6.0).exp());
        } else if keys.up > 0.0 && self.grounded {
            self.fall = JUMP;
        } else {
            self.fall = (self.fall - GRAVITY * dt).max(-70.0);
        }
        let sinks = self.fall <= 0.0;
        let stopped = march(&mut self.goal.at, 1, self.fall * dt, 0.05, |at| {
            body_hits(world, at)
        });
        self.grounded = stopped && sinks;
        if stopped {
            self.fall = 0.0;
        }
        self.now = self.goal;
        for (axis, lag) in self.lag.iter_mut().enumerate() {
            *lag *= (-dt * 9.0).exp();
            self.now.at[axis] += *lag;
        }
    }

    fn stride(&mut self, axis: usize, delta: f64, world: World) {
        let start = self.goal.at;
        let blocked = |at| body_hits(world, at);
        if !march(&mut self.goal.at, axis, delta, 0.1, blocked) || !self.grounded {
            return;
        }
        let left = delta - (self.goal.at[axis] - start[axis]);
        for lift in [0.51, 1.01] {
            let mut raised = self.goal.at;
            raised[1] += lift;
            if blocked(raised) {
                return;
            }
            if !march(&mut raised, axis, left, 0.1, blocked) {
                self.goal.at = raised;
                self.lag[1] -= lift;
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcseedr_core::BlockTraits;

    const AIR: Cell = Cell::AIR;
    const STONE: Cell = Cell {
        traits: BlockTraits::cube(true),
        air: false,
        ..AIR
    };
    const WATER: Cell = Cell {
        fluid: VoxelFluid::Water,
        air: false,
        ..AIR
    };

    fn floor(_: i32, y: i32, _: i32) -> Option<Cell> {
        Some(if y < 64 { STONE } else { AIR })
    }

    fn walker(at: [f64; 3], yaw: f64) -> Rig {
        let mut rig = Rig::new(70.0);
        let pose = Pose {
            at,
            yaw,
            pitch: 0.0,
            away: 10.0,
        };
        rig.place(CameraMode::Walk, pose);
        rig
    }

    fn run(rig: &mut Rig, keys: Keys, seconds: f64, world: World) {
        for _ in 0..(seconds * 60.0) as usize {
            rig.tick(&keys, 1.0 / 60.0, world);
        }
    }

    const AHEAD: Keys = Keys {
        ahead: 1.0,
        right: 0.0,
        up: 0.0,
        turn: 0.0,
        fast: false,
    };

    #[test]
    fn walking_lands_steps_up_and_stops_at_walls() {
        let world = |x: i32, y: i32, z: i32| match (z, y) {
            (10.., 64..=66) if x < 50 => Some(STONE),
            (5..=9, 64) => Some(STONE),
            _ => floor(x, y, z),
        };
        let mut rig = walker([0.5, 70.0, 0.5], 0.0);
        run(&mut rig, Keys::default(), 2.0, &world);
        assert!((rig.now().at[1] - 64.0 - EYE_HEIGHT).abs() < 0.12);
        run(&mut rig, AHEAD, 3.0, &world);
        let at = rig.now().at;
        assert!((at[1] - 65.0 - EYE_HEIGHT).abs() < 0.12, "{at:?}");
        assert!(at[2] < 10.0 && at[2] > 9.0, "{at:?}");
    }

    #[test]
    fn walking_waits_for_the_ground_and_swims_in_water() {
        let mut rig = walker([0.5, 90.0, 0.5], 0.0);
        run(&mut rig, Keys::default(), 1.0, &|_, _, _| None);
        assert_eq!(rig.now().at[1], 90.0);
        let sea = |_: i32, y: i32, _: i32| Some(if y < 63 { WATER } else { AIR });
        run(&mut rig, Keys::default(), 4.0, &sea);
        let deep = rig.now().at[1];
        assert!(deep < 64.0, "{deep}");
        run(&mut rig, Keys { up: 1.0, ..AHEAD }, 5.0, &sea);
        assert!(rig.now().at[1] > deep + 1.0);
    }

    #[test]
    fn flying_stops_at_blocks_unless_no_clip_is_on() {
        let world = |x: i32, y: i32, z: i32| {
            if z == 20 {
                Some(STONE)
            } else {
                floor(x, y + 9, z)
            }
        };
        for no_clip in [false, true] {
            let mut rig = walker([0.5, 80.0, 0.5], 0.0);
            rig.set_mode(CameraMode::Fly, None);
            rig.no_clip = no_clip;
            run(&mut rig, AHEAD, 2.0, &world);
            assert_eq!(rig.now().at[2] > 21.0, no_clip);
        }
    }

    #[test]
    fn the_orbit_eye_stops_at_walls_and_comes_back_outside() {
        let cave = |x: i32, y: i32, z: i32| {
            let open = y >= 64 || (0..8).contains(&(y - 20)) && x.abs().max(z.abs()) <= 9;
            Some(if open { AIR } else { STONE })
        };
        let pose = |y: f64, away: f64| Pose {
            at: [0.5, y, 0.5],
            yaw: 0.0,
            pitch: 0.0,
            away,
        };
        let mut rig = Rig::new(70.0);
        rig.place(CameraMode::Orbit, pose(22.5, 60.0));
        rig.keep_clear(false, 0.01, &cave);
        let eye = rig.camera().eye;
        assert!((-8.8..-8.0).contains(&eye[2]), "{eye:?}");
        rig.zoom(100.0, rig.now().at);
        assert!(rig.goal().away < 9.0);
        rig.place(CameraMode::Orbit, pose(70.0, 60.0));
        rig.keep_clear(false, 0.01, &cave);
        assert!((rig.camera().eye[2] + 59.5).abs() < 1e-6);
        assert!(buried(&cave, [0.5, 22.0, 0.5]) && !buried(&cave, [0.5, 66.0, 0.5]));
    }

    #[test]
    fn zooming_with_a_wall_right_behind_the_eye_stays_in_place() {
        let shaft = |x: i32, y: i32, z: i32| {
            let open = x == 0 && z == 0 && y > 0;
            Some(if open { AIR } else { STONE })
        };
        let at = [0.5, 22.5, 0.3];
        let mut rig = Rig::new(70.0);
        let pose = Pose {
            at,
            yaw: 0.0,
            pitch: 0.0,
            away: 60.0,
        };
        rig.place(CameraMode::Orbit, pose);
        for scroll in [100.0, -40.0, 100.0, 100.0] {
            rig.keep_clear(true, 0.02, &shaft);
            rig.zoom(scroll, [0.5, 22.5, 1.0]);
            rig.tick(&Keys::default(), 0.02, &shaft);
        }
        assert!(gap(rig.goal().at, at) < 2.0, "{:?}", rig.goal());
        assert!(gap(rig.now().at, at) < 2.0, "{:?}", rig.now());
    }

    #[test]
    fn no_mix_of_moves_loses_the_camera() {
        let cave = |x: i32, y: i32, z: i32| {
            let hash = (x >> 1).wrapping_mul(73_856_093)
                ^ (y >> 1).wrapping_mul(19_349_663)
                ^ (z >> 1).wrapping_mul(83_492_791);
            let open = hash.rem_euclid(5) < 3 && (1..127).contains(&y);
            Some(if open { AIR } else { STONE })
        };
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut draw = |low: f64, high: f64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            low + (high - low) * (state >> 11) as f64 / (1_u64 << 53) as f64
        };
        let mut rig = Rig::new(70.0);
        rig.place(CameraMode::Orbit, Rig::home([0.5, 60.0, 0.5]));
        for step in 0..60_000 {
            let mode = CameraMode::ALL[draw(0.0, 4.0) as usize];
            let near = rig.goal().at;
            let spot = [0, 1, 2].map(|axis| near[axis] + draw(-20.0, 20.0));
            match draw(0.0, 40.0) as u32 {
                0..=9 => rig.zoom(draw(-300.0, 300.0), spot),
                10..=13 => rig.shift([0, 1, 2].map(|_| draw(-9.0, 9.0))),
                14..=17 => rig.turn(draw(-200.0, 200.0), draw(-200.0, 200.0)),
                18 => rig.set_mode(mode, Some(draw(0.0, 90.0))),
                19 => rig.place(mode, Rig::home(spot)),
                20 => rig.glide(mode, Rig::home(spot)),
                21 => rig.settle_height(draw(0.0, 120.0)),
                22 => rig.look_far(&cave),
                _ => {}
            }
            let keys = Keys {
                ahead: draw(-1.4, 1.4).round(),
                up: draw(-1.4, 1.4).round(),
                fast: draw(0.0, 9.0) < 1.0,
                ..Keys::default()
            };
            rig.tick(&keys, draw(0.0005, 0.1), &cave);
            rig.keep_clear(draw(0.0, 2.0) < 1.0, 0.016, &cave);
            for pose in [rig.now(), rig.goal()] {
                let sound = pose.at.iter().all(|value| value.abs() <= EDGE)
                    && pose.away > 0.0
                    && pose.away <= FARTHEST * 2.0
                    && pose.yaw.is_finite()
                    && pose.pitch.abs() <= 90.0;
                assert!(sound, "step {step}: {pose:?}");
            }
            let camera = rig.camera();
            let sees = camera.eye.iter().chain(&camera.target);
            assert!(sees.into_iter().all(|value| value.is_finite()), "{step}");
        }
    }

    #[test]
    fn a_blocked_view_turns_to_the_open_side() {
        let hall = |x: i32, y: i32, z: i32| {
            let open = (20..28).contains(&y) && (-40..3).contains(&x) && z.abs() < 3;
            Some(if open { AIR } else { STONE })
        };
        let mut rig = Rig::new(70.0);
        let pose = Pose {
            at: [0.5, 24.5, 0.5],
            yaw: 0.0,
            pitch: 0.0,
            away: 30.0,
        };
        rig.place(CameraMode::Orbit, pose);
        rig.look_far(&hall);
        rig.keep_clear(true, 0.01, &hall);
        let eye = rig.camera().eye;
        assert!(eye[0] < -20.0, "{eye:?}");
    }

    #[test]
    fn changing_the_mode_keeps_the_view() {
        let mut rig = Rig::new(70.0);
        let eye = rig.camera().eye;
        rig.set_mode(CameraMode::Fly, None);
        assert!(gap(eye, rig.camera().eye) < 1e-6);
        rig.set_mode(CameraMode::Orbit, Some(150.0));
        assert!(gap(eye, rig.camera().eye) < 1e-6);
        assert!(gap(rig.now().at, [0.5, 80.0, 0.5]) < 1e-6);
        rig.set_mode(CameraMode::Map, None);
        rig.set_mode(CameraMode::Orbit, None);
        assert!((rig.goal().away - 150.0).abs() < 1e-6);
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut rig = Rig::new(70.0);
        let anchor = [40.0, 70.0, -25.0];
        let side = |rig: &Rig| {
            let camera = rig.goal_camera();
            let to: [f64; 3] = std::array::from_fn(|i| anchor[i] - camera.eye[i]);
            let length = gap(anchor, camera.eye);
            to.map(|value| value / length)
        };
        let before = side(&rig);
        rig.zoom(300.0, anchor);
        assert!(rig.goal().away < 100.0);
        assert!(gap(before, side(&rig)) < 1e-9);
    }

    #[test]
    fn a_glide_rises_over_long_ways_and_ends_at_its_goal() {
        let mut rig = Rig::new(70.0);
        let goal = Pose {
            at: [3000.5, 90.0, -900.5],
            yaw: 100.0,
            pitch: -20.0,
            away: 60.0,
        };
        rig.glide(CameraMode::Orbit, goal);
        let mut highest = 0.0_f64;
        for _ in 0..400 {
            rig.tick(&Keys::default(), 1.0 / 60.0, &floor);
            highest = highest.max(rig.now().away);
        }
        assert!(highest > 400.0, "{highest}");
        assert_eq!(rig.now(), goal);
        assert!(rig.settled());
    }
}
