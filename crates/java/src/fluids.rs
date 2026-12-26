use crate::loading::{Area, holds_on, reshaped};
use chunker_data::Identifier;
use chunker_data::blocks::{BlockFlags, BlockId, BlockRegistry, BlockState, Fluid};
use chunker_worldgen::block_set::StateSet;
use chunker_worldgen::chunk::Ticks;
use chunker_worldgen::feature::Region;
use rustc_hash::{FxHashMap, FxHashSet};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;

const DOWN: usize = 0;
const UP: usize = 1;
const NORTH: usize = 2;
const SOUTH: usize = 3;
const WEST: usize = 4;
const EAST: usize = 5;
const WAYS: [Spot; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];
const SIDES: [usize; 4] = [NORTH, SOUTH, WEST, EAST];
const FULL: u8 = 8;
pub(crate) const REACH: i32 = 15;
const NO_HOLE: i32 = 1000;
pub(crate) const MOST_TICKS: usize = 400_000;
const WATER: usize = 0;
const LAVA: usize = 1;

pub(crate) type Spot = [i32; 3];

pub(crate) const WAKES: u16 = 1;
pub(crate) const FALLS: u16 = 1 << 1;
pub(crate) const VANISHES: u16 = 1 << 2;
pub(crate) const RESHAPES: u16 = 1 << 3;
pub(crate) const HANGS: u16 = 1 << 4;
pub(crate) const CLINGS: u16 = 1 << 5;
pub(crate) const DRIES: u16 = 1 << 6;
pub(crate) const DRAGS: u16 = 1 << 7;
pub(crate) const PUSHES: u16 = 1 << 8;
pub(crate) const BUBBLES: u16 = 1 << 9;
const TICKS: u16 = FALLS | VANISHES | HANGS | CLINGS | DRIES;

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
    habits: Vec<u16>,
    soaks: Vec<BlockState>,
    columns: [BlockState; 2],
    air: BlockState,
    dirt: BlockState,
    stone: BlockState,
    cobblestone: BlockState,
    obsidian: BlockState,
    basalt: BlockState,
    soul_soil: BlockState,
    blue_ice: BlockState,
    brittle_ice: Option<BlockState>,
}

fn holds_flowing(
    registry: &BlockRegistry,
    washed_away: Option<&StateSet>,
    state: BlockState,
) -> bool {
    if registry.flags(state).is_liquid_container() {
        return false;
    }
    if let Some(washed_away) = washed_away {
        return washed_away.contains(state);
    }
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
    );
    !solid && !closed && !name.ends_with("_door") && !name.ends_with("_sign")
}

fn soaked(registry: &BlockRegistry, state: BlockState) -> BlockState {
    let name = registry.name_of(state).path();
    let value = |name: &str| registry.get_property(state, name);
    if value("waterlogged") != Some("false") || value("type") == Some("double") || name == "barrier"
    {
        return state;
    }
    let wet = registry
        .with_property(state, "waterlogged", "true")
        .unwrap_or(state);
    let burns = name.ends_with("campfire") || name.ends_with("candle");
    let out = burns.then(|| registry.with_property(wet, "lit", "false"));
    out.flatten().unwrap_or(wet)
}

