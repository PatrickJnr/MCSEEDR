//! Nether feature types: deltas, replace blobs, neighbour spread, stepped columns, huge fungi.

use std::sync::Arc;

use anyhow::Result;
use chunker_data::blocks::{BlockId, BlockState};
use serde_json::Value;

use crate::block_set::StateSet;
use crate::codec::{field, i32_field, opt_f32, str_field};
use crate::feature::Region;
use crate::feature::behaviour::can_survive;
use crate::feature::predicate::BlockPredicate;
use crate::feature::provider::StateProvider;
use crate::feature::placement;
use crate::feature::registry::{Parser, PlacedFeature};
use crate::providers::{IntProvider, mth_next_int};
use crate::random::RandomSource;
use crate::structure::geom::{BlockPos, Direction};

/// `BlockPos.manhattanOrdered`: positions by increasing Manhattan distance, each z mirrored.
fn manhattan_ordered(
    origin: BlockPos,
    reach_x: i32,
    reach_y: i32,
    reach_z: i32,
    max_depth: i32,
) -> impl Iterator<Item = BlockPos> {
    let (mut depth, mut max_x, mut max_y, mut x, mut y) = (0, 0, 0, 0, 0);
    let mut mirror: Option<BlockPos> = None;
    let mut done = false;
    std::iter::from_fn(move || {
        if let Some(p) = mirror.take() {
            return Some(BlockPos::new(p.x, p.y, origin.z - (p.z - origin.z)));
        }
        if done {
            return None;
        }
        loop {
            if y > max_y {
                x += 1;
                if x > max_x {
                    depth += 1;
                    if depth > max_depth {
                        done = true;
                        return None;
                    }
                    max_x = reach_x.min(depth);
                    x = -max_x;
                }
                max_y = reach_y.min(depth - x.abs());
                y = -max_y;
            }
            let (xx, yy) = (x, y);
            y += 1;
            let zz = depth - xx.abs() - yy.abs();
            if zz <= reach_z {
                let p = BlockPos::new(origin.x + xx, origin.y + yy, origin.z + zz);
                if zz != 0 {
                    mirror = Some(p);
                }
                return Some(p);
            }
        }
    })
}

/// `BlockPos.withinBoxByManhattanDistance`.
fn within_box_by_manhattan(origin: BlockPos, rx: i32, ry: i32, rz: i32) -> impl Iterator<Item = BlockPos> {
    manhattan_ordered(origin, rx, ry, rz, rx + ry + rz)
}

/// `Vec3i.distManhattan` (sums as floats like vanilla; exact for block distances).
fn dist_manhattan(a: BlockPos, b: BlockPos) -> i32 {
    (a.x - b.x).abs() + (a.y - b.y).abs() + (a.z - b.z).abs()
}

/// `DeltaFeature`.
pub struct Delta {
    contents: BlockState,
    rim: BlockState,
    size: IntProvider,
    rim_size: IntProvider,
}

impl Delta {
    pub fn parse(p: &Parser, json: &Value) -> Result<Self> {
        Ok(Self {
            contents: p.state(field(json, "contents")?)?,
            rim: p.state(field(json, "rim")?)?,
            size: IntProvider::parse(field(json, "size")?)?,
            rim_size: IntProvider::parse(field(json, "rim_size")?)?,
        })
    }

    pub fn place(&self, region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
        let mut any = false;
        let spawn_rim = random.next_double() < 0.9;
        let rim_x = if spawn_rim {
            self.rim_size.sample(random)
        } else {
            0
        };
        let rim_z = if spawn_rim {
            self.rim_size.sample(random)
        } else {
            0
        };
        let has_rim = spawn_rim && rim_x != 0 && rim_z != 0;
        let radius_x = self.size.sample(random);
        let radius_z = self.size.sample(random);
        let limit = radius_x.max(radius_z);
        for pos in within_box_by_manhattan(origin, radius_x, 0, radius_z) {
            if dist_manhattan(pos, origin) > limit {
                break;
            }
            if self.is_clear(region, pos) {
                if has_rim {
                    any = true;
                    region.set_and_update(pos, self.rim);
                }
                let offset = pos.offset(rim_x, 0, rim_z);
                if self.is_clear(region, offset) {
                    any = true;
                    region.set_and_update(offset, self.contents);
                }
            }
        }
        any
    }

    fn is_clear(&self, region: &Region, pos: BlockPos) -> bool {
        let b = &region.env.b;
        let block = region.block_of(pos);
        if block == region.env.blocks.block_of(self.contents) {
            return false;
        }
        let cannot_replace = [
            b.bedrock,
            b.nether_bricks,
            b.nether_brick_fence,
            b.nether_brick_stairs,
            b.nether_wart,
            b.chest,
            b.spawner,
        ];
        if cannot_replace.contains(&block) {
            return false;
        }
        Direction::ALL
            .iter()
            .all(|d| region.flags(pos.relative(*d, 1)).is_air() == (*d == Direction::Up))
    }
}

