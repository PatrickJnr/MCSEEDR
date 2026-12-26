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

    fn region<T>(
        &mut self,
        at: Spot,
        work: impl FnOnce(&mut Region, BlockState, BlockPos) -> T,
    ) -> Option<T> {
        let (cx, cz) = (at[0] >> 4, at[2] >> 4);
        let (dx, dz) = (cx - self.corner[0], cz - self.corner[1]);
        let inner = 1..self.side - 1;
        if !inner.contains(&dx) || !inner.contains(&dz) {
            return None;
        }
        let around = std::array::from_fn::<usize, 9, _>(|index| {
            let index = index as i32;
            ((dz - 1 + index / 3) * self.side + dx - 1 + index % 3) as usize
        });
        let refs = self.chunks.get_disjoint_mut(around).ok()?;
        let mut region = Region::new(self.env, cx, cz, refs.into(), [true; 9]);
        region.lit = true;
        let pos = BlockPos::new(at[0], at[1], at[2]);
        let state = region.get(pos);
        Some(work(&mut region, state, pos))
    }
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

    fn reshaped(&mut self, at: Spot, way: usize) -> (Option<BlockState>, Vec<(BlockId, Spot)>) {
        let work = |region: &mut Region, state, pos: BlockPos| {
            let way = Direction::ALL[way];
            let mut kept: [Ticks<BlockId>; 9] = Default::default();
            region.swap_block_ticks(&mut kept);
            let near = region.get(pos.relative(way, 1));
            let new = update_shape(region, state, pos, way, near);
            region.swap_block_ticks(&mut kept);
            let ticks = kept.into_iter().flat_map(|ticks| ticks.list);
            let ticks = ticks.map(|(block, x, y, z, _)| (block, [x, y, z]));
            ((new != state).then_some(new), ticks.collect())
        };
        self.region(at, work).unwrap_or_default()
    }

    fn holds_on(&mut self, at: Spot) -> bool {
        self.region(at, |region, state, pos| can_survive(region, state, pos))
            .unwrap_or(true)
    }
}