impl Fluids {
    pub(crate) fn new(
        registry: &BlockRegistry,
        washed_away: Option<&StateSet>,
        habits: Vec<u16>,
        nether: bool,
    ) -> Self {
        let block = |name: &str| registry.vanilla_default(name);
        let levels = |name: &str| {
            let still = block(name);
            std::array::from_fn(|level| {
                let moved = registry.with_property(still, "level", &level.to_string());
                moved.unwrap_or(still)
            })
        };
        let column = |drags: &str| {
            let column = block("bubble_column");
            registry
                .with_property(column, "drag", drags)
                .unwrap_or(column)
        };
        let states = || (0..registry.state_count()).map(|id| BlockState(id as u16));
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
            holds: states()
                .map(|state| holds_flowing(registry, washed_away, state))
                .collect(),
            habits,
            soaks: states().map(|state| soaked(registry, state)).collect(),
            columns: [column("true"), column("false")],
            air: block("air"),
            dirt: block("dirt"),
            stone: block("stone"),
            cobblestone: block("cobblestone"),
            obsidian: block("obsidian"),
            basalt: block("basalt"),
            soul_soil: block("soul_soil"),
            blue_ice: block("blue_ice"),
            brittle_ice: registry.default_state(&Identifier::vanilla("brittle_ice")),
        }
    }

    pub(crate) fn settle(self: &Arc<Self>, area: Area, reach: i32) {
        let registry = area.env.blocks.clone();
        let mut start = Start::default();
        for chunk in area.chunks.iter() {
            let marks = chunk.marked().into_iter().map(|pos| [pos.x, pos.y, pos.z]);
            start.marks.extend(marks);
            let springs = chunk.fluid_ticks.list.iter();
            start
                .springs
                .extend(springs.map(|tick| [tick.1, tick.2, tick.3]));
            let blocks = chunk.block_ticks.list.iter();
            start
                .blocks
                .extend(blocks.map(|tick| (tick.0, [tick.1, tick.2, tick.3])));
        }
        let mut world = World::new(self.clone(), registry.clone(), area, reach);
        world.run(start);
        let cut = world.cut_streams();
        let area = world.ground;
        for chunk in area.chunks.iter_mut() {
            chunk.fluid_ticks = Ticks::default();
            chunk.block_ticks = Ticks::default();
        }
        for at in cut {
            let fluid = area
                .state(at)
                .map_or(Fluid::Empty, |state| registry.flags(state).fluid());
            if let Some(index) = area.chunk(at) {
                let [x, y, z] = at;
                area.chunks[index].fluid_ticks.schedule(fluid, x, y, z, 0);
            }
        }
    }
}

#[derive(Default)]
struct Start {
    marks: Vec<Spot>,
    springs: Vec<Spot>,
    blocks: Vec<(BlockId, Spot)>,
}

pub(crate) trait Ground {
    fn state(&self, at: Spot) -> Option<BlockState>;
    fn put(&mut self, at: Spot, state: BlockState);
    fn ready(&self, _at: Spot) -> bool {
        true
    }
    fn region(&mut self, _at: Spot, _work: &mut dyn FnMut(&mut Region)) {}
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Call {
    Block(BlockId),
    Fluid(u8),
}

type Due = Reverse<(u32, bool, u32, Call, Spot)>;

pub(crate) struct World<G> {
    rules: Arc<Fluids>,
    registry: Arc<BlockRegistry>,
    pub ground: G,
    reach: i32,
    now: u32,
    calls: BinaryHeap<Due>,
    count: u32,
    waiting: FxHashSet<(Call, Spot)>,
    parked: Vec<(Call, Spot)>,
    pub origins: FxHashMap<Spot, [i32; 2]>,
    stopped: Vec<Spot>,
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

fn beside([x, y, z]: Spot, [dx, dy, dz]: Spot) -> Spot {
    [x + dx, y + dy, z + dz]
}

impl<G: Ground> World<G> {
    pub fn new(rules: Arc<Fluids>, registry: Arc<BlockRegistry>, ground: G, reach: i32) -> Self {
        Self {
            rules,
            registry,
            ground,
            reach,
            now: 0,
            calls: BinaryHeap::new(),
            count: 0,
            waiting: FxHashSet::default(),
            parked: Vec::new(),
            origins: FxHashMap::default(),
            stopped: Vec::new(),
        }
    }

