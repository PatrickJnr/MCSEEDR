use super::flier::{
    Drop, Maker, RED, REST, Stage, WHITE, apart, beside, cell, fluid, is_air, is_source,
    rest_height, unit,
};
use super::{Point, Spot};
use crate::{BlockEntry, FluidKind};
use chunker_worldgen::random::{RandomSource, XoroshiroRandom};
use mcseedr_core::{FACE_STEPS, FLUID_FALLING, Speck, Spray, TRAIT_FULL_COLLISION};

const UP: usize = 2;
const DOWN: usize = 3;
const SIDES: [usize; 4] = [0, 1, 4, 5];
const FULL: i8 = 32;
const LEAF_SETS: [(Speck, f32); 7] = [
    (Speck::Leaf, 0.01),
    (Speck::CherryLeaf, 0.1),
    (Speck::PaleOakLeaf, 0.02),
    (Speck::RedPoplarLeaf, 0.01),
    (Speck::OrangePoplarLeaf, 0.01),
    (Speck::YellowPoplarLeaf, 0.01),
    (Speck::Leaf, 0.01),
];
const AZALEA: [u8; 3] = [112, 146, 45];
const SAND: [[u8; 3]; 3] = [[0xdb, 0xd3, 0xa0], [0xa9, 0x58, 0x21], [0x80, 0x7c, 0x7b]];
const GEYSER_SALT: i64 = -904_011_478;
const DORMANT: u16 = 2;
const ERUPTING: u16 = 3;
const CONTINUOUS: u16 = 4;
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

fn step(face: usize) -> Point {
    FACE_STEPS[face].map(f64::from)
}

fn has_full_top(entry: &BlockEntry) -> bool {
    let full = |edges: &[i8; 6]| edges[0] == 0 && edges[2] == 0 && edges[3..] == [FULL; 3];
    entry.boxes.iter().any(full)
}

