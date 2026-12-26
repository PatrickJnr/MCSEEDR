use crate::{BiomeEntry, BlockEntry, Java263Generator, describe_block};
use anyhow::{Result, bail};
use chunker_data::blocks::BlockState;
use chunker_data::spawns::SpawnTables;
use chunker_worldgen::biome::{BiomeId, BiomeResolver, ChunkBiomes};
use chunker_worldgen::chunk::{ChunkStatus, HeightmapKind, ProtoChunk};
use chunker_worldgen::density::sampler::SamplerRef;
use chunker_worldgen::density::{DensityVolume, SamplerContext};
use chunker_worldgen::feature::kinds::Feature;
use chunker_worldgen::feature::placement::Placement;
use chunker_worldgen::feature::{PlacedFeature, decorate};
use chunker_worldgen::terrain::material::SurfaceQuery;
use mcseedr_core::{Dimension, LodColumn, LodLayer, LodTile, VoxelBlock};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const LEVEL: i32 = 8;
const CANOPY_CHUNKS: i32 = 4;
const CANOPY_SIDE: i32 = CANOPY_CHUNKS * 16;
const CANOPY_GROUND: i32 = 100;
const CORE_DEPTH: i32 = 7;
const TOP: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Crown {
    block: BlockState,
    bottom: i32,
    top: i32,
}

#[derive(Debug)]
pub(crate) struct Canopy {
    crowns: Vec<Option<Crown>>,
    water_depth: i32,
}

fn grows_trees(placed: &PlacedFeature) -> bool {
    let any = |list: &[Arc<PlacedFeature>]| list.iter().any(|placed| grows_trees(placed));
    match &*placed.feature {
        Feature::Tree(_) | Feature::HugeMushroom(_) => true,
        Feature::RandomSelector(pick) => {
            grows_trees(&pick.default)
                || pick.features.iter().any(|(placed, _)| grows_trees(placed))
        }
        Feature::SimpleRandomSelector(list) | Feature::Sequence(list) | Feature::Overlay(list) => {
            any(list)
        }
        Feature::RandomBooleanSelector(one, other) => grows_trees(one) || grows_trees(other),
        Feature::WeightedRandomSelector(list) => {
            list.entries.iter().any(|(placed, _)| grows_trees(placed))
        }
        _ => false,
    }
}

fn scramble(x: i32, z: i32) -> u32 {
    let mut value = (x as u32).wrapping_mul(0x9E37_79B9) ^ (z as u32).wrapping_mul(0x85EB_CA6B);
    value ^= value >> 15;
    value = value.wrapping_mul(0x2C1B_3C6D);
    value ^ (value >> 13)
}

impl Canopy {
    fn crown_at(&self, x: i32, z: i32) -> Option<&Crown> {
        let turn = scramble(x.div_euclid(CANOPY_SIDE), z.div_euclid(CANOPY_SIDE));
        let (mut u, mut v) = (x.rem_euclid(CANOPY_SIDE), z.rem_euclid(CANOPY_SIDE));
        if turn & 1 != 0 {
            u = CANOPY_SIDE - 1 - u;
        }
        if turn & 2 != 0 {
            v = CANOPY_SIDE - 1 - v;
        }
        if turn & 4 != 0 {
            (u, v) = (v, u);
        }
        self.crowns[(v * CANOPY_SIDE + u) as usize].as_ref()
    }

    fn over(&self, x: i32, z: i32, step: i32) -> Option<(BlockState, [f32; 2])> {
        let samples = step.min(4);
        let stride = step / samples;
        let crowns: Vec<&Crown> = (0..samples * samples)
            .filter_map(|i| self.crown_at(x + i % samples * stride, z + i / samples * stride))
            .collect();
        let count = crowns.len() as i32;
        if count == 0 || count * 2 < samples * samples {
            return None;
        }
        let mean =
            |side: fn(&Crown) -> i32| crowns.iter().map(|crown| side(crown)).sum::<i32>() / count;
        let (bottom, top) = (mean(|crown| crown.bottom), mean(|crown| crown.top));
        Some((crowns[0].block, [bottom as f32, top as f32]))
    }
}

struct Lattice<'a> {
    density: &'a SamplerRef,
    edge: [i32; 2],
    size: [i32; 2],
    spacing: i32,
    min_y: i32,
    levels: usize,
    values: Vec<f32>,
}