    fn run(&mut self, mut start: Start) {
        let order = |[x, y, z]: &Spot| [*y, *z, *x];
        let has =
            |world: &Self, at: &Spot| world.get(*at).is_some_and(|(_, flags)| flags.has_fluid());
        let above_base = |world: &Self, at: Spot| {
            let above = beside(at, WAYS[UP]);
            world.over_base(above).then_some(above)
        };
        let columns: Vec<Spot> = start
            .marks
            .iter()
            .filter_map(|at| above_base(self, *at))
            .collect();
        start.marks.retain(|at| has(self, at));
        start.springs.retain(|at| has(self, at));
        start.blocks.retain(|(_, at)| {
            self.get(*at)
                .is_some_and(|(state, _)| self.habit(state, TICKS))
        });
        start.marks.sort_unstable_by_key(order);
        start.marks.dedup();
        start.springs.sort_unstable_by_key(order);
        start.blocks.sort_unstable_by_key(|(_, at)| order(at));
        let blocks = start.blocks.iter().map(|(_, at)| at);
        let starts = start.marks.iter().chain(&start.springs).chain(blocks);
        self.origins.extend(starts.map(|at| (*at, [at[0], at[2]])));
        for at in start.marks {
            self.tick(0, at);
            self.raise(0, at, [at[0], at[2]]);
        }
        for at in columns {
            self.await_column(0, at, [at[0], at[2]]);
        }
        for (block, at) in start.blocks {
            self.schedule(0, at, Call::Block(block), [at[0], at[2]]);
        }
        for at in start.springs {
            self.wake(at);
        }
        self.advance(MOST_TICKS);
    }

    pub fn wake(&mut self, at: Spot) {
        if let Some((_, flags)) = self.get(at).filter(|(_, flags)| flags.has_fluid()) {
            let call = Call::Fluid(flags.fluid() as u8);
            self.schedule(self.now, at, call, [at[0], at[2]]);
        }
    }

    pub fn unpark(&mut self) {
        for (call, at) in std::mem::take(&mut self.parked) {
            self.schedule(self.now, at, call, [at[0], at[2]]);
        }
    }

    pub fn advance(&mut self, most: usize) -> bool {
        for _ in 0..most {
            let Some(Reverse((time, _, _, call, at))) = self.calls.pop() else {
                return true;
            };
            self.now = time;
            self.waiting.remove(&(call, at));
            let Some((state, flags)) = self.get(at) else {
                continue;
            };
            if !self.ground.ready(at) {
                self.parked.push((call, at));
                continue;
            }
            match call {
                Call::Fluid(kind) if flags.fluid() as u8 == kind => self.tick(time, at),
                Call::Block(block) if self.registry.block_of(state) == block => {
                    self.tick_block(time, at, state);
                }
                _ => {}
            }
        }
        self.calls.is_empty()
    }

    fn habit(&self, state: BlockState, habit: u16) -> bool {
        self.rules.habits[usize::from(state.0)] & habit != 0
    }

    fn still_water(&self) -> BlockState {
        self.rules.liquids[WATER].levels[0]
    }

    fn over_base(&self, at: Spot) -> bool {
        let under = self.ground.state(beside(at, WAYS[DOWN]));
        self.ground.state(at) == Some(self.still_water())
            && under.is_some_and(|under| self.habit(under, DRAGS | PUSHES))
    }

    fn await_column(&mut self, time: u32, at: Spot, origin: [i32; 2]) {
        const COLUMN_DELAY: u32 = 20;
        if self.over_base(at) {
            let water = self.registry.block_of(self.still_water());
            self.schedule(time + COLUMN_DELAY, at, Call::Block(water), origin);
        }
    }

    fn raise(&mut self, time: u32, mut at: Spot, origin: [i32; 2]) {
        let still = self.still_water();
        let under = self.ground.state(beside(at, WAYS[DOWN]));
        let (Some(state), Some(under)) = (self.ground.state(at), under) else {
            return;
        };
        let column = if self.habit(under, BUBBLES) {
            under
        } else if self.habit(under, PUSHES) {
            self.rules.columns[1]
        } else if self.habit(under, DRAGS) {
            self.rules.columns[0]
        } else {
            still
        };
        if state == column {
            at = beside(at, WAYS[UP]);
        }
        while let Some(state) = self.ground.state(at)
            && state != column
            && (state == still || self.habit(state, BUBBLES))
        {
            self.swap(time, at, column, origin);
            at = beside(at, WAYS[UP]);
        }
    }

