use super::{Moment, Point, Spot, Surroundings};
use crate::{BlockEntry, FluidKind};
use chunker_worldgen::random::{LegacyRandom, RandomSource};
use mcseedr_core::{FLUID_FALLING, Particle, Speck};
use std::f32::consts::PI;

const TOUCH: f64 = 1.0e-7;
const FASTEST: f64 = 10_000.0;
const STILL: f64 = 1.0e-5;
const BOX_STEPS: f64 = 32.0;
const SOURCE: u8 = 8;
const LEAF_LIFE: i32 = 300;
const LEAF_PULL: f64 = 0.0025;
const NEAR: f64 = 1024.0;
const GAS_REACH: f64 = 9.0;
const MIST_LIFE: i32 = 50;
const FADED: [f32; 3] = [242.0 / 255.0, 222.0 / 255.0, 201.0 / 255.0];
const SPORE: [f32; 3] = [0.32, 0.5, 0.22];
pub(super) const RED: [f32; 3] = [1.0, 0.0, 0.0];
pub(super) const WHITE: [f32; 3] = [1.0; 3];
pub(super) const REST: Point = [0.0; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Drop {
    Water,
    Lava,
    Tear,
    Spore,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Hanging,
    Falling,
    Landed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Smoke,
    Gas,
    Flame,
    Campfire,
    Pop,
    Drip(Drop, Stage),
    Splash,
    Leaf {
        flow: [f64; 2],
        swirl: [f64; 2],
        rush: f32,
        spin: f32,
    },
    Rod,
    Portal(Point),
    Firefly,
    Spore,
    AirSpore,
    Mote,
    Dust(f32),
    Bubble,
    Burst,
    Whirl(f64),
    SulfurBubble {
        from: f64,
        last: f64,
        small: f32,
    },
    Geyser(i32),
    Plume {
        from: f64,
        top: f64,
        push: f64,
        spread: [f64; 2],
        sizes: [f32; 2],
        done: bool,
    },
    Cloud,
    Mist,
}

#[derive(Clone, Debug)]
pub(super) struct Flier {
    pub kind: Kind,
    pub set: Speck,
    pub at: Point,
    pub speed: Point,
    old: Point,
    seat: Point,
    span: f64,
    size: f32,
    color: [f32; 3],
    alpha: f32,
    age: i32,
    life: i32,
    pull: f64,
    drag: f64,
    solid: bool,
    lifts: bool,
    grounded: bool,
    stuck: bool,
    roll: [f32; 2],
    tile: Option<u16>,
}

pub(super) struct Maker<'a> {
    pub world: &'a dyn Surroundings,
    pub moment: &'a Moment,
    pub tiles: &'a [Vec<u16>],
    pub fizzes: bool,
    pub dice: &'a mut LegacyRandom,
    pub fresh: &'a mut Vec<Flier>,
}

pub(super) fn cell(at: Point) -> Spot {
    at.map(|part| part.floor() as i32)
}

pub(super) fn beside([x, y, z]: Spot, [dx, dy, dz]: Spot) -> Spot {
    [x + dx, y + dy, z + dz]
}

pub(super) fn square(way: Point) -> f64 {
    way.iter().map(|part| part * part).sum()
}

pub(super) fn apart(from: Point, to: Point) -> f64 {
    square(std::array::from_fn(|axis| to[axis] - from[axis]))
}

pub(super) fn fluid(entry: &BlockEntry) -> FluidKind {
    if entry.waterlogged {
        FluidKind::Water
    } else {
        entry.fluid
    }
}

pub(super) fn is_source(entry: Option<&BlockEntry>, wanted: FluidKind) -> bool {
    entry.is_some_and(|entry| entry.traits.fluid_level == SOURCE && fluid(entry) == wanted)
}

pub(super) fn is_air(entry: Option<&BlockEntry>) -> bool {
    entry.is_none_or(|entry| entry.air)
}

fn is_wet(world: &dyn Surroundings, at: Point) -> bool {
    let entry = world.block(cell(at));
    entry.is_some_and(|entry| fluid(entry) == FluidKind::Water)
}

pub(super) fn fluid_top(world: &dyn Surroundings, at: Spot) -> f64 {
    let Some(entry) = world.block(at) else {
        return 0.0;
    };
    let kind = fluid(entry);
    if kind == FluidKind::None {
        return 0.0;
    }
    let above = world.block(beside(at, [0, 1, 0]));
    if above.is_some_and(|above| fluid(above) == kind) {
        1.0
    } else {
        f64::from(entry.traits.fluid_level & !FLUID_FALLING) / 9.0
    }
}

fn boxes_of(entry: &BlockEntry, [x, y, z]: Spot) -> impl Iterator<Item = [f64; 6]> + '_ {
    let [east, _, south] = entry.traits.offset.at(x, z).map(f64::from);
    let base = [f64::from(x) + east, f64::from(y), f64::from(z) + south];
    let boxes = entry.boxes.iter();
    boxes.map(move |edges| {
        std::array::from_fn(|edge| base[edge % 3] + f64::from(edges[edge]) / BOX_STEPS)
    })
}

pub(super) fn rest_height(world: &dyn Surroundings, at: Spot, [x, z]: [f64; 2]) -> f64 {
    let over = |low: i8, high: i8, part: f64| {
        (f64::from(low) / BOX_STEPS..f64::from(high) / BOX_STEPS).contains(&part)
    };
    let boxes = world.block(at).map_or(&[][..], |entry| &entry.boxes);
    let under = boxes
        .iter()
        .filter(|[west, _, north, east, _, south]| over(*west, *east, z) && over(*north, *south, x))
        .map(|edges| f64::from(edges[4]) / BOX_STEPS);
    under.fold(fluid_top(world, at), f64::max)
}

