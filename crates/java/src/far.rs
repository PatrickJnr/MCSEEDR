use crate::building::{Brick, plants};
use crate::growth::{
    ALL_FACES, Crown, Field, Growth, Slab, any_feature, blend, grows_trees, sites_near,
};
use crate::{BiomeEntry, BlockEntry, Java263Generator, describe_block};
use anyhow::{Result, bail};
use chunker_data::blocks::BlockState;
use chunker_data::spawns::SpawnTables;
use chunker_worldgen::Detail;
use chunker_worldgen::biome::{BiomeId, BiomeResolver, ChunkBiomes};
use chunker_worldgen::chunk::{ChunkStatus, HeightmapKind, ProtoChunk};
use chunker_worldgen::density::sampler::SamplerRef;
use chunker_worldgen::density::{DensityVolume, SamplerContext};
use chunker_worldgen::feature::placement::Placement;
use chunker_worldgen::feature::{PlacedFeature, decorate};
use chunker_worldgen::structure::cache::{Reference, beardifier};
use chunker_worldgen::terrain::beardifier::Beardifier;
use chunker_worldgen::terrain::material::SurfaceQuery;
use mcseedr_core::{Dimension, LodBox, LodColumn, LodLayer, LodTile, VoxelBlock};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const CANOPY_CHUNKS: i32 = 4;
const CANOPY_SIDE: i32 = CANOPY_CHUNKS * 16;
const CANOPY_GROUND: i32 = 100;
pub(crate) const CORE_DEPTH: i32 = 7;
const TOP: usize = 2;
const UNDERSIDE: usize = 3;
const LAVA_REACH: i32 = 14;
pub(crate) const SURFACE_DIP: f32 = 1.0 / 9.0;
const GROWN_SPAN: i32 = 160;
const ISLE_SPAN: i32 = 256;
pub(crate) const TRUNK_STEP: i32 = 4;
const EXACT_STEP: i32 = 2;
const LOOK_UP: i32 = 2;
const PILLAR_RING: i32 = 48;
const BUILT_SPAN: i32 = 512;
const CROWN_REACH: i32 = 6;
const CHUNK: i32 = 16;

#[derive(Debug)]
pub(crate) struct Canopy {
    crowns: Vec<Option<Crown>>,
    water_depth: i32,
}

fn scramble(x: i32, z: i32) -> u32 {
    let mut value = (x as u32).wrapping_mul(0x9E37_79B9) ^ (z as u32).wrapping_mul(0x85EB_CA6B);
    value ^= value >> 15;
    value = value.wrapping_mul(0x2C1B_3C6D);
    value ^ (value >> 13)
}

pub(crate) fn middle(step: i32) -> i32 {
    if step >= 16 { step / 2 } else { 0 }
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
        let crowns: Vec<Crown> = (0..samples * samples)
            .filter_map(|i| self.crown_at(x + i % samples * stride, z + i / samples * stride))
            .copied()
            .collect();
        blend(&crowns, samples * samples)
    }
}

struct Lattice<'a> {
    density: &'a SamplerRef,
    edge: [i32; 2],
    size: [i32; 2],
    spacing: i32,
    rise: i32,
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
            self.rise,
            spacing,
        )
    }

    fn fill(&mut self, ctx: &mut SamplerContext, first: usize, levels: usize) {
        let volume = self.volume(self.min_y + first as i32 * self.rise, levels);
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
                self.min_y + level as i32 * self.rise,
                self.edge[1] + z * self.spacing,
            );
        }
        *slot
    }
}

pub(crate) struct Blocks<'a> {
    generator: &'a Java263Generator,
    shapes: Arc<SpawnTables>,
    known: HashMap<BlockState, BlockEntry>,
    biomes: HashMap<BiomeId, BiomeEntry>,
}

impl<'a> Blocks<'a> {
    pub fn new(generator: &'a Java263Generator) -> Self {
        Self {
            generator,
            shapes: SpawnTables::for_blocks(&generator.data.registries.blocks),
            known: HashMap::new(),
            biomes: HashMap::new(),
        }
    }

    pub fn core(&mut self, state: BlockState) -> u16 {
        self.get(state).face_tiles[0]
    }

    fn get(&mut self, state: BlockState) -> &BlockEntry {
        let data = &self.generator.data;
        self.known.entry(state).or_insert_with(|| {
            let textures = data.textures.as_deref();
            let registry = &data.registries.blocks;
            describe_block(registry, &self.shapes, state, textures, &mut Vec::new())
        })
    }

    pub fn paint(&mut self, state: BlockState, biome: BiomeId, [x, z]: [i32; 2]) -> VoxelBlock {
        let generator = self.generator;
        let climate = self.biomes.entry(biome);
        let climate = climate
            .or_insert_with(|| generator.biome_entry(biome))
            .clone();
        self.get(state).in_biome(&climate, x.into(), z.into())
    }