/// `ReplaceBlobsFeature`.
pub struct ReplaceBlobs {
    target: BlockId,
    state: BlockState,
    radius: IntProvider,
}

impl ReplaceBlobs {
    pub fn parse(p: &Parser, json: &Value) -> Result<Self> {
        let target = p.state(field(json, "target")?)?;
        Ok(Self {
            target: p.reg.blocks.block_of(target),
            state: p.state(field(json, "state")?)?,
            radius: IntProvider::parse(field(json, "radius")?)?,
        })
    }

    pub fn place(&self, region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
        let min_y = region.min_y();
        let mut cursor = BlockPos::new(origin.x, origin.y.clamp(min_y + 1, region.max_y()), origin.z);
        let center = loop {
            if cursor.y <= min_y + 1 {
                return false;
            }
            if region.is(cursor, self.target) {
                break cursor;
            }
            cursor = cursor.below();
        };
        let rx = self.radius.sample(random);
        let ry = self.radius.sample(random);
        let rz = self.radius.sample(random);
        let max = rx.max(ry.max(rz));
        let mut any = false;
        for pos in within_box_by_manhattan(center, rx, ry, rz) {
            if dist_manhattan(pos, center) > max {
                break;
            }
            if region.is(pos, self.target) {
                region.set_and_update(pos, self.state);
                any = true;
            }
        }
        any
    }
}

/// `SingleBlockPillarFeature`.
pub struct SingleBlockPillar {
    block: Arc<StateProvider>,
    can_replace: Option<BlockPredicate>,
    direction: Direction,
    chance_to_continue: f32,
    cap: Option<Arc<PlacedFeature>>,
}

impl SingleBlockPillar {
    pub fn parse(p: &Parser, json: &Value) -> Result<Self> {
        Ok(Self {
            block: p.provider(field(json, "block")?)?,
            can_replace: json
                .get("can_replace")
                .map(|v| BlockPredicate::parse(p, v))
                .transpose()?,
            direction: Direction::parse(str_field(json, "direction")?)?,
            chance_to_continue: opt_f32(json, "chance_to_continue", 1.0)?,
            cap: json.get("cap_feature").map(|v| p.placed(v)).transpose()?,
        })
    }

    pub fn place(&self, region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
        let mut pos = origin;
        while self.can_replace.as_ref().is_none_or(|c| c.test(region, pos))
            && random.next_float() < self.chance_to_continue
            && !region.is_outside_build_height(pos.y)
        {
            let s = self.block.get(region, random, pos);
            region.set(pos, s, 2);
            pos = pos.relative(self.direction, 1);
        }
        if let Some(cap) = &self.cap {
            placement::place(region, cap, None, random, pos.relative(self.direction.opposite(), 1));
        }
        true
    }
}

/// `ProjectedRandomPatchySquare`.
pub struct ProjectedRandomPatchySquare {
    block: Arc<StateProvider>,
    project_through: BlockPredicate,
    size: IntProvider,
    max_projection_height: i32,
}

impl ProjectedRandomPatchySquare {
    pub fn parse(p: &Parser, json: &Value) -> Result<Self> {
        Ok(Self {
            block: p.provider(field(json, "block")?)?,
            project_through: BlockPredicate::parse(p, field(json, "project_through")?)?,
            size: IntProvider::parse(field(json, "size")?)?,
            max_projection_height: i32_field(json, "max_projection_height")?,
        })
    }

    pub fn place(&self, region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
        let size = self.size.sample(random);
        let bound = size * size + 1;
        for dx in -size..=size {
            for dz in -size..=size {
                if random.next_int_bounded(bound) >= bound - dx.abs() * dz.abs() {
                    continue;
                }
                let mut pos = origin.offset(dx, 0, dz);
                let mut left = self.max_projection_height;
                while self.project_through.test(region, pos.below()) {
                    pos = pos.below();
                    left -= 1;
                    if left <= 0 {
                        break;
                    }
                }
                if let Some(s) = self.block.get_optional(region, random, pos) {
                    region.set(pos, s, 2);
                }
            }
        }
        true
    }
}

/// `RandomNeighborSpreadFeature`.
pub struct RandomNeighborSpread {
    block: Arc<StateProvider>,
    accepted: Arc<StateSet>,
    can_replace: BlockPredicate,
    attempts: IntProvider,
    xz_offset: IntProvider,
    y_offset: IntProvider,
}