fn walls(world: &dyn Surroundings, low: Point, high: Point, way: Point) -> Vec<[f64; 6]> {
    let from: Spot = std::array::from_fn(|axis| (low[axis] + way[axis].min(0.0)).floor() as i32);
    let to: Spot = std::array::from_fn(|axis| (high[axis] + way[axis].max(0.0)).floor() as i32);
    let mut found = Vec::new();
    for y in from[1] - 1..=to[1] + 1 {
        for z in from[2]..=to[2] {
            for x in from[0]..=to[0] {
                if let Some(entry) = world.block([x, y, z]) {
                    found.extend(boxes_of(entry, [x, y, z]));
                }
            }
        }
    }
    found
}

fn collide(world: &dyn Surroundings, seat: Point, span: f64, wanted: Point) -> Point {
    let half = span / 2.0;
    let mut low = [seat[0] - half, seat[1], seat[2] - half];
    let mut high = [seat[0] + half, seat[1] + span, seat[2] + half];
    let walls = walls(world, low, high, wanted);
    if walls.is_empty() {
        return wanted;
    }
    let order = if wanted[0].abs() < wanted[2].abs() {
        [1, 2, 0]
    } else {
        [1, 0, 2]
    };
    let mut way = [0.0; 3];
    for axis in order {
        let mut left = wanted[axis];
        for wall in &walls {
            if left.abs() < TOUCH {
                left = 0.0;
                break;
            }
            let meets = (0..3).filter(|other| *other != axis).all(|other| {
                low[other] + TOUCH < wall[other + 3] && high[other] - TOUCH >= wall[other]
            });
            if !meets {
                continue;
            }
            if left > 0.0 {
                let gap = wall[axis] - high[axis];
                if gap >= -TOUCH {
                    left = left.min(gap);
                }
            } else {
                let gap = wall[axis + 3] - low[axis];
                if gap <= TOUCH {
                    left = left.max(gap);
                }
            }
        }
        way[axis] = left;
        low[axis] += left;
        high[axis] += left;
    }
    way
}

fn has_clear_line(world: &dyn Surroundings, from: Point, to: Point) -> bool {
    let low = cell(std::array::from_fn(|axis| from[axis].min(to[axis])));
    let high = cell(std::array::from_fn(|axis| from[axis].max(to[axis])));
    let crosses = |edges: [f64; 6]| {
        let mut part = [0.0f64, 1.0];
        for axis in 0..3 {
            let way = to[axis] - from[axis];
            let sides = [edges[axis] - from[axis], edges[axis + 3] - from[axis]];
            if way.abs() < TOUCH {
                if sides[0] > 0.0 || sides[1] < 0.0 {
                    return false;
                }
                continue;
            }
            let [near, far] = sides.map(|side| side / way);
            part = [part[0].max(near.min(far)), part[1].min(near.max(far))];
        }
        part[0] <= part[1]
    };
    (low[1] - 1..=high[1]).all(|y| {
        (low[2]..=high[2]).all(|z| {
            (low[0]..=high[0]).all(|x| {
                let entry = world.block([x, y, z]);
                entry.is_none_or(|entry| !boxes_of(entry, [x, y, z]).any(crosses))
            })
        })
    })
}

fn swell(part: f32, fall: f32, rise: f32) -> f32 {
    if part >= 1.0 - fall {
        (1.0 - part) / fall
    } else {
        (part / rise).min(1.0)
    }
}

pub(super) fn unit(color: [u8; 3]) -> [f32; 3] {
    color.map(|channel| f32::from(channel) / 255.0)
}

impl Flier {
    fn part(&self, more: f32) -> f32 {
        (self.age as f32 + more) / self.life as f32
    }

    fn travel(&mut self, world: &dyn Surroundings, wanted: Point) {
        if self.stuck {
            return;
        }
        let fast = square(wanted);
        let way = if self.solid && fast > 0.0 && fast < FASTEST {
            collide(world, self.seat, self.span, wanted)
        } else {
            wanted
        };
        if way != REST {
            self.seat = std::array::from_fn(|axis| self.seat[axis] + way[axis]);
            self.at = self.seat;
        }
        self.stuck = wanted[1].abs() >= STILL && way[1].abs() < STILL;
        self.grounded = wanted[1] != way[1] && wanted[1] < 0.0;
        for axis in [0, 2] {
            if wanted[axis] != way[axis] {
                self.speed[axis] = 0.0;
            }
        }
    }

    fn slow(&mut self, across: f64, up: f64) {
        let [x, y, z] = self.speed;
        self.speed = [x * across, y * up, z * across];
    }

    fn drift(&mut self, world: &dyn Surroundings) {
        self.speed[1] -= 0.04 * self.pull;
        self.travel(world, self.speed);
        if self.lifts && self.at[1] == self.old[1] {
            self.slow(1.1, 1.0);
        }
        self.slow(self.drag, self.drag);
        if self.grounded {
            self.slow(0.7, 1.0);
        }
    }