    pub fn snowy(&mut self, mut block: VoxelBlock) -> VoxelBlock {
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

fn lava_light(field: &Field, sea: i32) -> Vec<Option<f32>> {
    let side = field.side as usize;
    let dry = |slab: &Slab| slab.bottom < sea && slab.top >= sea;
    let columns = field.slabs.iter();
    let mut away: Vec<i32> = columns
        .map(|slabs| if slabs.iter().any(dry) { LAVA_REACH } else { 0 })
        .collect();
    let near = |away: &mut Vec<i32>, index: usize, beside: Option<usize>, behind: Option<usize>| {
        for next in [beside, behind].into_iter().flatten() {
            away[index] = away[index].min(away[next] + 1);
        }
    };
    for index in 0..away.len() {
        let beside = (index % side > 0).then(|| index - 1);
        near(&mut away, index, beside, index.checked_sub(side));
    }
    for index in (0..away.len()).rev() {
        let beside = (index % side + 1 < side).then_some(index + 1);
        let behind = Some(index + side).filter(|next| *next < away.len());
        near(&mut away, index, beside, behind);
    }
    let light = |cells: i32| {
        let blocks = (cells * field.step - field.step / 2).max(0);
        (blocks < LAVA_REACH).then_some((sea + LAVA_REACH - blocks) as f32)
    };
    away.into_iter().map(light).collect()
}

impl Java263Generator {
    fn grow_canopy(&self, biome: BiomeId) -> Option<Canopy> {
        let steps = self.features.features.biome_steps.get(biome.0 as usize)?;
        let trees: Vec<&Arc<PlacedFeature>> = steps
            .iter()
            .flatten()
            .filter(|placed| any_feature(placed, &grows_trees))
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
        beards: &HashMap<[i32; 2], Beardifier>,
    ) -> Vec<Vec<Slab>> {
        let noise = &self.generator.noise;
        let (min_y, height) = noise.clamped_noise_range(self.min_y, self.height);
        let end = self.dimension == Dimension::End;
        let hollow = self.dimension != Dimension::Overworld;
        let cell = if end { 8 } else { 4 };
        let spacing = step.max(cell);
        let rise = if end && spacing == cell { 4 } else { 8 };
        let edge = min.map(|min| min.div_euclid(cell) * cell);
        let offset = [min[0] - edge[0], min[1] - edge[1]];
        let size = offset.map(|offset| (offset + (side - 1) * step + spacing - 1) / spacing + 1);
        let mut lattice = Lattice {
            density: &self.surface,
            edge,
            size,
            spacing,
            rise,
            min_y,
            levels: (height / rise + 1) as usize,
            values: Vec::new(),
        };
        let highest = lattice.levels - 1;
        let columns = (size[0] * size[1]) as usize;
        lattice.values = vec![f32::NAN; columns * lattice.levels];
        let mut start = vec![highest; columns];
        if hollow {
            lattice.fill(ctx, 0, highest + 1);
        } else {
            let mut estimate = vec![0.0f32; columns];
            let volume = lattice.volume(0, 1);
            self.estimate.sample_volume(ctx, &mut estimate, &volume);
            for (start, estimate) in start.iter_mut().zip(estimate) {
                let level = (estimate as i32 - min_y).div_euclid(rise) + LOOK_UP;
                *start = level.clamp(0, highest as i32) as usize;
            }
            let sea_level = self.generator.settings.sea_level;
            lattice.fill(ctx, ((sea_level - min_y) / rise) as usize, 1);
        }
        let blocks = [self.generator.settings.default_block; 3];
        let slab = |bottom: i32, top: i32| Slab {
            bottom,
            top,
            blocks,
        };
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
            let [x, z] = [edge[0] + x, edge[1] + z];
            let beard = beards.get(&[x >> 4, z >> 4]);
            let lift = |y: i32| beard.map_or(0.0, |beard| beard.sample_value(x, y, z));
            let mut raw = |level: usize| -> f32 {
                let used = corners.iter().filter(|(_, part)| *part > 0.0);
                used.map(|(column, part)| part * lattice.value(ctx, *column, level))
                    .sum()
            };
            let solid = |level: usize, value: f32| value + lift(min_y + level as i32 * rise) > 0.0;
            let edge = |level: usize, [low, high]: [f32; 2]| {
                let base = min_y + level as i32 * rise;
                if beard.is_none() {
                    return base + (low / (low - high) * rise as f32).ceil() as i32;
                }
                let solid = |up: &i32| {
                    let part = *up as f32 / rise as f32;
                    low + (high - low) * part + lift(base + up) > 0.0
                };
                base + (0..rise).rev().find(solid).map_or(0, |up| up + 1)
            };
            let mut slabs = Vec::new();
            if hollow {
                let levels: Vec<f32> = (0..=highest).map(&mut raw).collect();
                let mut roof = solid(highest, levels[highest]).then_some(min_y + height);
                for level in (0..highest).rev() {
                    let ends = [levels[level], levels[level + 1]];
                    match (solid(level, ends[0]), roof) {
                        (true, None) => roof = Some(edge(level, ends)),
                        (false, Some(top)) => {
                            slabs.push(slab(edge(level, ends), top));
                            roof = None;
                        }
                        _ => {}
                    }
                }
                slabs.extend(roof.map(|top| slab(min_y, top)));
                ground.push(slabs);
                continue;
            }
            let mut level = start[column];
            if let Some(reach) = beard.and_then(|beard| beard.affected) {
                let top = (reach.max_y - min_y).div_euclid(rise) + 1;
                level = level.max(top.clamp(0, highest as i32) as usize);
            }
            while level < highest && solid(level, raw(level)) {
                level += 1;
            }
            while level > 0 && !solid(level, raw(level)) {
                level -= 1;
            }
            if solid(level, raw(level)) {
                let top = if level < highest {
                    edge(level, [raw(level), raw(level + 1)])
                } else {
                    min_y + height
                };
                slabs.push(slab(min_y, top));
            }
            ground.push(slabs);
        }
        ground
    }

    pub(crate) fn field(
        &self,
        corner: [i32; 2],
        side: i32,
        step: i32,
        sites: &[Reference],
    ) -> Field {
        let [min_x, min_z] = corner.map(|edge| edge + middle(step));
        let terrain = &self.generator;
        let sea = terrain.settings.sea_level;
        let floods = self.floods();
        let mut ctx = SamplerContext::cached(Default::default());
        let biomes =
            terrain
                .biome_source
                .surface_grid(&terrain.climate, &mut ctx, min_x, min_z, side, step);
        let mut beards = HashMap::new();
        if let Some(structures) = self.structures.as_ref().filter(|_| !sites.is_empty()) {
            let [x0, z0] = corner.map(|edge| edge >> 4);
            let [x1, z1] = corner.map(|edge| (edge + side * step - 1) >> 4);
            for (x, z) in (z0..=z1).flat_map(|z| (x0..=x1).map(move |x| (x, z))) {
                if let Some(beard) = beardifier(structures, &sites_near(sites, x, z), x, z) {
                    beards.insert([x, z], beard);
                }
            }
        }
        let mut slabs = self.far_ground(&mut ctx, [min_x, min_z], side, step, &beards);
        let faces = if self.dimension == Dimension::Overworld {
            2
        } else {
            3
        };
        let at = |x: i32, z: i32| (z * side + x) as usize;
        let mut queries = Vec::with_capacity(slabs.len() * faces);
        for (index, column) in slabs.iter().enumerate() {
            let Some(highest) = column.first() else {
                continue;
            };
            let (x, z) = (index as i32 % side, index as i32 / side);
            let height = |x: i32, z: i32| {
                let near = &slabs[at(x.clamp(0, side - 1), z.clamp(0, side - 1))];
                near.first().unwrap_or(highest).top
            };
            let slope = |low: i32, high: i32| ((high - low) as f32 / step as f32).round() as i32;
            let [gradient_x, gradient_z] = [
                slope(height(x - 1, z), height(x + 1, z)),
                slope(height(x, z - 1), height(x, z + 1)),
            ];
            for Slab { bottom, top, .. } in column {
                let depths = [1, CORE_DEPTH + 1, top - bottom].map(|depth| depth.min(top - bottom));
                queries.extend(depths[..faces].iter().map(|depth| SurfaceQuery {
                    x: min_x + x * step,
                    y: top - depth,
                    z: min_z + z * step,
                    gradient_x,
                    gradient_z,
                    stone_above: *depth,
                    stone_below: top - depth - bottom + 1,
                    water_height: if floods && *top < sea { sea } else { i32::MIN },
                }));
            }
        }
        let states = terrain.material.surface_blocks(
            &mut ctx,
            DensityVolume::new(side, 1, side, min_x, 0, min_z, step, 1, step),
            &mut |x, _, z| biomes[at((x - min_x) / step, (z - min_z) / step)],
            &biomes.iter().copied().collect(),
            terrain.generation_context_for(self.min_y, self.height),
            &queries,
        );
        let slices = slabs.iter_mut().flatten();
        let blocks = slices.flat_map(|slab| &mut slab.blocks[..faces]);
        for (block, state) in blocks.zip(states) {
            *block = state.unwrap_or(*block);
        }
        if self.dimension == Dimension::Nether {
            self.carve(&mut slabs, [min_x, min_z], side, step);
        }
        let sea = if floods { sea } else { i32::MIN };
        let flood = |column: &Vec<Slab>| {
            let top = column.first().map_or(self.min_y, |slab| slab.top);
            top.max(sea)
        };
        Field {
            corner,
            step,
            side,
            sea,
            floods: slabs.iter().map(flood).collect(),
            slabs,
            biomes,
        }
    }

    fn crust(&self, chunks: &mut [ProtoChunk], corner: [i32; 2], side: i32, step: i32) -> Field {
        let registry = &self.data.registries.blocks;
        let rock = self.generator.settings.default_block;
        let first = [chunks[0].x, chunks[0].z];
        let row = chunks.len().isqrt() as i32;
        let (mut slabs, mut floods) = (Vec::new(), Vec::new());
        for index in 0..side * side {
            let [x, z] = [index % side, index / side].map(|at| at * step);
            let [x, z] = [corner[0] + x, corner[1] + z];
            let chunk = ((z >> 4) - first[1]) * row + (x >> 4) - first[0];
            let chunk = &mut chunks[chunk as usize];
            let top = chunk.height_at(HeightmapKind::OceanFloor, x, z) + 1;
            floods.push(top.max(chunk.height_at(HeightmapKind::MotionBlocking, x, z) + 1));
            let at = |depth: i32| {
                let state = chunk.get_block(x, (top - depth).max(self.min_y), z);
                let hollow = registry.flags(state).is_air();
                if hollow { rock } else { state }
            };
            slabs.push(vec![Slab {
                bottom: self.min_y,
                top,
                blocks: [at(1), at(CORE_DEPTH + 1), rock],
            }]);
        }
        let biomes = self.biome_grid(corner, side, step);
        Field {
            corner,
            step,
            side,
            sea: self.generator.settings.sea_level,
            slabs,
            floods,
            biomes: biomes.into_iter().map(BiomeId).collect(),
        }
    }

    fn carve(&self, slabs: &mut [Vec<Slab>], [min_x, min_z]: [i32; 2], side: i32, step: i32) {
        let mut masks = HashMap::new();
        for (index, column) in slabs.iter_mut().enumerate() {
            let [x, z] = [
                min_x + index as i32 % side * step,
                min_z + index as i32 / side * step,
            ];
            let [cx, cz] = [x >> 4, z >> 4];
            let mask = masks.entry([cx, cz]);
            let mask =
                mask.or_insert_with(|| self.generator.carved(cx, cz, self.min_y, self.height));
            let carved = |y: i32| mask.is_carved(x & 15, y, z & 15);
            *column = column
                .iter()
                .flat_map(|slab| slab.without(carved))
                .collect();
        }
    }

    fn floods(&self) -> bool {
        let fluid = self.generator.settings.default_fluid;
        self.data.registries.blocks.flags(fluid).has_fluid()
    }

    pub(crate) fn lay<'b>(
        &self,
        blocks: &mut Blocks,
        bricks: impl Iterator<Item = &'b Brick>,
        [west, north, span, grain]: [i32; 4],
        biome: impl Fn(i32, i32) -> BiomeId,
    ) -> Vec<LodBox> {
        let sea = self.generator.settings.sea_level;
        let origin = [west, north];
        let far = origin.map(|edge| edge + span);
        let mut boxes = Vec::new();
        for brick in bricks {
            let [x0, z0] = [0, 1].map(|i| brick.low[2 * i].max(origin[i]) - origin[i]);
            let [x1, z1] = [0, 1].map(|i| brick.high[2 * i].min(far[i]) - origin[i]);
            let parts = |low: i32, high: i32| low / grain..(high + grain - 1) / grain;
            let parts = parts(z0, z1).flat_map(|z| parts(x0, x1).map(move |x| [x, z]));
            for part in parts {
                let [x, z] = [0, 1].map(|i| origin[i] + part[i] * grain);
                let [x_end, z_end] = [(x + grain).min(far[0]), (z + grain).min(far[1])];
                let Some(brick) = brick.cut([x, z, x_end, z_end]) else {
                    continue;
                };
                let [x, y, z] = brick.low;
                let biome = biome(x, z);
                let climate = self.data.biomes.data(biome);
                let mut block = blocks.paint(brick.block, biome, [x, z]);
                if climate.climate.has_precipitation
                    && climate.cold_enough_to_snow(x, y, z, sea)
                    && y >= sea
                {
                    block = blocks.snowy(block);
                }
                boxes.push(brick.solid(block, origin));
            }
        }
        boxes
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
        let origin = [origin_x as i32, origin_z as i32];
        let Some(kept) = self.kept(origin, cells, step)? else {
            return self.made_tile(origin, cells, step);
        };
        if !kept.whole() {
            return Ok(kept.over(self.made_tile(origin, cells, step)?));
        }
        let total = (cells + 2) * (cells + 2);
        Ok(kept.over(LodTile {
            origin_x,
            origin_z,
            step,
            cells,
            columns: vec![LodColumn::default(); total],
            boxes: Vec::new(),
            biomes: vec![0; total],
        }))
    }