    fn swap(&mut self, time: u32, at: Spot, state: BlockState, origin: [i32; 2]) {
        self.ground.put(at, state);
        self.meet(time, at, origin);
        for way in [WEST, EAST, NORTH, SOUTH, DOWN, UP] {
            self.nudge(time, beside(at, WAYS[way]), way ^ 1, origin);
        }
    }

    fn cut_streams(&self) -> Vec<Spot> {
        let cut = |at: &Spot| {
            self.get(*at).is_some_and(|(_, flags)| {
                !flags.is_fluid_source()
                    && liquid_of(flags).is_some_and(|liquid| {
                        self.natural(*at, flags, liquid) != Some(level_of(flags))
                    })
            })
        };
        let wet = |at: &&Spot| self.get(**at).is_some_and(|(_, flags)| flags.has_fluid());
        let shortened = self.origins.keys().filter(|at| cut(at));
        let stopped = self.stopped.iter().filter(wet);
        let mut streams: Vec<Spot> = shortened.chain(stopped).copied().collect();
        streams.sort_unstable();
        streams.dedup();
        streams
    }

    fn get(&self, at: Spot) -> Option<(BlockState, BlockFlags)> {
        let state = self.ground.state(at)?;
        Some((state, self.registry.flags(state)))
    }

    fn room(&self, at: Spot, origin: [i32; 2]) -> i32 {
        let [x, z] = *self.origins.get(&at).unwrap_or(&origin);
        self.reach + 1 - (at[0] - x).abs().max((at[2] - z).abs())
    }

    fn schedule(&mut self, time: u32, at: Spot, call: Call, origin: [i32; 2]) {
        if self.waiting.insert((call, at)) {
            self.origins.entry(at).or_insert(origin);
            self.count += 1;
            let fluid = matches!(call, Call::Fluid(_));
            self.calls
                .push(Reverse((time, fluid, self.count, call, at)));
        }
    }

    fn place(&mut self, time: u32, at: Spot, state: BlockState, origin: [i32; 2]) {
        let Some(old) = self.ground.state(at) else {
            return;
        };
        self.ground.put(at, state);
        self.origins.entry(at).or_insert(origin);
        self.meet(time, at, origin);
        if self.ground.state(at) != Some(state) {
            return;
        }
        for way in [WEST, EAST, DOWN, UP, NORTH, SOUTH] {
            self.meet(time, beside(at, WAYS[way]), origin);
        }
        if let Some(half) = self.registry.get_property(old, "half") {
            let other = beside(at, WAYS[if half == "lower" { UP } else { DOWN }]);
            let plant = self.registry.block_of(old);
            if self
                .get(other)
                .is_some_and(|(state, _)| self.registry.block_of(state) == plant)
            {
                self.place(time, other, self.rules.air, origin);
            }
        }
        for way in [WEST, EAST, NORTH, SOUTH, DOWN, UP] {
            self.nudge(time, beside(at, WAYS[way]), way ^ 1, origin);
        }
    }

