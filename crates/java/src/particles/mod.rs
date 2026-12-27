mod emit;
mod flier;

use crate::fluids::Spot;
use crate::{BlockEntry, BlockTextures, FluidKind};
use chunker_data::McVersion;
use chunker_worldgen::random::{LegacyRandom, RandomSource};
use flier::{Flier, Kind, Maker, beside, cell, fluid, unit};
use mcseedr_core::{Particle, Seed, Spray};

const TICKS_PER_SECOND: f64 = 20.0;
const MOST_TICKS: f64 = 10.0;
const PICKS: usize = 667;
const REACHES: [i32; 2] = [16, 32];
const MOST: usize = 16_384;
const CROWD: usize = 12_288;
const MOST_AIR_SPORES: usize = 1_000;
const EYE_HEIGHT: f64 = 1.62;

pub type Point = [f64; 3];

#[derive(Debug, Clone, Copy, Default)]
pub struct Moment {
    pub center: Point,
    pub rain: f32,
    pub darkness: i32,
    pub nether: bool,
    pub foam: bool,
}

pub trait Surroundings {
    fn block(&self, at: Spot) -> Option<&BlockEntry>;
    fn light(&self, at: Spot) -> [u8; 2];
    fn tint(&self, at: Spot, entry: &BlockEntry) -> [u8; 3];
    fn drifting(&self, at: Spot) -> Option<(&str, f32)>;
    fn rain_top(&self, x: i32, z: i32) -> Option<i32>;
    fn sources(&self, found: &mut dyn FnMut(Spot, Spray, u8));
}

pub struct Particles {
    tiles: Vec<Vec<u16>>,
    fizzes: bool,
    seed: i64,
    dice: LegacyRandom,
    clock: i64,
    rest: f64,
    all: Vec<Flier>,
}

impl Particles {
    pub fn new(version: McVersion, seed: Seed, textures: Option<&BlockTextures>) -> Self {
        let tiles = textures.map_or_else(Vec::new, |textures| textures.atlas.speck_tiles.clone());
        Self::with_tiles(tiles, version >= McVersion::V26_4, seed.signed())
    }