impl Lattice<'_> {
    fn volume(&self, min_y: i32, levels: usize) -> DensityVolume {
        let ([x, z], [size_x, size_z]) = (self.edge, self.size);
        let spacing = self.spacing;
        DensityVolume::new(
            size_x,
            levels as i32,
            size_z,
            x,
            min_y,
            z,
            spacing,
            LEVEL,
            spacing,
        )
    }

    fn fill(&mut self, ctx: &mut SamplerContext, first: usize, levels: usize) {
        let volume = self.volume(self.min_y + first as i32 * LEVEL, levels);
        let mut values = vec![0.0f32; volume.size()];
        self.density.sample_volume(ctx, &mut values, &volume);
        let columns = self.values.chunks_exact_mut(self.levels);
        for (column, values) in columns.zip(values.chunks_exact(levels)) {
            column[first..first + levels].copy_from_slice(values);
        }
    }

    fn value(&mut self, ctx: &mut SamplerContext, column: usize, level: usize) -> f32 {
        let slot = &mut self.values[column * self.levels + level];
        if slot.is_nan() {
            let (x, z) = (column as i32 % self.size[0], column as i32 / self.size[0]);
            *slot = self.density.sample_value(
                ctx,
                self.edge[0] + x * self.spacing,
                self.min_y + level as i32 * LEVEL,
                self.edge[1] + z * self.spacing,
            );
        }
        *slot
    }
}

struct Blocks<'a> {
    generator: &'a Java263Generator,
    shapes: Arc<SpawnTables>,
    known: HashMap<BlockState, BlockEntry>,
}

impl Blocks<'_> {
    fn get(&mut self, state: BlockState) -> &BlockEntry {
        let data = &self.generator.data;
        self.known.entry(state).or_insert_with(|| {
            let textures = data.textures.as_deref();
            let registry = &data.registries.blocks;
            describe_block(registry, &self.shapes, state, textures, &mut Vec::new())
        })
    }

    fn snowy(&mut self, mut block: VoxelBlock) -> VoxelBlock {
        let snow = self
            .generator
            .data
            .registries
            .blocks
            .vanilla_default("snow_block");
        let snow = self.get(snow);
        block.face_tiles[TOP] = snow.face_tiles[TOP];
        block.color = snow.color;
        block.tinted &= !(1 << TOP);
        block
    }
}