    fn nudge(&mut self, time: u32, at: Spot, way: usize, origin: [i32; 2]) {
        const FALL_DELAY: u32 = 2;
        const BUBBLE_DELAY: u32 = 5;
        let Some((state, flags)) = self.get(at) else {
            return;
        };
        if self.habit(state, WAKES) {
            let time = time + self.rules.liquids[WATER].delay;
            self.schedule(time, at, Call::Fluid(Fluid::Water as u8), origin);
        }
        if self.room(at, origin) <= 0 {
            return;
        }
        if self.habit(state, BUBBLES) {
            let base = BUBBLES | DRAGS | PUSHES;
            let near = |way| self.ground.state(beside(at, WAYS[way]));
            let stands = near(DOWN).is_some_and(|under| self.habit(under, base));
            let grows = way == UP && near(UP) == Some(self.still_water());
            if !stands || way == DOWN || grows {
                let block = self.registry.block_of(state);
                self.schedule(time + BUBBLE_DELAY, at, Call::Block(block), origin);
            }
        }
        if self.habit(state, FALLS | VANISHES) {
            let block = self.registry.block_of(state);
            self.schedule(time + FALL_DELAY, at, Call::Block(block), origin);
        }
        if self.habit(state, RESHAPES) {
            let (new, calls) = reshaped(&mut self.ground, at, way);
            for (block, at) in calls {
                self.schedule(time + 1, at, Call::Block(block), origin);
            }
            if let Some(new) = new {
                let new = if new == self.rules.air {
                    self.left_by(flags)
                } else {
                    new
                };
                self.place(time, at, new, origin);
            }
        }
    }

    fn left_by(&self, flags: BlockFlags) -> BlockState {
        if is_source(flags, WATER) {
            self.rules.liquids[WATER].levels[0]
        } else {
            self.rules.air
        }
    }

    fn tick_block(&mut self, time: u32, at: Spot, state: BlockState) {
        let origin = self.origins.get(&at).copied().unwrap_or([at[0], at[2]]);
        if state == self.still_water() || self.habit(state, BUBBLES) {
            self.raise(time, at, origin);
        } else if self.habit(state, FALLS | VANISHES) {
            self.fall(time, at, state, origin);
        } else if self.habit(state, HANGS) {
            let block = self.registry.block_of(state);
            let mut at = at;
            while let Some((state, flags)) = self.get(at)
                && self.registry.block_of(state) == block
                && self.habit(state, HANGS)
            {
                self.place(time, at, self.left_by(flags), origin);
                at = beside(at, WAYS[DOWN]);
            }
        } else if self.habit(state, CLINGS | DRIES) && !holds_on(&mut self.ground, at) {
            let left = if self.habit(state, DRIES) {
                self.rules.dirt
            } else {
                self.left_by(self.registry.flags(state))
            };
            self.place(time, at, left, origin);
        }
    }

    fn fall(&mut self, time: u32, at: Spot, state: BlockState, origin: [i32; 2]) {
        let below = |at| beside(at, WAYS[DOWN]);
        let free = self.get(below(at)).is_some_and(|(state, flags)| {
            flags.is_air()
                || flags.liquid()
                || flags.can_be_replaced()
                || self.registry.name_of(state).path().ends_with("fire")
        });
        if !free {
            return;
        }
        self.place(time, at, self.left_by(self.registry.flags(state)), origin);
        let mut rest = at;
        while let Some((_, flags)) = self.get(below(rest))
            && flags.collision_empty()
        {
            rest = below(rest);
        }
        let Some((floor, flags)) = self.get(below(rest)) else {
            return;
        };
        let block = self.registry.block_of(floor);
        let flat = flags.collision_face_full_up()
            || ["FenceBlock", "WallBlock"]
                .iter()
                .any(|class| self.registry.is_instance(block, class));
        let fits = self
            .get(rest)
            .is_some_and(|(_, flags)| flags.can_be_replaced());
        if flat && fits && self.habit(state, FALLS) {
            self.place(time, rest, state, origin);
        }
    }

