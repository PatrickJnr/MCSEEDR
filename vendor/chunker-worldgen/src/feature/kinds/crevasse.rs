use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use anyhow::Result;
use chunker_data::blocks::{BlockId, BlockState, Fluid};
use serde_json::Value;

use crate::codec::{f32_field, field, i32_field};
use crate::feature::Region;
use crate::feature::predicate::BlockPredicate;
use crate::feature::provider::StateProvider;
use crate::feature::registry::Parser;
use crate::math;
use crate::providers::IntProvider;
use crate::random::RandomSource;
use crate::structure::geom::{BlockPos, Direction};

#[derive(Clone, Copy)]
struct Surface {
    pos: BlockPos,
    block: BlockState,
}

#[derive(Clone)]
struct CarveColumn {
    surface_pos: BlockPos,
    original_surface_block: BlockState,
    depth: i32,
}

impl CarveColumn {
    fn bottom_y(&self) -> i32 {
        self.surface_pos.y - self.depth
    }

    fn contains_y(&self, y: i32) -> bool {
        y >= self.bottom_y() && y <= self.surface_pos.y
    }
}

pub struct Crevasse {
    max_width: i32,
    max_length: i32,
    min_footprint: i32,
    cursor_surface_search_range: i32,
    column_surface_search_range: i32,
    twistiness: f32,
    tapering: f32,
    turn_factor: f32,
    carve_depth: IntProvider,
    fill_depth: IntProvider,
    surface_block: Arc<StateProvider>,
    fill_block: Arc<StateProvider>,
    carvable_blocks: BlockPredicate,
    acceptable_barrier: BlockPredicate,
}

impl Crevasse {
    pub fn parse(p: &Parser, json: &Value) -> Result<Self> {
        Ok(Self {
            max_width: i32_field(json, "max_width")?,
            max_length: i32_field(json, "max_length")?,
            min_footprint: i32_field(json, "min_footprint")?,
            cursor_surface_search_range: i32_field(json, "cursor_surface_search_range")?,
            column_surface_search_range: i32_field(json, "column_surface_search_range")?,
            twistiness: f32_field(json, "twistiness")?,
            tapering: f32_field(json, "tapering")?,
            turn_factor: f32_field(json, "turn_factor")?,
            carve_depth: IntProvider::parse(field(json, "carve_depth")?)?,
            fill_depth: IntProvider::parse(field(json, "fill_depth")?)?,
            surface_block: p.provider(field(json, "surface_block")?)?,
            fill_block: p.provider(field(json, "fill_block")?)?,
            carvable_blocks: BlockPredicate::parse(p, field(json, "carvable_blocks")?)?,
            acceptable_barrier: BlockPredicate::parse(p, field(json, "acceptable_barrier")?)?,
        })
    }

    fn find_carvable_surface(
        &self,
        region: &Region,
        center_pos: BlockPos,
        search_range: i32,
    ) -> Option<Surface> {
        let pos = center_pos.offset(0, search_range / 2, 0);
        let mut is_block_above_empty = region
            .env
            .blocks
            .flags(region.get(pos.above()))
            .is_air();
        let min_y = region.min_y().max(pos.y - search_range);
        let mut block_pos = pos;
        while block_pos.y >= min_y {
            let block = region.get(block_pos);
            if self.carvable_blocks.test(region, block_pos) && is_block_above_empty {
                return Some(Surface {
                    pos: block_pos,
                    block,
                });
            }
            is_block_above_empty = region.env.blocks.flags(block).is_air();
            block_pos = block_pos.below();
        }
        None
    }

    fn would_expose_side_liquid(&self, region: &Region, pos: BlockPos) -> bool {
        Direction::HORIZONTAL
            .iter()
            .any(|dir| region.fluid(pos.relative(*dir, 1)) != Fluid::Empty)
    }

    fn has_steep_neighbor(
        &self,
        columns: &BTreeMap<(i32, i32), CarveColumn>,
        column: &CarveColumn,
    ) -> bool {
        for dir in Direction::HORIZONTAL {
            let neighbor_pos = column.surface_pos.relative(dir, 1);
            let Some(neighbor) = columns.get(&(neighbor_pos.x, neighbor_pos.z)) else {
                continue;
            };
            if (column.surface_pos.y - neighbor.surface_pos.y).abs() > 1 {
                return true;
            }
        }
        false
    }

