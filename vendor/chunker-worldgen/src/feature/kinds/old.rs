//! Feature types that only older releases have.

use anyhow::Result;
use chunker_data::blocks::{BlockId, BlockState};
use serde_json::Value;

use std::sync::Arc;

use super::{coral_claw, coral_tree, mark_above_for_post_processing};
use crate::codec::{as_array, field, i32_field, opt_i32};
use crate::feature::Region;
use crate::feature::placement;
use crate::feature::registry::{Parser, PlacedFeature};
use crate::providers::IntProvider;
use crate::random::RandomSource;
use crate::structure::geom::{BlockPos, Direction};

/// `RandomPatchFeature` (up to 1.21.11).
pub struct RandomPatch {
    tries: i32,
    xz_spread: i32,
    y_spread: i32,
    feature: Arc<PlacedFeature>,
}

impl RandomPatch {
    pub fn parse(p: &Parser, json: &Value) -> Result<Self> {
        Ok(Self {
            tries: opt_i32(json, "tries", 128)?,
            xz_spread: opt_i32(json, "xz_spread", 7)?,
            y_spread: opt_i32(json, "y_spread", 3)?,
            feature: p.placed(field(json, "feature")?)?,
        })
    }

    pub fn place(&self, region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
        let (xz, y) = (self.xz_spread + 1, self.y_spread + 1);
        let mut placed = false;
        for _ in 0..self.tries {
            let dx = random.next_int_bounded(xz) - random.next_int_bounded(xz);
            let dy = random.next_int_bounded(y) - random.next_int_bounded(y);
            let dz = random.next_int_bounded(xz) - random.next_int_bounded(xz);
            placed |= placement::place(region, &self.feature, None, random, origin.offset(dx, dy, dz));
        }
        placed
    }
}

/// `BaseDiskFeature` of 1.18.2, as `DiskReplaceFeature` or as `IcePatchFeature`.
pub struct OldDisk {
    ice_patch: bool,
    state: BlockState,
    targets: Vec<BlockId>,
    radius: IntProvider,
    half_height: i32,
}

impl OldDisk {
    pub fn parse(p: &Parser, json: &Value, ice_patch: bool) -> Result<Self> {
        Ok(Self {
            ice_patch,
            state: p.state(field(json, "state")?)?,
            targets: as_array(field(json, "targets")?)?
                .iter()
                .map(|t| Ok(p.reg.blocks.block_of(p.state(t)?)))
                .collect::<Result<_>>()?,
            radius: IntProvider::parse(field(json, "radius")?)?,
            half_height: i32_field(json, "half_height")?,
        })
    }

    pub fn place(&self, region: &mut Region, random: &mut dyn RandomSource, mut origin: BlockPos) -> bool {
        let b = &region.env.b;
        if self.ice_patch {
            while region.is_empty_block(origin) && origin.y > region.min_y() + 2 {
                origin = origin.below();
            }
            if !region.is(origin, b.snow_block) {
                return false;
            }
        } else if !region.fluid(origin).is_water() {
            return false;
        }
        let blocks = &region.env.blocks;
        let block = blocks.block_of(self.state);
        let sandstone = blocks.is_instance(block, "FallingBlock").then(|| {
            blocks.vanilla_default(if block == b.red_sand {
                "red_sandstone"
            } else {
                "sandstone"
            })
        });
        let bottom = origin.y - self.half_height - 1;
        let r = self.radius.sample(random);
        let mut placed_any = false;
        for dx in -r..=r {
            for dz in -r..=r {
                if dx * dx + dz * dz > r * r {
                    continue;
                }
                let mut placed_above = false;
                for y in (bottom..=origin.y + self.half_height).rev() {
                    let pos = BlockPos::new(origin.x + dx, y, origin.z + dz);
                    let current = region.get(pos);
                    let placed = y > bottom && self.targets.contains(&blocks.block_of(current));
                    if placed {
                        region.set(pos, self.state, 2);
                        mark_above_for_post_processing(region, pos);
                        placed_any = true;
                    }
                    if let Some(sandstone) = sandstone
                        && placed_above
                        && blocks.flags(current).is_air()
                    {
                        region.set(pos.above(), sandstone, 2);
                    }
                    placed_above = placed;
                }
            }
        }
        placed_any
    }
}

