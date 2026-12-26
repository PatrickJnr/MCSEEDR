use crate::fluids::{
    BUBBLES, CLINGS, DRAGS, DRIES, FALLS, Ground, HANGS, PUSHES, RESHAPES, Spot, VANISHES, WAKES,
};
use chunker_data::blocks::{BlockId, BlockRegistry, BlockState};
use chunker_worldgen::chunk::{ProtoChunk, Ticks};
use chunker_worldgen::feature::behaviour::{Kind, can_survive, update_shape};
use chunker_worldgen::feature::{FeatureEnv, Region};
use chunker_worldgen::structure::geom::{BlockPos, Direction};
use chunker_worldgen::structure::place::update_from_neighbour_shapes;

const QUIET: u32 = 276;

pub(crate) fn habits(blocks: &BlockRegistry, kind: impl Fn(BlockId) -> Kind) -> Vec<u16> {
    let habit = |state: BlockState| {
        let block = blocks.block_of(state);
        let name = blocks.name_of(state).path();
        let is = |class: &str| blocks.is_instance(block, class);
        let hangs = blocks.get_property(state, "vertical_direction") == Some("down");
        let wet = blocks.flags(state).is_water_fluid();
        let kind = kind(block);
        let wakes = wet && !matches!(kind, Kind::Liquid | Kind::TallSeagrass);
        let calm = matches!(
            kind,
            Kind::Default
                | Kind::Standing(_)
                | Kind::Liquid
                | Kind::Leaves
                | Kind::AlwaysTick
                | Kind::BubbleColumn
        );
        let clings = matches!(
            kind,
            Kind::GrowingHead
                | Kind::GrowingBody
                | Kind::Speleothem
                | Kind::Bamboo
                | Kind::SugarCane
                | Kind::Cactus
                | Kind::ChorusPlant
                | Kind::ChorusFlower
                | Kind::BigDripleafStem
                | Kind::HangingMoss
        );
        [
            (WAKES, wakes),
            (FALLS, is("FallingBlock")),
            (VANISHES, is("BrushableBlock")),
            (RESHAPES, !calm),
            (HANGS, kind == Kind::Speleothem && hangs),
            (CLINGS, clings && !hangs),
            (DRIES, matches!(kind, Kind::Farmland | Kind::Path)),
            (DRAGS, name == "magma_block"),
            (PUSHES, name == "soul_sand"),
            (BUBBLES, name == "bubble_column"),
        ]
        .into_iter()
        .filter_map(|(habit, has)| has.then_some(habit))
        .sum()
    };
    (0..blocks.state_count())
        .map(|id| habit(BlockState(id as u16)))
        .collect()
}

pub(crate) fn refresh_marked(region: &mut Region) {
    let env = region.env;
    region.lit = true;
    for pos in region.center().marked() {
        let old = region.get(pos);
        if env.behaviours.kind(env.blocks.block_of(old)) == Kind::Liquid {
            continue;
        }
        let new = update_from_neighbour_shapes(region, old, pos);
        if new != old {
            region.set(pos, new, QUIET);
        }
    }
}

pub(crate) struct Area<'a> {
    pub env: &'a FeatureEnv,
    pub chunks: &'a mut [ProtoChunk],
    pub corner: [i32; 2],
    pub side: i32,
}

impl Area<'_> {
    pub fn chunk(&self, [x, y, z]: Spot) -> Option<usize> {
        let (dx, dz) = ((x >> 4) - self.corner[0], (z >> 4) - self.corner[1]);
        let inside = (0..self.side).contains(&dx) && (0..self.side).contains(&dz);
        let index = (dz * self.side + dx) as usize;
        (inside && !self.chunks[index].is_outside_build_height(y)).then_some(index)
    }
}

pub(crate) fn lit_region<'a>(
    env: &'a FeatureEnv,
    [cx, cz]: [i32; 2],
    around: Vec<&'a mut ProtoChunk>,
) -> Region<'a> {
    let mut region = Region::new(env, cx, cz, around, [true; 9]);
    region.lit = true;
    region
}

pub(crate) fn reshaped(
    ground: &mut impl Ground,
    [x, y, z]: Spot,
    way: usize,
) -> (Option<BlockState>, Vec<(BlockId, Spot)>) {
    let mut reshaped = (None, Vec::new());
    ground.region([x, y, z], &mut |region| {
        let (pos, way) = (BlockPos::new(x, y, z), Direction::ALL[way]);
        let mut kept: [Ticks<BlockId>; 9] = Default::default();
        region.swap_block_ticks(&mut kept);
        let (old, near) = (region.get(pos), region.get(pos.relative(way, 1)));
        let new = update_shape(region, old, pos, way, near);
        region.swap_block_ticks(&mut kept);
        let ticks = kept.into_iter().flat_map(|ticks| ticks.list);
        let ticks = ticks.map(|(block, x, y, z, _)| (block, [x, y, z]));
        reshaped = ((new != old).then_some(new), ticks.collect());
    });
    reshaped
}

pub(crate) fn holds_on(ground: &mut impl Ground, [x, y, z]: Spot) -> bool {
    let mut holds = true;
    ground.region([x, y, z], &mut |region| {
        let pos = BlockPos::new(x, y, z);
        holds = can_survive(region, region.get(pos), pos);
    });
    holds
}

impl Ground for Area<'_> {
    fn state(&self, at: Spot) -> Option<BlockState> {
        Some(self.chunks[self.chunk(at)?].get_block(at[0], at[1], at[2]))
    }

    fn put(&mut self, at: Spot, state: BlockState) {
        if let Some(index) = self.chunk(at) {
            self.chunks[index].set_block(at[0], at[1], at[2], state);
        }
    }

    fn region(&mut self, at: Spot, work: &mut dyn FnMut(&mut Region)) {
        let center = [at[0] >> 4, at[2] >> 4];
        let [dx, dz] = [center[0] - self.corner[0], center[1] - self.corner[1]];
        let inner = 1..self.side - 1;
        if !inner.contains(&dx) || !inner.contains(&dz) {
            return;
        }
        let around = std::array::from_fn::<usize, 9, _>(|index| {
            let index = index as i32;
            ((dz - 1 + index / 3) * self.side + dx - 1 + index % 3) as usize
        });
        if let Ok(around) = self.chunks.get_disjoint_mut(around) {
            work(&mut lit_region(self.env, center, around.into()));
        }
    }
}