impl RandomNeighborSpread {
    pub fn parse(p: &Parser, json: &Value) -> Result<Self> {
        Ok(Self {
            block: p.provider(field(json, "block")?)?,
            accepted: p.block_set(field(json, "accepted_neighbors")?)?,
            can_replace: BlockPredicate::parse(p, field(json, "can_replace")?)?,
            attempts: IntProvider::parse(field(json, "attempts")?)?,
            xz_offset: IntProvider::parse(field(json, "xz_offset")?)?,
            y_offset: IntProvider::parse(field(json, "y_offset")?)?,
        })
    }

    pub fn place(&self, region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
        let s = self.block.get(region, random, origin);
        region.set(origin, s, 2);
        let attempts = self.attempts.sample(random);
        for _ in 0..attempts {
            let dx = self.xz_offset.sample(random);
            let dy = self.y_offset.sample(random);
            let dz = self.xz_offset.sample(random);
            let pos = origin.offset(dx, dy, dz);
            if self.can_replace.test(region, pos) {
                let mut neighbours = 0;
                for d in Direction::ALL {
                    if self.accepted.contains(region.get(pos.relative(d, 1))) {
                        neighbours += 1;
                    }
                    if neighbours > 1 {
                        break;
                    }
                }
                if neighbours == 1 {
                    let s = self.block.get(region, random, pos);
                    region.set(pos, s, 2);
                }
            }
        }
        true
    }
}

/// `SteppedColumnClusterFeature` (basalt columns).
pub struct SteppedColumnCluster {
    block: Arc<StateProvider>,
    continue_through: BlockPredicate,
    can_replace: BlockPredicate,
    cannot_place_on: Arc<StateSet>,
    cluster_reach: IntProvider,
    column_count: IntProvider,
    column_reach: IntProvider,
    height: IntProvider,
}

impl SteppedColumnCluster {
    pub fn parse(p: &Parser, json: &Value) -> Result<Self> {
        Ok(Self {
            block: p.provider(field(json, "block")?)?,
            continue_through: BlockPredicate::parse(p, field(json, "continue_through")?)?,
            can_replace: BlockPredicate::parse(p, field(json, "can_replace")?)?,
            cannot_place_on: p.block_set(field(json, "cannot_place_on")?)?,
            cluster_reach: IntProvider::parse(field(json, "cluster_reach")?)?,
            column_count: IntProvider::parse(field(json, "column_count")?)?,
            column_reach: IntProvider::parse(field(json, "column_reach")?)?,
            height: IntProvider::parse(field(json, "height")?)?,
        })
    }

    pub fn place(&self, region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
        if !self.can_place_at(region, origin) {
            return false;
        }
        let column_height = self.height.sample(random);
        let reach = column_height.min(self.cluster_reach.sample(random));
        let count = self.column_count.sample(random);
        let mut placed = false;
        // `BlockPos.randomBetweenClosed` over a flat square.
        let width = 2 * reach + 1;
        for _ in 0..count {
            let x = origin.x - reach + random.next_int_bounded(width);
            let y = origin.y + random.next_int_bounded(1);
            let z = origin.z - reach + random.next_int_bounded(width);
            let pos = BlockPos::new(x, y, z);
            let blocks_y = column_height - dist_manhattan(pos, origin);
            if blocks_y >= 0 {
                let column_reach = self.column_reach.sample(random);
                placed |= self.place_column(region, random, pos, blocks_y, column_reach);
            }
        }
        placed
    }

    fn place_column(
        &self,
        region: &mut Region,
        random: &mut dyn RandomSource,
        origin: BlockPos,
        height: i32,
        reach: i32,
    ) -> bool {
        let mut any = false;
        // `BlockPos.betweenClosed`: x fastest, then z (y is fixed).
        for z in origin.z - reach..=origin.z + reach {
            for x in origin.x - reach..=origin.x + reach {
                let pos = BlockPos::new(x, origin.y, z);
                let step_limit = dist_manhattan(pos, origin);
                let column = if self.can_replace.test(region, pos) {
                    self.find_surface(region, pos, step_limit)
                } else {
                    self.find_air(region, pos, step_limit)
                };
                let Some(mut cursor) = column else { continue };
                let mut blocks_y = height - step_limit / 2;
                while blocks_y >= 0 {
                    if self.can_replace.test(region, cursor) {
                        let s = self.block.get(region, random, cursor);
                        region.set_and_update(cursor, s);
                        cursor = cursor.above();
                        any = true;
                    } else {
                        if !self.continue_through.test(region, cursor) {
                            break;
                        }
                        cursor = cursor.above();
                    }
                    blocks_y -= 1;
                }
            }
        }
        any
    }