    fn remove_disconnected_columns(
        &self,
        columns: &mut BTreeMap<(i32, i32), CarveColumn>,
        origin_surface_pos: BlockPos,
    ) {
        let Some(origin_column) = columns
            .get(&(origin_surface_pos.x, origin_surface_pos.z))
            .cloned()
        else {
            columns.clear();
            return;
        };
        if self.has_steep_neighbor(columns, &origin_column) {
            columns.clear();
            return;
        }
        let mut connected = vec![origin_column];
        let mut processed = BTreeSet::new();
        processed.insert((origin_surface_pos.x, origin_surface_pos.z));
        let mut index = 0;
        while index < connected.len() {
            let column = connected[index].clone();
            for dir in Direction::HORIZONTAL {
                let neighbor_pos = column.surface_pos.relative(dir, 1);
                let key = (neighbor_pos.x, neighbor_pos.z);
                let Some(neighbor) = columns.get(&key) else {
                    continue;
                };
                if processed.contains(&key) {
                    continue;
                }
                if self.has_steep_neighbor(columns, neighbor) {
                    continue;
                }
                connected.push(neighbor.clone());
                processed.insert(key);
            }
            index += 1;
        }
        columns.clear();
        for column in connected {
            columns.insert(
                (column.surface_pos.x, column.surface_pos.z),
                column,
            );
        }
    }

    fn append_branch_columns(
        &self,
        columns: &mut BTreeMap<(i32, i32), CarveColumn>,
        region: &Region,
        origin_surface_pos: BlockPos,
        branch_length: i32,
        carve_depth: i32,
        mut yaw: f32,
        random: &mut dyn RandomSource,
    ) {
        let mut cursor_x = origin_surface_pos.x as f64;
        let mut cursor_z = origin_surface_pos.z as f64;
        let mut previous_surface_y = origin_surface_pos.y;
        let mut yaw_acceleration = 0.0f32;
        for step in 0..branch_length {
            let turn_direction = random.next_gaussian() as f32;
            let turn_magnitude = random.next_float();
            yaw_acceleration *= 0.5;
            cursor_x += (yaw as f64).cos();
            let block_x = math::floor(cursor_x);
            yaw_acceleration += turn_direction * turn_magnitude * self.twistiness;
            yaw += yaw_acceleration * self.turn_factor;
            cursor_z += (yaw as f64).sin();
            let block_z = math::floor(cursor_z);
            let Some(surface) = self.find_carvable_surface(
                region,
                BlockPos::new(block_x, previous_surface_y, block_z),
                self.cursor_surface_search_range,
            ) else {
                continue;
            };
            let progress = step as f32 / branch_length as f32;
            let taper = 1.0f32 - progress * self.tapering;
            let radius = (self.max_width as f32 * 0.5 * taper).max(0.5f32);
            let radius_squared = radius * radius;
            let max_depth = ((carve_depth as f32 * taper) as i32).max(1);
            let expanded_radius = radius.ceil() as i32;
            for x in block_x - expanded_radius..=block_x + expanded_radius {
                for z in block_z - expanded_radius..=block_z + expanded_radius {
                    let dx = (x - block_x) as f32;
                    let dz = (z - block_z) as f32;
                    if dx * dx + dz * dz > radius_squared {
                        continue;
                    }
                    let key = (x, z);
                    if columns.contains_key(&key) {
                        continue;
                    }
                    let Some(column_surface) = self.find_carvable_surface(
                        region,
                        BlockPos::new(x, surface.pos.y, z),
                        self.column_surface_search_range,
                    ) else {
                        continue;
                    };
                    let mut test_pos = column_surface.pos.below();
                    let mut depth = 1;
                    while depth < max_depth && self.carvable_blocks.test(region, test_pos) {
                        test_pos = test_pos.below();
                        depth += 1;
                    }
                    columns.insert(
                        key,
                        CarveColumn {
                            surface_pos: column_surface.pos,
                            original_surface_block: column_surface.block,
                            depth: depth - 1,
                        },
                    );
                }
            }
            previous_surface_y = surface.pos.y;
        }
    }

    fn seal_external_sides(
        &self,
        region: &mut Region,
        columns: &BTreeMap<(i32, i32), CarveColumn>,
        column: &CarveColumn,
        pos: BlockPos,
        placement_block: BlockId,
    ) {
        for facing in Direction::HORIZONTAL {
            let neighbor_pos = pos.relative(facing, 1);
            if self.acceptable_barrier.test(region, neighbor_pos) {
                continue;
            }
            if let Some(neighbor) = columns.get(&(neighbor_pos.x, neighbor_pos.z))
                && neighbor.contains_y(pos.y)
            {
                continue;
            }
            if region.block_of(neighbor_pos) == placement_block {
                continue;
            }
            region.set(neighbor_pos, column.original_surface_block, 2);
        }
    }

    fn seal_filled_bottom(
        &self,
        region: &mut Region,
        column: &CarveColumn,
        pos: BlockPos,
        fill_block: BlockId,
    ) {
        let below_pos = pos.below();
        if self.acceptable_barrier.test(region, below_pos) {
            return;
        }
        if region.block_of(below_pos) == fill_block {
            return;
        }
        region.set(below_pos, column.original_surface_block, 2);
    }