    fn with_tiles(tiles: Vec<Vec<u16>>, fizzes: bool, seed: i64) -> Self {
        Self {
            tiles,
            fizzes,
            seed,
            dice: LegacyRandom::new(0),
            clock: 0,
            rest: 0.0,
            all: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        let tiles = std::mem::take(&mut self.tiles);
        *self = Self::with_tiles(tiles, self.fizzes, self.seed);
    }

    pub fn advance(&mut self, seconds: f64, moment: &Moment, world: &dyn Surroundings) {
        self.rest = (self.rest + seconds * TICKS_PER_SECOND).min(MOST_TICKS);
        while self.rest >= 1.0 {
            self.rest -= 1.0;
            self.tick(moment, world);
        }
    }

    pub fn tick(&mut self, moment: &Moment, world: &dyn Surroundings) {
        let mut fresh = Vec::new();
        let mut air = Maker {
            world,
            moment,
            tiles: &self.tiles,
            fizzes: self.fizzes,
            dice: &mut self.dice,
            fresh: &mut fresh,
        };
        let (clock, seed) = (self.clock, self.seed);
        world.sources(&mut |at, spray, way| air.steady(at, spray, way, clock, seed));
        air.patter();
        let [x, y, z] = moment.center;
        let from = cell([x, y - EYE_HEIGHT, z]);
        for _ in 0..PICKS {
            for reach in REACHES {
                let at = from.map(|part| {
                    part + air.dice.next_int_bounded(reach) - air.dice.next_int_bounded(reach)
                });
                air.pick(at);
            }
        }
        self.all.retain_mut(|flier| flier.tick(&mut air));
        self.admit(fresh);
        self.clock += 1;
    }

    pub fn burst(
        &mut self,
        [at, struck]: [Point; 2],
        might: f64,
        moment: &Moment,
        world: &dyn Surroundings,
    ) {
        let mut fresh = Vec::new();
        let mut air = Maker {
            world,
            moment,
            tiles: &self.tiles,
            fizzes: self.fizzes,
            dice: &mut self.dice,
            fresh: &mut fresh,
        };
        let spot = cell(struck);
        let struck = [spot, beside(spot, [0, -1, 0])];
        let struck = struck.into_iter().find_map(|at| {
            let entry = world.block(at)?;
            (!entry.air).then_some((fluid(entry), entry.color))
        });
        let Some((liquid, color)) = struck.filter(|(liquid, _)| *liquid != FluidKind::Lava) else {
            return;
        };
        for _ in 0..(might * 60.0) as usize {
            let turn = air.roll() * std::f64::consts::TAU;
            let (east, south) = turn.sin_cos();
            let ring = |far: f64, up: f64| [at[0] + east * far, at[1] + up, at[2] + south * far];
            let out = (0.04 + air.roll() * 0.2) * (0.5 + might * 0.5);
            let up = (0.1 + air.roll() * 0.4) * (0.4 + might * 0.6);
            if liquid == FluidKind::Water {
                air.droplet(ring(0.6, 0.1), [east * out, up, south * out]);
                let (far, deep) = (0.3 + air.roll() * 1.1, air.roll() * 2.2);
                air.bubble([at[0] + east * far, at[1] - deep, at[2] + south * far]);
                continue;
            }
            let color = unit(color);
            air.crumb(ring(0.4, 0.1), [east * out, up * 0.6, south * out], color);
            if air.one_in(2) {
                let push = [east * out * 1.6, 0.02, south * out * 1.6];
                air.cloud_of_dust(ring(0.5, 0.15), push, color);
            }
        }
        self.admit(fresh);
    }

    fn admit(&mut self, fresh: Vec<Flier>) {
        let is_air_spore = |flier: &Flier| flier.kind == Kind::AirSpore;
        let mut spores = self.all.iter().filter(|flier| is_air_spore(flier)).count();
        for flier in fresh {
            let room = MOST.saturating_sub(self.all.len()) as f32 / (MOST - CROWD) as f32;
            if room < 1.0 && self.dice.next_float() >= room * room {
                continue;
            }
            if is_air_spore(&flier) {
                if spores >= MOST_AIR_SPORES {
                    continue;
                }
                spores += 1;
            }
            self.all.push(flier);
        }
    }

    pub fn shown(&self, world: &dyn Surroundings) -> Vec<Particle> {
        let more = self.rest as f32;
        let shown = |flier: &Flier| flier.shown(more, &self.tiles, world);
        self.all.iter().filter_map(shown).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::flier::{Drop, REST, Stage};
    use super::*;
    use crate::{describe_block, model_offset};
    use chunker_data::blocks::{BlockRegistry, BlockState};
    use chunker_data::spawns::SpawnTables;
    use mcseedr_core::{ModelOffset, SPECK_FILES, Speck};
    use std::collections::{BTreeSet, HashMap};

    const MIDDLE: Point = [0.5, 1.0, 0.5];

    #[derive(Default)]
    struct Room {
        blocks: HashMap<Spot, BlockEntry>,
        steady: Vec<(Spot, Spray, u8)>,
        rain_top: Option<i32>,
        drifting: Option<(&'static str, f32)>,
    }

    impl Surroundings for Room {
        fn block(&self, at: Spot) -> Option<&BlockEntry> {
            self.blocks.get(&at)
        }

        fn light(&self, _: Spot) -> [u8; 2] {
            [15, 0]
        }

        fn tint(&self, _: Spot, entry: &BlockEntry) -> [u8; 3] {
            entry.fixed_tint
        }

        fn drifting(&self, _: Spot) -> Option<(&str, f32)> {
            self.drifting
        }

        fn rain_top(&self, _: i32, _: i32) -> Option<i32> {
            self.rain_top
        }

        fn sources(&self, found: &mut dyn FnMut(Spot, Spray, u8)) {
            for (at, spray, way) in &self.steady {
                found(*at, *spray, *way);
            }
        }
    }

    fn room(blocks: impl IntoIterator<Item = (Spot, &'static str)>) -> Room {
        let registry = BlockRegistry::for_version(McVersion::LATEST);
        let shapes = SpawnTables::for_blocks(&registry);
        let mut known = HashMap::new();
        let mut room = Room::default();
        for (at, name) in blocks {
            let entry = known.entry(name).or_insert_with(|| {
                let state = registry.parse_state_str(name).expect(name);
                describe_block(&registry, &shapes, state, None, &mut Vec::new())
            });
            if entry.spray.is_steady() {
                room.steady.push((at, entry.spray, entry.way as u8));
            }
            room.blocks.insert(at, entry.clone());
        }
        room
    }

    fn sheet(y: i32, name: &'static str) -> impl Iterator<Item = (Spot, &'static str)> {
        (-20..=20).flat_map(move |x| (-20..=20).map(move |z| ([x, y, z], name)))
    }

    fn particles() -> Particles {
        let tiles = (0..SPECK_FILES.len() as u16).map(|set| vec![set; 8]);
        Particles::with_tiles(tiles.collect(), true, 0)
    }

    fn moment() -> Moment {
        Moment {
            center: MIDDLE,
            ..Moment::default()
        }
    }

    fn make(world: &Room, moment: &Moment, maker: impl FnOnce(&mut Maker)) -> Particles {
        let mut made = particles();
        let mut fresh = Vec::new();
        maker(&mut Maker {
            world,
            moment,
            tiles: &made.tiles,
            fizzes: made.fizzes,
            dice: &mut made.dice,
            fresh: &mut fresh,
        });
        made.all = fresh;
        made
    }

    fn sets(particles: &Particles) -> BTreeSet<u8> {
        particles.all.iter().map(|flier| flier.set as u8).collect()
    }

    fn after(world: &Room, moment: &Moment, ticks: usize) -> Particles {
        let mut made = particles();
        (0..ticks).for_each(|_| made.tick(moment, world));
        made
    }

    #[test]
    fn what_was_struck_decides_what_flies_up() {
        let thrown = |name: &'static str| {
            let world = room(sheet(0, name));
            let mut made = particles();
            made.burst([MIDDLE; 2], 1.0, &moment(), &world);
            sets(&made)
        };
        assert_eq!(thrown("stone"), BTreeSet::from([Speck::Smoke as u8]));
        assert!(thrown("water").contains(&(Speck::Bubble as u8)));
        assert!(thrown("lava").is_empty());
        let mut made = particles();
        made.burst([MIDDLE; 2], 1.0, &moment(), &Room::default());
        assert!(made.all.is_empty());
    }

    #[test]
    fn walls_and_ceilings_stop_particles() {
        let world = room(sheet(5, "stone").chain((0..5).map(|y| ([2, y, 0], "stone"))));
        let moment = moment();
        let mut smoke = make(&world, &moment, |air| {
            (0..50).for_each(|_| air.campfire_smoke(MIDDLE, false));
        });
        (0..70).for_each(|_| smoke.tick(&moment, &world));
        assert_eq!(smoke.all.len(), 50);
        let resting: Vec<Point> = smoke.all.iter().map(|flier| flier.at).collect();
        assert!(resting.iter().all(|[_, y, _]| (y - 4.75).abs() < 1.0e-6));
        smoke.tick(&moment, &world);
        assert!(smoke.all.iter().map(|flier| flier.at).eq(resting));

        let mut puffs = make(&world, &moment, |air| {
            (0..50).for_each(|_| air.smoke(MIDDLE, [0.6, 0.0, 0.0], 4.0));
        });
        (0..8).for_each(|_| puffs.tick(&moment, &world));
        assert!(!puffs.all.is_empty());
        for puff in &puffs.all {
            assert!((puff.at[0] - 1.9).abs() < 1.0e-6, "{:?}", puff.at);
            assert_eq!(puff.speed[0], 0.0);
        }
    }

    #[test]
    fn drips_hang_fall_and_splash_on_what_is_below() {
        let moment = moment();
        for (floor, height) in [("stone", 1.0), ("stone_slab[type=bottom]", 0.5)] {
            let world = room(sheet(0, floor));
            let mut drip = make(&world, &moment, |air| {
                air.drip(Drop::Water, Stage::Hanging, [0.5, 3.0, 0.5]);
            });
            (0..40).for_each(|_| drip.tick(&moment, &world));
            assert_eq!(drip.all[0].kind, Kind::Drip(Drop::Water, Stage::Hanging));
            assert!(drip.all[0].at[1] > 2.9);
            drip.tick(&moment, &world);
            assert_eq!(drip.all[0].kind, Kind::Drip(Drop::Water, Stage::Falling));
            let mut lowest = f64::MAX;
            while sets(&drip).contains(&(Speck::Falling as u8)) {
                lowest = drip.all[0].at[1];
                drip.tick(&moment, &world);
            }
            assert!(lowest > height);
            assert_eq!(drip.all[0].kind, Kind::Splash);
            assert!((drip.all[0].at[1] - height).abs() < 1.0e-6);
        }
    }

    #[test]
    fn bubbles_rise_to_the_surface_and_pop() {
        let world = room((0..3).flat_map(|y| sheet(y, "water[level=0]")));
        let moment = moment();
        let mut bubbles = make(&world, &moment, |air| {
            (0..200).for_each(|_| air.bubble([0.5, 0.1, 0.5]));
        });
        let mut popped = false;
        for _ in 0..120 {
            bubbles.tick(&moment, &world);
            for flier in &bubbles.all {
                popped |= flier.kind == Kind::Burst;
                assert!(flier.kind != Kind::Bubble || flier.at[1] < 3.0);
            }
        }
        assert!(popped);
        assert!(!sets(&bubbles).contains(&(Speck::Bubble as u8)));
    }

    #[test]
    fn only_campfire_smoke_and_geysers_show_beyond_32_blocks() {
        let world = Room::default();
        let made = make(&world, &moment(), |air| {
            air.smoke([32.0, 1.0, 0.5], REST, 1.0);
            air.smoke([33.0, 1.0, 0.5], REST, 1.0);
            air.campfire_smoke([300.0, 1.0, 0.5], true);
        });
        let kept: Vec<Speck> = made.all.iter().map(|flier| flier.set).collect();
        assert_eq!(kept, [Speck::Smoke, Speck::Campfire]);
    }

    #[test]
    fn leaves_drip_only_in_rain_and_not_onto_a_covered_top() {
        let hanging = |world: &Room, rain: f32| {
            let moment = Moment { rain, ..moment() };
            let made = after(world, &moment, 60);
            made.all.iter().any(|flier| flier.set == Speck::Hanging)
        };
        let mut open = room(sheet(3, "oak_leaves"));
        open.rain_top = Some(4);
        assert!(hanging(&open, 1.0));
        assert!(!hanging(&open, 0.0));
        let mut sheltered = room(sheet(3, "oak_leaves"));
        sheltered.rain_top = Some(9);
        assert!(!hanging(&sheltered, 1.0));
        let mut covered = room(sheet(3, "oak_leaves").chain(sheet(2, "stone")));
        covered.rain_top = Some(4);
        assert!(!hanging(&covered, 1.0));
    }

    #[test]
    fn every_light_burns_with_its_own_flame() {
        for (torch, flame) in [
            ("torch", Some(Speck::Flame)),
            ("soul_torch", Some(Speck::SoulFlame)),
            ("copper_torch", Some(Speck::CopperFlame)),
            ("soul_wall_torch[facing=east]", Some(Speck::SoulFlame)),
            ("redstone_torch", None),
        ] {
            let made = after(&room([([0, 0, 0], torch)]), &moment(), 60);
            let wanted = [Some(Speck::Smoke), flame].into_iter().flatten();
            let wanted: BTreeSet<u8> = wanted.map(|set| set as u8).collect();
            assert_eq!(sets(&made), wanted, "{torch}");
        }
    }

    #[test]
    fn blocks_and_biomes_send_out_their_own_particles() {
        for (block, set) in [
            ("nether_portal[axis=x]", Speck::Portal),
            ("ender_chest", Speck::Portal),
            ("end_rod", Speck::EndRod),
            ("lava[level=0]", Speck::Lava),
            ("soul_campfire[lit=true]", Speck::Campfire),
            ("cherry_leaves", Speck::CherryLeaf),
            ("spore_blossom", Speck::Falling),
        ] {
            let made = after(&room(sheet(0, block)), &moment(), 40);
            assert!(sets(&made).contains(&(set as u8)), "{block}");
        }
        for (mote, chance) in [("minecraft:white_ash", 0.118), ("crimson_spore", 0.025)] {
            let world = Room {
                drifting: Some((mote, chance)),
                ..Room::default()
            };
            let made = after(&world, &moment(), 40);
            assert!(made.all.len() > 500, "{mote}: {}", made.all.len());
        }
    }

    #[test]
    fn a_waterfall_sprays_beside_its_foot() {
        let spray = |foam: bool, walls: bool| {
            let fall = (1..4).map(|y| ([0, y, 0], "water[level=8]"));
            let shaft = [[1, 1, 0], [-1, 1, 0], [0, 1, 1], [0, 1, -1]].map(|at| (at, "stone"));
            let shaft = shaft.into_iter().filter(|_| walls);
            let mut world = room(sheet(0, "stone").chain(fall).chain(shaft));
            world.steady.push(([0, 1, 0], Spray::Waterfall, 2));
            let moment = Moment { foam, ..moment() };
            let mut made = after(&world, &moment, 60);
            made.all.retain(|flier| flier.kind == Kind::Splash);
            made.all
        };
        let drops = spray(true, false);
        assert!(drops.len() > 5, "{}", drops.len());
        let beside = |[x, _, z]: Point| (x - 0.5).abs().max((z - 0.5).abs()) > 0.5;
        assert!(drops.iter().all(|drop| beside(drop.at)));
        assert!(spray(false, false).is_empty());
        assert!(spray(true, true).is_empty());
    }

    #[test]
    fn the_same_start_gives_the_same_picture() {
        let world = room(sheet(0, "lava[level=0]").chain([([0, 1, 0], "torch")]));
        let picture = |mut made: Particles| {
            made.clear();
            (0..80).for_each(|_| made.tick(&moment(), &world));
            made.shown(&world)
        };
        let first = picture(particles());
        assert!(!first.is_empty());
        assert_eq!(first, picture(after(&world, &moment(), 7)));
    }

    #[test]
    fn a_full_sky_takes_no_more_particles() {
        let world = Room::default();
        let crowd = |count: usize| {
            let mut made = make(&world, &moment(), |air| {
                (0..count).for_each(|_| air.campfire_smoke(MIDDLE, false));
            });
            let fresh = made.all[..1000].to_vec();
            made.admit(fresh);
            made.all.len() - count
        };
        assert_eq!(crowd(CROWD - 1000), 1000);
        assert!((150..350).contains(&crowd(CROWD + 2048)));
        assert_eq!(crowd(MOST), 0);
    }

    #[test]
    fn shapes_move_with_the_blocks_that_stand_off_centre() {
        for &version in McVersion::ALL {
            let registry = BlockRegistry::for_version(version);
            let shapes = SpawnTables::for_version(version);
            for id in 0..registry.state_count() {
                let state = BlockState(id as u16);
                let (boxes, offset) = shapes.collision(state);
                let name = registry.block_info_of(state).name.path();
                let moves = model_offset(name) != ModelOffset::None;
                assert!(
                    boxes.is_empty() || moves == (offset > 0.0),
                    "{version:?} {name}"
                );
            }
        }
    }
}