    fn find_surface(&self, region: &Region, mut cursor: BlockPos, mut limit: i32) -> Option<BlockPos> {
        while cursor.y > region.min_y() + 1 && limit > 0 {
            limit -= 1;
            if self.can_place_at(region, cursor) {
                return Some(cursor);
            }
            cursor = cursor.below();
        }
        None
    }

    fn can_place_at(&self, region: &Region, pos: BlockPos) -> bool {
        if !self.can_replace.test(region, pos) {
            return false;
        }
        let below = region.get(pos.below());
        !region.env.blocks.flags(below).is_air() && !self.cannot_place_on.contains(below)
    }

    fn find_air(&self, region: &Region, mut cursor: BlockPos, mut limit: i32) -> Option<BlockPos> {
        while cursor.y <= region.max_y() && limit > 0 {
            limit -= 1;
            let s = region.get(cursor);
            if self.cannot_place_on.contains(s) {
                return None;
            }
            if region.env.blocks.flags(s).is_air() {
                return Some(cursor);
            }
            cursor = cursor.above();
        }
        None
    }
}

/// `HugeFungusFeature`.
pub struct HugeFungus {
    valid_base: BlockId,
    stem: BlockState,
    hat: BlockState,
    decor: BlockState,
    replaceable: BlockPredicate,
    planted: bool,
}