    pub(super) fn tick(&mut self, air: &mut Maker) -> bool {
        self.old = self.at;
        self.roll[0] = self.roll[1];
        if self.kind == Kind::Drip(Drop::Lava, Stage::Hanging) {
            let age = self.age as f32;
            self.color = [1.0, 16.0 / (age + 16.0), 4.0 / (age + 8.0)];
        }
        if self.age >= self.life {
            if let Kind::Drip(drop, Stage::Hanging) = self.kind {
                air.drip(drop, Stage::Falling, self.at);
            }
            return false;
        }
        self.age += 1;
        self.fly(air)
    }

    fn fly(&mut self, air: &mut Maker) -> bool {
        let world = air.world;
        match self.kind {
            Kind::Smoke | Kind::Flame | Kind::Spore | Kind::AirSpore => self.drift(world),
            Kind::Gas => {
                self.drift(world);
                let late = self.age as f32 - self.life as f32 / 2.0;
                if late > 0.0 {
                    self.alpha = 1.0 - late / self.life as f32;
                }
            }
            Kind::Campfire => {
                if self.alpha <= 0.0 {
                    return false;
                }
                for axis in [0, 2] {
                    let push = f64::from(air.dice.next_float() / 5000.0);
                    self.speed[axis] += if air.dice.next_bool() { push } else { -push };
                }
                self.speed[1] -= self.pull;
                self.travel(world, self.speed);
                if self.age >= self.life - 60 && self.alpha > 0.01 {
                    self.alpha -= 0.015;
                }
            }
            Kind::Pop => {
                self.drift(world);
                if air.dice.next_float() > self.part(0.0) {
                    air.smoke(self.at, self.speed, 1.0);
                }
            }
            Kind::Drip(drop, stage) => return self.drip(air, drop, stage),
            Kind::Splash => {
                self.speed[1] -= self.pull;
                self.travel(world, self.speed);
                self.slow(0.98, 0.98);
                if self.grounded {
                    if air.dice.next_bool() {
                        return false;
                    }
                    self.slow(0.7, 1.0);
                }
                let block = cell(self.at);
                let part = [0, 2].map(|axis| self.at[axis] - f64::from(block[axis]));
                let top = rest_height(world, block, part);
                return top <= 0.0 || self.at[1] >= f64::from(block[1]) + top;
            }
            Kind::Leaf {
                flow,
                swirl: [period, wind],
                rush,
                spin,
            } => {
                let part = f64::from(self.age) / f64::from(LEAF_LIFE);
                let (sin, cos) = (part * period).sin_cos();
                let away = part.powf(1.25);
                self.speed[0] += (flow[0] * away + part * cos * wind) * LEAF_PULL;
                self.speed[2] += (flow[1] * away + part * sin * wind) * LEAF_PULL;
                self.speed[1] -= self.pull;
                let rush = rush + spin / 20.0;
                self.roll[1] += rush / 20.0;
                self.kind = Kind::Leaf {
                    flow,
                    swirl: [period, wind],
                    rush,
                    spin,
                };
                self.travel(world, self.speed);
                let blocked = self.speed[0] == 0.0 || self.speed[2] == 0.0;
                return !(self.grounded || self.age > 1 && blocked);
            }
            Kind::Rod => {
                self.drift(world);
                let half = self.life / 2;
                if self.age > half {
                    self.alpha = 1.0 - (self.age - half) as f32 / self.life as f32;
                    for (channel, faded) in self.color.iter_mut().zip(FADED) {
                        *channel += (faded - *channel) * 0.2;
                    }
                }
            }
            Kind::Portal(from) => {
                let part = f64::from(self.age) / f64::from(self.life);
                let left = 1.0 + part - 2.0 * part * part;
                self.at = std::array::from_fn(|axis| from[axis] + self.speed[axis] * left);
                self.at[1] += 1.0 - part;
            }
            Kind::Firefly => {
                self.drift(world);
                if !is_air(world.block(cell(self.at))) {
                    return false;
                }
                self.alpha = swell(self.part(0.0), 0.3, 0.5);
                if air.dice.next_float() > 0.95 || self.age == 1 {
                    self.speed = [(); 3].map(|()| -0.05 + 0.1 * air.dice.next_double());
                }
            }
            Kind::Mote => {
                self.travel(world, self.speed);
                self.slow(0.99, 0.99);
            }
            Kind::Dust(spin) => {
                self.roll[1] += PI * spin * 2.0;
                if self.grounded {
                    self.roll = [0.0; 2];
                }
                self.travel(world, self.speed);
                self.speed[1] = (self.speed[1] - 0.003).max(-0.14);
            }
            Kind::Bubble => {
                self.drift(world);
                if !is_wet(world, self.at) {
                    if air.fizzes && air.dice.next_bool() {
                        air.burst(self.at);
                    }
                    return false;
                }
            }
            Kind::Burst => {
                self.speed[1] -= self.pull;
                self.travel(world, self.speed);
            }
            Kind::Whirl(angle) => {
                let radius = if air.fizzes { 0.5 } else { 0.6 };
                self.speed[0] = (self.speed[0] + radius * angle.cos()) * 0.07;
                self.speed[2] = (self.speed[2] + radius * angle.sin()) * 0.07;
                self.travel(world, self.speed);
                self.kind = Kind::Whirl(angle + 0.08);
                return is_wet(world, self.at);
            }
            Kind::SulfurBubble { from, last, small } => {
                self.drift(world);
                let high = self.at[1];
                let wet = is_source(world.block(cell(self.at)), FluidKind::Water);
                if !wet || high >= from + 3.0 || high <= last {
                    return false;
                }
                for axis in [0, 2] {
                    let push = f64::from(air.dice.next_float()) * 0.0015;
                    self.speed[axis] += if air.dice.next_bool() { push } else { -push };
                }
                self.travel(world, [self.speed[0], 0.0, self.speed[2]]);
                self.size = small + ((high - from) / 3.0) as f32 * (0.15 - small);
                self.kind = Kind::SulfurBubble {
                    from,
                    last: high,
                    small,
                };
            }
            Kind::Geyser(depth) => {
                if self.age % 2 == 0 {
                    (0..2).for_each(|_| air.geyser_puff(Speck::GeyserBase, self.at, depth));
                }
                (0..depth + 2).for_each(|_| air.plume(self.at, depth));
                if self.age % 10 == 0 {
                    (0..20).for_each(|_| air.geyser_puff(Speck::GeyserPoof, self.at, depth));
                }
            }
            Kind::Plume {
                from,
                top,
                push,
                spread,
                sizes,
                mut done,
            } => {
                self.drift(world);
                let high = self.at[1];
                if !done && (self.speed[1] < 0.0 || high > top || high == self.old[1]) {
                    self.life = self.life.min(self.age + 5);
                    self.drag = 0.0;
                    done = true;
                }
                let part = ((high - from) / (top - from)).clamp(0.0, 1.0);
                self.pull = push * part.powi(3) * 0.12;
                self.speed[0] = part * spread[0];
                self.speed[2] = part * spread[1];
                self.size = sizes[0] + part as f32 * (sizes[1] - sizes[0]);
                self.kind = Kind::Plume {
                    from,
                    top,
                    push,
                    spread,
                    sizes,
                    done,
                };
            }
            Kind::Cloud => {
                if self.age % 2 == 0 {
                    air.seep_gas(cell(self.at));
                }
            }
            Kind::Mist => self.drift(world),
        }
        true
    }