    fn made_tile(&self, origin: [i32; 2], cells: usize, step: i32) -> Result<LodTile> {
        let span = cells as i32 * step;
        let end = self.dimension == Dimension::End;
        let nether = self.dimension == Dimension::Nether;
        let grown = span <= if end { ISLE_SPAN } else { GROWN_SPAN };
        let reach = match () {
            _ if nether => LAVA_REACH,
            _ if grown => CROWN_REACH,
            _ => 0,
        };
        let rim = reach / step + 1;
        let side = cells as i32 + 2 * rim;
        let corner = origin.map(|edge| edge - rim * step);
        let registry = &self.data.registries.blocks;
        let sea = self.generator.settings.sea_level;
        let sites = if span <= BUILT_SPAN {
            let reach = if grown { 2 * CHUNK } else { 0 };
            let end = origin.map(|edge| edge + span - 1 + reach);
            self.sites(origin.map(|edge| edge - reach), end)
        } else {
            Vec::new()
        };
        let first = origin.map(|edge| edge >> 4);
        let last = origin.map(|edge| (edge + span - 1) >> 4);
        let size = (last[0] - first[0]).max(last[1] - first[1]) + 1;
        let open = self.dimension == Dimension::Overworld;
        let (field, ground) = if open && grown && step <= EXACT_STEP {
            let mut chunks = self.built_area(Detail::Surface, first[0], first[1], size);
            let field = self.crust(&mut chunks, corner, side, step);
            (field, Some(chunks))
        } else {
            let field = self.field(corner, side, step, if grown { &sites } else { &[] });
            let ground = grown.then(|| self.bare_chunks(&field, first, size));
            (field, ground)
        };
        let standing = ground.as_ref().filter(|_| open && !sites.is_empty());
        let standing = standing.map(|ground| {
            let built = self.grow(ground.clone(), first, size, &sites, &HashSet::new());
            Arc::new(self.scan(&field, built, first, size))
        });
        let mut growth =
            ground.map(|ground| self.grow(ground, first, size, &sites, self.landmarks()));
        let chorus = [self.features.b.chorus_plant, self.features.b.chorus_flower];
        let stem = self.features.b.mushroom_stem;
        let wood = |state: BlockState| {
            self.features.t.logs.contains(state) || registry.block_of(state) == stem
        };
        let leaves = |state: BlockState| self.features.t.leaves.contains(state);
        let mut blocks = Blocks::new(self);
        let lit = if nether {
            lava_light(&field, sea)
        } else {
            vec![None; field.slabs.len()]
        };
        let total = (cells + 2) * (cells + 2);
        let mut boxes = Vec::new();
        let mut columns = vec![LodColumn::default(); total];
        let mut biomes = Vec::with_capacity(total);
        let shown = rim - 1..side - rim + 1;
        let shown = shown
            .clone()
            .flat_map(|z| shown.clone().map(move |x| (x, z)));
        for (cell, (gx, gz)) in shown.enumerate() {
            let index = (gz * side + gx) as usize;
            let biome = field.biomes[index];
            biomes.push(biome.0);
            let area = [corner[0] + gx * step, corner[1] + gz * step, step];
            let [cell_x, cell_z, _] = area;
            let at = [cell_x, cell_z].map(|edge| edge + middle(step));
            let inside = [gx, gz].iter().all(|at| (rim..side - rim).contains(at));
            let spots = (0..step * step).map(|i| [cell_x + i % step, cell_z + i / step]);
            let storey = |blocks: &mut Blocks, growth: &mut Option<Growth>, slab: &Slab| {
                let [skin, core, under] = slab.blocks;
                let y = (!open).then_some(slab.top - 1);
                let grown = growth.as_mut();
                let grown = grown.and_then(|growth| growth.skin(registry, area, y));
                let state = grown.unwrap_or(skin);
                let pool = registry.flags(state).has_fluid();
                let top = slab.top as f32;
                let mut block = blocks.paint(if pool { core } else { state }, biome, at);
                block.face_tiles[UNDERSIDE] = blocks.get(under).face_tiles[UNDERSIDE];
                let deep = if nether { sea } else { self.min_y + 1 };
                let ground = LodLayer {
                    block,
                    core: blocks.core(core),
                    bottom: if end || slab.bottom >= deep {
                        slab.bottom as f32
                    } else {
                        f32::NEG_INFINITY
                    },
                    top: if pool { top - 1.0 } else { top },
                };
                let water = pool.then(|| LodLayer {
                    block: blocks.paint(state, biome, at),
                    core: 0,
                    bottom: ground.top,
                    top: top - SURFACE_DIP,
                });
                (ground, water)
            };
            let slabs = &field.slabs[index][..];
            let (main, others) = if nether {
                let above = slabs.partition_point(|slab| slab.bottom >= sea);
                let floor = slabs.get(above).filter(|slab| slab.top >= sea);
                (floor, &slabs[..above])
            } else {
                (slabs.first(), slabs.get(1..).unwrap_or_default())
            };
            for (sheet, slab) in others.iter().enumerate() {
                let start = (sheet + 1) * total;
                columns.resize(columns.len().max(start + total), LodColumn::default());
                let (ground, water) = storey(&mut blocks, &mut growth, slab);
                columns[start + cell] = LodColumn {
                    ground: Some(ground),
                    water,
                    cover: None,
                    lit: lit[index],
                };
            }
            if let Some(growth) = growth
                .as_mut()
                .filter(|_| end && inside && step <= TRUNK_STEP)
            {
                let floor = main.map_or(self.min_y, |slab| slab.top);
                for spot in spots.clone() {
                    let [stems, limbs] = growth.stalks(registry, chorus, spot, floor);
                    for stalk in stems.into_iter().chain(limbs) {
                        let [x, z] = [spot[0] - origin[0], spot[1] - origin[1]];
                        let at = |[u, y, v]: [f32; 3]| [x as f32 + u, y, z as f32 + v];
                        boxes.push(LodBox {
                            block: blocks.paint(stalk.block, biome, spot),
                            low: at(stalk.low),
                            high: at(stalk.high),
                            faces: stalk.faces,
                        });
                    }
                }
            }
            let mut column = LodColumn {
                lit: lit[index],
                ..LodColumn::default()
            };
            let Some(slab) = main else {
                column.ground = if nether {
                    Some(LodLayer {
                        block: blocks.paint(self.generator.settings.default_fluid, biome, at),
                        core: 0,
                        bottom: f32::NEG_INFINITY,
                        top: sea as f32 - SURFACE_DIP,
                    })
                } else {
                    let isle = growth.as_mut();
                    let isle = isle.and_then(|isle| isle.over(registry, &wood, area));
                    isle.map(|(state, [bottom, top])| LodLayer {
                        block: blocks.paint(state, biome, at),
                        core: blocks.get(state).face_tiles[0],
                        bottom,
                        top,
                    })
                };
                columns[cell] = column;
                continue;
            };
            let depth = field.floods[index] - slab.top;
            let slab = &match &growth {
                Some(growth) if open => growth.dug(*slab, at),
                _ => *slab,
            };
            let (mut surface, pool) = storey(&mut blocks, &mut growth, slab);
            if nether {
                (column.ground, column.water) = (Some(surface), pool);
                columns[cell] = column;
                continue;
            }
            let top = slab.top;
            let climate = self.data.biomes.data(biome);
            let cold = |y: i32| climate.cold_enough_to_snow(at[0], y, at[1], sea);
            let snows = climate.climate.has_precipitation && cold(top) && pool.is_none();
            column.water = pool;
            let flood = field.floods[index];
            if depth > 0 && cold(flood - 1) {
                surface.block = blocks.paint(registry.vanilla_default("ice"), biome, at);
                surface.top = flood as f32;
            } else if depth > 0 {
                column.water = Some(LodLayer {
                    block: blocks.paint(self.generator.settings.default_fluid, biome, at),
                    core: 0,
                    bottom: surface.top,
                    top: flood as f32 - SURFACE_DIP,
                });
            } else if snows {
                surface.block = blocks.snowy(surface.block);
                surface.top += 0.125;
            }
            column.ground = Some(surface);
            let skin = slab.blocks[0];
            let crown = match &mut growth {
                Some(growth) => growth.over(registry, &wood, area),
                None if self.features.t.supports_vegetation.contains(skin) => self.canopies
                    [biome.0 as usize]
                    .get_or_init(|| self.grow_canopy(biome))
                    .as_ref()
                    .filter(|canopy| depth <= canopy.water_depth)
                    .and_then(|canopy| canopy.over(cell_x, cell_z, step))
                    .map(|(leaves, span)| (leaves, span.map(|edge| top as f32 + edge))),
                None => None,
            };
            if let Some((leaves, [low, high])) = crown {
                let block = blocks.paint(leaves, biome, at);
                column.cover = Some(LodLayer {
                    block: if snows { blocks.snowy(block) } else { block },
                    core: 0,
                    bottom: low,
                    top: high,
                });
            }
            columns[cell] = column;
            let Some(growth) = growth.as_mut().filter(|_| step <= TRUNK_STEP && inside) else {
                continue;
            };
            let roof = crown.map_or(i32::MAX, |(_, [low, _])| low as i32);
            for [x, z] in spots {
                for trunk in growth.trunks([&wood, &leaves], [x, z], roof) {
                    let brick = Brick {
                        block: trunk.block,
                        low: [x, trunk.bottom, z],
                        high: [x + 1, trunk.top, z + 1],
                        faces: ALL_FACES,
                    };
                    boxes.push(brick.solid(blocks.paint(trunk.block, biome, [x, z]), origin));
                }
            }
        }
        let grain = if grown { CHUNK } else { span };
        let mut buildings: Vec<_> = match standing {
            Some(standing) => vec![standing],
            None => sites.iter().map(|site| self.building(site)).collect(),
        };
        let central = |edge: &i32| (-PILLAR_RING - span..PILLAR_RING).contains(edge);
        if end && origin.iter().all(central) {
            buildings.push(self.pillars());
        }
        let risen = growth.filter(|_| nether);
        let risen = risen.map(|growth| plants(&growth.risen(registry, origin, span), step));
        let buildings = buildings.iter().map(|building| building.bricks(step));
        let bricks = buildings.chain(risen.as_deref()).flatten();
        let biome = |x: i32, z: i32| field.biomes[field.cell(x, z)];
        boxes.extend(self.lay(
            &mut blocks,
            bricks,
            [origin[0], origin[1], span, grain],
            biome,
        ));
        Ok(LodTile {
            origin_x: origin[0].into(),
            origin_z: origin[1].into(),
            step,
            cells,
            columns,
            boxes,
            biomes,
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
        let (mut alike, mut level, mut wooded) = (0, 0, 0);
        for (cx, cz) in [(24, 188), (0, 100), (2, 9)] {
            let (origin_x, origin_z) = (cx * 16, cz * 16);
            let tile = generator
                .far_tile(i64::from(origin_x), i64::from(origin_z), 32, 4)
                .unwrap();
            let mut chunks = generator.terrain_area(cx, cz, SPAN);
            let field = generator.field([origin_x, origin_z], 32, 4, &[]);
            for index in 0..32 * 32 {
                let (x, z) = (index % 32, index / 32);
                let chunk = (z / 4 + 2) * (SPAN + 4) + x / 4 + 2;
                let chunk = &mut chunks[chunk as usize];
                let (block_x, block_z) = (origin_x + x * 4, origin_z + z * 4);
                let top = chunk.height_at(HeightmapKind::OceanFloorWg, block_x, block_z) + 1;
                let column = tile.column(x, z);
                let ground = column.ground.unwrap();
                close += usize::from((ground.top.floor() as i32 - top).abs() <= 1);
                if field.top(block_x, block_z) == Some(top) {
                    let real = chunk.get_block(block_x, top - 1, block_z);
                    alike += usize::from(field.bare(block_x, top - 1, block_z) == Some(real));
                    level += 1;
                }
                let flooded = flags(chunk.get_block(block_x, sea - 1, block_z)).has_fluid();
                wet += usize::from(flooded == column.water.is_some());
                total += 1;
            }
            wooded += usize::from(tile.columns.iter().any(|column| column.cover.is_some()));
        }
        assert_eq!(wooded, 2);
        assert!(close * 100 > total * 85, "{close} of {total} heights");
        assert!(wet * 100 > total * 90, "{wet} of {total} water columns");
        assert!(
            level * 2 > total && alike * 100 > level * 95,
            "{alike} of {level} blocks"
        );
    }

    #[test]
    fn far_trees_and_buildings_stand_where_the_chunks_have_them_when_data_is_present() {
        const SPAN: i32 = 4;
        let cache = default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.exists() {
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V26_3, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
        let real = |chunks: &mut [ProtoChunk], x: i32, z: i32| {
            let chunk = &mut chunks[((z / 16 + 2) * (SPAN + 4) + x / 16 + 2) as usize];
            let [x, z] = [chunk.x * 16 + x % 16, chunk.z * 16 + z % 16];
            let top = chunk.height_at(HeightmapKind::MotionBlocking, x, z);
            (chunk.get_block(x, top, z), top + 1)
        };
        let compare = |cx: i32, cz: i32| {
            let tile = generator.far_tile(i64::from(cx) * 16, i64::from(cz) * 16, 64, 1);
            (tile.unwrap(), generator.decorated_area(cx, cz, SPAN))
        };
        for (cx, cz) in [(92, -105), (-250, -328)] {
            let (wood, mut chunks) = compare(cx, cz);
            let mut covered = 0;
            for (x, z) in (0..64 * 64).map(|i| (i % 64, i / 64)) {
                let column = wood.column(x, z);
                let layers = [column.cover, column.water, column.ground];
                let top = layers.iter().flatten().next().unwrap().top;
                assert_eq!(top.ceil() as i32, real(&mut chunks, x, z).1, "{x} {z}");
                covered += usize::from(column.cover.is_some());
            }
            assert!(covered > 500 && !wood.boxes.is_empty(), "{covered}");
        }
        let (village, mut chunks) = compare(107, -131);
        let (mut same, mut roofs) = (0, 0);
        for (index, top) in village.tops().into_iter().enumerate() {
            let [x, z] = [index as i32 % 64, index as i32 / 64];
            let column = village.column(x, z);
            let layers = [column.ground, column.water, column.cover];
            let land = layers.iter().flatten().map(|layer| layer.top);
            let Some((roof, _)) = top.filter(|(top, _)| land.fold(f32::MIN, f32::max) < *top)
            else {
                continue;
            };
            same += usize::from(real(&mut chunks, x, z).1 as f32 == roof);
            roofs += 1;
        }
        assert!(
            roofs > 200 && same * 100 > roofs * 97,
            "{same} of {roofs} roofs"
        );
    }

    #[test]
    fn far_end_is_the_same_as_the_chunks_when_data_is_present() {
        let cache = default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.exists() {
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V26_3, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::End).unwrap();
        let known = &generator.features.b;
        let chorus = [known.chorus_plant, known.chorus_flower];
        let compare = |cx: i32, cz: i32, span: i32| {
            let corner = [cx, cz].map(|at| i64::from(at) * 16);
            let tile = generator.far_tile(corner[0], corner[1], span as usize * 16, 1);
            let mut chunks = generator.decorated_area(cx, cz, span);
            let mut tops = Vec::new();
            let mut plants = HashSet::new();
            for (x, z) in (0..span * span * 256).map(|i| (i % (span * 16), i / (span * 16))) {
                let chunk = &mut chunks[((z / 16 + 2) * (span + 4) + x / 16 + 2) as usize];
                let [u, v] = [chunk.x * 16 + x % 16, chunk.z * 16 + z % 16];
                let top = chunk.height_at(HeightmapKind::WorldSurface, u, v);
                for y in 0..=top {
                    let block = data.registries.blocks.block_of(chunk.get_block(u, y, v));
                    if chorus.contains(&block) {
                        plants.insert([x, y, z]);
                    }
                }
                tops.push((top >= 0).then_some(top as f32 + 1.0));
            }
            (tile.unwrap(), tops, plants)
        };
        let (tile, _, plants) = compare(64, -34, 4);
        let mut far = HashSet::new();
        for part in &tile.boxes {
            let [wide, _, deep] = std::array::from_fn(|axis| part.high[axis] - part.low[axis]);
            if [wide, deep] == [0.5; 2] || [wide, deep] == [0.875; 2] {
                let [x, low, z] = part.low.map(|at| at.floor() as i32);
                far.extend((low..part.high[1].ceil() as i32).map(|y| [x, y, z]));
            }
        }
        assert!(plants.len() > 500, "{}", plants.len());
        assert_eq!(far, plants);
        let (tile, tops, _) = compare(-3, -3, 6);
        let high = tile.tops().into_iter().map(|top| top.map(|(top, _)| top));
        let same = high.zip(&tops).filter(|(far, near)| far == *near).count();
        let pillars = tops.iter().flatten().filter(|top| **top > 75.0).count();
        assert!(pillars > 200, "{pillars}");
        assert!(same * 100 > tops.len() * 99, "{same} of {}", tops.len());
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
    fn far_nether_is_the_same_as_the_chunks_when_data_is_present() {
        const SPAN: i32 = 4;
        let cache = default_cache_dir();
        for version in [McVersion::V26_3, McVersion::V26_4] {
            let id = version.id();
            let jar = cache.join(id).join(format!("server-{id}.jar"));
            if !jar.exists() {
                continue;
            }
            let data = Java263Data::open_version(&cache, version, Some(&jar), false, None).unwrap();
            let seed = Seed::parse(Edition::Java, "dasboot").unwrap();
            let generator = data.generator(seed, Dimension::Nether).unwrap();
            let (mut holes, mut blocks, mut alike, mut faces) = (0, 0, 0, 0);
            for (cx, cz) in [(-4, 2), (54, 32), (22, 34)] {
                let corner = [cx * 16, cz * 16];
                let field = generator.field(corner, SPAN * 16, 1, &[]);
                let mut chunks = generator.terrain_area(cx, cz, SPAN);
                for index in 0..SPAN * SPAN * 256 {
                    let [x, z] = [index % (SPAN * 16), index / (SPAN * 16)];
                    let chunk = &mut chunks[((z / 16 + 2) * (SPAN + 4) + x / 16 + 2) as usize];
                    let [x, z] = [corner[0] + x, corner[1] + z];
                    for y in 32..128 {
                        let real = chunk.get_block(x, y, z);
                        let rock = !data.registries.blocks.flags(real).is_air();
                        holes += usize::from(rock != field.bare(x, y, z).is_some());
                        blocks += 1;
                    }
                    for slab in &field.slabs[field.cell(x, z)] {
                        for y in [slab.top - 1, slab.bottom].into_iter().filter(|y| *y >= 32) {
                            alike += usize::from(slab.at(y) == Some(chunk.get_block(x, y, z)));
                            faces += 1;
                        }
                    }
                }
            }
            assert!(holes * 1000 < blocks, "{id}: {holes} of {blocks} blocks");
            assert!(alike * 100 > faces * 97, "{id}: {alike} of {faces} faces");

            let [cx, cz] = [36, 8];
            let origin = [cx * 16, cz * 16];
            let edge = origin.map(|at| at - 32);
            let field = generator.field(edge, (SPAN + 4) * 16, 1, &[]);
            let ground = generator.bare_chunks(&field, [cx, cz], SPAN);
            let growth = generator.grow(ground, [cx, cz], SPAN, &[], generator.landmarks());
            let registry = &data.registries.blocks;
            let glowstone = registry.vanilla_default("glowstone");
            let mut lamps = growth.risen(registry, origin, SPAN * 16);
            lamps.retain(|(_, state)| *state == glowstone);
            let chunks = generator.decorated_area(cx, cz, SPAN);
            let real = lamps.iter().filter(|([x, y, z], _)| {
                let [u, v] = [(x >> 4) - cx + 2, (z >> 4) - cz + 2];
                chunks[(v * (SPAN + 4) + u) as usize].get_block(*x, *y, *z) == glowstone
            });
            let real = real.count();
            assert!(real > 100, "{id}: {real} lamps");
            assert!(real * 100 > lamps.len() * 95, "{id}: {real} lamps");
        }
    }

    #[test]
    fn light_of_lava_ends_after_fourteen_blocks() {
        let slab = |top: i32| Slab {
            bottom: 0,
            top,
            blocks: [BlockState(1); 3],
        };
        let field = |step: i32| Field {
            corner: [0, 0],
            step,
            side: 20,
            sea: 32,
            slabs: (0..400)
                .map(|i| vec![slab(if i == 0 { 20 } else { 40 })])
                .collect(),
            floods: vec![40; 400],
            biomes: vec![BiomeId(0); 400],
        };
        let light = lava_light(&field(1), 32);
        assert_eq!(
            [0, 1, 13, 14].map(|x| light[x]),
            [Some(46.0), Some(45.0), Some(33.0), None]
        );
        assert_eq!(
            [20, 21, 3 * 20 + 4].map(|at| light[at]),
            [Some(45.0), Some(44.0), Some(39.0)]
        );
        let light = lava_light(&field(4), 32);
        assert_eq!(
            [0, 1, 3, 4].map(|x| light[x]),
            [Some(46.0), Some(44.0), Some(36.0), None]
        );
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