impl HugeFungus {
    pub fn parse(p: &Parser, json: &Value) -> Result<Self> {
        let base = p.state(field(json, "valid_base_block")?)?;
        Ok(Self {
            valid_base: p.reg.blocks.block_of(base),
            stem: p.state(field(json, "stem_state")?)?,
            hat: p.state(field(json, "hat_state")?)?,
            decor: p.state(field(json, "decor_state")?)?,
            replaceable: BlockPredicate::parse(p, field(json, "replaceable_blocks")?)?,
            planted: json.get("planted").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    pub fn place(&self, region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
        if !region.is(origin.below(), self.valid_base) {
            return false;
        }
        let mut total = mth_next_int(random, 4, 13);
        if random.next_int_bounded(12) == 0 {
            total *= 2;
        }
        if !self.planted && origin.y + total + 1 >= region.env.gen_depth {
            return false;
        }
        let huge = !self.planted && random.next_float() < 0.06;
        region.set(origin, BlockState::AIR, 260);
        self.place_stem(region, random, origin, total, huge);
        self.place_hat(region, random, origin, total, huge);
        true
    }

    fn is_replaceable(&self, region: &Region, pos: BlockPos, check_plants: bool) -> bool {
        region.flags(pos).can_be_replaced() || (check_plants && self.replaceable.test(region, pos))
    }

    /// `WorldGenRegion.destroyBlock(pos, true)` without drops (only used for planted fungi).
    fn destroy(region: &mut Region, pos: BlockPos) {
        if !region.flags(pos).is_air() {
            // Planted fungi only come from bone meal; source fluids are enough here.
            let env = region.env;
            let fluid = region.fluid(pos);
            let state = if fluid.is_water() {
                env.blocks.block(env.b.water).default_state
            } else if fluid.is_lava() {
                env.blocks.block(env.b.lava).default_state
            } else {
                BlockState::AIR
            };
            region.set(pos, state, 3);
        }
    }

    fn place_stem(
        &self,
        region: &mut Region,
        random: &mut dyn RandomSource,
        origin: BlockPos,
        total: i32,
        huge: bool,
    ) {
        let r: i32 = if huge { 1 } else { 0 };
        for dx in -r..=r {
            for dz in -r..=r {
                let corner = huge && dx.abs() == r && dz.abs() == r;
                for dy in 0..total {
                    let pos = origin.offset(dx, dy, dz);
                    if self.is_replaceable(region, pos, true) {
                        if self.planted {
                            if !region.flags(pos.below()).is_air() {
                                Self::destroy(region, pos);
                            }
                            region.set_and_update(pos, self.stem);
                        } else if corner {
                            if random.next_float() < 0.1 {
                                region.set_and_update(pos, self.stem);
                            }
                        } else {
                            region.set_and_update(pos, self.stem);
                        }
                    }
                }
            }
        }
    }

    fn place_hat(
        &self,
        region: &mut Region,
        random: &mut dyn RandomSource,
        origin: BlockPos,
        total: i32,
        huge: bool,
    ) {
        let vines = region.env.blocks.block_of(self.hat) == region.env.b.nether_wart_block;
        let hat_height = (random.next_int_bounded(1 + total / 3) + 5).min(total);
        let start = total - hat_height;
        for dy in start..=total {
            let mut radius = if dy < total - random.next_int_bounded(3) {
                2
            } else {
                1
            };
            if hat_height > 8 && dy < start + 4 {
                radius = 3;
            }
            if huge {
                radius += 1;
            }
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let edge_x = dx == -radius || dx == radius;
                    let edge_z = dz == -radius || dz == radius;
                    let inside = !edge_x && !edge_z && dy != total;
                    let corner = edge_x && edge_z;
                    let bottom = dy < start + 3;
                    let pos = origin.offset(dx, dy, dz);
                    if !self.is_replaceable(region, pos, false) {
                        continue;
                    }
                    if self.planted && !region.flags(pos.below()).is_air() {
                        Self::destroy(region, pos);
                    }
                    if bottom {
                        if !inside {
                            self.place_drop(region, random, pos, vines);
                        }
                    } else if inside {
                        self.place_hat_block(region, random, pos, 0.1, 0.2, if vines { 0.1 } else { 0.0 });
                    } else if corner {
                        self.place_hat_block(region, random, pos, 0.01, 0.7, if vines { 0.083 } else { 0.0 });
                    } else {
                        self.place_hat_block(
                            region,
                            random,
                            pos,
                            5.0E-4,
                            0.98,
                            if vines { 0.07 } else { 0.0 },
                        );
                    }
                }
            }
        }
    }

    fn place_hat_block(
        &self,
        region: &mut Region,
        random: &mut dyn RandomSource,
        pos: BlockPos,
        decor: f32,
        hat: f32,
        vines: f32,
    ) {
        if random.next_float() < decor {
            region.set_and_update(pos, self.decor);
        } else if random.next_float() < hat {
            region.set_and_update(pos, self.hat);
            if random.next_float() < vines {
                weeping_vines(region, random, pos);
            }
        }
    }

    fn place_drop(&self, region: &mut Region, random: &mut dyn RandomSource, pos: BlockPos, vines: bool) {
        if region.is(pos.below(), region.env.blocks.block_of(self.hat)) {
            region.set_and_update(pos, self.hat);
        } else if (random.next_float() as f64) < 0.15 {
            region.set_and_update(pos, self.hat);
            if vines && random.next_int_bounded(11) == 0 {
                weeping_vines(region, random, pos);
            }
        }
    }
}

/// `HugeFungusFeature.tryPlaceWeepingVines`.
fn weeping_vines(region: &mut Region, random: &mut dyn RandomSource, hat: BlockPos) {
    let start = hat.below();
    if !region.is_empty_block(start) {
        return;
    }
    let mut goal = mth_next_int(random, 1, 5);
    if random.next_int_bounded(7) == 0 {
        goal *= 2;
    }
    let env = region.env;
    let mut pos = start;
    for h in 0..=goal {
        if region.is_empty_block(pos) {
            if h == goal || !region.is_empty_block(pos.below()) {
                let age = mth_next_int(random, 23, 25);
                let s = env.blocks.block(env.b.weeping_vines).default_state;
                let s = env.blocks.with_property(s, "age", &age.to_string()).unwrap();
                region.set(pos, s, 2);
                break;
            }
            region.set(pos, env.blocks.block(env.b.weeping_vines_plant).default_state, 2);
        }
        pos = pos.below();
    }
}

pub struct BasaltColumns {
    height: IntProvider,
    reach: IntProvider,
}

impl BasaltColumns {
    pub fn parse(_p: &Parser, json: &Value) -> Result<Self> {
        Ok(Self {
            height: IntProvider::parse(field(json, "height")?)?,
            reach: IntProvider::parse(field(json, "reach")?)?,
        })
    }

