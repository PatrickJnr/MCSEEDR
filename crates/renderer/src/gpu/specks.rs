use super::chunks::RenderChunk;
use super::frame::{Frame, FrameGlobals};
use crate::light::FACE_STEPS;
use crate::sky::JarRandom;
use crate::voxel::SpraySpot;
use mcseedr_core::voxel::position_seed;
use mcseedr_core::{Speck, Spray};
use std::cmp::Reverse;
use std::f32::consts::{FRAC_PI_3, FRAC_PI_6};

pub(super) type Quad = [[f32; 4]; 3];
type Point = [f32; 3];

const PICKS: f32 = 0.1;
const REACH: f32 = 64.0;
const SMOKE_REACH: f32 = 240.0;
const MARGIN: f64 = 12.0;
const USUAL_VIEW: f64 = 0.7;
const SPLASHES: f32 = 100.0 / (RAIN_SIDE * RAIN_SIDE) as f32;
const TURN: f32 = 20.0;
const HOP_LIFE: f32 = 12.0;
const RAIN_SIDE: i32 = 21;
const WANDER: f32 = 0.000_115_5;
const LEAF_LIFE: f32 = 300.0;
const SMOKE_LIFE: f32 = 40.0;
const MIST_LIFE: f32 = 50.0;
const LEAF_CHANCES: [f32; 7] = [0.01, 0.1, 0.02, 0.01, 0.01, 0.01, 0.01];
const AZALEA: [u8; 3] = [112, 146, 45];
const GLOWING: f32 = 2.0;
const WHITE: Point = [1.0; 3];
const SPORE: Point = [0.32, 0.5, 0.22];
const WICKS: [&[Point]; 4] = [
    &[[8.0, 8.0, 8.0]],
    &[[6.0, 7.0, 8.0], [10.0, 8.0, 7.0]],
    &[[8.0, 5.0, 10.0], [6.0, 7.0, 8.0], [9.0, 8.0, 7.0]],
    &[
        [7.0, 5.0, 9.0],
        [10.0, 7.0, 9.0],
        [6.0, 7.0, 6.0],
        [9.0, 8.0, 6.0],
    ],
];

#[derive(Clone, Copy, PartialEq)]
enum Drip {
    Water,
    Lava,
    Tear,
}

#[derive(Clone, Copy)]
enum Cel {
    ByAge(f32),
    Any(f32),
}

struct Look {
    set: usize,
    cel: Cel,
    at: Point,
    size: f32,
    roll: f32,
    color: Point,
    alpha: f32,
    lit: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            set: 0,
            cel: Cel::ByAge(0.0),
            at: [0.0; 3],
            size: 0.0,
            roll: 0.0,
            color: WHITE,
            alpha: 1.0,
            lit: 0.0,
        }
    }
}

struct Source<'a> {
    spots: &'a [SpraySpot],
    locate: &'a dyn Fn(&SpraySpot) -> (Point, f32),
    spot: SpraySpot,
    at: Point,
    fade: f32,
    seed: i64,
    clock: f64,
    tiles: &'a [Vec<u16>],
    out: &'a mut Vec<Quad>,
}

