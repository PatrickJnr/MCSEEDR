use chunker_data::blocks::{BlockFlags, BlockRegistry, BlockState};
use chunker_worldgen::chunk::ProtoChunk;
use rustc_hash::{FxHashMap, FxHashSet};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

const DOWN: usize = 0;
const UP: usize = 1;
const SIDES: [(usize, i32, i32); 4] = [(2, 0, -1), (3, 0, 1), (4, -1, 0), (5, 1, 0)];
const FULL: u8 = 8;
const REACH: i32 = 15;
const NO_HOLE: i32 = 1000;
const MOST_TICKS: usize = 400_000;
const WATER: usize = 0;
const LAVA: usize = 1;

type Spot = [i32; 3];

struct Liquid {
    levels: [BlockState; 9],
    drop: u8,
    sight: i32,
    delay: u32,
    renews: bool,
}

pub(crate) struct Fluids {
    liquids: [Liquid; 2],
    holds: Vec<bool>,
    air: BlockState,
    stone: BlockState,
    cobblestone: BlockState,
    obsidian: BlockState,
    basalt: BlockState,
    soul_soil: BlockState,
    blue_ice: BlockState,
}

fn holds_flowing(registry: &BlockRegistry, state: BlockState) -> bool {
    let name = registry.name_of(state).path();
    let solid = registry.flags(state).is_solid() && !matches!(name, "cobweb" | "bamboo_sapling");
    let closed = matches!(
        name,
        "ladder"
            | "sugar_cane"
            | "bubble_column"
            | "nether_portal"
            | "end_portal"
            | "end_gateway"
            | "structure_void"
            | "kelp"
            | "kelp_plant"
            | "seagrass"
            | "tall_seagrass"
    );
    !solid
        && !closed
        && !name.ends_with("_door")
        && !name.ends_with("_sign")
        && !registry.has_property(state, "waterlogged")
}

impl Fluids {
    pub(crate) fn new(registry: &BlockRegistry, nether: bool) -> Self {
        let block = |name: &str| registry.vanilla_default(name);
        let levels = |name: &str| {
            let still = block(name);
            std::array::from_fn(|level| {
                let moved = registry.with_property(still, "level", &level.to_string());
                moved.unwrap_or(still)
            })
        };
        Self {
            liquids: [
                Liquid {
                    levels: levels("water"),
                    drop: 1,
                    sight: 4,
                    delay: 5,
                    renews: true,
                },
                Liquid {
                    levels: levels("lava"),
                    drop: if nether { 1 } else { 2 },
                    sight: if nether { 4 } else { 2 },
                    delay: if nether { 10 } else { 30 },
                    renews: false,
                },
            ],
            holds: (0..registry.state_count())
                .map(|id| holds_flowing(registry, BlockState(id as u16)))
                .collect(),
            air: block("air"),
            stone: block("stone"),
            cobblestone: block("cobblestone"),
            obsidian: block("obsidian"),
            basalt: block("basalt"),
            soul_soil: block("soul_soil"),
            blue_ice: block("blue_ice"),
        }
    }

    pub(crate) fn settle(
        &self,
        registry: &BlockRegistry,
        chunks: &mut [ProtoChunk],
        corner: [i32; 2],
        side: i32,
    ) {
        let mut marks = Vec::new();
        for chunk in chunks.iter() {
            let (west, north, floor) = (chunk.min_block_x(), chunk.min_block_z(), chunk.min_y);
            for (section, packed) in chunk.post_processing.iter().enumerate() {
                marks.extend(packed.iter().map(|packed| {
                    let [x, y, z] = [0, 4, 8].map(|shift| i32::from(*packed) >> shift & 15);
                    [west + x, floor + section as i32 * 16 + y, north + z]
                }));
            }
            marks.extend(
                chunk
                    .fluid_ticks
                    .list
                    .iter()
                    .map(|tick| [tick.1, tick.2, tick.3]),
            );
        }
        let mut world = World {
            rules: self,
            registry,
            chunks,
            corner,
            side,
            ticks: BinaryHeap::new(),
            waiting: FxHashSet::default(),
            origins: FxHashMap::default(),
        };
        for at in marks {
            world.schedule(0, at, [at[0], at[2]]);
        }
        world.run();
    }
}