    pub fn place(&self, region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
        let sea_level = region.env.sea_level;
        if !basalt_columns_can_place(region, sea_level, origin) {
            return false;
        }
        let height = self.height.sample(random);
        let near = random.next_float() < 0.9;
        let spread = height.min(if near { 5 } else { 8 });
        let tries = if near { 50 } else { 15 };
        let mut placed = false;
        for _ in 0..tries {
            // `BlockPos.randomBetweenClosed`
            let dx = random.next_int_bounded(spread * 2 + 1) - spread;
            let dy = random.next_int_bounded(1);
            let dz = random.next_int_bounded(spread * 2 + 1) - spread;
            let pos = origin.offset(dx, dy, dz);
            let distance = pos.dist_manhattan(origin);
            let column_height = height - distance;
            if column_height >= 0 {
                let reach = self.reach.sample(random);
                placed |= place_basalt_column(region, sea_level, pos, column_height, reach);
            }
        }
        placed
    }
}

fn basalt_cannot_replace(block: BlockId, b: &crate::feature::blocks::KnownBlocks) -> bool {
    [
        b.lava,
        b.bedrock,
        b.magma_block,
        b.soul_sand,
        b.nether_bricks,
        b.nether_brick_fence,
        b.nether_brick_stairs,
        b.nether_wart,
        b.chest,
        b.spawner,
    ]
    .contains(&block)
}

fn basalt_air_or_lava_ocean(region: &Region, sea_level: i32, pos: BlockPos) -> bool {
    let b = &region.env.b;
    region.is_empty_block(pos) || (region.is(pos, b.lava) && pos.y <= sea_level)
}

fn basalt_columns_can_place(region: &Region, sea_level: i32, pos: BlockPos) -> bool {
    if !basalt_air_or_lava_ocean(region, sea_level, pos) {
        return false;
    }
    let below = pos.below();
    let state = region.get(below);
    !region.env.blocks.flags(state).is_air()
        && !basalt_cannot_replace(region.block_of(below), &region.env.b)
}

fn basalt_move_down_to_ground(
    region: &Region,
    sea_level: i32,
    mut pos: BlockPos,
    mut distance: i32,
) -> Option<BlockPos> {
    while pos.y > region.min_y() + 1 && distance > 0 {
        distance -= 1;
        if basalt_columns_can_place(region, sea_level, pos) {
            return Some(pos);
        }
        pos = pos.below();
    }
    None
}

fn basalt_move_up_to_air(
    region: &Region,
    mut pos: BlockPos,
    mut distance: i32,
) -> Option<BlockPos> {
    while pos.y <= region.max_y() && distance > 0 {
        distance -= 1;
        let state = region.get(pos);
        if basalt_cannot_replace(region.block_of(pos), &region.env.b) {
            return None;
        }
        if region.env.blocks.flags(state).is_air() {
            return Some(pos);
        }
        pos = pos.above();
    }
    None
}

fn place_basalt_column(
    region: &mut Region,
    sea_level: i32,
    pos: BlockPos,
    height: i32,
    reach: i32,
) -> bool {
    let basalt = region.env.blocks.block(region.env.b.basalt).default_state;
    let mut placed = false;
    for z in pos.z - reach..=pos.z + reach {
        for x in pos.x - reach..=pos.x + reach {
            let column_pos = BlockPos::new(x, pos.y, z);
            let distance = column_pos.dist_manhattan(pos);
            let start = if basalt_air_or_lava_ocean(region, sea_level, column_pos) {
                basalt_move_down_to_ground(region, sea_level, column_pos, distance)
            } else {
                basalt_move_up_to_air(region, column_pos, distance)
            };
            let Some(mut cursor) = start else { continue };
            let mut remaining = height - distance / 2;
            while remaining >= 0 {
                if basalt_air_or_lava_ocean(region, sea_level, cursor) {
                    region.set(cursor, basalt, 2);
                    cursor = cursor.above();
                    placed = true;
                } else {
                    if region.block_of(cursor) != region.env.b.basalt {
                        break;
                    }
                    cursor = cursor.above();
                }
                remaining -= 1;
            }
        }
    }
    placed
}

fn basalt_pillar_try(region: &mut Region, random: &mut dyn RandomSource, pos: BlockPos, basalt: BlockState) {
    if random.next_bool() {
        region.set(pos, basalt, 2);
    }
}

fn basalt_pillar_stop_or_place(
    region: &mut Region,
    random: &mut dyn RandomSource,
    pos: BlockPos,
    basalt: BlockState,
) -> bool {
    if random.next_int_bounded(10) != 0 {
        region.set(pos, basalt, 2);
        true
    } else {
        false
    }
}

pub fn basalt_pillar(region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
    if !region.is_empty_block(origin) || region.is_empty_block(origin.above()) {
        return false;
    }
    let basalt = region.env.blocks.block(region.env.b.basalt).default_state;
    let mut cursor = origin;
    let mut north = true;
    let mut south = true;
    let mut west = true;
    let mut east = true;
    while region.is_empty_block(cursor) {
        if region.is_outside_build_height(cursor.y) {
            return true;
        }
        region.set(cursor, basalt, 2);
        if north {
            north = basalt_pillar_stop_or_place(region, random, cursor.relative(Direction::North, 1), basalt);
        }
        if south {
            south = basalt_pillar_stop_or_place(region, random, cursor.relative(Direction::South, 1), basalt);
        }
        if west {
            west = basalt_pillar_stop_or_place(region, random, cursor.relative(Direction::West, 1), basalt);
        }
        if east {
            east = basalt_pillar_stop_or_place(region, random, cursor.relative(Direction::East, 1), basalt);
        }
        cursor = cursor.below();
    }
    cursor = cursor.above();
    basalt_pillar_try(region, random, cursor.relative(Direction::North, 1), basalt);
    basalt_pillar_try(region, random, cursor.relative(Direction::South, 1), basalt);
    basalt_pillar_try(region, random, cursor.relative(Direction::West, 1), basalt);
    basalt_pillar_try(region, random, cursor.relative(Direction::East, 1), basalt);
    cursor = cursor.below();
    for dx in -3i32..4 {
        for dz in -3i32..4 {
            let k = dx.abs() * dz.abs();
            if random.next_int_bounded(10) < 10 - k {
                let mut pos = cursor.offset(dx, 0, dz);
                let mut limit = 3;
                while region.is_empty_block(pos.below()) {
                    pos = pos.below();
                    limit -= 1;
                    if limit <= 0 {
                        break;
                    }
                }
                if !region.is_empty_block(pos.below()) {
                    region.set(pos, basalt, 2);
                }
            }
        }
    }
    true
}

pub fn glowstone_blob(region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
    let b = &region.env.b;
    if !region.is_empty_block(origin) {
        return false;
    }
    let above = region.block_of(origin.above());
    if above != b.netherrack && above != b.basalt && above != b.blackstone {
        return false;
    }
    let glowstone = region.env.blocks.block(b.glowstone).default_state;
    region.set(origin, glowstone, 2);
    for _ in 0..1500 {
        let dx = random.next_int_bounded(8) - random.next_int_bounded(8);
        let dy = -random.next_int_bounded(12);
        let dz = random.next_int_bounded(8) - random.next_int_bounded(8);
        let pos = origin.offset(dx, dy, dz);
        if !region.is_empty_block(pos) {
            continue;
        }
        let mut count = 0;
        for d in Direction::ALL {
            if region.is(pos.relative(d, 1), b.glowstone) {
                count += 1;
            }
            if count > 1 {
                break;
            }
        }
        if count == 1 {
            region.set(pos, glowstone, 2);
        }
    }
    true
}

pub struct NetherForestVegetation {
    spread_height: i32,
    spread_width: i32,
    state_provider: Arc<StateProvider>,
}

impl NetherForestVegetation {
    pub fn parse(p: &Parser, json: &Value) -> Result<Self> {
        Ok(Self {
            spread_height: crate::codec::i32_field(json, "spread_height")?,
            spread_width: crate::codec::i32_field(json, "spread_width")?,
            state_provider: p.provider(field(json, "state_provider")?)?,
        })
    }