/// `CoralFeature` (up to 26.2): one coral block for the whole shape, with corals and sea pickles on it.
pub struct OldCoral {
    shape: String,
    coral_blocks: Vec<BlockId>,
    corals: Vec<BlockId>,
    wall_corals: Vec<BlockId>,
}

impl OldCoral {
    pub fn parse(p: &Parser, shape: &str) -> Result<Self> {
        let list = |tag: &str| p.block_list(&Value::from(tag));
        Ok(Self {
            shape: shape.to_owned(),
            coral_blocks: list("#coral_blocks")?,
            corals: list("#corals")?,
            wall_corals: list("#wall_corals")?,
        })
    }

    pub fn place(&self, region: &mut Region, random: &mut dyn RandomSource, origin: BlockPos) -> bool {
        let block = pick(region, &self.coral_blocks, random);
        let place = |region: &mut Region, random: &mut dyn RandomSource, pos: BlockPos| {
            self.place_block(region, random, pos, block)
        };
        match self.shape.as_str() {
            "coral_claw" => coral_claw(region, random, origin, &place),
            "coral_tree" => coral_tree(region, random, origin, &place),
            _ => coral_mushroom(region, random, origin, &place),
        }
    }

    /// `placeCoralBlock`.
    fn place_block(
        &self,
        region: &mut Region,
        random: &mut dyn RandomSource,
        pos: BlockPos,
        block: BlockState,
    ) -> bool {
        let b = &region.env.b;
        let above = pos.above();
        let current = region.block_of(pos);
        if (current != b.water && !self.corals.contains(&current)) || !region.is(above, b.water) {
            return false;
        }
        let blocks = &region.env.blocks;
        region.set_and_update(pos, block);
        if random.next_float() < 0.25 {
            let coral = pick(region, &self.corals, random);
            region.set(above, coral, 2);
        } else if random.next_float() < 0.05 {
            let pickles = (random.next_int_bounded(4) + 1).to_string();
            let pickle = blocks.block(b.sea_pickle).default_state;
            let pickle = blocks.with_property(pickle, "pickles", &pickles).unwrap_or(pickle);
            region.set(above, pickle, 2);
        }
        for d in Direction::HORIZONTAL {
            if random.next_float() < 0.2 {
                let side = pos.relative(d, 1);
                if region.is(side, b.water) {
                    let fan = pick(region, &self.wall_corals, random);
                    let fan = blocks.with_property(fan, "facing", d.name()).unwrap_or(fan);
                    region.set(side, fan, 2);
                }
            }
        }
        true
    }
}

/// `Registry.getRandomElementOf(tag, random)`.
fn pick(region: &Region, list: &[BlockId], random: &mut dyn RandomSource) -> BlockState {
    let block = list[random.next_int_bounded(list.len() as i32) as usize];
    region.env.blocks.block(block).default_state
}

/// `CoralMushroomFeature.placeFeature`: the faces of a box without their edges.
fn coral_mushroom(
    region: &mut Region,
    random: &mut dyn RandomSource,
    origin: BlockPos,
    place: &super::PlaceAt,
) -> bool {
    let height = random.next_int_bounded(3) + 3;
    let width = random.next_int_bounded(3) + 3;
    let depth = random.next_int_bounded(3) + 3;
    let sink = random.next_int_bounded(3) + 1;
    for x in 0..=width {
        for y in 0..=height {
            for z in 0..=depth {
                let borders = [(x, width), (y, height), (z, depth)]
                    .iter()
                    .filter(|(v, max)| *v == 0 || v == max)
                    .count();
                if borders == 1 && random.next_float() >= 0.1 {
                    place(region, random, origin.offset(x, y - sink, z));
                }
            }
        }
    }
    true
}