    fn drip(&mut self, air: &mut Maker, drop: Drop, stage: Stage) -> bool {
        let world = air.world;
        self.speed[1] -= self.pull;
        self.travel(world, self.speed);
        match stage {
            Stage::Hanging => self.slow(0.02, 0.02),
            Stage::Falling if self.grounded => {
                match drop {
                    Drop::Water => air.splash(self.at, 0.04),
                    Drop::Lava | Drop::Tear => air.drip(drop, Stage::Landed, self.at),
                    Drop::Spore => {}
                }
                return false;
            }
            Stage::Falling | Stage::Landed => {}
        }
        self.slow(0.98, 0.98);
        let own = match drop {
            Drop::Water => FluidKind::Water,
            Drop::Lava => FluidKind::Lava,
            Drop::Tear | Drop::Spore => return true,
        };
        let block = cell(self.at);
        let sinks = self.at[1] < f64::from(block[1]) + fluid_top(world, block);
        !(is_source(world.block(block), own) && sinks)
    }

    pub(super) fn shown(
        &self,
        more: f32,
        tiles: &[Vec<u16>],
        world: &dyn Surroundings,
    ) -> Option<Particle> {
        if matches!(self.kind, Kind::Geyser(_) | Kind::Cloud) {
            return None;
        }
        let part = self.part(more);
        let grown = match self.kind {
            Kind::Smoke | Kind::Gas | Kind::Dust(_) => (part * 32.0).clamp(0.0, 1.0),
            Kind::Flame => 1.0 - part * part * 0.5,
            Kind::Pop => (1.0 - part * part).max(0.0),
            Kind::Portal(_) => 1.0 - (1.0 - part) * (1.0 - part),
            _ => 1.0,
        };
        let block = cell(self.at);
        let [sky, near] = world.light(block).map(|level| f32::from(level) / 15.0);
        let (sky, near, glows) = match self.kind {
            Kind::Flame => (sky, near + part.clamp(0.0, 1.0), true),
            Kind::Pop | Kind::Drip(Drop::Lava | Drop::Tear, _) => (sky, 1.0, true),
            Kind::Rod => (1.0, 1.0, true),
            Kind::Firefly => (0.0, swell(part.min(1.0), 0.1, 0.3) * 17.0 / 16.0, true),
            Kind::Portal(_) => (sky, near + self.part(0.0).powi(4), true),
            _ => (sky, near, false),
        };
        let set = &tiles[self.set as usize];
        let last = set.len() - 1;
        let cel = match (self.tile, self.kind) {
            (Some(tile), _) => tile.into(),
            (None, Kind::Mist) => (self.part(0.0) * 0.5 * last as f32) as usize,
            (None, _) => self.age as usize * last / self.life.max(1) as usize,
        };
        let entry = world.block(block);
        let wet = entry.is_some_and(|entry| fluid(entry) == FluidKind::Water)
            && self.at[1] < f64::from(block[1]) + fluid_top(world, block);
        let alpha = match self.kind {
            Kind::Mist => self.alpha * swell(part.min(1.0), 0.7, 0.15),
            _ => self.alpha,
        };
        let moved =
            |axis: usize| self.old[axis] + (self.at[axis] - self.old[axis]) * f64::from(more);
        Some(Particle {
            at: std::array::from_fn(moved),
            size: self.size * grown,
            roll: self.roll[0] + (self.roll[1] - self.roll[0]) * more,
            tile: set[cel.min(last)],
            color: self.color,
            alpha,
            sky,
            block: near.min(1.0),
            glows,
            wet,
        })
    }
}

