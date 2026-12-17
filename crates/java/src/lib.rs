use anyhow::{Context, Result, anyhow, bail};
use chunker_data::blocks::{BlockRegistry, BlockState};
use chunker_data::{DataPacks, Identifier, McVersion, vanilla};
use chunker_worldgen::biome::{BiomeRegistry, BiomeSource};
use chunker_worldgen::chunk::{BlockEnv, ChunkStatus, HeightmapKind, ProtoChunk};
use chunker_worldgen::random_state::RandomState;
use chunker_worldgen::registry::WorldgenRegistries;
use chunker_worldgen::terrain::{NeighborBiomes, TerrainGenerator};
use mcseedr_core::{ChunkPos, Dimension, Seed, VoxelBlock, VoxelFluid, VoxelSource};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FluidKind {
    None,
    Water,
    Lava,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockEntry {
    pub state: u16,
    pub name: String,
    pub color: [u8; 3],
    pub air: bool,
    pub opaque: bool,
    pub full_cube: bool,
    pub fluid: FluidKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BiomeEntry {
    pub registry_id: i32,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct ChunkData {
    pub position: ChunkPos,
    pub dimension: Dimension,
    pub min_y: i32,
    pub height: i32,
    pub blocks: Vec<u16>,
    pub block_palette: Vec<BlockEntry>,
    pub biome_quarts: Vec<u16>,
    pub biome_palette: Vec<BiomeEntry>,
    pub surface_heights: Vec<i32>,
}

impl ChunkData {
    pub fn block_at(&self, local_x: i32, y: i32, local_z: i32) -> Option<&BlockEntry> {
        if !(0..16).contains(&local_x) || !(0..16).contains(&local_z) {
            return None;
        }
        if y < self.min_y || y >= self.min_y + self.height {
            return None;
        }
        let index = (y - self.min_y) as usize * 256 + local_z as usize * 16 + local_x as usize;
        let palette_index = *self.blocks.get(index)? as usize;
        self.block_palette.get(palette_index)
    }

    pub fn surface_y(&self, local_x: i32, local_z: i32) -> Option<i32> {
        if !(0..16).contains(&local_x) || !(0..16).contains(&local_z) {
            return None;
        }
        self.surface_heights
            .get(local_z as usize * 16 + local_x as usize)
            .copied()
    }

    pub fn surface_block_at(&self, local_x: i32, local_z: i32) -> Option<&BlockEntry> {
        let y = self.surface_y(local_x, local_z)?;
        self.block_at(local_x, y, local_z)
    }

    pub fn biome_at(&self, local_x: i32, y: i32, local_z: i32) -> Option<&BiomeEntry> {
        if !(0..16).contains(&local_x) || !(0..16).contains(&local_z) {
            return None;
        }
        let qx = (local_x >> 2) as usize;
        let qz = (local_z >> 2) as usize;
        let qcount = (self.height >> 2) as usize;
        if qcount == 0 {
            return None;
        }
        let qy = ((y - self.min_y) >> 2).clamp(0, qcount as i32 - 1) as usize;
        let index = qy * 16 + qz * 4 + qx;
        let palette_index = *self.biome_quarts.get(index)? as usize;
        self.biome_palette.get(palette_index)
    }

    pub fn non_air_count(&self) -> usize {
        self.blocks
            .iter()
            .filter(|index| {
                self.block_palette
                    .get(**index as usize)
                    .map(|entry| !entry.air)
                    .unwrap_or(false)
            })
            .count()
    }

    pub fn surface_height_range(&self) -> Option<(i32, i32)> {
        let mut iter = self.surface_heights.iter().copied();
        let first = iter.next()?;
        Some(iter.fold((first, first), |(lo, hi), value| {
            (lo.min(value), hi.max(value))
        }))
    }

    pub fn surface_biome_counts(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for z in 0..16 {
            for x in 0..16 {
                let Some(height) = self.surface_y(x, z) else {
                    continue;
                };
                if let Some(biome) = self.biome_at(x, height, z) {
                    *counts.entry(biome.name.clone()).or_insert(0) += 1;
                }
            }
        }
        counts
    }

    pub fn surface_block_counts(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for z in 0..16 {
            for x in 0..16 {
                if let Some(block) = self.surface_block_at(x, z) {
                    *counts.entry(block.name.clone()).or_insert(0) += 1;
                }
            }
        }
        counts
    }
}

pub fn top_visible_y(chunk: &ChunkData, cut: Option<i32>) -> i32 {
    let Some(limit) = cut else {
        return chunk.surface_y(8, 8).unwrap_or(chunk.min_y);
    };
    let top = limit.min(chunk.min_y + chunk.height - 1);
    for y in (chunk.min_y..=top).rev() {
        if let Some(block) = chunk.block_at(8, y, 8)
            && !block.air
        {
            return y + 1;
        }
    }
    chunk.min_y
}

pub struct Java263Data {
    registries: Arc<WorldgenRegistries>,
    biomes: Arc<BiomeRegistry>,
    env: Arc<BlockEnv>,
    jar_origin: String,
}

struct DimensionSpec {
    settings: &'static str,
    source: serde_json::Value,
    min_y: i32,
    height: i32,
}

fn dimension_spec(dimension: Dimension) -> DimensionSpec {
    match dimension {
        Dimension::Overworld => DimensionSpec {
            settings: "overworld",
            source: serde_json::json!({"type": "minecraft:multi_noise", "preset": "minecraft:overworld"}),
            min_y: -64,
            height: 384,
        },
        Dimension::Nether => DimensionSpec {
            settings: "nether",
            source: serde_json::json!({"type": "minecraft:multi_noise", "preset": "minecraft:nether"}),
            min_y: 0,
            height: 256,
        },
        Dimension::End => DimensionSpec {
            settings: "end",
            source: serde_json::json!({"type": "minecraft:the_end"}),
            min_y: 0,
            height: 256,
        },
    }
}

fn is_leaves(path: &str) -> bool {
    path == "leaves" || path.ends_with("_leaves")
}

fn fallback_color(path: &str) -> [u8; 3] {
    match path {
        "water" | "flowing_water" | "bubble_column" => [52, 104, 220],
        "lava" | "flowing_lava" => [235, 110, 25],
        "ice" | "packed_ice" | "blue_ice" | "frosted_ice" => [140, 190, 245],
        "snow" | "snow_block" | "powder_snow" => [240, 245, 250],
        "grass_block" | "grass" | "short_grass" | "tall_grass" | "fern" | "large_fern" => {
            [110, 170, 70]
        }
        "glass" | "glass_pane" | "tinted_glass" => [190, 220, 230],
        "torch" | "wall_torch" | "glowstone" | "sea_lantern" | "shroomlight" | "lantern"
        | "soul_lantern" => [250, 220, 120],
        _ if is_leaves(path) => [78, 138, 56],
        _ => {
            let mut hash: u32 = 2_166_136_261;
            for byte in path.bytes() {
                hash ^= byte as u32;
                hash = hash.wrapping_mul(16_777_619);
            }
            [
                92 + (hash & 0x3f) as u8,
                100 + ((hash >> 8) & 0x3f) as u8,
                92 + ((hash >> 16) & 0x3f) as u8,
            ]
        }
    }
}

fn block_color(registry: &BlockRegistry, state: BlockState, path: &str) -> [u8; 3] {
    match path {
        "water" | "flowing_water" | "bubble_column" => [52, 104, 220],
        "lava" | "flowing_lava" => [235, 110, 25],
        _ => {
            let map = registry.map_color(state);
            if map != 0 {
                [
                    ((map >> 16) & 0xff) as u8,
                    ((map >> 8) & 0xff) as u8,
                    (map & 0xff) as u8,
                ]
            } else {
                fallback_color(path)
            }
        }
    }
}

fn describe_block(registry: &BlockRegistry, state: BlockState) -> BlockEntry {
    let info = registry.block_info_of(state);
    let path = info.name.path();
    let flags = registry.flags(state);
    let fluid = if flags.is_water_fluid() {
        FluidKind::Water
    } else if flags.is_lava_fluid() {
        FluidKind::Lava
    } else {
        FluidKind::None
    };
    let air = flags.is_air();
    let full_cube = !air && fluid == FluidKind::None && flags.is_shape_full_block();
    let opaque = full_cube && !is_leaves(path) && flags.can_occlude();
    BlockEntry {
        state: state.id(),
        name: info.name.to_string(),
        color: block_color(registry, state, path),
        air,
        opaque,
        full_cube,
        fluid,
    }
}

impl VoxelSource for ChunkData {
    fn chunk_origin(&self) -> (i64, i64) {
        (self.position.block_x(), self.position.block_z())
    }

    fn min_y(&self) -> i32 {
        self.min_y
    }

    fn height(&self) -> i32 {
        self.height
    }

    fn voxel(&self, local_x: i32, y: i32, local_z: i32) -> Option<VoxelBlock> {
        let entry = self.block_at(local_x, y, local_z)?;
        let fluid = match entry.fluid {
            FluidKind::None => VoxelFluid::None,
            FluidKind::Water => VoxelFluid::Water,
            FluidKind::Lava => VoxelFluid::Lava,
        };
        Some(VoxelBlock {
            color: entry.color,
            air: entry.air,
            opaque: entry.opaque,
            full_cube: entry.full_cube,
            fluid,
        })
    }
}

impl Java263Data {
    pub fn open(
        cache_dir: &Path,
        server_jar: Option<&Path>,
        allow_download: bool,
    ) -> Result<Arc<Self>> {
        let version = McVersion::V26_3;
        let jar = vanilla::locate(version, server_jar, None, cache_dir, allow_download)
            .with_context(|| format!("locating the Minecraft {} server jar", version.id()))?;
        let origin = jar.origin.clone();
        let mut packs = DataPacks::new();
        packs.push(jar.vanilla_pack()?);
        let registries = Arc::new(WorldgenRegistries::new(
            packs,
            BlockRegistry::for_version(version),
        ));
        let biomes = BiomeRegistry::load(&registries.packs)?;
        let env = BlockEnv::load(&registries)?;
        Ok(Arc::new(Self {
            registries,
            biomes,
            env,
            jar_origin: origin,
        }))
    }

    pub fn jar_origin(&self) -> &str {
        &self.jar_origin
    }

    pub fn generator(
        self: &Arc<Self>,
        seed: Seed,
        dimension: Dimension,
    ) -> Result<Java263Generator> {
        let spec = dimension_spec(dimension);
        let settings = self
            .registries
            .noise_settings(&Identifier::vanilla(spec.settings))
            .with_context(|| format!("loading {} noise settings", spec.settings))?;
        let random_state = Arc::new(RandomState::new(
            self.registries.clone(),
            seed.signed(),
            false,
        ));
        let source = Arc::new(BiomeSource::parse(
            &self.registries,
            &self.biomes,
            &spec.source,
        )?);
        let generator = TerrainGenerator::new(
            &self.registries,
            self.biomes.clone(),
            settings,
            random_state,
            source,
            self.env.clone(),
        )?;
        Ok(Java263Generator {
            data: self.clone(),
            seed,
            dimension,
            min_y: spec.min_y,
            height: spec.height,
            generator,
        })
    }
}

pub struct Java263Generator {
    data: Arc<Java263Data>,
    seed: Seed,
    dimension: Dimension,
    min_y: i32,
    height: i32,
    generator: TerrainGenerator,
}

impl Java263Generator {
    pub const fn seed(&self) -> Seed {
        self.seed
    }

    pub const fn dimension(&self) -> Dimension {
        self.dimension
    }

    pub const fn min_y(&self) -> i32 {
        self.min_y
    }

    pub const fn height(&self) -> i32 {
        self.height
    }

    pub fn generate(&self, chunk_x: i64, chunk_z: i64) -> Result<ChunkData> {
        if !(-100_000_000..=100_000_000).contains(&chunk_x)
            || !(-100_000_000..=100_000_000).contains(&chunk_z)
        {
            bail!("chunk coordinate is outside the supported range");
        }
        let cx = chunk_x as i32;
        let cz = chunk_z as i32;
        let mut resolvers = Vec::with_capacity(9);
        for dz in -1..=1 {
            for dx in -1..=1 {
                resolvers.push(self.generator.resolve_biomes(
                    cx + dx,
                    cz + dz,
                    self.min_y,
                    self.height,
                ));
            }
        }
        let neighbors = NeighborBiomes {
            center_x: cx,
            center_z: cz,
            chunks: std::array::from_fn(|index| &resolvers[index]),
            beardifier: None,
        };
        let mut chunk = ProtoChunk::new(self.data.env.clone(), cx, cz, self.min_y, self.height);
        chunk.fill_biomes(&resolvers[4]);
        chunk.status = ChunkStatus::Biomes;
        self.generator.build_terrain(&mut chunk, &neighbors);
        chunk.status = ChunkStatus::Terrain;

        let registry = &self.data.registries.blocks;
        let mut state_lookup: HashMap<u16, u16> = HashMap::new();
        let mut state_ids: Vec<u16> = Vec::new();
        let mut blocks = Vec::with_capacity((self.height as usize) * 256);
        for y in self.min_y..self.min_y + self.height {
            for z in 0..16 {
                for x in 0..16 {
                    let state = chunk.get_block(x, y, z);
                    let state_id = state.id();
                    let palette_index = match state_lookup.get(&state_id) {
                        Some(index) => *index,
                        None => {
                            let index = u16::try_from(state_ids.len())
                                .map_err(|_| anyhow!("block palette exceeds 65535 entries"))?;
                            state_ids.push(state_id);
                            state_lookup.insert(state_id, index);
                            index
                        }
                    };
                    blocks.push(palette_index);
                }
            }
        }
        let block_palette = state_ids
            .iter()
            .map(|state_id| describe_block(registry, BlockState(*state_id)))
            .collect();

        let mut biome_lookup: HashMap<u16, u16> = HashMap::new();
        let mut biome_ids: Vec<u16> = Vec::new();
        let mut biome_quarts = Vec::with_capacity(((self.height >> 2) as usize) * 16);
        let q_min_y = self.min_y >> 2;
        for qy in 0..(self.height >> 2) {
            for qz in 0..4 {
                for qx in 0..4 {
                    let biome = chunk.noise_biome(cx * 4 + qx, q_min_y + qy, cz * 4 + qz);
                    let key = biome.0;
                    let palette_index = match biome_lookup.get(&key) {
                        Some(index) => *index,
                        None => {
                            let index = u16::try_from(biome_ids.len())
                                .map_err(|_| anyhow!("biome palette exceeds 65535 entries"))?;
                            biome_ids.push(key);
                            biome_lookup.insert(key, index);
                            index
                        }
                    };
                    biome_quarts.push(palette_index);
                }
            }
        }
        let biome_palette = biome_ids
            .iter()
            .map(|key| BiomeEntry {
                registry_id: *key as i32,
                name: self
                    .data
                    .biomes
                    .name(chunker_worldgen::biome::BiomeId(*key))
                    .to_string(),
            })
            .collect();

        let mut surface_heights = Vec::with_capacity(256);
        for z in 0..16 {
            for x in 0..16 {
                surface_heights.push(chunk.height_at(HeightmapKind::WorldSurfaceWg, x, z));
            }
        }

        Ok(ChunkData {
            position: ChunkPos::new(chunk_x, chunk_z),
            dimension: self.dimension,
            min_y: self.min_y,
            height: self.height,
            blocks,
            block_palette,
            biome_quarts,
            biome_palette,
            surface_heights,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcseedr_core::default_cache_dir;

    #[test]
    fn block_colors_are_stable() {
        assert_eq!(fallback_color("water"), [52, 104, 220]);
        assert_eq!(fallback_color("lava"), [235, 110, 25]);
        assert!(is_leaves("oak_leaves"));
        assert!(!is_leaves("oak_log"));
    }

    #[test]
    fn real_26_3_chunks_match_basic_expectations_when_data_is_present() {
        let cache = default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.is_file() {
            eprintln!(
                "skipping 26.3 generation check: {} not found",
                jar.display()
            );
            return;
        }
        let data = Java263Data::open(&cache, Some(&jar), false).unwrap();
        let generator = data
            .generator(Seed::from_signed(12_345), Dimension::Overworld)
            .unwrap();
        let chunk = generator.generate(0, 0).unwrap();
        assert_eq!(chunk.position, ChunkPos::new(0, 0));
        assert_eq!(chunk.blocks.len(), 384 * 256);
        assert_eq!(chunk.surface_heights.len(), 256);
        assert_eq!(chunk.biome_quarts.len(), 96 * 16);
        assert!(
            chunk
                .block_palette
                .iter()
                .any(|entry| entry.name == "minecraft:air")
        );
        assert!(chunk.non_air_count() > 10_000);
        let (low, high) = chunk.surface_height_range().unwrap();
        assert!(low >= -64 && high < 320);
        assert!(high > 40);
        let center = chunk.surface_block_at(8, 8).unwrap();
        assert!(!center.air);
        assert!(!chunk.surface_biome_counts().is_empty());
        assert!(
            chunk
                .biome_at(8, chunk.surface_y(8, 8).unwrap(), 8)
                .is_some()
        );
    }
}