impl Maker<'_> {
    pub(super) fn pick(&mut self, at: Spot) {
        let world = self.world;
        let entry = world.block(at);
        if let Some(entry) = entry.filter(|entry| !entry.air) {
            self.animate(at, entry);
            let kind = fluid(entry);
            if kind != FluidKind::None {
                self.stir(at, entry, kind);
                if self.one_in(10) {
                    self.leak(at, entry, kind);
                }
            }
            if entry.traits.flags & TRAIT_FULL_COLLISION != 0 {
                return;
            }
        }
        if let Some((name, chance)) = world.drifting(at)
            && self.dice.next_float() <= chance
        {
            let spot = self.inside(at);
            match name.strip_prefix("minecraft:").unwrap_or(name) {
                "ash" => self.ash(spot, false),
                "white_ash" => self.ash(spot, true),
                "crimson_spore" => self.crimson_spore(spot),
                "warped_spore" => self.warped_spore(spot),
                _ => {}
            }
        }
    }

    fn next(&self, at: Spot, face: usize) -> Option<&BlockEntry> {
        self.world.block(beside(at, FACE_STEPS[face]))
    }

    fn is_sturdy(&self, at: Spot, face: usize) -> bool {
        self.next(at, face)
            .is_some_and(|entry| entry.sturdy & 1 << (face ^ 1) != 0)
    }

    fn below(&mut self, [x, y, z]: Spot) -> Point {
        let [east, south] = [(); 2].map(|()| self.dice.next_double());
        [
            f64::from(x) + east,
            f64::from(y) - 0.05,
            f64::from(z) + south,
        ]
    }

    fn animate(&mut self, at: Spot, entry: &BlockEntry) {
        let way = usize::from(entry.way);
        let from: Point = at.map(f64::from);
        let on = |[x, y, z]: Point| [from[0] + x, from[1] + y, from[2] + z];
        let tip = |toward: Point| {
            let [x, y, z] = toward;
            on([0.5 - 0.27 * x, 0.7 + 0.22 * (1.0 - y), 0.5 - 0.27 * z])
        };
        match entry.spray {
            Spray::None
            | Spray::SoulCampfire
            | Spray::Spawner
            | Spray::TrialSpawner
            | Spray::Vault
            | Spray::Waterfall => {}
            Spray::Torch | Spray::SoulTorch | Spray::CopperTorch => {
                let set = match entry.spray {
                    Spray::SoulTorch => Speck::SoulFlame,
                    Spray::CopperTorch => Speck::CopperFlame,
                    _ => Speck::Flame,
                };
                let tip = tip(step(way));
                self.smoke(tip, REST, 1.0);
                self.flame(set, tip, 1.0);
            }
            Spray::RedstoneTorch => {
                let tip = tip(step(way)).map(|part| part + (self.dice.next_double() - 0.5) * 0.2);
                self.dust(tip, RED, 1.0);
            }
            Spray::RedstoneWire => {
                let color = unit(entry.fixed_tint);
                for (index, side) in SIDES.into_iter().enumerate() {
                    let reach = match way >> (index * 2) & 3 {
                        0 => 0.3,
                        1 => 0.5,
                        _ => {
                            self.wire(from, color, side, UP, [-0.5, 0.5]);
                            0.5
                        }
                    };
                    self.wire(from, color, DOWN, side, [0.0, reach]);
                }
            }
            Spray::Repeater => {
                let back = self.dice.next_bool();
                let along = if back {
                    (way >> 3) as f64 * 2.0 - 1.0
                } else {
                    -5.0
                } / 16.0;
                let [x, _, z] = step(way & 7);
                let [east, up, south] = [(); 3].map(|()| (self.dice.next_double() - 0.5) * 0.2);
                let spot = [0.5 + east + along * x, 0.4 + up, 0.5 + south + along * z];
                self.dust(on(spot), RED, 1.0);
            }
            Spray::Lever => {
                if self.dice.next_float() < 0.25 {
                    let [facing, held] = [step(way & 7), step(way >> 3)];
                    let spot = [0, 1, 2].map(|axis| 0.5 - 0.1 * facing[axis] - 0.2 * held[axis]);
                    self.dust(on(spot), RED, 0.5);
                }
            }
            Spray::Candle => {
                for wick in WICKS[way.clamp(1, 4) - 1] {
                    let spot = on(wick.map(|part| part / 16.0));
                    if self.dice.next_float() < 0.3 {
                        self.smoke(spot, REST, 1.0);
                    }
                    self.flame(Speck::Flame, spot, 0.5);
                }
            }
            Spray::Campfire => {
                if self.one_in(5) {
                    self.lava_pop(on([0.5; 3]));
                }
            }
            Spray::Fire | Spray::SoulFire => self.burn(at, entry.spray == Spray::SoulFire),
            Spray::BrewingStand => {
                let [x, y, z] = [(); 3].map(|()| self.roll());
                let spot = [0.4 + x * 0.2, 0.7 + y * 0.3, 0.4 + z * 0.2];
                self.smoke(on(spot), REST, 1.0);
            }
            Spray::EndRod => {
                if self.one_in(5) {
                    let ahead = step(way);
                    let out = 0.4 - (self.roll() + self.roll()) * 0.4;
                    let spot = ahead.map(|part| 0.55 - self.roll() * 0.1 + part * out);
                    self.end_rod(on(spot));
                }
            }
            Spray::EnderChest => {
                for _ in 0..3 {
                    let [x, z] = [(); 2].map(|()| self.side());
                    let spot = [0.5 + 0.25 * x, self.roll(), 0.5 + 0.25 * z];
                    let up = (self.roll() - 0.5) * 0.125;
                    let speed = [self.roll() * x, up, self.roll() * z];
                    self.portal(on(spot), speed);
                }
            }
            Spray::NetherPortal => {
                let is_portal = |entry: Option<&BlockEntry>| {
                    entry.is_some_and(|entry| entry.spray == Spray::NetherPortal)
                };
                let across = is_portal(self.next(at, 0)) || is_portal(self.next(at, 1));
                for _ in 0..4 {
                    self.portal_side(at, if across { 2 } else { 0 });
                }
            }
            Spray::EndPortal => {
                let [x, _, z] = self.inside(at);
                self.smoke([x, from[1] + 0.8, z], REST, 1.0);
            }
            Spray::EndGateway => {
                let hidden = |face: &usize| {
                    let entry = self.next(at, *face);
                    entry.is_some_and(|entry| entry.traits.occlusion & 1 << (face ^ 1) != 0)
                };
                let shown = (0..FACE_STEPS.len()).filter(|face| !hidden(face)).count();
                for _ in 0..shown {
                    let axis = if self.dice.next_bool() { 2 } else { 0 };
                    self.portal_side(at, axis);
                }
            }
            Spray::FireflyBush => {
                let [sky, near] = self.world.light(at).map(i32::from);
                let bright = near.max(sky - self.moment.darkness);
                if bright <= 13 && self.dice.next_double() <= 0.7 {
                    let [x, y, z] = [(); 3].map(|()| self.dice.next_double());
                    self.firefly(on([x * 10.0 - 5.0, y * 5.0, z * 10.0 - 5.0]));
                }
            }
            Spray::SporeBlossom => {
                let [x, _, z] = self.inside(at);
                self.drip(Drop::Spore, Stage::Falling, [x, from[1] + 0.7, z]);
                for _ in 0..14 {
                    let [x, z] = [(); 2].map(|()| self.dice.next_int_between_inclusive(-10, 10));
                    let spot = beside(at, [x, -self.dice.next_int_bounded(10), z]);
                    let entry = self.world.block(spot);
                    if entry.is_none_or(|entry| entry.traits.flags & TRAIT_FULL_COLLISION == 0) {
                        let spot = self.inside(spot);
                        self.air_spore(spot);
                    }
                }
            }
            Spray::Mycelium => {
                if self.one_in(10) {
                    let [x, _, z] = self.inside(at);
                    self.mote(Speck::Ash, [x, from[1] + 1.1, z], REST);
                }
            }
            Spray::CryingObsidian => {
                if self.one_in(5) {
                    let face = self.dice.next_int_bounded(6) as usize;
                    if face != UP && !self.is_sturdy(at, face) {
                        let ahead = step(face);
                        let spot = ahead.map(|part| match part {
                            0.0 => self.dice.next_double(),
                            part => 0.5 + part * 0.6,
                        });
                        self.drip(Drop::Tear, Stage::Hanging, on(spot));
                    }
                }
            }
            Spray::WetSponge => {
                let face = self.dice.next_int_bounded(6) as usize;
                if face != UP && !self.is_sturdy(at, face) {
                    let [x, y, z] = [(); 3].map(|()| self.dice.next_double());
                    let spot = match face {
                        DOWN => [x, -0.05, z],
                        0 => [1.1, y * 0.8, z],
                        1 => [0.05, y * 0.8, z],
                        4 => [x, y * 0.8, 1.1],
                        _ => [x, y * 0.8, 0.05],
                    };
                    self.drip(Drop::Water, Stage::Hanging, on(spot));
                }
            }
            Spray::DriedGhast => {
                if self.one_in(6) {
                    if entry.way == 0 {
                        self.white_smoke(on([0.5; 3]), [0.0, 0.02, 0.0]);
                    } else {
                        let [x, z] = [(); 2].map(|()| (self.roll() * 2.0 - 1.0) / 3.0);
                        let push = [0.0, self.roll(), 0.0];
                        self.mote(Speck::Glint, on([0.5 + x, 0.9, 0.5 + z]), push);
                    }
                }
            }
            Spray::Stalactite | Spray::Icicle => {
                let [x, _, z] = entry.traits.offset.at(at[0], at[2]).map(f64::from);
                let spot = on([0.5 + x, 0.25, 0.5 + z]);
                let luck = self.dice.next_float();
                if entry.spray == Spray::Icicle {
                    if luck <= 0.02 {
                        self.falling_dust(spot, WHITE);
                    }
                } else if luck <= 0.12
                    && let Some((drop, still)) = self.above_stalactite(at)
                    && (still || luck < 0.02)
                {
                    self.drip(drop, Stage::Hanging, spot);
                }
            }
            Spray::Dust => {
                if self.one_in(16) && self.next(at, DOWN).is_none_or(|entry| entry.free) {
                    let color = match way {
                        0 => entry.color,
                        kind => SAND[(kind - 1) % SAND.len()],
                    };
                    let spot = self.below(at);
                    self.falling_dust(spot, unit(color));
                }
            }
            Spray::Leaves => self.shed(at, entry),
            Spray::BubbleColumn => {
                if way == 1 {
                    self.whirl(on([0.5, 0.8, 0.0]));
                } else {
                    self.bubble(on([0.5, 0.0, 0.5]));
                    let spot = self.inside(at);
                    self.bubble(spot);
                }
            }
            Spray::PotentSulfur => {
                let above = beside(at, FACE_STEPS[UP]);
                if is_source(self.world.block(above), FluidKind::Water) {
                    for _ in 0..2 {
                        let spot = self.inside(above);
                        self.sulfur_bubble(spot);
                    }
                }
            }
        }
    }

    fn side(&mut self) -> f64 {
        if self.dice.next_bool() { 1.0 } else { -1.0 }
    }

    fn portal_side(&mut self, at: Spot, axis: usize) {
        let mut spot = self.inside(at);
        let mut speed = [(); 3].map(|()| (self.roll() - 0.5) * 0.5);
        let side = self.side();
        spot[axis] = f64::from(at[axis]) + 0.5 + 0.25 * side;
        speed[axis] = self.roll() * 2.0 * side;
        self.portal(spot, speed);
    }

    fn wire(
        &mut self,
        from: Point,
        color: [f32; 3],
        side: usize,
        along: usize,
        [near, far]: [f64; 2],
    ) {
        if self.roll() < 0.2 * (far - near) {
            let place = near + (far - near) * self.roll();
            let [side, along] = [step(side), step(along)];
            let spot = std::array::from_fn(|axis| {
                from[axis] + 0.5 + 0.4375 * side[axis] + place * along[axis]
            });
            self.dust(spot, color, 1.0);
        }
    }

    fn burn(&mut self, at: Spot, soul: bool) {
        let burns = |entry: Option<&BlockEntry>| entry.is_some_and(|entry| entry.burns);
        if soul || self.is_sturdy(at, DOWN) || burns(self.next(at, DOWN)) {
            for _ in 0..3 {
                let [x, y, z] = self.inside(at);
                let floor = f64::from(at[1]);
                self.smoke([x, floor + 0.5 + (y - floor) * 0.5, z], REST, 2.5);
            }
            return;
        }
        for face in [1, 0, 5, 4, UP] {
            if burns(self.next(at, face)) {
                for _ in 0..2 {
                    let mut spot = self.inside(at);
                    let depth = self.dice.next_double() * 0.1;
                    let [axis, low] = [face / 2, face % 2];
                    let edge = f64::from(at[axis]);
                    spot[axis] = edge + if low == 1 { depth } else { 1.0 - depth };
                    self.smoke(spot, REST, 2.5);
                }
            }
        }
    }

    fn above_stalactite(&self, at: Spot) -> Option<(Drop, bool)> {
        let spike = |entry: &BlockEntry| entry.name.ends_with(":pointed_dripstone");
        let up = |height| self.world.block(beside(at, [0, height, 0]));
        let root = (1..11).find(|height| !up(*height).is_some_and(spike))?;
        let above = up(root + 1);
        let nether = self.moment.nether;
        if !nether && above.is_some_and(|entry| entry.name.ends_with(":mud")) {
            return Some((Drop::Water, true));
        }
        let kind = above.map_or(FluidKind::None, fluid);
        let drop = match kind {
            FluidKind::Lava => Drop::Lava,
            FluidKind::None if nether => Drop::Lava,
            FluidKind::None | FluidKind::Water => Drop::Water,
        };
        Some((drop, kind != FluidKind::None && is_source(above, kind)))
    }

    fn shed(&mut self, at: Spot, entry: &BlockEntry) {
        let world = self.world;
        let under = self.next(at, DOWN);
        let covered = under.is_some_and(|under| under.traits.occlusion & 1 << UP != 0);
        let roofed = under.is_some_and(has_full_top);
        let above = beside(at, FACE_STEPS[UP]);
        if !covered && self.is_rained_on(above) && self.one_in(15) {
            let spot = self.below(at);
            self.drip(Drop::Water, Stage::Hanging, spot);
        }
        let way = usize::from(entry.way) % LEAF_SETS.len();
        let (set, chance) = LEAF_SETS[way];
        if self.dice.next_float() < chance && !roofed {
            let color = match way {
                0 => unit(world.tint(at, entry)),
                6 => unit(AZALEA),
                _ => WHITE,
            };
            let spot = self.below(at);
            self.leaf(set, spot, color);
        }
    }

    fn is_rained_on(&self, at: Spot) -> bool {
        self.moment.rain > 0.2
            && self.world.light(at)[0] == 15
            && self
                .world
                .rain_top(at[0], at[2])
                .is_some_and(|top| top <= at[1])
    }

    fn stir(&mut self, at: Spot, entry: &BlockEntry, kind: FluidKind) {
        if kind == FluidKind::Lava {
            if is_air(self.next(at, UP)) && self.one_in(100) {
                let [x, _, z] = self.inside(at);
                self.lava_pop([x, f64::from(at[1]) + 1.0, z]);
            }
            return;
        }
        let level = entry.traits.fluid_level;
        if (level & FLUID_FALLING != 0 || is_source(Some(entry), kind)) && self.one_in(10) {
            let spot = self.inside(at);
            self.underwater(spot);
        }
    }

    fn leak(&mut self, at: Spot, entry: &BlockEntry, kind: FluidKind) {
        let spot = beside(at, FACE_STEPS[DOWN]);
        let world = self.world;
        let under = world.block(spot);
        if under.is_some_and(|under| fluid(under) != FluidKind::None) {
            return;
        }
        let boxes = under.map_or(&[][..], |under| &under.boxes);
        let edge = |edges: &[[i8; 6]], edge: usize| {
            let parts = edges.iter().map(|edges| edges[edge]);
            let found = if edge < 3 { parts.min() } else { parts.max() };
            found.map(|part| f64::from(part) / f64::from(FULL))
        };
        let [mut low, mut high] = [[0.0; 2], [1.0; 2]];
        let height;
        if edge(boxes, 4).is_none_or(|top| top < 1.0) {
            if entry.sturdy & 1 << DOWN == 0 {
                return;
            }
            height = 0.95;
        } else {
            if under.is_some_and(|under| under.name.ends_with("glass")) {
                return;
            }
            let bottom = edge(boxes, 1).unwrap_or(0.0);
            if bottom <= 0.0 {
                let deeper = world.block(beside(spot, FACE_STEPS[DOWN]));
                let boxes = deeper.map_or(&[][..], |deeper| &deeper.boxes);
                let dry = deeper.is_none_or(|deeper| fluid(deeper) == FluidKind::None);
                if !dry || edge(boxes, 4).is_some_and(|top| top >= 1.0) {
                    return;
                }
            }
            height = bottom.max(0.0) - 0.05;
            low = [0, 2].map(|side| edge(boxes, side).unwrap_or(0.0));
            high = [3, 5].map(|side| edge(boxes, side).unwrap_or(1.0));
        }
        let [east, south] =
            [0, 1].map(|axis| low[axis] + (high[axis] - low[axis]) * self.dice.next_double());
        let [x, y, z] = spot.map(f64::from);
        let drop = if kind == FluidKind::Lava {
            Drop::Lava
        } else {
            Drop::Water
        };
        self.drip(drop, Stage::Hanging, [x + east, y + height, z + south]);
    }

    pub(super) fn steady(&mut self, at: Spot, spray: Spray, way: u8, clock: i64, seed: i64) {
        let from = at.map(f64::from);
        match spray {
            Spray::Campfire | Spray::SoulCampfire => {
                if self.dice.next_float() < 0.11 {
                    let signal = self.world.block(at).is_some_and(|entry| entry.way == 1);
                    for _ in 0..2 + self.dice.next_int_bounded(2) {
                        let [x, z] = [(); 2].map(|()| self.dice.next_double() / 3.0 * self.side());
                        let up = self.dice.next_double() + self.dice.next_double();
                        let spot = [from[0] + 0.5 + x, from[1] + up, from[2] + 0.5 + z];
                        self.campfire_smoke(spot, signal);
                    }
                }
            }
            Spray::Spawner => {
                let middle = from.map(|part| part + 0.5);
                if apart(middle, self.moment.center) < 256.0 {
                    let spot = self.inside(at);
                    self.smoke(spot, REST, 1.0);
                    self.flame(Speck::Flame, spot, 1.0);
                }
            }
            Spray::TrialSpawner => {
                if self.dice.next_bool() {
                    let spot = from.map(|part| part + 0.5 + (self.roll() - 0.5) * 0.9);
                    self.flame(Speck::Flame, spot, 0.5);
                }
            }
            Spray::Vault => {
                if self.dice.next_bool() {
                    let [x, y, z] = [(); 3].map(|()| self.dice.next_double());
                    let spot = [0.1 + x * 0.8, 0.25 + y * 0.5, 0.1 + z * 0.8];
                    self.smoke([0, 1, 2].map(|axis| from[axis] + spot[axis]), REST, 1.0);
                }
            }
            Spray::PotentSulfur => self.simmer(at, clock, seed),
            Spray::Waterfall => self.churn(at, way),
            _ => {}
        }
    }

    fn churn(&mut self, at: Spot, height: u8) {
        const REACH: f64 = 4096.0;
        let from = at.map(f64::from);
        if !self.moment.foam || apart(from, self.moment.center) > REACH {
            return;
        }
        let face = SIDES[self.dice.next_int_bounded(4) as usize];
        if is_air(self.next(at, face)) {
            let out = step(face);
            let away = 0.55 + self.roll() * 0.2;
            let along = self.roll() - 0.5;
            let [x, z] =
                [0, 2].map(|axis| from[axis] + 0.5 + out[axis] * away + out[2 - axis] * along);
            self.splash([x, from[1] + 0.05, z], 0.04);
        }
        if height > 0 && self.roll() < 0.12 {
            self.mist(at, f32::from(height) / 15.0);
        }
    }

    fn simmer(&mut self, at: Spot, clock: i64, seed: i64) {
        if clock % 20 != 0 {
            return;
        }
        let world = self.world;
        let up = |height| beside(at, [0, height, 0]);
        let wet = |height: &i32| is_source(world.block(up(*height)), FluidKind::Water);
        let Some(height) = (1..=5).find(|height| !wet(height)) else {
            return;
        };
        if !world
            .block(up(height))
            .is_none_or(|entry| entry.boxes.is_empty())
        {
            return;
        }
        let depth = height - 1;
        let state = world.block(at).map_or(0, |entry| entry.way);
        let erupts = match state {
            DORMANT | ERUPTING => {
                let [x, y, z] = at;
                let dice = || {
                    let mut root = XoroshiroRandom::new(seed ^ GEYSER_SALT);
                    root.fork_positional().at(x, y, z)
                };
                let rest = 10 * (depth - 1) + dice().next_int_between_inclusive(15, 30);
                let mut dice = dice();
                dice.next_int();
                let burst = depth - 1 + dice.next_int_between_inclusive(1, 2);
                let second = clock / 20 % i64::from(rest + burst);
                (i64::from(rest) - 1..i64::from(rest + burst) - 1).contains(&second)
            }
            state => state == CONTINUOUS,
        };
        if erupts {
            self.geyser(up(height), depth);
        } else {
            self.gas_cloud(up(height));
        }
    }

    pub(super) fn patter(&mut self) {
        const REACH: i32 = 10;
        let side = REACH * 2 + 1;
        let drops = 0.225 * (side * side) as f32 * self.moment.rain * self.moment.rain;
        let middle = cell(self.moment.center);
        for _ in 0..drops as i32 {
            let [x, z] =
                [middle[0], middle[2]].map(|part| part + self.dice.next_int_bounded(side) - REACH);
            let Some(top) = self.world.rain_top(x, z) else {
                continue;
            };
            if (top - middle[1]).abs() > REACH {
                continue;
            }
            let ground = [x, top - 1, z];
            let part = [(); 2].map(|()| self.dice.next_double());
            let height = rest_height(self.world, ground, part);
            let [x, y, z] = ground.map(f64::from);
            let spot = [x + part[0], y + height, z + part[1]];
            let hot = self.world.block(ground).is_some_and(|entry| {
                fluid(entry) == FluidKind::Lava
                    || matches!(entry.spray, Spray::Campfire | Spray::SoulCampfire)
                    || entry.name.ends_with(":magma_block")
            });
            if hot {
                self.smoke(spot, REST, 1.0);
            } else {
                self.splash(spot, 0.06);
            }
        }
    }
}