    fn carve_column(
        &self,
        region: &mut Region,
        columns: &BTreeMap<(i32, i32), CarveColumn>,
        column: &CarveColumn,
        fill_level: i32,
        random: &mut dyn RandomSource,
    ) {
        let air = region.env.blocks.block(region.env.b.air).default_state;
        let carve_min_y = column.bottom_y();
        let mut carved_any_block = false;
        let mut carve_pos = column.surface_pos;
        while carve_pos.y >= carve_min_y {
            let fill_state = self.fill_block.get_optional(region, random, carve_pos);
            let should_fill = fill_state.is_some() && carve_pos.y <= fill_level;
            if !should_fill && self.would_expose_side_liquid(region, carve_pos) {
                break;
            }
            let (placement_block, placed_state) = if should_fill {
                let state = fill_state.unwrap();
                (region.env.blocks.block_of(state), state)
            } else {
                (region.env.b.air, air)
            };
            self.seal_external_sides(region, columns, column, carve_pos, placement_block);
            region.set(carve_pos, placed_state, 2);
            if should_fill && carve_pos.y == carve_min_y {
                self.seal_filled_bottom(region, column, carve_pos, placement_block);
            }
            carved_any_block = true;
            carve_pos = carve_pos.below();
        }
        if carved_any_block
            && let Some(state) =
                self.surface_block
                    .get_optional(region, random, column.surface_pos)
        {
            region.set(column.surface_pos, state, 2);
        }
    }

    fn fill_level(origin_surface_y: i32, fill_depth: i32, lowest_surface_y: i32) -> i32 {
        (origin_surface_y - fill_depth).min(lowest_surface_y - 1)
    }

    fn get_fill_level(
        &self,
        columns: &BTreeMap<(i32, i32), CarveColumn>,
        origin_surface_y: i32,
        fill_depth: i32,
    ) -> i32 {
        let lowest = columns
            .values()
            .map(|c| c.surface_pos.y)
            .min()
            .unwrap_or(origin_surface_y);
        Self::fill_level(origin_surface_y, fill_depth, lowest)
    }

    pub fn place(
        &self,
        region: &mut Region,
        random: &mut dyn RandomSource,
        origin: BlockPos,
    ) -> bool {
        let carve_depth = self.carve_depth.sample(random);
        if origin.y <= region.min_y() + carve_depth {
            return false;
        }
        let branch_length = self.max_length / 2;
        let pi = std::f64::consts::PI as f32;
        let yaw = random.next_float() * (pi * 2.0);
        let fill_depth = self.fill_depth.sample(random);
        let mut columns = BTreeMap::new();
        for direction in 0..2 {
            self.append_branch_columns(
                &mut columns,
                region,
                origin,
                branch_length,
                carve_depth,
                yaw + direction as f32 * pi,
                random,
            );
        }
        self.remove_disconnected_columns(&mut columns, origin);
        if columns.len() < self.min_footprint as usize {
            return false;
        }
        let fill_level = self.get_fill_level(&columns, origin.y, fill_depth);
        let ordered: Vec<CarveColumn> = columns.values().cloned().collect();
        for column in &ordered {
            self.carve_column(region, &columns, column, fill_level, random);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carve_column_depth_and_bounds_cover_the_surface() {
        let column = CarveColumn {
            surface_pos: BlockPos::new(3, 70, -4),
            original_surface_block: BlockState::AIR,
            depth: 4,
        };
        assert_eq!(column.bottom_y(), 66);
        assert!(!column.contains_y(65));
        assert!(column.contains_y(66));
        assert!(column.contains_y(70));
        assert!(!column.contains_y(71));
    }

    #[test]
    fn fill_level_uses_lower_of_origin_depth_and_lowest_surface() {
        assert_eq!(Crevasse::fill_level(70, 4, 70), 66);
        assert_eq!(Crevasse::fill_level(70, 4, 60), 59);
    }

    #[test]
    fn column_map_orders_by_x_then_z() {
        let mut columns = BTreeMap::new();
        for (x, z) in [(2, 1), (1, 5), (1, -2), (-1, 7)] {
            columns.insert(
                (x, z),
                CarveColumn {
                    surface_pos: BlockPos::new(x, 64, z),
                    original_surface_block: BlockState::AIR,
                    depth: 1,
                },
            );
        }
        let order: Vec<(i32, i32)> = columns
            .values()
            .map(|c| (c.surface_pos.x, c.surface_pos.z))
            .collect();
        assert_eq!(order, vec![(-1, 7), (1, -2), (1, 5), (2, 1)]);
    }
}