fn shuffled(seed: i64, stream: u64, index: i64) -> JarRandom {
    let step = (index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut mixed = (seed as u64 ^ stream << 56).wrapping_add(step);
    mixed = (mixed ^ mixed >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    mixed = (mixed ^ mixed >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    JarRandom::new((mixed ^ mixed >> 31) as i64)
}

fn anywhere(dice: &mut JarRandom) -> Point {
    [(); 3].map(|()| dice.next_float())
}

fn half_width(dice: &mut JarRandom) -> f32 {
    0.1 * (dice.next_float() * 0.5 + 0.5) * 2.0
}

fn life(dice: &mut JarRandom, ticks: f32) -> f32 {
    (ticks / (dice.next_float() * 0.8 + 0.2)).floor()
}

fn toss(dice: &mut JarRandom, toward: Point) -> Point {
    let way = toward.map(|part| part + (dice.next_float() * 2.0 - 1.0) * 0.4);
    let speed = (dice.next_float() + dice.next_float() + 1.0) * 0.15 * 0.4;
    let length = way.iter().map(|part| part * part).sum::<f32>().sqrt();
    let [x, y, z] = way.map(|part| part / length.max(1e-4) * speed);
    [x, y + 0.1, z]
}

fn travel(drag: f32, ticks: f32) -> [f32; 2] {
    if drag == 1.0 {
        return [ticks, ticks * (ticks + 1.0) / 2.0];
    }
    let [drag, ticks] = [drag, ticks].map(f64::from);
    let carried = (1.0 - drag.powf(ticks)) / (1.0 - drag);
    [carried, (ticks - drag * carried) / (1.0 - drag)].map(|sum| sum as f32)
}

fn glide(speed: f32, drag: f32, pull: f32, ticks: f32) -> f32 {
    let [carried, sunk] = travel(drag, ticks);
    speed * carried + pull * sunk
}

fn fly(from: Point, speed: Point, drag: f32, pull: f32, ticks: f32) -> Point {
    let [carried, sunk] = travel(drag, ticks);
    let [x, y, z] = std::array::from_fn(|axis| from[axis] + speed[axis] * carried);
    [x, y + pull * sunk, z]
}

fn swirl(period: f32, part: f32) -> [f32; 2] {
    let (sin, cos) = (period * part).sin_cos();
    [
        (2.0 * sin / period - part * cos - part) / (period * period),
        (2.0 * (1.0 - cos) / period - part * sin) / (period * period),
    ]
}

fn swell(part: f32, fall: f32, rise: f32) -> f32 {
    if part >= 1.0 - fall {
        (1.0 - part) / fall
    } else {
        (part / rise).min(1.0)
    }
}

fn unit(color: [u8; 3]) -> Point {
    color.map(|channel| f32::from(channel) / 255.0)
}

impl Source<'_> {
    fn each(
        &mut self,
        stream: u64,
        rate: f32,
        span: f32,
        born: impl Fn(&mut Self, &mut JarRandom, f32),
    ) {
        let spots = self.spots;
        let window = 1.0 / (f64::from(rate) * spots.len() as f64);
        let [first, last] =
            [self.clock - f64::from(span), self.clock].map(|time| (time / window).floor() as i64);
        for index in first..=last {
            let mut dice = shuffled(self.seed, stream, index);
            let age = (self.clock - (index as f64 + dice.next_double()) * window) as f32;
            if (0.0..span).contains(&age) {
                let pick = (dice.next_float() * spots.len() as f32) as usize;
                self.spot = spots[pick.min(spots.len() - 1)];
                (self.at, self.fade) = (self.locate)(&self.spot);
                if self.fade > 0.0 {
                    born(self, &mut dice, age);
                }
            }
        }
    }

    fn put(&mut self, look: Look) {
        let Some(tiles) = self.tiles.get(look.set).filter(|tiles| !tiles.is_empty()) else {
            return;
        };
        let last = tiles.len() - 1;
        let index = match look.cel {
            Cel::ByAge(part) => part * last as f32,
            Cel::Any(share) => share * tiles.len() as f32,
        };
        let [x, y, z] = look.at;
        let far = [x - 0.5, y - 0.5, z - 0.5].map(|part| part * part);
        let glow = self.spot.light[1] - far.iter().sum::<f32>().sqrt() / 15.0;
        let [r, g, b] = look.color;
        self.out.push([
            [self.at[0] + x, self.at[1] + y, self.at[2] + z, look.size],
            [
                look.roll,
                self.spot.light[0],
                glow.max(look.lit),
                f32::from(tiles[(index as usize).min(last)]),
            ],
            [r, g, b, look.alpha * self.fade],
        ]);
    }

    fn flame(&mut self, dice: &mut JarRandom, age: f32, from: Point, scale: f32) {
        let speed = toss(dice, [0.0; 3]).map(|part| part * 0.01);
        let size = half_width(dice) * scale;
        let start = from.map(|part| part + (dice.next_float() - dice.next_float()) * 0.05);
        let part = age / (life(dice, 8.0) + 4.0);
        if part < 1.0 {
            self.put(Look {
                set: Speck::Flame as usize,
                cel: Cel::ByAge(part),
                at: fly(start, speed, 0.96, 0.0, age),
                size: size * (1.0 - part * part * 0.5),
                lit: GLOWING,
                ..Look::default()
            });
        }
    }

    fn smoke(
        &mut self,
        dice: &mut JarRandom,
        age: f32,
        from: Point,
        push: Point,
        scale: f32,
        dust: Option<Point>,
    ) {
        let own = toss(dice, [0.0; 3]);
        let speed = std::array::from_fn(|axis| own[axis] * 0.1 + push[axis]);
        let size = half_width(dice) * 0.75 * scale;
        let shade = dice.next_float() * 0.3;
        let whole = (8.0 / (dice.next_float() * 0.8 + 0.2) * scale).floor();
        let pull = if dust.is_some() { 0.0 } else { 0.004 };
        let part = age / whole;
        if part < 1.0 {
            self.put(Look {
                set: Speck::Smoke as usize,
                cel: Cel::ByAge(part),
                at: fly(from, speed, 0.96, pull, age),
                size: size * (part * 32.0).min(1.0),
                color: dust.unwrap_or([shade; 3]),
                ..Look::default()
            });
        }
    }

    fn campfire(&mut self, dice: &mut JarRandom, age: f32, signal: bool) {
        let [x, y, z] = anywhere(dice);
        let foot = y + dice.next_float();
        let side = |part: f32| 0.5 + (part * 2.0 - 1.0) / 3.0;
        let rise = 0.07 + dice.next_float() / 500.0;
        let size = half_width(dice) * 3.0;
        let cel = Cel::Any(dice.next_float());
        let whole = (dice.next_float() * 50.0).floor() + if signal { 280.0 } else { 80.0 };
        let [east, south] = [(); 2].map(|()| (dice.next_float() * 2.0 - 1.0) * WANDER);
        let bend = age.powf(1.5);
        let alpha = if signal { 0.95 } else { 0.9 } - 0.015 * (age - whole + 60.0).max(0.0);
        if age < whole && alpha > 0.0 {
            self.put(Look {
                set: Speck::Campfire as usize,
                cel,
                at: [
                    side(x) + east * bend,
                    foot + glide(rise, 1.0, -3.0e-6, age),
                    side(z) + south * bend,
                ],
                size,
                alpha,
                ..Look::default()
            });
        }
    }

    fn pop(&mut self, dice: &mut JarRandom, age: f32, from: Point) {
        const DRAG: f32 = 0.999;
        const PULL: f32 = -0.03;
        let [x, _, z] = toss(dice, [0.0; 3]).map(|part| part * 0.8);
        let speed = [x, dice.next_float() * 0.4 + 0.05, z];
        let size = half_width(dice) * (dice.next_float() * 2.0 + 0.2);
        let whole = life(dice, 16.0);
        let part = age / whole;
        if part < 1.0 {
            self.put(Look {
                set: Speck::Lava as usize,
                cel: Cel::ByAge(part),
                at: fly(from, speed, DRAG, PULL, age),
                size: size * (1.0 - part * part),
                lit: GLOWING,
                ..Look::default()
            });
        }
        let puffs = dice.next_double().to_bits() as i64;
        for tick in (age - SMOKE_LIFE).max(1.0) as i32..=age.min(whole) as i32 {
            let mut dice = shuffled(puffs, 2, tick.into());
            let tick = tick as f32;
            if dice.next_float() > tick / whole {
                let [carried, _] = travel(DRAG, tick);
                let kept = 1.0 - carried * (1.0 - DRAG);
                let [x, y, z] = speed.map(|part| part * kept);
                let push = [x, y + PULL * DRAG * carried, z];
                let place = fly(from, speed, DRAG, PULL, tick);
                self.smoke(&mut dice, age - tick, place, push, 1.0, None);
            }
        }
    }

    fn leaf(&mut self, dice: &mut JarRandom, age: f32) {
        let SpraySpot {
            way, drop, tint, ..
        } = self.spot;
        let cherry = way == 1;
        let [x, z] = [(); 2].map(|()| dice.next_float());
        let size = if dice.next_float() < 0.5 { 0.05 } else { 0.075 };
        let angle = dice.next_float() * FRAC_PI_3;
        let period = (1000.0 + dice.next_float() * 3000.0).to_radians();
        let [turn, spin] = [(); 2].map(|()| if dice.next_float() < 0.5 { -1.0 } else { 1.0 });
        let cel = Cel::Any(dice.next_float());
        let (start, pull, scale) = if cherry {
            (0.0, 0.25 * 0.003, 1.0)
        } else {
            (0.021, 0.07 * 0.003, 2.0)
        };
        let fallen = glide(start, 1.0, pull, age);
        if age >= LEAF_LIFE || fallen + 0.05 >= f32::from(drop) {
            return;
        }
        let [east, south] = if cherry {
            let drift = (age + 1.0).powf(3.25) * 2.0 * 0.0025 / (LEAF_LIFE.powf(1.25) * 7.3125);
            [angle.cos() * drift, angle.sin() * drift]
        } else {
            swirl(period, (age + 1.0) / LEAF_LIFE).map(|part| part * 2250.0)
        };
        let color = match way {
            0 => unit(tint),
            6 => unit(AZALEA),
            _ => WHITE,
        };
        self.put(Look {
            set: Speck::Leaves as usize + if way == 6 { 0 } else { way.into() },
            cel,
            at: [x + east, -0.05 - fallen, z + south],
            size: size * scale,
            roll: FRAC_PI_6 * (turn * age / 20.0 + spin * age * (age + 1.0) / 4800.0),
            color,
            ..Look::default()
        });
    }

    fn end_rod(&mut self, dice: &mut JarRandom, age: f32, way: u8) {
        const FADED: Point = [242.0 / 255.0, 222.0 / 255.0, 201.0 / 255.0];
        let shift = anywhere(dice);
        let out = 0.4 - (dice.next_float() + dice.next_float()) * 0.4;
        let ahead = FACE_STEPS[usize::from(way)];
        let from = std::array::from_fn(|axis| 0.55 - shift[axis] * 0.1 + ahead[axis] as f32 * out);
        let size = half_width(dice) * 0.75;
        let whole = 60.0 + (dice.next_float() * 12.0).floor();
        let [a, b] = dice.next_gaussian_pair();
        let [c, _] = dice.next_gaussian_pair();
        let speed = [a, b, c].map(|part| part as f32 * 0.005);
        let late = (age - whole / 2.0).max(0.0);
        if age < whole {
            let kept = 0.8f32.powf(late);
            let color = FADED.map(|part| part + (1.0 - part) * kept);
            self.put(Look {
                set: Speck::EndRod as usize,
                cel: Cel::ByAge(age / whole),
                at: fly(from, speed, 0.91, -0.0005, age),
                size,
                color,
                alpha: 1.0 - late / whole,
                lit: GLOWING,
                ..Look::default()
            });
        }
    }

    fn portal(&mut self, dice: &mut JarRandom, age: f32) {
        let [x, z] = [(); 2].map(|()| if dice.next_float() < 0.5 { -1.0 } else { 1.0 });
        let from = [0.5 + 0.25 * x, dice.next_float(), 0.5 + 0.25 * z];
        let [east, up, south] = anywhere(dice);
        let speed = [east * x, (up - 0.5) * 0.125, south * z];
        let size = 0.1 * (dice.next_float() * 0.2 + 0.5);
        let shade = dice.next_float() * 0.6 + 0.4;
        let cel = Cel::Any(dice.next_float());
        let part = age / (40.0 + (dice.next_float() * 10.0).floor());
        if part < 1.0 {
            let left = 1.0 + part - 2.0 * part * part;
            let mut at: Point = std::array::from_fn(|axis| from[axis] + speed[axis] * left);
            at[1] += 1.0 - part;
            self.put(Look {
                set: Speck::Portal as usize,
                cel,
                at,
                size: size * (1.0 - (1.0 - part) * (1.0 - part)),
                color: [shade * 0.9, shade * 0.3, shade],
                lit: part.powi(4) * GLOWING,
                ..Look::default()
            });
        }
    }

    fn firefly(&mut self, dice: &mut JarRandom, age: f32) {
        let [x, y, z] = anywhere(dice);
        let size = half_width(dice) * 0.75 * 1.5;
        let part = age / (200.0 + (dice.next_float() * 101.0).floor());
        if part >= 1.0 {
            return;
        }
        let mut at = [x * 10.0 - 5.0, y * 5.0, z * 10.0 - 5.0];
        let hops = (0..).map(|hop| age - hop as f32 * TURN);
        for ticks in hops.take_while(|ticks| *ticks > 0.0) {
            let speed = anywhere(dice).map(|part| part * 0.1 - 0.05);
            at = fly(at, speed, 0.96, 0.0, ticks.min(TURN));
        }
        self.put(Look {
            set: Speck::Firefly as usize,
            cel: Cel::ByAge(part),
            at,
            size,
            alpha: swell(part, 0.3, 0.5),
            lit: swell(part, 0.1, 0.3) * GLOWING,
            ..Look::default()
        });
    }

    fn spore(&mut self, dice: &mut JarRandom, age: f32) {
        let [x, y, z] = anywhere(dice);
        let speed = toss(dice, [0.0, -0.8, 0.0]);
        let size = half_width(dice) * (dice.next_float() * 0.6 + 0.6);
        self.put(Look {
            set: Speck::Falling as usize,
            cel: Cel::ByAge(0.0),
            at: fly([x * 10.5, y * 5.0, z * 10.5], speed, 1.0, -0.0004, age),
            size,
            color: SPORE,
            lit: self.spot.light[1],
            ..Look::default()
        });
    }

    fn fall(&mut self, dice: &mut JarRandom, age: f32, from: Point) {
        let depth = from[1] + f32::from(self.spot.drop);
        let size = half_width(dice);
        let whole = (64.0 / (0.1 + dice.next_float() * 0.8)).floor();
        let fallen = -glide(0.0, 0.98, -0.005, age);
        if age < whole && fallen < depth {
            self.put(Look {
                set: Speck::Falling as usize,
                cel: Cel::ByAge(0.0),
                at: [from[0], from[1] - fallen, from[2]],
                size,
                color: SPORE,
                ..Look::default()
            });
        }
    }

    fn drip(&mut self, dice: &mut JarRandom, age: f32, from: Point, drip: Drip) {
        let depth = from[1] + f32::from(self.spot.drop);
        let (hang, pull, slack, color) = match drip {
            Drip::Water => (40.0, 0.06, 0.02, [0.2, 0.3, 1.0]),
            Drip::Lava => (40.0, 0.06, 0.02, [1.0, 0.285_714_3, 0.083_333_34]),
            Drip::Tear => (100.0, 0.01, 0.01, [0.511_718_75, 0.031_25, 0.890_625]),
        };
        let size = half_width(dice);
        let sag = age.min(hang) * pull * slack;
        let falling = age - hang;
        let fallen = |ticks: f32| -glide(0.0, 0.98, -pull, ticks.max(0.0));
        let mut ticks = (0..200).map(|tick| tick as f32);
        let landed = ticks.find(|tick| sag + fallen(*tick) >= depth);
        let late = falling - landed.unwrap_or(f32::INFINITY);
        let mut look = Look {
            set: Speck::Hanging as usize,
            cel: Cel::ByAge(0.0),
            at: [from[0], from[1] - sag - fallen(falling), from[2]],
            size,
            color,
            lit: if drip == Drip::Water { 0.0 } else { GLOWING },
            ..Look::default()
        };
        if late >= 0.0 {
            let floor = [from[0], from[1] - depth + 0.01, from[2]];
            if drip == Drip::Water {
                self.splash(dice, late, floor);
                return;
            }
            let rest = if drip == Drip::Lava { 16.0 } else { 28.0 };
            if late >= life(dice, rest) {
                return;
            }
            look.set = Speck::Landed as usize;
            look.at = floor;
        } else if falling >= 0.0 {
            look.set = Speck::Falling as usize;
        } else if drip == Drip::Lava {
            look.color = [1.0, 16.0 / (age + 16.0), 4.0 / (age + 8.0)];
        }
        self.put(look);
    }

    fn splash(&mut self, dice: &mut JarRandom, age: f32, from: Point) {
        let [x, _, z] = toss(dice, [0.0; 3]).map(|part| part * 0.3);
        let speed = [x, dice.next_float() * 0.2 + 0.1, z];
        let size = half_width(dice);
        let cel = Cel::Any(dice.next_float());
        let at = fly(from, speed, 0.98, -0.06, age);
        if age < life(dice, 8.0) && at[1] >= from[1] {
            self.put(Look {
                set: Speck::Rain as usize,
                cel,
                at,
                size,
                ..Look::default()
            });
        }
    }

    fn mist(&mut self, dice: &mut JarRandom, age: f32, might: f32) {
        let [x, y, z] = anywhere(dice);
        let [east, up, south] = anywhere(dice);
        let reach = 0.05 + 0.1 * might;
        let speed = [
            (east - 0.5) * reach,
            0.01 + up * reach / 2.0,
            (south - 0.5) * reach,
        ];
        let part = age / MIST_LIFE;
        self.put(Look {
            set: Speck::Smoke as usize,
            cel: Cel::ByAge(part * 0.5),
            at: fly([x, y * 0.3, z], speed, 0.96, 0.0, age),
            size: 0.2 + (0.2 + 0.4 * might) * dice.next_float(),
            alpha: (0.3 + 0.3 * might) * swell(part, 0.7, 0.15),
            ..Look::default()
        });
    }

    fn mycelium(&mut self, dice: &mut JarRandom, age: f32) {
        let [x, _, z] = anywhere(dice);
        let speed = toss(dice, [0.0; 3]).map(|part| part * 0.02);
        let shade = dice.next_float() * 0.1 + 0.2;
        let size = half_width(dice) * (dice.next_float() * 0.6 + 0.5);
        if age < life(dice, 20.0) {
            self.put(Look {
                set: Speck::Smoke as usize,
                cel: Cel::ByAge(1.0),
                at: fly([x, 1.1, z], speed, 0.99, 0.0, age),
                size,
                color: [shade; 3],
                ..Look::default()
            });
        }
    }

    fn spray(&mut self, darkness: f32) {
        let SpraySpot { kind, way, .. } = self.spots[0];
        let torch = |lift: f32| {
            let [x, y, z] = FACE_STEPS[usize::from(way)].map(|step| step as f32);
            [0.5 - 0.27 * x, lift + 0.22 * (1.0 - y), 0.5 - 0.27 * z]
        };
        match kind {
            Spray::None => {}
            Spray::Torch => self.each(0, PICKS, 44.0, |source, dice, age| {
                source.flame(dice, age, torch(0.7), 1.0);
                source.smoke(dice, age, torch(0.7), [0.0; 3], 1.0, None);
            }),
            Spray::RedstoneTorch => self.each(0, PICKS, 40.0, |source, dice, age| {
                let shift = anywhere(dice);
                let tip = torch(0.7);
                let from = std::array::from_fn(|axis| tip[axis] + (shift[axis] - 0.5) * 0.2);
                let red = (dice.next_float() * 0.2 + 0.8) * (dice.next_float() * 0.4 + 0.6);
                source.smoke(dice, age, from, [0.0; 3], 1.0, Some([red, 0.0, 0.0]));
            }),
            Spray::Candle => {
                let wicks = WICKS[usize::from(way.clamp(1, 4)) - 1];
                for (stream, wick) in (0..).zip(wicks) {
                    let from = wick.map(|part| part / 16.0);
                    self.each(stream, PICKS, 44.0, |source, dice, age| {
                        source.flame(dice, age, from, 0.5);
                        if dice.next_float() < 0.3 {
                            source.smoke(dice, age, from, [0.0; 3], 1.0, None);
                        }
                    });
                }
            }
            Spray::Campfire => {
                let signal = way == 1;
                let span = if signal { 330.0 } else { 130.0 };
                self.each(0, 0.275, span, |source, dice, age| {
                    source.campfire(dice, age, signal);
                });
                self.each(1, PICKS * 0.2, 120.0, |source, dice, age| {
                    source.pop(dice, age, [0.5; 3]);
                });
            }
            Spray::Fire => {
                for stream in 0..3 {
                    self.each(stream, PICKS, 100.0, |source, dice, age| {
                        let [x, y, z] = anywhere(dice);
                        source.smoke(dice, age, [x, y * 0.5 + 0.5, z], [0.0; 3], 2.5, None);
                    });
                }
            }
            Spray::Spawner => self.each(0, 1.0, 44.0, |source, dice, age| {
                let from = anywhere(dice);
                source.flame(dice, age, from, 1.0);
                source.smoke(dice, age, from, [0.0; 3], 1.0, None);
            }),
            Spray::TrialSpawner => self.each(0, 0.5, 44.0, |source, dice, age| {
                let from = anywhere(dice).map(|part| 0.05 + part * 0.9);
                source.flame(dice, age, from, 0.5);
            }),
            Spray::Vault => self.each(0, 0.5, 40.0, |source, dice, age| {
                let from = anywhere(dice).map(|part| 0.1 + part * 0.8);
                source.smoke(dice, age, from, [0.0; 3], 1.0, None);
            }),
            Spray::BrewingStand => self.each(0, PICKS, 40.0, |source, dice, age| {
                let [x, y, z] = anywhere(dice);
                let from = [0.4 + x * 0.2, 0.7 + y * 0.3, 0.4 + z * 0.2];
                source.smoke(dice, age, from, [0.0; 3], 1.0, None);
            }),
            Spray::EndRod => self.each(0, PICKS * 0.2, 72.0, |source, dice, age| {
                source.end_rod(dice, age, way);
            }),
            Spray::EnderChest => {
                for stream in 0..3 {
                    self.each(stream, PICKS, 50.0, |source, dice, age| {
                        source.portal(dice, age);
                    });
                }
            }
            Spray::FireflyBush => {
                self.each(0, PICKS * 0.7, 301.0, |source, dice, age| {
                    let [sky, glow] = source.spot.light.map(|level| level * 15.0);
                    if glow.max(sky - darkness) <= 13.0 {
                        source.firefly(dice, age);
                    }
                });
            }
            Spray::SporeBlossom => self.each(0, PICKS, 640.0, |source, dice, age| {
                let [x, _, z] = anywhere(dice);
                source.fall(dice, age, [x, 0.7, z]);
            }),
            Spray::Spores => self.each(0, PICKS * 14.0 / 8.0, 200.0, |source, dice, age| {
                source.spore(dice, age);
            }),
            Spray::Mycelium => self.each(0, PICKS * 0.1, 100.0, |source, dice, age| {
                source.mycelium(dice, age);
            }),
            Spray::CryingObsidian => {
                let ahead = FACE_STEPS[usize::from(way)].map(|step| step as f32);
                self.each(0, PICKS / 30.0, 360.0, |source, dice, age| {
                    let any = anywhere(dice);
                    let from: Point = std::array::from_fn(|axis| match ahead[axis] {
                        0.0 => any[axis],
                        step => 0.5 + step * 0.6,
                    });
                    source.drip(dice, age, from, Drip::Tear);
                });
            }
            Spray::Stalactite => self.each(0, PICKS * 0.02, 150.0, |source, dice, age| {
                source.drip(dice, age, [0.5, 0.625, 0.5], Drip::Water);
            }),
            Spray::Leaves => {
                let chance = LEAF_CHANCES[usize::from(way) % LEAF_CHANCES.len()];
                self.each(0, PICKS * chance, LEAF_LIFE, |source, dice, age| {
                    source.leaf(dice, age);
                });
            }
            Spray::Lava => self.each(0, PICKS * 0.01, 120.0, |source, dice, age| {
                let [x, _, z] = anywhere(dice);
                source.pop(dice, age, [x, 1.0, z]);
            }),
            Spray::Waterfall => {
                self.each(0, 0.5, HOP_LIFE, |source, dice, age| {
                    let [x, _, z] = anywhere(dice).map(|part| part * 1.3 - 0.15);
                    source.splash(dice, age, [x, 0.05, z]);
                });
                if way > 0 {
                    self.each(1, 0.12, MIST_LIFE, |source, dice, age| {
                        source.mist(dice, age, f32::from(way) / 15.0);
                    });
                }
            }
            Spray::Ceiling => {
                let drip = [Drip::Water, Drip::Lava][usize::from(way != 0)];
                self.each(0, PICKS * 0.1, 200.0, |source, dice, age| {
                    let [x, _, z] = anywhere(dice);
                    source.drip(dice, age, [x, -0.05, z], drip);
                });
            }
        }
    }
}

pub(super) fn specks(
    view: &FrameGlobals,
    frame: &Frame,
    chunks: &[RenderChunk],
    tiles: &[Vec<u16>],
) -> Vec<Quad> {
    let eye = view.camera.eye;
    let clock = if view.animate { view.time * 20.0 } else { 0.0 };
    let zoom = (view.camera.fov_y_deg.to_radians() / 2.0).tan() / USUAL_VIEW;
    let distance = |at: [f64; 3]| match view.ortho_half_height {
        Some(half) => (half / USUAL_VIEW) as f32,
        None => {
            let square: f64 = (0..3).map(|axis| (at[axis] - eye[axis]).powi(2)).sum();
            (square.sqrt() * zoom) as f32
        }
    };
    let near = |at: [f64; 3]| -> Point {
        std::array::from_fn(|axis| (at[axis] - frame.anchor[axis]) as f32)
    };
    let brightest = view.light.sky.into_iter().fold(0.0, f32::max);
    let darkness = (1.0 - brightest).max(0.0) * 14.5;
    let mut out = Vec::new();
    for mesh in chunks.iter().map(|chunk| &chunk.mesh) {
        if mesh.sprays.is_empty() {
            continue;
        }
        let place = |at: Point, shift: f64| -> [f64; 3] {
            std::array::from_fn(|axis| mesh.origin[axis] + f64::from(at[axis]) + shift)
        };
        let low = place(mesh.bounds_min, -MARGIN);
        let high = place(mesh.bounds_max, MARGIN);
        let nearest = distance(std::array::from_fn(|axis| {
            eye[axis].clamp(low[axis], high[axis])
        }));
        if nearest > SMOKE_REACH || !frame.sees(low, high) {
            continue;
        }
        let [x, _, z] = mesh.origin.map(|value| value.floor() as i32);
        for spots in mesh
            .sprays
            .chunk_by(|a, b| (a.kind, a.way) == (b.kind, b.way))
        {
            let SpraySpot { kind, way, .. } = spots[0];
            let reach = if kind == Spray::Campfire {
                SMOKE_REACH
            } else {
                REACH
            };
            if nearest > reach || kind == Spray::Waterfall && !view.effects.enabled {
                continue;
            }
            let mut source = Source {
                spots,
                locate: &|spot| {
                    let at = place(spot.at, 0.0);
                    let fade = ((1.0 - distance(at) / reach) * 3.0).min(1.0);
                    (near(at), fade)
                },
                spot: spots[0],
                at: [0.0; 3],
                fade: 0.0,
                seed: position_seed([x, i32::from(way) << 8 | kind as i32, z]),
                clock,
                tiles,
                out: &mut out,
            };
            source.spray(darkness);
        }
    }
    if view.rain > 0.0 {
        let mut spots = vec![SpraySpot::default(); (RAIN_SIDE * RAIN_SIDE) as usize];
        for column in view.rain_columns.iter().filter(|column| !column.snow) {
            let [x, z] = [column.x, column.z].map(|side| side.rem_euclid(RAIN_SIDE));
            spots[(x * RAIN_SIDE + z) as usize] = SpraySpot {
                at: near([column.x.into(), column.bottom, column.z.into()]),
                drop: 1,
                light: [column.sky, column.block],
                ..SpraySpot::default()
            };
        }
        let mut source = Source {
            spots: &spots,
            locate: &|spot| (spot.at, spot.drop.into()),
            spot: spots[0],
            at: [0.0; 3],
            fade: 0.0,
            seed: 0,
            clock,
            tiles,
            out: &mut out,
        };
        source.each(0, SPLASHES, HOP_LIFE, |source, dice, age| {
            let [x, chance, z] = anywhere(dice);
            if chance < view.rain * view.rain {
                source.splash(dice, age, [x, 0.02, z]);
            }
        });
    }
    let ahead: Point = std::array::from_fn(|axis| (view.camera.target[axis] - eye[axis]) as f32);
    let depth = |[place, ..]: &Quad| -> f32 { (0..3).map(|axis| place[axis] * ahead[axis]).sum() };
    out.sort_by_cached_key(|quad| Reverse((depth(quad) * 1024.0) as i64));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use crate::pack::PackedMesh;
    use mcseedr_core::SPECK_FILES;
    use std::sync::Arc;

    fn stepped(speed: f32, drag: f64, pull: f64, ticks: usize) -> f32 {
        let (mut at, mut speed) = (0.0, f64::from(speed));
        for _ in 0..ticks {
            speed += pull;
            at += speed;
            speed *= drag;
        }
        at as f32
    }

    #[test]
    fn paths_match_a_tick_by_tick_flight() {
        for (speed, drag, pull) in [
            (0.1, 0.96, 0.004),
            (0.45, 0.999, -0.03),
            (0.0, 0.98, -0.06),
            (0.07, 1.0, -3.0e-6),
        ] {
            for ticks in [1, 7, 40, 200] {
                let wanted = stepped(speed, drag, pull, ticks);
                let found = glide(speed, drag as f32, pull as f32, ticks as f32);
                assert!((wanted - found).abs() < 0.01 * wanted.abs().max(0.1));
            }
        }
        let (period, wind) = (2500f64.to_radians(), 10.0);
        let [mut at, mut speed] = [[0.0f64; 2]; 2];
        for tick in 1..=300 {
            let part = f64::from(tick) / 300.0;
            let (sin, cos) = (part * period).sin_cos();
            for (axis, turn) in [cos, sin].into_iter().enumerate() {
                speed[axis] += part * turn * wind * 0.0025;
                at[axis] += speed[axis];
            }
        }
        let found = swirl(period as f32, 301.0 / 300.0).map(|part| part * 2250.0);
        for axis in 0..2 {
            assert!((at[axis] as f32 - found[axis]).abs() < 0.03);
        }
    }

    #[test]
    fn the_same_moment_shows_the_same_particles() {
        let spray = |kind, x: f32, way, drop| SpraySpot {
            at: [x, 64.0, 8.0],
            kind,
            way,
            drop,
            light: [1.0, 0.9],
            tint: [90, 160, 60],
        };
        let sprays: Vec<_> = Spray::ALL
            .into_iter()
            .enumerate()
            .map(|(index, kind)| spray(kind, index as f32, 2, 6))
            .collect();
        let chunk = RenderChunk {
            id: 1,
            mesh: Arc::new(PackedMesh {
                bounds_max: [16.0, 80.0, 16.0],
                sprays,
                ..PackedMesh::default()
            }),
            fade_in: false,
        };
        let tiles = vec![vec![7u16; 4]; SPECK_FILES.len()];
        let shown = |time: f64| {
            let view = FrameGlobals {
                camera: Camera::look_at([8.0, 66.0, 30.0], [8.0, 66.0, 8.0], 70.0),
                time,
                animate: true,
                particles: true,
                ..FrameGlobals::default()
            };
            let frame = Frame::new(&view, [1280, 720], 0, None);
            specks(&view, &frame, std::slice::from_ref(&chunk), &tiles)
        };
        let first = shown(1000.0);
        assert!(first.len() > 100);
        assert_eq!(first, shown(1000.0));
        assert_ne!(first, shown(1000.05));
        assert!(
            first
                .iter()
                .flatten()
                .flatten()
                .all(|value| value.is_finite())
        );
        let far = first
            .windows(2)
            .all(|pair| pair[0][0][2] <= pair[1][0][2] + 0.01);
        assert!(far);
    }
}