impl Java263Generator {
    fn grow_canopy(&self, biome: BiomeId) -> Option<Canopy> {
        let steps = self.features.features.biome_steps.get(biome.0 as usize)?;
        let trees: Vec<&Arc<PlacedFeature>> = steps
            .iter()
            .flatten()
            .filter(|placed| grows_trees(placed))
            .collect();
        let names: HashSet<&str> = trees
            .iter()
            .filter_map(|placed| placed.id.as_deref())
            .collect();
        if names.is_empty() {
            return None;
        }
        let depths = trees.iter().flat_map(|placed| &placed.placement);
        let water_depth = depths
            .filter_map(|rule| match rule {
                Placement::SurfaceWaterDepth(depth) => Some(*depth),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        let registry = &self.data.registries.blocks;
        let mut meadow = ProtoChunk::new(self.data.env.clone(), 0, 0, self.min_y, self.height);
        meadow.status = ChunkStatus::Terrain;
        let layers = self.height / 4;
        meadow.biomes = ChunkBiomes::Quarts(BiomeResolver {
            min_qx: 0,
            min_qy: self.min_y >> 2,
            min_qz: 0,
            size_y: layers,
            biomes: vec![biome; layers as usize * 16],
        });
        for (y, name) in [
            (CANOPY_GROUND - 3, "stone"),
            (CANOPY_GROUND - 2, "dirt"),
            (CANOPY_GROUND - 1, "grass_block"),
        ] {
            let state = registry.vanilla_default(name);
            for column in 0..256 {
                meadow.set_block_raw(column % 16, y, column / 16, state);
            }
        }
        meadow.prime_heightmaps(&HeightmapKind::WORLDGEN);
        meadow.prime_heightmaps(&HeightmapKind::FINAL);
        let side = CANOPY_CHUNKS + 4;
        let mut chunks: Vec<ProtoChunk> = (0..side * side)
            .map(|i| ProtoChunk {
                x: i % side - 2,
                z: i / side - 2,
                ..meadow.clone()
            })
            .collect();
        self.each_region(&mut chunks, [0, 0, CANOPY_CHUNKS, 1], |region| {
            decorate(region, |_, _, _, _| {}, Some(&|name| names.contains(name)));
        });
        let leaves = &self.features.t.leaves;
        let crowns = (0..CANOPY_SIDE * CANOPY_SIDE)
            .map(|i| {
                let (x, z) = (i % CANOPY_SIDE, i / CANOPY_SIDE);
                let chunk = &mut chunks[(((z >> 4) + 2) * side + (x >> 4) + 2) as usize];
                let highest = chunk.height_at(HeightmapKind::MotionBlocking, x, z);
                if highest < CANOPY_GROUND {
                    return None;
                }
                let block = chunk.get_block(x, highest, z);
                let mut bottom = highest;
                for y in (CANOPY_GROUND..highest).rev() {
                    let state = chunk.get_block(x, y, z);
                    if registry.flags(state).is_air() {
                        break;
                    }
                    if leaves.contains(state) {
                        bottom = y;
                    }
                }
                Some(Crown {
                    block,
                    bottom: bottom - CANOPY_GROUND,
                    top: highest + 1 - CANOPY_GROUND,
                })
            })
            .collect();
        Some(Canopy {
            crowns,
            water_depth,
        })
    }

    fn far_ground(
        &self,
        ctx: &mut SamplerContext,
        min: [i32; 2],
        side: i32,
        step: i32,
    ) -> Vec<Option<[i32; 2]>> {
        let noise = &self.generator.noise;
        let (min_y, height) = noise.clamped_noise_range(self.min_y, self.height);
        let floating = self.dimension == Dimension::End;
        let cell = if floating { 8 } else { 4 };
        let spacing = step.max(cell);
        let edge = min.map(|min| min.div_euclid(cell) * cell);
        let offset = [min[0] - edge[0], min[1] - edge[1]];
        let size = offset.map(|offset| (offset + (side - 1) * step + spacing - 1) / spacing + 1);
        let mut lattice = Lattice {
            density: &self.surface,
            edge,
            size,
            spacing,
            min_y,
            levels: (height / LEVEL + 1) as usize,
            values: Vec::new(),
        };
        let highest = lattice.levels - 1;
        let columns = (size[0] * size[1]) as usize;
        lattice.values = vec![f32::NAN; columns * lattice.levels];
        let mut start = vec![highest; columns];
        if floating {
            lattice.fill(ctx, 0, highest + 1);
        } else {
            let mut estimate = vec![0.0f32; columns];
            let volume = lattice.volume(0, 1);
            self.estimate.sample_volume(ctx, &mut estimate, &volume);
            for (start, estimate) in start.iter_mut().zip(estimate) {
                let level = (estimate as i32 - min_y).div_euclid(LEVEL);
                *start = level.clamp(0, highest as i32) as usize;
            }
            let sea_level = self.generator.settings.sea_level;
            lattice.fill(ctx, ((sea_level - min_y) / LEVEL) as usize, 1);
        }
        let mut ground = Vec::with_capacity((side * side) as usize);
        for index in 0..side * side {
            let (x, z) = (
                offset[0] + index % side * step,
                offset[1] + index / side * step,
            );
            let column = (z / spacing * size[0] + x / spacing) as usize;
            let [u, v] = [x % spacing, z % spacing].map(|rest| rest as f32 / spacing as f32);
            let corners = [
                (column, (1.0 - u) * (1.0 - v)),
                (column + 1, u * (1.0 - v)),
                (column + size[0] as usize, (1.0 - u) * v),
                (column + size[0] as usize + 1, u * v),
            ];
            let mut at = |level: usize| -> f32 {
                let used = corners.iter().filter(|(_, part)| *part > 0.0);
                used.map(|(column, part)| part * lattice.value(ctx, *column, level))
                    .sum()
            };
            let mut level = start[column];
            while level < highest && at(level) > 0.0 {
                level += 1;
            }
            while level > 0 && at(level) <= 0.0 {
                level -= 1;
            }
            if at(level) <= 0.0 {
                ground.push(None);
                continue;
            }
            let gap = (0..level).rev().find(|below| floating && at(*below) <= 0.0);
            let mut crossing = |below: usize| {
                let (low, high) = (at(below), at(below + 1));
                let level = below as f32 + low / (low - high);
                min_y + (level * LEVEL as f32).ceil() as i32
            };
            let top = if level < highest {
                crossing(level)
            } else {
                min_y + height
            };
            ground.push(Some([gap.map_or(min_y, crossing), top]));
        }
        ground
    }

    pub fn far_tile(
        &self,
        origin_x: i64,
        origin_z: i64,
        cells: usize,
        step: i32,
    ) -> Result<LodTile> {
        const REACH: i64 = 1_600_000_000;
        if !(1..=1024).contains(&step)
            || !(1..=128).contains(&cells)
            || !(-REACH..=REACH).contains(&origin_x)
            || !(-REACH..=REACH).contains(&origin_z)
        {
            bail!("far tile is outside the supported range");
        }
        let side = cells as i32 + 2;
        let middle = if step >= 16 { step / 2 } else { 0 };
        let corner = [origin_x as i32 - step, origin_z as i32 - step];
        let [min_x, min_z] = corner.map(|edge| edge + middle);
        let terrain = &self.generator;
        let registry = &self.data.registries.blocks;
        let sea = terrain.settings.sea_level;
        let floods = registry.flags(terrain.settings.default_fluid).has_fluid();
        let mut ctx = SamplerContext::cached(Default::default());
        let biomes =
            terrain
                .biome_source
                .surface_grid(&terrain.climate, &mut ctx, min_x, min_z, side, step);
        let ground = self.far_ground(&mut ctx, [min_x, min_z], side, step);
        let at = |x: i32, z: i32| (z * side + x) as usize;
        let place = |index: usize| (index as i32 % side, index as i32 / side);
        let mut queries = Vec::with_capacity(ground.len());
        for (index, column) in ground.iter().enumerate() {
            let Some([_, top]) = column else {
                continue;
            };
            let (x, z) = place(index);
            let height = |x: i32, z: i32| {
                let near = ground[at(x.clamp(0, side - 1), z.clamp(0, side - 1))];
                near.map_or(*top, |[_, top]| top)
            };
            let slope = |low: i32, high: i32| ((high - low) as f32 / step as f32).round() as i32;
            queries.push(SurfaceQuery {
                x: min_x + x * step,
                y: top - 1,
                z: min_z + z * step,
                gradient_x: slope(height(x - 1, z), height(x + 1, z)),
                gradient_z: slope(height(x, z - 1), height(x, z + 1)),
                water_height: if floods && *top < sea { sea } else { i32::MIN },
            });
        }
        let states = terrain.material.surface_blocks(
            &mut ctx,
            DensityVolume::new(side, 1, side, min_x, 0, min_z, step, 1, step),
            &mut |x, _, z| biomes[at((x - min_x) / step, (z - min_z) / step)],
            &biomes.iter().copied().collect(),
            terrain.generation_context_for(self.min_y, self.height),
            &queries,
            CORE_DEPTH,
        );
        let mut blocks = Blocks {
            generator: self,
            shapes: SpawnTables::for_blocks(&self.data.registries.blocks),
            known: HashMap::new(),
        };
        let mut entries = HashMap::new();
        let mut columns = vec![LodColumn::default(); ground.len()];
        for (query, [state, core]) in queries.iter().zip(states) {
            let (gx, gz) = ((query.x - min_x) / step, (query.z - min_z) / step);
            let index = at(gx, gz);
            let Some([bottom, top]) = ground[index] else {
                continue;
            };
            let biome_id = biomes[index];
            let biome = entries
                .entry(biome_id)
                .or_insert_with(|| self.biome_entry(biome_id));
            let (x, z) = (i64::from(query.x), i64::from(query.z));
            let climate = self.data.biomes.data(biome_id);
            let cold = |y: i32| climate.cold_enough_to_snow(query.x, y, query.z, sea);
            let state = state.unwrap_or(terrain.settings.default_block);
            let core = core.unwrap_or(terrain.settings.default_block);
            let mut surface = LodLayer {
                block: blocks.get(state).in_biome(biome, x, z),
                core: blocks.get(core).face_tiles[0],
                bottom: if self.dimension == Dimension::End {
                    bottom as f32
                } else {
                    f32::NEG_INFINITY
                },
                top: top as f32,
            };
            let column = &mut columns[index];
            let depth = if floods { (sea - top).max(0) } else { 0 };
            let snows = climate.climate.has_precipitation && cold(top);
            if depth > 0 && cold(sea - 1) {
                let ice = blocks.get(registry.vanilla_default("ice"));
                surface.block = ice.in_biome(biome, x, z);
                surface.top = sea as f32;
            } else if depth > 0 {
                let water = blocks.get(terrain.settings.default_fluid);
                column.water = Some(LodLayer {
                    block: water.in_biome(biome, x, z),
                    core: 0,
                    bottom: surface.top,
                    top: sea as f32 - 1.0 / 9.0,
                });
            } else if snows {
                surface.block = blocks.snowy(surface.block);
                surface.top += 0.125;
            }
            column.ground = Some(surface);
            if !self.features.t.supports_vegetation.contains(state) {
                continue;
            }
            let canopy = self.canopies[biome_id.0 as usize]
                .get_or_init(|| self.grow_canopy(biome_id))
                .as_ref()
                .filter(|canopy| depth <= canopy.water_depth);
            let (cell_x, cell_z) = (corner[0] + gx * step, corner[1] + gz * step);
            if let Some((leaves, [low, high])) =
                canopy.and_then(|canopy| canopy.over(cell_x, cell_z, step))
            {
                let block = blocks.get(leaves).in_biome(biome, x, z);
                column.cover = Some(LodLayer {
                    block: if snows { blocks.snowy(block) } else { block },
                    core: 0,
                    bottom: top as f32 + low,
                    top: top as f32 + high,
                });
            }
        }
        Ok(LodTile {
            origin_x,
            origin_z,
            step,
            cells,
            columns,
            biomes: biomes.into_iter().map(|biome| biome.0).collect(),
        })
    }

    pub fn biome_grid(&self, min: [i32; 2], side: i32, step: i32) -> Vec<u16> {
        let terrain = &self.generator;
        let mut ctx = SamplerContext::cached(Default::default());
        let [x, z] = min;
        terrain
            .biome_source
            .surface_grid(&terrain.climate, &mut ctx, x, z, side, step)
            .into_iter()
            .map(|biome| biome.0)
            .collect()
    }

    pub fn biomes_at(&self, places: &[[i32; 2]], height: Option<i32>, blocks: bool) -> Vec<u16> {
        const GROUND: i32 = 64;
        let terrain = &self.generator;
        let (source, climate) = (&terrain.biome_source, &terrain.climate);
        let mut ctx = SamplerContext::cached(Default::default());
        let mut known = HashMap::new();
        let mut cell = |x: i32, y: i32, z: i32| {
            *known.entry([x, y, z]).or_insert_with(|| match height {
                Some(_) => source.noise_biome(climate, &mut ctx, x, y, z),
                None => source.surface_grid(climate, &mut ctx, x << 2, z << 2, 1, 1)[0],
            })
        };
        let y = height.unwrap_or(GROUND);
        let mut biome = |&[x, z]: &[i32; 2]| match blocks {
            true => terrain.biome_manager.get_biome(x, y, z, &mut cell).0,
            false => cell(x >> 2, y >> 2, z >> 2).0,
        };
        places.iter().map(&mut biome).collect()
    }

    pub fn biome(&self, id: u16) -> BiomeEntry {
        self.biome_entry(BiomeId(id))
    }

    pub fn dimension_biomes(&self) -> Vec<BiomeEntry> {
        let mut entries: Vec<BiomeEntry> = self
            .generator
            .biome_source
            .possible_biomes()
            .iter()
            .map(|id| self.biome_entry(*id))
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Java263Data;
    use chunker_data::McVersion;
    use mcseedr_core::{Edition, Seed, default_cache_dir};

    #[test]
    fn far_tiles_follow_the_real_terrain_when_data_is_present() {
        const SPAN: i32 = 8;
        let cache = default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.exists() {
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V26_3, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
        let sea = generator.generator.settings.sea_level;
        let flags = |state| data.registries.blocks.flags(state);
        let (mut close, mut wet, mut total) = (0, 0, 0);
        for (cx, cz) in [(24, 188), (0, 100)] {
            let (origin_x, origin_z) = (cx * 16, cz * 16);
            let tile = generator
                .far_tile(i64::from(origin_x), i64::from(origin_z), 32, 4)
                .unwrap();
            let mut chunks = generator.terrain_area(cx, cz, SPAN);
            for index in 0..32 * 32 {
                let (x, z) = (index % 32, index / 32);
                let chunk = (z / 4 + 2) * (SPAN + 4) + x / 4 + 2;
                let chunk = &mut chunks[chunk as usize];
                let (block_x, block_z) = (origin_x + x * 4, origin_z + z * 4);
                let top = chunk.height_at(HeightmapKind::OceanFloorWg, block_x, block_z) + 1;
                let column = tile.column(x, z);
                let ground = column.ground.unwrap();
                close += usize::from((ground.top.floor() as i32 - top).abs() <= 1);
                let flooded = flags(chunk.get_block(block_x, sea - 1, block_z)).has_fluid();
                wet += usize::from(flooded == column.water.is_some());
                total += 1;
            }
            assert!(tile.columns.iter().any(|column| column.cover.is_some()));
        }
        assert!(close * 100 > total * 85, "{close} of {total} heights");
        assert!(wet * 100 > total * 90, "{wet} of {total} water columns");
    }

    #[test]
    fn biome_maps_agree_with_the_chunks_when_data_is_present() {
        let cache = default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.exists() {
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V26_3, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(Edition::Java, "dasboot").unwrap();
        let corner = [92 * 16, -105 * 16];
        let square = |side: i32, step: i32| -> Vec<[i32; 2]> {
            (0..side * side)
                .map(|i| [corner[0] + i % side * step, corner[1] + i / side * step])
                .collect()
        };
        let mut seen = HashSet::new();
        for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
            let generator = data.generator(seed, dimension).unwrap();
            let chunk = generator.generate(92, -105).unwrap();
            let places = square(16, 1);
            for y in [1, 62, 101] {
                let map = generator.biomes_at(&places, Some(y), false);
                for ([x, z], id) in places.iter().zip(map) {
                    let stored = chunk.biome_at(x & 15, y, z & 15).unwrap();
                    assert_eq!(stored.name, generator.biome(id).name, "{x} {y} {z}");
                    seen.insert(id);
                }
            }
            let cells = square(64, 4);
            let mut surface = generator.biomes_at(&cells, None, false);
            assert_eq!(surface, generator.biome_grid(corner, 64, 4));
            seen.extend(&surface);
            let backwards: Vec<_> = cells.into_iter().rev().collect();
            surface.reverse();
            assert_eq!(surface, generator.biomes_at(&backwards, None, false));
        }
        assert!(seen.len() > 5, "{seen:?}");
    }

    #[test]
    fn biomes_agree_with_cubiomes_when_data_is_present() {
        let cache = default_cache_dir();
        let jar = cache.join("1.19.2").join("server-1.19.2.jar");
        if !jar.exists() {
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V1_19_2, Some(&jar), false, None).unwrap();
        let text = include_str!("../../../tests/fixtures/biome_vectors.json");
        let root: serde_json::Value = serde_json::from_str(text).unwrap();
        let vectors = root["vectors"].as_array().unwrap();
        for vector in vectors.iter().filter(|row| row["version"] == "1.19.2") {
            let word = |key: &str| vector[key].as_str().unwrap();
            let [x, y, z] = ["x", "y", "z"].map(|key| vector[key].as_i64().unwrap() as i32);
            let seed = Seed::parse(Edition::Java, word("seed")).unwrap();
            let dimension = Dimension::parse(word("dimension")).unwrap();
            let generator = data.generator(seed, dimension).unwrap();
            let found = generator.biomes_at(&[[x, z]], Some(y), true)[0];
            let name = format!("minecraft:{}", word("biome"));
            assert_eq!(generator.biome(found).name, name, "{vector}");
        }
    }

    #[test]
    fn crowns_need_half_of_a_cell() {
        let crown = |top| {
            Some(Crown {
                block: BlockState(7),
                bottom: 3,
                top,
            })
        };
        let mut crowns = vec![None; (CANOPY_SIDE * CANOPY_SIDE) as usize];
        crowns
            .iter_mut()
            .enumerate()
            .filter(|(index, _)| (*index as i32 / CANOPY_SIDE) % 4 < 2)
            .for_each(|(index, slot)| *slot = crown(6 + index as i32 % 2 * 2));
        let canopy = Canopy {
            crowns,
            water_depth: 0,
        };
        let covered = |step| canopy.over(0, 0, step);
        assert_eq!(covered(4), Some((BlockState(7), [3.0, 7.0])));
        assert_eq!(
            (0..4).filter(|z| canopy.over(0, *z, 1).is_some()).count(),
            2
        );
        let bare = Canopy {
            crowns: vec![None; (CANOPY_SIDE * CANOPY_SIDE) as usize],
            water_depth: 0,
        };
        assert_eq!(bare.over(-100, 70, 4), None);
    }
}