struct World<'a> {
    rules: &'a Fluids,
    registry: &'a BlockRegistry,
    chunks: &'a mut [ProtoChunk],
    corner: [i32; 2],
    side: i32,
    ticks: BinaryHeap<Reverse<(u32, Spot)>>,
    waiting: FxHashSet<Spot>,
    origins: FxHashMap<Spot, [i32; 2]>,
}

fn liquid_of(flags: BlockFlags) -> Option<usize> {
    if flags.is_water_fluid() {
        Some(WATER)
    } else {
        flags.is_lava_fluid().then_some(LAVA)
    }
}

fn is_source(flags: BlockFlags, liquid: usize) -> bool {
    liquid_of(flags) == Some(liquid) && flags.is_fluid_source()
}

fn level_of(flags: BlockFlags) -> u8 {
    match flags.fluid_amount() {
        _ if flags.is_fluid_source() => 0,
        FULL => FULL,
        amount => FULL - amount,
    }
}

fn open(from: BlockFlags, to: BlockFlags, way: usize) -> bool {
    !(from.is_collision_full_block()
        || to.is_collision_full_block()
        || from.collision_face_full(way)
        || to.collision_face_full(way ^ 1))
}

impl World<'_> {
    fn chunk(&self, [x, y, z]: Spot) -> Option<usize> {
        let (dx, dz) = ((x >> 4) - self.corner[0], (z >> 4) - self.corner[1]);
        let inside = (0..self.side).contains(&dx) && (0..self.side).contains(&dz);
        let index = (dz * self.side + dx) as usize;
        (inside && !self.chunks[index].is_outside_build_height(y)).then_some(index)
    }

    fn get(&self, at: Spot) -> Option<(BlockState, BlockFlags)> {
        let state = self.chunks[self.chunk(at)?].get_block(at[0], at[1], at[2]);
        Some((state, self.registry.flags(state)))
    }

    fn schedule(&mut self, time: u32, at: Spot, origin: [i32; 2]) {
        if self.waiting.insert(at) {
            self.origins.entry(at).or_insert(origin);
            self.ticks.push(Reverse((time, [at[1], at[2], at[0]])));
        }
    }

    fn run(&mut self) {
        for _ in 0..MOST_TICKS {
            let Some(Reverse((time, [y, z, x]))) = self.ticks.pop() else {
                return;
            };
            self.waiting.remove(&[x, y, z]);
            self.tick(time, [x, y, z]);
        }
    }

    fn place(&mut self, time: u32, at: Spot, state: BlockState, origin: [i32; 2]) {
        let Some(index) = self.chunk(at) else {
            return;
        };
        let [x, y, z] = at;
        let old = self.chunks[index].set_block(x, y, z, state);
        self.origins.entry(at).or_insert(origin);
        let registry = self.registry;
        if let Some(half) = registry.get_property(old, "half") {
            let other = [x, if half == "lower" { y + 1 } else { y - 1 }, z];
            let plant = registry.block_of(old);
            if self
                .get(other)
                .is_some_and(|(state, _)| registry.block_of(state) == plant)
            {
                self.place(time, other, self.rules.air, origin);
            }
        }
        self.meet(time, at, origin);
        for near in neighbors(at) {
            self.meet(time, near, origin);
        }
    }

    fn meet(&mut self, time: u32, at: Spot, origin: [i32; 2]) {
        let Some((state, flags)) = self.get(at) else {
            return;
        };
        let Some(liquid) = liquid_of(flags).filter(|liquid| {
            let own = &self.rules.liquids[*liquid].levels;
            own.contains(&state)
        }) else {
            return;
        };
        if liquid == LAVA {
            let [under, beside @ ..] = neighbors(at);
            let under = self.get(under);
            let soul = under.is_some_and(|(state, _)| state == self.rules.soul_soil);
            let mut beside = beside.into_iter().filter_map(|near| self.get(near));
            let rock = beside.find_map(|(state, near)| {
                if !near.is_water_fluid() {
                    (soul && state == self.rules.blue_ice).then_some(self.rules.basalt)
                } else if flags.is_fluid_source() {
                    Some(self.rules.obsidian)
                } else {
                    Some(self.rules.cobblestone)
                }
            });
            if let Some(rock) = rock {
                self.place(time, at, rock, origin);
                return;
            }
        }
        self.schedule(time + self.rules.liquids[liquid].delay, at, origin);
    }

    fn room(&self, at: Spot, origin: [i32; 2]) -> i32 {
        let [x, z] = *self.origins.get(&at).unwrap_or(&origin);
        REACH + 1 - (at[0] - x).abs().max((at[2] - z).abs())
    }

    fn settled(&self, at: Spot, flags: BlockFlags, liquid: usize, origin: [i32; 2]) -> Option<u8> {
        let [x, y, z] = at;
        let rules = &self.rules.liquids[liquid];
        let (mut most, mut sources) = (0, 0);
        for (way, dx, dz) in SIDES {
            if let Some((_, near)) = self.get([x + dx, y, z + dz])
                && liquid_of(near) == Some(liquid)
                && open(flags, near, way)
            {
                sources += usize::from(near.is_fluid_source());
                most = most.max(near.fluid_amount());
            }
        }
        if sources >= 2
            && rules.renews
            && let Some((_, under)) = self.get([x, y - 1, z])
            && (under.is_solid() || is_source(under, liquid))
        {
            return Some(0);
        }
        if let Some((_, above)) = self.get([x, y + 1, z])
            && liquid_of(above) == Some(liquid)
            && open(flags, above, UP)
        {
            return Some(FULL);
        }
        let left = i32::from(most.saturating_sub(rules.drop)).min(self.room(at, origin));
        (left > 0).then(|| FULL - left as u8)
    }

    fn tick(&mut self, time: u32, at: Spot) {
        let Some((state, flags)) = self.get(at) else {
            return;
        };
        let Some(liquid) = liquid_of(flags) else {
            return;
        };
        let origin = self.origins.get(&at).copied().unwrap_or([at[0], at[2]]);
        let mut level = level_of(flags);
        let mut seen = state;
        if level != 0 {
            let next = self.settled(at, flags, liquid, origin);
            let Some(next) = next else {
                self.place(time, at, self.rules.air, origin);
                return;
            };
            if next != level {
                level = next;
                seen = self.rules.liquids[liquid].levels[usize::from(next)];
                self.place(time, at, seen, origin);
            }
        }
        let flags = self.registry.flags(seen);
        if self.get(at).is_some_and(|(state, _)| state == seen) {
            self.spread(time, at, flags, liquid, level, origin);
        }
    }

    fn may_enter(&self, from: BlockFlags, to: Spot, way: usize, liquid: usize) -> bool {
        self.get(to).is_some_and(|(state, flags)| {
            !is_source(flags, liquid)
                && self.rules.holds[usize::from(state.0)]
                && open(from, flags, way)
        })
    }

    fn is_hole(&self, at: Spot, flags: BlockFlags, liquid: usize) -> bool {
        self.get([at[0], at[1] - 1, at[2]])
            .is_some_and(|(state, under)| {
                open(flags, under, DOWN)
                    && (liquid_of(under) == Some(liquid) || self.rules.holds[usize::from(state.0)])
            })
    }

    fn spread(
        &mut self,
        time: u32,
        at: Spot,
        flags: BlockFlags,
        liquid: usize,
        level: u8,
        origin: [i32; 2],
    ) {
        let [x, y, z] = at;
        let below = [x, y - 1, z];
        if self.may_enter(flags, below, DOWN, liquid)
            && let Some((under, under_flags)) = self.get(below)
            && let Some(next) = self.settled(below, under_flags, liquid, origin)
            && yields(under_flags, liquid, DOWN)
        {
            self.flow_into(
                time,
                below,
                (under, under_flags),
                DOWN,
                liquid,
                next,
                origin,
            );
            let sources = SIDES.iter().filter(|(_, dx, dz)| {
                self.get([x + dx, y, z + dz])
                    .is_some_and(|(_, near)| is_source(near, liquid))
            });
            if sources.count() < 3 {
                return;
            }
        } else if level != 0 && self.is_hole(at, flags, liquid) {
            return;
        }
        let amount = if level == FULL {
            FULL - 1
        } else {
            (FULL - level).saturating_sub(self.rules.liquids[liquid].drop)
        };
        if amount == 0 {
            return;
        }
        let mut best = NO_HOLE;
        let mut ways = Vec::with_capacity(4);
        for (way, dx, dz) in SIDES {
            let to = [x + dx, y, z + dz];
            if !self.may_enter(flags, to, way, liquid) {
                continue;
            }
            let Some((state, near)) = self.get(to) else {
                continue;
            };
            let Some(next) = self.settled(to, near, liquid, origin) else {
                continue;
            };
            let far = if self.is_hole(to, near, liquid) {
                0
            } else {
                self.slope(to, near, 1, way ^ 1, liquid)
            };
            if far < best {
                ways.clear();
            }
            if far <= best {
                if yields(near, liquid, way) {
                    ways.push((to, state, near, way, next));
                }
                best = far;
            }
        }
        for (to, state, near, way, next) in ways {
            self.flow_into(time, to, (state, near), way, liquid, next, origin);
        }
    }

    fn slope(&self, at: Spot, flags: BlockFlags, depth: i32, from: usize, liquid: usize) -> i32 {
        let mut best = NO_HOLE;
        for (way, dx, dz) in SIDES {
            let to = [at[0] + dx, at[1], at[2] + dz];
            if way == from || !self.may_enter(flags, to, way, liquid) {
                continue;
            }
            let Some((_, near)) = self.get(to) else {
                continue;
            };
            if self.is_hole(to, near, liquid) {
                return depth;
            }
            if depth < self.rules.liquids[liquid].sight {
                best = best.min(self.slope(to, near, depth + 1, way ^ 1, liquid));
            }
        }
        best
    }

    #[allow(clippy::too_many_arguments)]
    fn flow_into(
        &mut self,
        time: u32,
        at: Spot,
        (old, flags): (BlockState, BlockFlags),
        way: usize,
        liquid: usize,
        level: u8,
        origin: [i32; 2],
    ) {
        let state = if way == DOWN && liquid == LAVA && flags.is_water_fluid() {
            self.rules.stone
        } else {
            self.rules.liquids[liquid].levels[usize::from(level)]
        };
        if state != old {
            self.place(time, at, state, origin);
        }
    }
}