    pub fn place(&self, region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
        if !region.env.t.nylium.contains(region.get(origin.below())) {
            return false;
        }
        let y = origin.y;
        if y < region.min_y() + 1 || y >= region.max_y() {
            return false;
        }
        let mut placed = 0;
        for _ in 0..self.spread_width * self.spread_width {
            let dx = random.next_int_bounded(self.spread_width) - random.next_int_bounded(self.spread_width);
            let dy = random.next_int_bounded(self.spread_height) - random.next_int_bounded(self.spread_height);
            let dz = random.next_int_bounded(self.spread_width) - random.next_int_bounded(self.spread_width);
            let pos = origin.offset(dx, dy, dz);
            let state = self.state_provider.get(region, random, pos);
            if region.is_empty_block(pos) && pos.y > region.min_y() && can_survive(region, state, pos) {
                region.set(pos, state, 2);
                placed += 1;
            }
        }
        placed > 0
    }
}

pub struct TwistingVines {
    max_height: i32,
    spread_height: i32,
    spread_width: i32,
}

impl TwistingVines {
    pub fn parse(json: &Value) -> Result<Self> {
        Ok(Self {
            max_height: crate::codec::i32_field(json, "max_height")?,
            spread_height: crate::codec::i32_field(json, "spread_height")?,
            spread_width: crate::codec::i32_field(json, "spread_width")?,
        })
    }