impl Maker<'_> {
    pub(super) fn roll(&mut self) -> f64 {
        self.dice.next_float().into()
    }

    pub(super) fn one_in(&mut self, count: i32) -> bool {
        self.dice.next_int_bounded(count) == 0
    }

    pub(super) fn inside(&mut self, at: Spot) -> Point {
        at.map(|part| f64::from(part) + self.dice.next_double())
    }

    fn life(&mut self, ticks: f64) -> i32 {
        (ticks / (self.roll() * 0.8 + 0.2)) as i32
    }

    fn add(&mut self, mut flier: Flier, any_tile: bool) {
        let count = self.tiles.get(flier.set as usize).map_or(0, Vec::len);
        let far = matches!(
            flier.set,
            Speck::Campfire | Speck::GeyserBase | Speck::GeyserPlume | Speck::GeyserPoof
        );
        if count == 0 || !far && apart(self.moment.center, flier.old) > NEAR {
            return;
        }
        if any_tile {
            flier.tile = Some(self.dice.next_int_bounded(count as i32) as u16);
        }
        self.fresh.push(flier);
    }

    fn still(&mut self, set: Speck, kind: Kind, at: Point) -> Flier {
        Flier {
            kind,
            set,
            at,
            old: at,
            seat: at,
            speed: REST,
            span: 0.2,
            size: 0.1 * (self.dice.next_float() * 0.5 + 0.5) * 2.0,
            color: WHITE,
            alpha: 1.0,
            age: 0,
            life: 1,
            pull: 0.0,
            drag: 0.98,
            solid: true,
            lifts: false,
            grounded: false,
            stuck: false,
            roll: [0.0; 2],
            tile: None,
        }
    }

    fn tossed(&mut self, set: Speck, kind: Kind, at: Point, toward: Point) -> Flier {
        let way = toward.map(|part| part + (self.roll() * 2.0 - 1.0) * 0.4);
        let push = (self.roll() + self.roll() + 1.0) * 0.15 * 0.4;
        let [x, y, z] = way.map(|part| part / square(way).sqrt() * push);
        Flier {
            speed: [x, y + 0.1, z],
            ..self.still(set, kind, at)
        }
    }

    fn puff(&mut self, set: Speck, at: Point, push: Point, scale: f32) -> Flier {
        let mut flier = self.tossed(set, Kind::Smoke, at, REST);
        flier.speed = std::array::from_fn(|axis| flier.speed[axis] * 0.1 + push[axis]);
        flier.size *= 0.75 * scale;
        flier.drag = 0.96;
        flier.pull = -0.1;
        flier.lifts = true;
        flier.color = [self.dice.next_float() * 0.3; 3];
        flier.life = ((8.0 / (self.roll() * 0.8 + 0.2) * f64::from(scale)) as i32).max(1);
        flier
    }

    pub(super) fn smoke(&mut self, at: Point, push: Point, scale: f32) {
        let flier = self.puff(Speck::Smoke, at, push, scale);
        self.add(flier, false);
    }

    pub(super) fn white_smoke(&mut self, at: Point, push: Point) {
        let mut flier = self.puff(Speck::Smoke, at, push, 1.0);
        flier.color = [0.729_411_8, 0.694_117_67, 0.760_784_3];
        self.add(flier, false);
    }

    pub(super) fn ash(&mut self, at: Point, white: bool) {
        let mut flier = self.puff(Speck::Ash, at, REST, 1.0);
        flier.solid = false;
        flier.life = self.life(20.0).max(1);
        if white {
            let mut side = || f64::from(self.dice.next_float()) * 2.0 - 1.0;
            let [x, z] = [(); 2].map(|()| side() * -1.9 * side() * 0.1);
            let fall = self.roll() * -0.5 * self.roll() * 0.1 * 5.0;
            let [east, up, south] = flier.speed;
            flier.speed = [east + x, fall - up, south + z];
            flier.color = unit([0xba, 0xb1, 0xc2]);
            flier.pull = 0.0125;
        } else {
            flier.speed[1] *= -1.0;
            flier.color = [self.dice.next_float() * 0.5; 3];
            flier.pull = 0.1;
        }
        self.add(flier, true);
    }

    fn gas(&mut self, at: Point) {
        let mut flier = self.puff(Speck::Gas, at, REST, 3.0);
        flier.kind = Kind::Gas;
        flier.color = WHITE;
        flier.pull = -0.02;
        flier.life = (6.0 / (self.roll() * 0.5 + 0.5) * 3.0) as i32;
        self.add(flier, false);
    }

    fn seep_gas(&mut self, source: Spot) {
        let middle = source.map(|part| f64::from(part) + 0.5);
        let [x, z] = [(); 2].map(|()| self.roll() - 0.5);
        let reach = self.roll() * 3.0 / (x * x + z * z).sqrt().max(STILL);
        let at = [
            middle[0] + x * reach,
            middle[1] - 0.25,
            middle[2] + z * reach,
        ];
        let under = [at[0], at[1] - 1.0, at[2]];
        let entry = self.world.block(cell(at));
        let passes = entry.is_none_or(|entry| entry.boxes.is_empty());
        let below = [middle[0], middle[1] - 1.0, middle[2]];
        if passes
            && apart(middle, at) <= GAS_REACH
            && is_source(self.world.block(cell(under)), FluidKind::Water)
            && has_clear_line(self.world, below, under)
        {
            self.gas(at);
        }
    }

    pub(super) fn flame(&mut self, set: Speck, at: Point, scale: f32) {
        let mut flier = self.tossed(set, Kind::Flame, at, REST);
        flier.speed = flier.speed.map(|part| part * 0.01);
        flier.at = at.map(|part| part + (self.roll() - self.roll()) * 0.05);
        flier.size *= scale;
        flier.life = self.life(8.0) + 4;
        flier.drag = 0.96;
        flier.solid = false;
        self.add(flier, true);
    }

    pub(super) fn campfire_smoke(&mut self, at: Point, signal: bool) {
        let mut flier = self.still(Speck::Campfire, Kind::Campfire, at);
        flier.size *= 3.0;
        flier.span = 0.25;
        flier.life = self.dice.next_int_bounded(50) + if signal { 280 } else { 80 };
        flier.pull = 3.0e-6;
        flier.speed[1] = 0.07 + self.roll() / 500.0;
        flier.alpha = if signal { 0.95 } else { 0.9 };
        self.add(flier, true);
    }

    pub(super) fn lava_pop(&mut self, at: Point) {
        let mut flier = self.tossed(Speck::Lava, Kind::Pop, at, REST);
        flier.slow(0.8, 0.8);
        flier.speed[1] = self.roll() * 0.4 + 0.05;
        flier.pull = 0.75;
        flier.drag = 0.999;
        flier.size *= self.dice.next_float() * 2.0 + 0.2;
        flier.life = self.life(16.0);
        self.add(flier, true);
    }

    pub(super) fn drip(&mut self, drop: Drop, stage: Stage, at: Point) {
        let set = match stage {
            Stage::Hanging => Speck::Hanging,
            Stage::Falling => Speck::Falling,
            Stage::Landed => Speck::Landed,
        };
        let mut flier = self.still(set, Kind::Drip(drop, stage), at);
        flier.span = 0.01;
        flier.color = match drop {
            Drop::Water => [0.2, 0.3, 1.0],
            Drop::Lava if stage == Stage::Hanging => WHITE,
            Drop::Lava => [1.0, 0.285_714_3, 0.083_333_336],
            Drop::Tear => [0.511_718_75, 0.031_25, 0.890_625],
            Drop::Spore => SPORE,
        };
        flier.pull = match (stage, drop) {
            (Stage::Hanging, Drop::Tear) => 0.06 * 0.02 * 0.01,
            (Stage::Hanging, _) => 0.06 * 0.02,
            (Stage::Falling, Drop::Tear) => 0.01,
            (_, Drop::Spore) => 0.005,
            _ => 0.06,
        };
        flier.life = match (stage, drop) {
            (Stage::Hanging, Drop::Tear) => 100,
            (Stage::Hanging, _) => 40,
            (Stage::Falling, Drop::Spore) => (64.0 / (0.1 + self.roll() * 0.8)) as i32,
            (Stage::Falling, _) => self.life(64.0),
            (Stage::Landed, Drop::Tear) => self.life(28.0),
            (Stage::Landed, _) => self.life(16.0),
        };
        self.add(flier, true);
    }

    pub(super) fn splash(&mut self, at: Point, pull: f64) {
        let mut flier = self.tossed(Speck::Rain, Kind::Splash, at, REST);
        flier.slow(0.3, 1.0);
        flier.speed[1] = self.roll() * 0.2 + 0.1;
        flier.span = 0.01;
        flier.pull = pull;
        flier.life = self.life(8.0);
        self.add(flier, true);
    }

    pub(super) fn crumb(&mut self, at: Point, push: Point, color: [f32; 3]) {
        let mut flier = self.still(Speck::Smoke, Kind::Splash, at);
        flier.speed = push;
        flier.span = 0.05;
        flier.pull = 0.04;
        flier.life = self.life(14.0);
        let shade = self.dice.next_float() * 0.45 + 0.4;
        flier.color = color.map(|part| (part * 0.7 + 0.2) * shade);
        flier.tile = Some(self.grain(flier.set));
        self.add(flier, false);
    }

    fn grain(&self, set: Speck) -> u16 {
        let tiles = self.tiles.get(set as usize).map_or(0, Vec::len);
        tiles.saturating_sub(2) as u16
    }

    pub(super) fn cloud_of_dust(&mut self, at: Point, push: Point, color: [f32; 3]) {
        let mut flier = self.still(Speck::Smoke, Kind::Smoke, at);
        flier.speed = push;
        flier.size *= 1.8;
        flier.alpha = 0.45;
        flier.drag = 0.86;
        flier.pull = -0.02;
        flier.life = self.life(12.0);
        flier.color = color.map(|part| part * 0.5 + 0.35);
        self.add(flier, false);
    }

    pub(super) fn droplet(&mut self, at: Point, push: Point) {
        let mut flier = self.still(Speck::Smoke, Kind::Splash, at);
        flier.speed = push;
        flier.span = 0.01;
        flier.pull = 0.04;
        flier.life = self.life(16.0);
        flier.size *= 0.7;
        flier.alpha = 0.7;
        flier.color = [0.86, 0.94, 1.0];
        flier.tile = Some(self.grain(flier.set));
        self.add(flier, false);
    }

    pub(super) fn leaf(&mut self, set: Speck, at: Point, color: [f32; 3]) {
        let flows = set == Speck::CherryLeaf;
        let (fall, wind, scale, start) = if flows {
            (0.25, 2.0, 1.0, 0.0)
        } else {
            (0.07, 10.0, 2.0, 0.021)
        };
        let luck = self.roll();
        let angle = (luck * 60.0).to_radians();
        let period = (1000.0 + luck * 3000.0).to_radians();
        let mut turn = |degrees: f32| {
            let way = if self.dice.next_bool() { -1.0 } else { 1.0 };
            (way * degrees).to_radians()
        };
        let kind = Kind::Leaf {
            flow: if flows {
                [angle.cos() * wind, angle.sin() * wind]
            } else {
                [0.0; 2]
            },
            swirl: [period, if flows { 0.0 } else { wind }],
            rush: turn(30.0),
            spin: turn(5.0),
        };
        let mut flier = self.still(set, kind, at);
        flier.size = scale * if self.dice.next_bool() { 0.05 } else { 0.075 };
        flier.span = flier.size.into();
        flier.life = LEAF_LIFE;
        flier.pull = fall * 1.2 * LEAF_PULL;
        flier.speed[1] = -start;
        flier.color = color;
        self.add(flier, true);
    }

    pub(super) fn end_rod(&mut self, at: Point) {
        let mut flier = self.still(Speck::EndRod, Kind::Rod, at);
        flier.speed = [(); 3].map(|()| self.dice.next_gaussian() * 0.005);
        flier.size *= 0.75;
        flier.pull = 0.0125;
        flier.drag = 0.91;
        flier.solid = false;
        flier.life = 60 + self.dice.next_int_bounded(12);
        self.add(flier, false);
    }

    pub(super) fn portal(&mut self, at: Point, speed: Point) {
        let mut flier = self.still(Speck::Portal, Kind::Portal(at), at);
        flier.speed = speed;
        flier.size = 0.1 * (self.dice.next_float() * 0.2 + 0.5);
        let shade = self.dice.next_float() * 0.6 + 0.4;
        flier.color = [shade * 0.9, shade * 0.3, shade];
        flier.life = (self.roll() * 10.0) as i32 + 40;
        self.add(flier, true);
    }

    pub(super) fn firefly(&mut self, at: Point) {
        let [x, z] = [(); 2].map(|()| 0.5 - self.dice.next_double());
        let mut flier = self.tossed(Speck::Firefly, Kind::Firefly, at, [x, 0.0, z]);
        flier.slow(0.8, 0.8);
        flier.size *= 0.75 * 1.5;
        flier.span = 0.3;
        flier.drag = 0.96;
        flier.lifts = true;
        flier.life = self.dice.next_int_between_inclusive(200, 300);
        flier.alpha = 0.0;
        self.add(flier, true);
    }

    fn suspended(&mut self, set: Speck, at: Point, toward: Option<Point>) -> Flier {
        let at = [at[0], at[1] - 0.125, at[2]];
        let mut flier = match toward {
            Some(toward) => self.tossed(set, Kind::Spore, at, toward),
            None => self.still(set, Kind::Spore, at),
        };
        flier.size *= self.dice.next_float() * 0.6 + if toward.is_some() { 0.6 } else { 0.2 };
        flier.span = 0.01;
        flier.drag = 1.0;
        flier.solid = false;
        flier.life = self.life(16.0);
        flier
    }

    pub(super) fn underwater(&mut self, at: Point) {
        let mut flier = self.suspended(Speck::Ash, at, None);
        flier.color = [0.4, 0.4, 0.7];
        self.add(flier, true);
    }

    pub(super) fn crimson_spore(&mut self, at: Point) {
        let drift = [1.0e-6, 1.0e-4, 1.0e-6].map(|part| self.dice.next_gaussian() * part);
        let mut flier = self.suspended(Speck::Ash, at, Some(drift));
        flier.color = [0.9, 0.4, 0.5];
        self.add(flier, true);
    }

    pub(super) fn warped_spore(&mut self, at: Point) {
        let fall = self.roll() * -1.9 * self.roll() * 0.1;
        let mut flier = self.suspended(Speck::Ash, at, Some([0.0, fall, 0.0]));
        flier.color = [0.1, 0.1, 0.3];
        self.add(flier, true);
    }

    pub(super) fn air_spore(&mut self, at: Point) {
        let mut flier = self.suspended(Speck::Falling, at, Some([0.0, -0.8, 0.0]));
        flier.kind = Kind::AirSpore;
        flier.life = self.dice.next_int_between_inclusive(500, 1000);
        flier.pull = 0.01;
        flier.color = SPORE;
        self.add(flier, true);
    }

    pub(super) fn mote(&mut self, set: Speck, at: Point, push: Point) {
        let mut flier = self.tossed(set, Kind::Mote, at, push);
        flier.slow(0.02, 0.02);
        flier.span = 0.02;
        flier.size *= self.dice.next_float() * 0.6 + 0.5;
        flier.solid = false;
        flier.life = self.life(20.0);
        if set == Speck::Ash {
            flier.color = [self.dice.next_float() * 0.1 + 0.2; 3];
        }
        self.add(flier, true);
    }

    pub(super) fn dust(&mut self, at: Point, color: [f32; 3], scale: f32) {
        let mut flier = self.tossed(Speck::Smoke, Kind::Smoke, at, REST);
        flier.slow(0.1, 0.1);
        flier.size *= 0.75 * scale;
        flier.drag = 0.96;
        flier.lifts = true;
        flier.life = ((self.life(8.0) as f32 * scale) as i32).max(1);
        let shade = self.dice.next_float() * 0.4 + 0.6;
        flier.color = color.map(|part| (self.dice.next_float() * 0.2 + 0.8) * part * shade);
        self.add(flier, false);
    }

    pub(super) fn falling_dust(&mut self, at: Point, color: [f32; 3]) {
        let spin = (self.dice.next_float() - 0.5) * 0.1;
        let mut flier = self.still(Speck::Smoke, Kind::Dust(spin), at);
        flier.size *= 0.675;
        flier.life = ((self.life(32.0) as f32 * 0.9) as i32).max(1);
        flier.roll = [self.dice.next_float() * PI * 2.0; 2];
        flier.color = color;
        self.add(flier, false);
    }

    pub(super) fn bubble(&mut self, at: Point) {
        let mut flier = self.still(Speck::Bubble, Kind::Bubble, at);
        let mut side = || (f64::from(self.dice.next_float()) * 2.0 - 1.0) * 0.02;
        flier.speed = [side(), 0.04 * 0.2 + side(), side()];
        flier.pull = -0.125;
        flier.drag = 0.85;
        flier.span = 0.02;
        flier.size *= self.dice.next_float() * 0.6 + 0.2;
        flier.life = self.life(40.0);
        self.add(flier, true);
    }

    fn burst(&mut self, at: Point) {
        let mut flier = self.still(Speck::BubblePop, Kind::Burst, at);
        flier.life = 4;
        flier.pull = 0.008;
        self.add(flier, false);
    }

    pub(super) fn whirl(&mut self, at: Point) {
        let mut flier = self.still(Speck::Bubble, Kind::Whirl(0.0), at);
        flier.life = (self.roll() * 60.0) as i32 + 30;
        flier.solid = false;
        flier.speed[1] = -0.05;
        flier.span = 0.02;
        flier.size *= self.dice.next_float() * 0.6 + 0.2;
        self.add(flier, true);
    }

    pub(super) fn sulfur_bubble(&mut self, at: Point) {
        let small = 0.02 + 0.02 * self.dice.next_float();
        let kind = Kind::SulfurBubble {
            from: at[1],
            last: at[1],
            small,
        };
        let mut flier = self.still(Speck::SulfurBubble, kind, at);
        let [x, z] = [(); 2].map(|()| (self.roll() * 2.0 - 1.0) * 0.02);
        flier.speed = [x, 0.0, z];
        flier.pull = -0.04;
        flier.drag = 0.85;
        flier.span = 0.02;
        flier.size = small;
        flier.life = i32::MAX;
        self.add(flier, true);
    }

    pub(super) fn geyser(&mut self, source: Spot, depth: i32) {
        let [x, y, z] = source.map(f64::from);
        let at = [x + 0.5, y, z + 0.5];
        let mut flier = self.still(Speck::GeyserPlume, Kind::Geyser(depth), at);
        flier.life = 20;
        self.add(flier, false);
    }

    pub(super) fn gas_cloud(&mut self, source: Spot) {
        let at = source.map(|part| f64::from(part) + 0.5);
        let mut flier = self.still(Speck::Gas, Kind::Cloud, at);
        flier.life = 20;
        self.add(flier, false);
    }

    fn geyser_puff(&mut self, set: Speck, at: Point, depth: i32) {
        let [x, y, z] = at.map(|part| part + (self.roll() - 0.5) * 0.5);
        let base = if set == Speck::GeyserPoof { 2.0 } else { 1.5 };
        let burst = base + 0.25 * f64::from(depth);
        let mut flier = self.tossed(set, Kind::Smoke, [x, y + 0.2, z], REST);
        flier.slow(burst, burst);
        flier.speed[1] = flier.speed[1].abs();
        flier.size *= 0.75 * (3.0 + 0.125 * depth as f32);
        flier.drag = 0.725;
        flier.lifts = true;
        flier.life = (25.0 * (0.8 + 0.2 * self.roll())) as i32;
        self.add(flier, false);
    }

    fn plume(&mut self, at: Point, depth: i32) {
        let [x, z] = [at[0], at[2]].map(|part| part + (self.roll() - 0.5) * 0.2);
        let from = at[1] + self.roll();
        let height = 5 * depth.max(1);
        let push = if depth == 1 { 1.5 } else { 1.0 } * f64::from(height) * 1.45;
        let spread = [(); 2].map(|()| (self.roll() - 0.5) * 0.2);
        let mut flier = self.tossed(Speck::GeyserPlume, Kind::Smoke, [x, from, z], REST);
        let sizes = [2.0, 3.0].map(|base| flier.size * 0.75 * (base + height as f32 / 8.0));
        flier.kind = Kind::Plume {
            from,
            top: from + f64::from(height) - 1.0,
            push,
            spread,
            sizes,
            done: false,
        };
        flier.speed[1] = 0.0;
        flier.size = sizes[0];
        flier.life = height * 5;
        flier.drag = 1.0;
        flier.pull = -push;
        flier.lifts = true;
        self.add(flier, false);
    }

    pub(super) fn mist(&mut self, at: Spot, might: f32) {
        let [x, y, z] = at.map(f64::from);
        let [east, up, south] = [(); 3].map(|()| self.roll());
        let reach = 0.05 + 0.1 * f64::from(might);
        let speed = [
            (self.roll() - 0.5) * reach,
            0.01 + self.roll() * reach / 2.0,
            (self.roll() - 0.5) * reach,
        ];
        let mut flier = self.still(
            Speck::Smoke,
            Kind::Mist,
            [x + east, y + up * 0.3, z + south],
        );
        flier.speed = speed;
        flier.size = 0.2 + (0.2 + 0.4 * might) * self.dice.next_float();
        flier.drag = 0.96;
        flier.solid = false;
        flier.life = MIST_LIFE;
        flier.alpha = 0.3 + 0.3 * might;
        self.add(flier, false);
    }
}