fn yields(flags: BlockFlags, liquid: usize, way: usize) -> bool {
    match liquid_of(flags) {
        None => true,
        Some(WATER) => way == DOWN && liquid != WATER,
        Some(_) => liquid == WATER && flags.fluid_amount() >= 4,
    }
}

fn neighbors([x, y, z]: Spot) -> [Spot; 6] {
    [
        [x, y - 1, z],
        [x, y + 1, z],
        [x, y, z - 1],
        [x, y, z + 1],
        [x - 1, y, z],
        [x + 1, y, z],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chunker_data::McVersion;
    use chunker_worldgen::block_set::StateSet;
    use chunker_worldgen::chunk::BlockEnv;
    use std::sync::Arc;

    struct Yard {
        registry: Arc<BlockRegistry>,
        chunks: Vec<ProtoChunk>,
        nether: bool,
    }

    impl Yard {
        fn new(nether: bool) -> Self {
            let registry = BlockRegistry::for_version(McVersion::LATEST);
            let env = Arc::new(BlockEnv {
                blocks: registry.clone(),
                motion_blocking: StateSet::empty(&registry),
                motion_blocking_no_leaves: StateSet::empty(&registry),
            });
            let chunks = (0..9).map(|i| ProtoChunk::new(env.clone(), i % 3, i / 3, 0, 48));
            let mut yard = Self {
                chunks: chunks.collect(),
                registry,
                nether,
            };
            yard.fill([0, 0, 0], [47, 9, 47], "stone");
            yard
        }

        fn fill(&mut self, low: Spot, high: Spot, block: &str) {
            let state = self.registry.parse_state_str(block).unwrap();
            for x in low[0]..=high[0] {
                for z in low[2]..=high[2] {
                    let chunk = &mut self.chunks[((z >> 4) * 3 + (x >> 4)) as usize];
                    for y in low[1]..=high[1] {
                        chunk.set_block(x, y, z, state);
                    }
                }
            }
        }

        fn spring(&mut self, [x, y, z]: Spot, block: &str) {
            self.fill([x, y, z], [x, y, z], block);
            self.chunks[((z >> 4) * 3 + (x >> 4)) as usize].mark_post_processing(x, y, z);
        }

        fn settle(&mut self) {
            let rules = Fluids::new(&self.registry, self.nether);
            rules.settle(&self.registry, &mut self.chunks, [0, 0], 3);
        }

        fn at(&self, [x, y, z]: Spot) -> String {
            let state = self.chunks[((z >> 4) * 3 + (x >> 4)) as usize].get_block(x, y, z);
            let text = self.registry.describe(state);
            text.trim_start_matches("minecraft:").to_string()
        }
    }

    #[test]
    fn water_thins_out_with_distance() {
        let mut yard = Yard::new(false);
        yard.spring([24, 10, 24], "water");
        yard.settle();
        for step in 1..=7 {
            assert_eq!(yard.at([24 + step, 10, 24]), format!("water[level={step}]"));
        }
        assert_eq!(yard.at([32, 10, 24]), "air");
        assert_eq!(yard.at([27, 10, 28]), "water[level=7]");
        assert_eq!(yard.at([28, 10, 28]), "air");
    }

    #[test]
    fn water_runs_to_the_nearest_edge_and_falls() {
        let mut yard = Yard::new(false);
        yard.fill([27, 3, 0], [47, 9, 47], "air");
        yard.spring([24, 10, 24], "water");
        yard.settle();
        assert_eq!(yard.at([25, 10, 24]), "water[level=1]");
        assert_eq!(yard.at([27, 10, 24]), "water[level=3]");
        assert_eq!(yard.at([23, 10, 24]), "air");
        assert_eq!(yard.at([24, 10, 25]), "air");
        for y in 3..10 {
            assert_eq!(yard.at([27, y, 24]), "water[level=8]");
        }
        assert_eq!(yard.at([28, 3, 24]), "water[level=1]");
        assert_eq!(yard.at([28, 5, 24]), "air");
    }

    #[test]
    fn two_sources_make_a_third_and_walls_hold() {
        let mut yard = Yard::new(false);
        yard.fill([19, 10, 23], [25, 11, 25], "stone");
        yard.fill([20, 10, 24], [24, 10, 24], "air");
        yard.spring([20, 10, 24], "water");
        yard.spring([22, 10, 24], "water");
        yard.settle();
        let row: Vec<_> = (20..=24).map(|x| yard.at([x, 10, 24])).collect();
        let still = "water[level=0]";
        assert_eq!(
            row,
            [still, still, still, "water[level=1]", "water[level=2]"]
        );
        assert_eq!(yard.at([21, 11, 24]), "stone");
    }

    #[test]
    fn lava_is_slower_outside_the_nether_and_hardens_in_water() {
        let reach = |nether| {
            let mut yard = Yard::new(nether);
            yard.spring([24, 10, 24], "lava");
            yard.settle();
            let wet = |step: &i32| yard.at([24 + step, 10, 24]).starts_with("lava");
            (1..12).take_while(wet).count()
        };
        assert_eq!((reach(false), reach(true)), (3, 7));
        let mut yard = Yard::new(false);
        yard.fill([24, 10, 24], [24, 10, 24], "lava");
        yard.spring([26, 10, 24], "water");
        yard.settle();
        assert_eq!(yard.at([24, 10, 24]), "obsidian");
        let mut yard = Yard::new(false);
        yard.spring([24, 10, 24], "lava");
        yard.spring([28, 10, 24], "water");
        yard.settle();
        assert_eq!(yard.at([24, 10, 24]), "lava[level=0]");
        assert_eq!(yard.at([25, 10, 24]), "cobblestone");
    }

    #[test]
    fn plants_are_washed_away_but_waterlogged_blocks_are_not() {
        let mut yard = Yard::new(false);
        yard.fill([25, 10, 24], [25, 10, 24], "tall_grass[half=lower]");
        yard.fill([25, 11, 24], [25, 11, 24], "tall_grass[half=upper]");
        yard.fill([23, 10, 24], [23, 10, 24], "oak_fence");
        yard.spring([24, 10, 24], "water");
        yard.settle();
        assert_eq!(yard.at([25, 10, 24]), "water[level=1]");
        assert_eq!(yard.at([25, 11, 24]), "air");
        assert!(yard.at([23, 10, 24]).starts_with("oak_fence"));
    }

    #[test]
    fn long_streams_end_within_reach() {
        let mut yard = Yard::new(false);
        for x in 0..48 {
            yard.fill([x, 1, 0], [x, 40, 47], "air");
            yard.fill([x, 0, 0], [x, 40 - x * 3 / 4, 47], "stone");
        }
        yard.spring([10, 34, 24], "water");
        yard.settle();
        let wet = |x: i32| (0..48).any(|y| yard.at([x, y, 24]).starts_with("water"));
        assert!((11..=20).all(wet));
        assert!((10 + REACH + 1..48).all(|x| !wet(x)));
    }
}