    pub fn place(&self, region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
        if twisting_not_suitable(region, origin) {
            return false;
        }
        let head = region.env.blocks.block(region.env.b.twisting_vines).default_state;
        let plant = region.env.blocks.block(region.env.b.twisting_vines_plant).default_state;
        for _ in 0..self.spread_width * self.spread_width {
            let dx = mth_next_int(random, -self.spread_width, self.spread_width);
            let dy = mth_next_int(random, -self.spread_height, self.spread_height);
            let dz = mth_next_int(random, -self.spread_width, self.spread_width);
            let pos = origin.offset(dx, dy, dz);
            let Some(up) = twisting_can_generate(region, pos) else { continue };
            if twisting_not_suitable(region, up) {
                continue;
            }
            let mut length = mth_next_int(random, 1, self.max_height);
            if random.next_int_bounded(6) == 0 {
                length *= 2;
            }
            if random.next_int_bounded(5) == 0 {
                length = 1;
            }
            twisting_vine_column(region, random, up, length, head, plant);
        }
        true
    }
}

fn twisting_not_suitable(region: &Region, pos: BlockPos) -> bool {
    if !region.is_empty_block(pos) {
        return true;
    }
    let b = &region.env.b;
    let below = region.block_of(pos.below());
    below != b.netherrack && below != b.warped_nylium && below != b.warped_wart_block
}

fn twisting_can_generate(region: &Region, mut pos: BlockPos) -> Option<BlockPos> {
    loop {
        pos = pos.below();
        if region.is_outside_build_height(pos.y) {
            return None;
        }
        if !region.is_empty_block(pos) {
            break;
        }
    }
    Some(pos.above())
}

fn twisting_vine_column(
    region: &mut Region,
    random: &mut dyn RandomSource,
    mut pos: BlockPos,
    max_length: i32,
    head: BlockState,
    plant: BlockState,
) {
    for i in 1..=max_length {
        if region.is_empty_block(pos) {
            if i == max_length || !region.is_empty_block(pos.above()) {
                let age = mth_next_int(random, 17, 25);
                let state = region
                    .env
                    .blocks
                    .with_property(head, "age", &age.to_string())
                    .unwrap_or(head);
                region.set(pos, state, 2);
                break;
            }
            region.set(pos, plant, 2);
        }
        pos = pos.above();
    }
}

pub fn weeping_vines_feature(region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
    let b = &region.env.b;
    if !region.is_empty_block(origin) {
        return false;
    }
    let above = region.block_of(origin.above());
    if above != b.netherrack && above != b.nether_wart_block {
        return false;
    }
    let wart = region.env.blocks.block(b.nether_wart_block).default_state;
    region.set(origin, wart, 2);
    for _ in 0..200 {
        let dx = random.next_int_bounded(6) - random.next_int_bounded(6);
        let dy = random.next_int_bounded(2) - random.next_int_bounded(5);
        let dz = random.next_int_bounded(6) - random.next_int_bounded(6);
        let pos = origin.offset(dx, dy, dz);
        if !region.is_empty_block(pos) {
            continue;
        }
        let mut count = 0;
        for d in Direction::ALL {
            let block = region.block_of(pos.relative(d, 1));
            if block == b.netherrack || block == b.nether_wart_block {
                count += 1;
            }
            if count > 1 {
                break;
            }
        }
        if count == 1 {
            region.set(pos, wart, 2);
        }
    }
    let head = region.env.blocks.block(b.weeping_vines).default_state;
    let plant = region.env.blocks.block(b.weeping_vines_plant).default_state;
    for _ in 0..100 {
        let dx = random.next_int_bounded(8) - random.next_int_bounded(8);
        let dy = random.next_int_bounded(2) - random.next_int_bounded(7);
        let dz = random.next_int_bounded(8) - random.next_int_bounded(8);
        let pos = origin.offset(dx, dy, dz);
        if !region.is_empty_block(pos) {
            continue;
        }
        let above = region.block_of(pos.above());
        if above != b.netherrack && above != b.nether_wart_block {
            continue;
        }
        let mut length = mth_next_int(random, 1, 8);
        if random.next_int_bounded(6) == 0 {
            length *= 2;
        }
        if random.next_int_bounded(5) == 0 {
            length = 1;
        }
        weeping_vine_column(region, random, pos, length, head, plant);
    }
    true
}

fn weeping_vine_column(
    region: &mut Region,
    random: &mut dyn RandomSource,
    mut pos: BlockPos,
    length: i32,
    head: BlockState,
    plant: BlockState,
) {
    for i in 0..=length {
        if region.is_empty_block(pos) {
            if i == length || !region.is_empty_block(pos.below()) {
                let age = mth_next_int(random, 17, 25);
                let state = region
                    .env
                    .blocks
                    .with_property(head, "age", &age.to_string())
                    .unwrap_or(head);
                region.set(pos, state, 2);
                break;
            }
            region.set(pos, plant, 2);
        }
        pos = pos.below();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manhattan_order_starts_at_origin_and_mirrors_z() {
        let o = BlockPos::new(0, 0, 0);
        let v: Vec<_> = manhattan_ordered(o, 1, 1, 1, 3)
            .take(8)
            .map(|p| (p.x, p.y, p.z))
            .collect();
        assert_eq!(
            v,
            vec![
                (0, 0, 0),
                (-1, 0, 0),
                (0, -1, 0),
                (0, 0, 1),
                (0, 0, -1),
                (0, 1, 0),
                (1, 0, 0),
                (-1, -1, 0)
            ]
        );
        assert_eq!(manhattan_ordered(o, 1, 1, 1, 3).count(), 27);
    }
}