    fn meet(&mut self, time: u32, at: Spot, origin: [i32; 2]) {
        let Some((state, flags)) = self.get(at) else {
            return;
        };
        let Some(liquid) = liquid_of(flags) else {
            return;
        };
        if !self.rules.liquids[liquid].levels.contains(&state) {
            return;
        }
        if liquid == LAVA {
            let under = self.ground.state(beside(at, WAYS[DOWN]));
            let soul = under == Some(self.rules.soul_soil);
            let rock = [UP, NORTH, SOUTH, WEST, EAST]
                .into_iter()
                .filter_map(|way| self.get(beside(at, WAYS[way])))
                .find_map(|(state, near)| {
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
        } else if let Some(brittle_ice) = self.rules.brittle_ice
            && SIDES
                .iter()
                .any(|way| self.ground.state(beside(at, WAYS[*way])) == Some(self.rules.blue_ice))
        {
            self.place(time, at, brittle_ice, origin);
            return;
        } else {
            self.await_column(time, at, origin);
        }
        let time = time + self.rules.liquids[liquid].delay;
        self.schedule(time, at, Call::Fluid(flags.fluid() as u8), origin);
    }

    fn natural(&self, at: Spot, flags: BlockFlags, liquid: usize) -> Option<u8> {
        let rules = &self.rules.liquids[liquid];
        let (mut most, mut sources) = (0, 0);
        for way in SIDES {
            if let Some((_, near)) = self.get(beside(at, WAYS[way]))
                && liquid_of(near) == Some(liquid)
                && open(flags, near, way)
            {
                sources += usize::from(near.is_fluid_source());
                most = most.max(near.fluid_amount());
            }
        }
        if sources >= 2
            && rules.renews
            && let Some((_, under)) = self.get(beside(at, WAYS[DOWN]))
            && (under.is_solid() || is_source(under, liquid))
        {
            return Some(0);
        }
        if let Some((_, above)) = self.get(beside(at, WAYS[UP]))
            && liquid_of(above) == Some(liquid)
            && open(flags, above, UP)
        {
            return Some(FULL);
        }
        let left = most.saturating_sub(rules.drop);
        (left > 0).then(|| FULL - left)
    }

    fn settled(&self, at: Spot, flags: BlockFlags, liquid: usize, origin: [i32; 2]) -> Option<u8> {
        let level = self.natural(at, flags, liquid)?;
        self.within_reach(at, level, origin)
    }

    fn within_reach(&self, at: Spot, level: u8, origin: [i32; 2]) -> Option<u8> {
        if level == 0 || level == FULL {
            return Some(level);
        }
        let left = i32::from(FULL - level).min(self.room(at, origin));
        (left > 0).then(|| FULL - left as u8)
    }

    fn tick(&mut self, time: u32, at: Spot) {
        let Some((mut state, mut flags)) = self.get(at) else {
            return;
        };
        let Some(liquid) = liquid_of(flags) else {
            return;
        };
        let origin = self.origins.get(&at).copied().unwrap_or([at[0], at[2]]);
        let mut level = level_of(flags);
        if level != 0 {
            let Some(next) = self.settled(at, flags, liquid, origin) else {
                self.place(time, at, self.rules.air, origin);
                return;
            };
            if next != level {
                level = next;
                state = self.rules.liquids[liquid].levels[usize::from(next)];
                flags = self.registry.flags(state);
                self.place(time, at, state, origin);
            }
        }
        if self.ground.state(at) == Some(state) {
            self.spread(time, at, flags, liquid, level, origin);
        }
    }

    fn holds(&self, state: BlockState) -> bool {
        self.rules.holds[usize::from(state.0)]
    }

    fn soaks(&self, state: BlockState, liquid: usize, level: u8) -> bool {
        liquid == WATER && level == 0 && self.rules.soaks[usize::from(state.0)] != state
    }

    fn entry(
        &self,
        from: Spot,
        from_flags: BlockFlags,
        way: usize,
        liquid: usize,
        origin: [i32; 2],
    ) -> Option<Entry> {
        let to = beside(from, WAYS[way]);
        let (state, flags) = self.get(to)?;
        if is_source(flags, liquid) || !open(from_flags, flags, way) {
            return None;
        }
        let level = self.natural(to, flags, liquid)?;
        (self.holds(state) || self.soaks(state, liquid, level)).then_some(Entry {
            at: to,
            state,
            flags,
            way,
            level: self.within_reach(to, level, origin),
        })
    }

    fn is_hole(&self, at: Spot, flags: BlockFlags, liquid: usize) -> bool {
        self.get(beside(at, WAYS[DOWN]))
            .is_some_and(|(state, under)| {
                open(flags, under, DOWN) && (liquid_of(under) == Some(liquid) || self.holds(state))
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
        let below = self
            .entry(at, flags, DOWN, liquid, origin)
            .filter(|below| yields(below.flags, liquid, DOWN));
        if let Some(below) = below {
            self.flow_into(time, below, liquid, origin);
            let sources = SIDES.into_iter().filter(|way| {
                self.get(beside(at, WAYS[*way]))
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
        for way in SIDES {
            let Some(to) = self.entry(at, flags, way, liquid, origin) else {
                continue;
            };
            let far = if self.is_hole(to.at, to.flags, liquid) {
                0
            } else {
                self.slope(to.at, to.flags, 1, way ^ 1, liquid)
            };
            if far < best {
                ways.clear();
            }
            if far <= best {
                if yields(to.flags, liquid, way) {
                    ways.push(to);
                }
                best = far;
            }
        }
        for to in ways {
            self.flow_into(time, to, liquid, origin);
        }
    }

    fn slope(&self, at: Spot, flags: BlockFlags, depth: i32, from: usize, liquid: usize) -> i32 {
        let mut best = NO_HOLE;
        for way in SIDES {
            let to = beside(at, WAYS[way]);
            let Some((state, near)) = self.get(to).filter(|_| way != from) else {
                continue;
            };
            if is_source(near, liquid) || !self.holds(state) || !open(flags, near, way) {
                continue;
            }
            if self.is_hole(to, near, liquid) {
                return depth;
            }
            if depth < self.rules.liquids[liquid].sight {
                best = best.min(self.slope(to, near, depth + 1, way ^ 1, liquid));
            }
        }
        best
    }

    fn flow_into(&mut self, time: u32, to: Entry, liquid: usize, origin: [i32; 2]) {
        let Some(level) = to.level else {
            self.stopped.push(beside(to.at, WAYS[to.way ^ 1]));
            return;
        };
        let state = if to.way == DOWN && liquid == LAVA && to.flags.is_water_fluid() {
            self.rules.stone
        } else if self.holds(to.state) {
            self.rules.liquids[liquid].levels[usize::from(level)]
        } else {
            self.rules.soaks[usize::from(to.state.0)]
        };
        if state != to.state {
            self.place(time, to.at, state, origin);
        }
    }
}

struct Entry {
    at: Spot,
    state: BlockState,
    flags: BlockFlags,
    way: usize,
    level: Option<u8>,
}

fn yields(flags: BlockFlags, liquid: usize, way: usize) -> bool {
    match liquid_of(flags) {
        None => true,
        Some(WATER) => way == DOWN && liquid != WATER,
        Some(_) => liquid == WATER && flags.fluid_amount() >= 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loading::habits;
    use chunker_data::McVersion;
    use chunker_worldgen::chunk::{BlockEnv, ProtoChunk};
    use chunker_worldgen::feature::behaviour::Kind;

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

        fn settle(&mut self) -> Vec<Spot> {
            let registry = self.registry.clone();
            let kind = |block| match registry.block(block).name.path() {
                "water" | "lava" => Kind::Liquid,
                _ => Kind::Default,
            };
            let rules = Fluids::new(&registry, None, habits(&registry, kind), self.nether);
            let marks = self.chunks.iter().flat_map(|chunk| chunk.marked());
            let start = Start {
                marks: marks.map(|pos| [pos.x, pos.y, pos.z]).collect(),
                ..Start::default()
            };
            let mut world = World::new(Arc::new(rules), registry, self, REACH);
            world.run(start);
            world.cut_streams()
        }

        fn at(&self, [x, y, z]: Spot) -> String {
            let state = self.chunks[((z >> 4) * 3 + (x >> 4)) as usize].get_block(x, y, z);
            let text = self.registry.describe(state);
            text.trim_start_matches("minecraft:").to_string()
        }
    }

    impl Ground for &mut Yard {
        fn state(&self, [x, y, z]: Spot) -> Option<BlockState> {
            let inside = (0..48).contains(&x) && (0..48).contains(&y) && (0..48).contains(&z);
            inside.then(|| self.chunks[((z >> 4) * 3 + (x >> 4)) as usize].get_block(x, y, z))
        }

        fn put(&mut self, [x, y, z]: Spot, state: BlockState) {
            self.chunks[((z >> 4) * 3 + (x >> 4)) as usize].set_block(x, y, z, state);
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
    fn bubbles_rise_and_loosen_the_gravel_beside_them() {
        let mut yard = Yard::new(false);
        yard.fill([23, 10, 23], [25, 15, 25], "stone");
        yard.fill([24, 10, 24], [25, 14, 24], "water");
        yard.fill([24, 9, 24], [24, 9, 24], "magma_block");
        yard.fill([25, 12, 24], [25, 12, 24], "gravel");
        yard.fill([24, 13, 24], [24, 13, 24], "seagrass");
        yard.chunks[4].mark_post_processing(24, 10, 24);
        yard.settle();
        let column: Vec<_> = (10..=14).map(|y| yard.at([24, y, 24])).collect();
        let bubbles = "bubble_column[drag=true]";
        let still = "water[level=0]";
        assert_eq!(column, [bubbles, bubbles, bubbles, "seagrass", still]);
        let beside: Vec<_> = (10..=14).map(|y| yard.at([25, y, 24])).collect();
        assert_eq!(beside, ["gravel", still, "water[level=8]", still, still]);
    }

    #[test]
    fn water_beside_blue_ice_turns_brittle() {
        let mut yard = Yard::new(false);
        yard.fill([26, 10, 24], [26, 10, 24], "blue_ice");
        yard.spring([24, 10, 24], "water");
        yard.settle();
        assert_eq!(yard.at([24, 10, 24]), "water[level=0]");
        assert!(yard.at([25, 10, 24]).starts_with("brittle_ice"));
    }

    #[test]
    fn long_streams_end_within_reach() {
        let mut yard = Yard::new(false);
        for x in 0..48 {
            yard.fill([x, 1, 0], [x, 40, 47], "air");
            yard.fill([x, 0, 0], [x, 40 - x * 3 / 4, 47], "stone");
        }
        yard.spring([10, 34, 24], "water");
        let cut = yard.settle();
        let wet = |x: i32| (0..48).any(|y| yard.at([x, y, 24]).starts_with("water"));
        assert!((11..=20).all(wet));
        assert!((10 + REACH + 1..48).all(|x| !wet(x)));
        assert!(!cut.is_empty());
        assert!(
            cut.iter()
                .all(|at| (at[0] - 10).max((at[2] - 24).abs()) <= REACH)
        );
        let mut yard = Yard::new(false);
        yard.spring([24, 10, 24], "water");
        assert!(yard.settle().is_empty());
    }

    #[test]
    fn water_makes_sand_fall_and_flows_on() {
        let mut yard = Yard::new(false);
        yard.fill([25, 11, 24], [25, 12, 24], "sand");
        yard.fill([26, 11, 24], [26, 11, 24], "suspicious_sand");
        yard.spring([24, 10, 24], "water");
        yard.settle();
        assert_eq!(yard.at([25, 10, 24]), "sand");
        assert_eq!(yard.at([25, 11, 24]), "sand");
        assert_eq!(yard.at([25, 12, 24]), "air");
        assert_eq!(yard.at([26, 10, 24]), "water[level=4]");
        assert_eq!(yard.at([26, 11, 24]), "air");
    }
}
