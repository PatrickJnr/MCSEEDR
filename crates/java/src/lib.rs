mod disk_cache;
mod environment;
mod textures;

pub use disk_cache::{
    CHUNK_CACHE_REVISION, ChunkCacheStats, ChunkDiskCache, DEFAULT_CHUNK_CACHE_BYTES,
    MESH_CACHE_REVISION, StructureCacheRequest, chunk_cache_key, jar_fingerprint,
    structure_cache_key,
};
pub use environment::EnvironmentColors;
pub use textures::{
    BlockAppearance, BlockTextures, EntityVariantTexture, StateAppearance, entity_texture_path,
    equipment_texture_path, legacy_block_name, load_entity_variants,
};

use anyhow::{Context, Result, anyhow, bail};
use chunker_data::blocks::{BlockRegistry, BlockState};
use chunker_data::{DataPacks, Identifier, McVersion, vanilla};
use chunker_nbt::Tag;
use chunker_worldgen::biome::{BiomeRegistry, BiomeResolver, BiomeSource};
use chunker_worldgen::chunk::{BlockEnv, ChunkStatus, HeightmapKind, ProtoChunk};
use chunker_worldgen::density::sampler::SamplerRef;
use chunker_worldgen::density::{Df, SamplerContext};
use chunker_worldgen::feature::{FeatureEnv, FeatureRegistry, Region as FeatureRegion, decorate};
use chunker_worldgen::random_state::RandomState;
use chunker_worldgen::registry::WorldgenRegistries;
use chunker_worldgen::structure::StructureGenerator;
use chunker_worldgen::structure::build::{decorate_step, writable_area};
use chunker_worldgen::structure::cache::{StartCache, beardifier, structures_nbt};
use chunker_worldgen::structure::placement::{FrequencyReduction, PlacementKind, SpreadType};
use chunker_worldgen::structure::registry::StructureRegistry;
use chunker_worldgen::structure::template::TemplateManager;
use chunker_worldgen::terrain::material::SurfaceQuery;
use chunker_worldgen::terrain::{NeighborBiomes, TerrainGenerator};
use mcseedr_core::{
    BannerInfo, BannerPattern, BlockModel, ChunkPos, Dimension, LodColumn, LodTile, Seed,
    SimpleEntity, StructureKind, VoxelBlock, VoxelFluid, VoxelSource, banner_pattern_index,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

pub struct FarPalette {
    entries: HashMap<&'static str, BlockEntry>,
}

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
    pub face_tiles: [u16; 6],
    pub plant_tile: u16,
    pub cactus: bool,
    pub model_id: u16,
    pub waterlogged: bool,
    pub emission: u8,
    pub fluid_tile: u16,
    pub layer: u8,
    pub tint_kind: u8,
    pub fixed_tint: [u8; 3],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockEntityEntry {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub kind: String,
    pub banner: Option<BannerInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BiomeEntry {
    pub registry_id: i32,
    pub name: String,
    pub grass_tint: [u8; 3],
    pub foliage_tint: [u8; 3],
    pub dry_foliage_tint: [u8; 3],
    pub water_tint: [u8; 3],
    pub swamp_grass: bool,
}

impl BiomeEntry {
    pub fn grass_at(&self, x: i32, z: i32) -> [u8; 3] {
        if self.swamp_grass {
            let noise = chunker_worldgen::biome::data::noises()
                .biome_info
                .get2(x as f64 * 0.0225, z as f64 * 0.0225);
            if noise < -0.1 {
                [76, 118, 60]
            } else {
                [106, 112, 57]
            }
        } else {
            self.grass_tint
        }
    }
}

fn parse_hex_color(value: &Value) -> Option<[u8; 3]> {
    if let Some(text) = value.as_str() {
        let hex = text.strip_prefix('#')?;
        if hex.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        return Some([r, g, b]);
    }
    if let Some(number) = value.as_u64() {
        return Some([
            ((number >> 16) & 0xff) as u8,
            ((number >> 8) & 0xff) as u8,
            (number & 0xff) as u8,
        ]);
    }
    None
}

fn dark_forest_grass(color: [u8; 3]) -> [u8; 3] {
    let packed = ((color[0] as u32) << 16) | ((color[1] as u32) << 8) | color[2] as u32;
    let modified = ((packed & 0x00fefefeu32) + 0x0028_340a) >> 1;
    [
        ((modified >> 16) & 0xff) as u8,
        ((modified >> 8) & 0xff) as u8,
        (modified & 0xff) as u8,
    ]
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
    pub models: Vec<Arc<BlockModel>>,
    pub block_entities: Vec<BlockEntityEntry>,
    pub entities: Vec<SimpleEntity>,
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

    pub fn block_tints(
        &self,
        local_x: i32,
        y: i32,
        local_z: i32,
        block_name: &str,
    ) -> ([u8; 3], [u8; 3]) {
        let path = block_name.strip_prefix("minecraft:").unwrap_or(block_name);
        let Some(biome) = self.biome_at(local_x, y, local_z) else {
            return ([255, 255, 255], [255, 255, 255]);
        };
        let wx = self.position.block_x() as i32 + local_x;
        let wz = self.position.block_z() as i32 + local_z;
        let (kind, fixed) = tint_info(path, &[]);
        if kind == 0 {
            return ([255, 255, 255], [255, 255, 255]);
        }
        let color = block_tint_color(kind, fixed, biome, wx, wz);
        (color, color)
    }

    fn entry_tints(
        &self,
        entry: &BlockEntry,
        local_x: i32,
        y: i32,
        local_z: i32,
    ) -> ([u8; 3], [u8; 3]) {
        let white = [255u8, 255, 255];
        if entry.tint_kind == 0 {
            return (white, white);
        }
        if !matches!(entry.tint_kind, 1 | 2 | 3 | 6 | 7 | 12) {
            return (entry.fixed_tint, entry.fixed_tint);
        }
        let sample_y = if entry.tint_kind == 12 { y - 1 } else { y };
        let Some(biome) = self.biome_at(local_x, sample_y, local_z) else {
            return (white, white);
        };
        let wx = self.position.block_x() as i32 + local_x;
        let wz = self.position.block_z() as i32 + local_z;
        let color = block_tint_color(entry.tint_kind, entry.fixed_tint, biome, wx, wz);
        (color, color)
    }

    pub fn biome_tint(&self, local_x: i32, y: i32, local_z: i32, kind: u8) -> Option<[u8; 3]> {
        let biome = self.biome_at(local_x, y, local_z)?;
        let wx = self.position.block_x() as i32 + local_x;
        let wz = self.position.block_z() as i32 + local_z;
        Some(match kind {
            1 => biome.grass_at(wx, wz),
            2 => biome.foliage_tint,
            3 => biome.dry_foliage_tint,
            4 => biome.water_tint,
            _ => return None,
        })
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

fn tint_property<'a>(properties: &'a [(&str, &str)], name: &str) -> Option<&'a str> {
    properties
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| *value)
}

fn redstone_power_color(power: i32) -> [u8; 3] {
    let f = power.clamp(0, 15) as f32 / 15.0;
    let red = f * 0.6 + if f > 0.0 { 0.4 } else { 0.3 };
    let green = (f * f * 0.7 - 0.5).clamp(0.0, 1.0);
    let blue = (f * f * 0.6 - 0.7).clamp(0.0, 1.0);
    [
        (red * 255.0) as u8,
        (green * 255.0) as u8,
        (blue * 255.0) as u8,
    ]
}

fn stem_color(age: i32) -> [u8; 3] {
    let age = age.clamp(0, 7);
    [(age * 32) as u8, (255 - age * 8) as u8, (age * 4) as u8]
}

fn tint_info(path: &str, properties: &[(&str, &str)]) -> (u8, [u8; 3]) {
    let white = [255u8, 255, 255];
    match path {
        "grass_block" => (1, white),
        "grass" | "short_grass" | "fern" | "bush" | "potted_fern" | "sugar_cane" => (2, white),
        "tall_grass" | "large_fern" => {
            if tint_property(properties, "half") == Some("upper") {
                (12, white)
            } else {
                (2, white)
            }
        }
        "oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves"
        | "mangrove_leaves" | "vine" => (3, white),
        "spruce_leaves" => (4, [97, 153, 97]),
        "birch_leaves" => (5, [128, 167, 85]),
        "water" | "flowing_water" | "bubble_column" | "water_cauldron" => (6, white),
        "leaf_litter" => (7, white),
        "lily_pad" => (8, [113, 195, 92]),
        "attached_melon_stem" | "attached_pumpkin_stem" => (9, [224, 199, 28]),
        "melon_stem" | "pumpkin_stem" => {
            let age = tint_property(properties, "age")
                .and_then(|value| value.parse::<i32>().ok())
                .unwrap_or(0);
            (10, stem_color(age))
        }
        "redstone_wire" => {
            let power = tint_property(properties, "power")
                .and_then(|value| value.parse::<i32>().ok())
                .unwrap_or(0);
            (11, redstone_power_color(power))
        }
        _ => (0, white),
    }
}

#[cfg(test)]
fn block_tint_kind(path: &str) -> u8 {
    tint_info(path, &[]).0
}

fn block_tint_color(
    kind: u8,
    fixed: [u8; 3],
    biome: &BiomeEntry,
    world_x: i32,
    world_z: i32,
) -> [u8; 3] {
    match kind {
        1 | 2 | 12 => biome.grass_at(world_x, world_z),
        3 => biome.foliage_tint,
        6 => biome.water_tint,
        7 => biome.dry_foliage_tint,
        0 => [255, 255, 255],
        _ => fixed,
    }
}

#[cfg(test)]
fn block_tint_for(
    path: &str,
    biome: &BiomeEntry,
    world_x: i32,
    world_z: i32,
) -> ([u8; 3], [u8; 3]) {
    let (kind, fixed) = tint_info(path, &[]);
    if kind == 0 {
        return ([255, 255, 255], [255, 255, 255]);
    }
    let color = block_tint_color(kind, fixed, biome, world_x, world_z);
    (color, color)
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

type SharedStructureData = Result<(Arc<StructureRegistry>, Arc<TemplateManager>), String>;

pub struct Java263Data {
    version: McVersion,
    registries: Arc<WorldgenRegistries>,
    biomes: Arc<BiomeRegistry>,
    env: Arc<BlockEnv>,
    jar_origin: String,
    textures: Option<Arc<BlockTextures>>,
    structure_data: std::sync::OnceLock<SharedStructureData>,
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

fn is_lod_cover(name: &str) -> bool {
    let path = name.strip_prefix("minecraft:").unwrap_or(name);
    is_leaves(path) || path.ends_with("_log") || path.ends_with("_wood") || path == "mangrove_roots"
}

fn far_surface_name(biome: &str, height: i32, sea_level: i32, water: bool) -> &'static str {
    let name = biome.strip_prefix("minecraft:").unwrap_or(biome);
    if water {
        return "water";
    }
    if name.contains("badlands") {
        return if height > sea_level + 24 {
            "terracotta"
        } else {
            "red_sand"
        };
    }
    if name.contains("desert") {
        return "sand";
    }
    if name.contains("frozen_ocean") || name.contains("frozen_river") {
        return "ice";
    }
    if name.contains("peaks") || name.contains("slopes") || name.contains("stone_shore") {
        return "stone";
    }
    if name.contains("ocean") || name.contains("beach") || name.contains("river") {
        return "sand";
    }
    if name.contains("swamp") || name.contains("mangrove") {
        return "mud";
    }
    if name.contains("taiga") || name.contains("old_growth") {
        return "podzol";
    }
    if name.contains("mushroom") {
        return "mycelium";
    }
    if name.contains("gravel") || name.contains("windswept") {
        return "gravel";
    }
    "grass_block"
}

fn far_forest_leaves(biome: &str) -> Option<(&'static str, u32)> {
    let name = biome.strip_prefix("minecraft:").unwrap_or(biome);
    if name.contains("desert")
        || name.contains("badlands")
        || name.contains("ocean")
        || name.contains("river")
        || name.contains("beach")
        || name.contains("plains")
        || name.contains("snowy_plains")
        || name.contains("ice_spikes")
        || name.contains("savanna")
        || name.contains("meadow")
    {
        return None;
    }
    if name.contains("jungle") {
        return Some((
            "jungle_leaves",
            if name.contains("sparse") { 58 } else { 92 },
        ));
    }
    if name.contains("taiga") || name.contains("grove") || name.contains("giant_spruce") {
        return Some(("spruce_leaves", 88));
    }
    if name.contains("cherry") {
        return Some(("cherry_leaves", 72));
    }
    if name.contains("swamp") || name.contains("mangrove") {
        return Some(("mangrove_leaves", 78));
    }
    if name.contains("birch") {
        return Some(("birch_leaves", 86));
    }
    if name.contains("dark_forest") || name.contains("roofed") {
        return Some(("dark_oak_leaves", 92));
    }
    if name.contains("forest") || name.contains("wooded") || name.contains("windswept") {
        return Some(("oak_leaves", 86));
    }
    None
}

fn far_crown(
    biome: &str,
    density: u32,
    center_x: i64,
    center_z: i64,
    cell_size: i32,
) -> Option<(f32, f32)> {
    let name = biome.strip_prefix("minecraft:").unwrap_or(biome);
    let conifer = name.contains("taiga") || name.contains("grove") || name.contains("giant_spruce");
    let sparse = name.contains("sparse") || name.contains("savanna");
    let spacing = if sparse { 6i64 } else { 4i64 };
    let scale = (cell_size as f32).max(1.0).sqrt();
    let gx0 = center_x.div_euclid(spacing);
    let gz0 = center_z.div_euclid(spacing);
    let mut best: Option<(f32, f32)> = None;
    for dz in -1i64..=1 {
        for dx in -1i64..=1 {
            let gx = gx0 + dx;
            let gz = gz0 + dz;
            let hash = far_hash(
                gx.wrapping_mul(0x51A3_7F2B) ^ 0x9E37,
                gz.wrapping_mul(0x2F9D_1C6B) ^ 0xC2B2,
            );
            if hash % 100 >= u64::from(density) {
                continue;
            }
            let tx = gx * spacing + ((hash >> 8) % spacing as u64) as i64;
            let tz = gz * spacing + ((hash >> 13) % spacing as u64) as i64;
            let ox = (center_x - tx) as f32;
            let oz = (center_z - tz) as f32;
            let radius = ((1u64 + ((hash >> 20) % 24)) as f32 * 0.125 + 1.3) * scale;
            let dist2 = ox * ox + oz * oz;
            if dist2 > radius * radius {
                continue;
            }
            let dist = dist2.sqrt();
            let trunk = 7.0 + ((hash >> 26) % 110) as f32 * 0.1;
            let spread = 3.2 + ((hash >> 34) % 20) as f32 * 0.08;
            let (top, bottom) = if conifer {
                let cone = 1.0 - dist / radius.max(0.1);
                let top = trunk * (0.62 + 0.38 * cone);
                let height = spread * (0.55 + 0.45 * cone);
                (top, top - height)
            } else {
                let dome = (1.0 - (dist / radius.max(0.1)).powi(2)).max(0.0).sqrt();
                let top = trunk * 0.74 + dome * spread * 0.7;
                let height = spread * (0.55 + 0.45 * dome);
                (top, top - height)
            };
            let bottom = bottom.max(1.4);
            if best.is_none_or(|(best_top, _)| top > best_top) {
                best = Some((top, bottom));
            }
        }
    }
    best
}

type FarVillageCache = std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<(u64, i64, i64), Vec<(i64, i64)>>>,
>;

static FAR_VILLAGE_CACHE: FarVillageCache = std::sync::OnceLock::new();

fn far_hash(x: i64, z: i64) -> u64 {
    let mut value = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    value ^= value >> 30;
    value = value.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value ^= value >> 27;
    value = value.wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

fn far_surface_rgb(entry: &BlockEntry, biome: &BiomeEntry, x: i64, z: i64) -> [u8; 3] {
    let voxel = BlockEntry::to_voxel(entry, biome, x, z);
    voxel.top_tint
}

pub fn chunk_to_lod_tile(chunk: &ChunkData) -> LodTile {
    let mut columns = Vec::with_capacity(256);
    let min_y = chunk.min_y;
    let max_y = chunk.min_y + chunk.height - 1;
    for z in 0..16 {
        for x in 0..16 {
            let mut top_y = None;
            for y in (min_y..=max_y).rev() {
                let Some(block) = chunk.voxel(x, y, z) else {
                    continue;
                };
                if block.air || block.plant_tile != 0 {
                    continue;
                }
                top_y = Some(y);
                break;
            }
            let Some(top_y) = top_y else {
                columns.push(LodColumn::empty());
                continue;
            };
            let Some(top_block) = chunk.voxel(x, top_y, z) else {
                columns.push(LodColumn::empty());
                continue;
            };
            let top_entry = chunk.block_at(x, top_y, z);
            let top_name = top_entry.map(|entry| entry.name.as_str()).unwrap_or("");
            let mut column = LodColumn {
                height: top_y as f32
                    + if top_block.fluid == VoxelFluid::Water {
                        8.0 / 9.0
                    } else {
                        1.0
                    },
                block: top_block,
                cover_base: 0.0,
                cover_top: f32::NEG_INFINITY,
                cover: VoxelBlock::air(),
                corner_heights: [0.0; 4],
                corner_colors: [[0; 3]; 4],
            };
            if is_lod_cover(top_name) {
                let mut cover_base = top_y;
                for y in (min_y..top_y).rev() {
                    let Some(entry) = chunk.block_at(x, y, z) else {
                        break;
                    };
                    if !is_lod_cover(&entry.name) {
                        break;
                    }
                    cover_base = y;
                }
                column.cover_base = cover_base as f32;
                column.cover_top = top_y as f32 + 1.0;
                column.cover = top_block;
                let mut ground_y = None;
                for y in (min_y..cover_base).rev() {
                    let Some(block) = chunk.voxel(x, y, z) else {
                        continue;
                    };
                    if block.air
                        || block.plant_tile != 0
                        || is_lod_cover(
                            chunk
                                .block_at(x, y, z)
                                .map(|entry| entry.name.as_str())
                                .unwrap_or(""),
                        )
                    {
                        continue;
                    }
                    ground_y = Some(y);
                    break;
                }
                if let Some(y) = ground_y {
                    let ground = chunk.voxel(x, y, z).unwrap_or(column.block);
                    column.height = y as f32
                        + if ground.fluid == VoxelFluid::Water {
                            8.0 / 9.0
                        } else {
                            1.0
                        };
                    column.block = ground;
                }
            }
            let top_color = if column.block.fluid == VoxelFluid::Water {
                column.block.tint
            } else if column.block.face_tiles[2] != 0 {
                column.block.top_tint
            } else {
                column.block.color
            };
            column.corner_heights = [column.height; 4];
            column.corner_colors = [top_color; 4];
            columns.push(column);
        }
    }
    LodTile {
        origin_x: chunk.position.block_x(),
        origin_z: chunk.position.block_z(),
        cell_size: 1.0,
        cells: 16,
        min_y,
        columns,
    }
}

impl BlockEntry {
    fn to_voxel(&self, biome: &BiomeEntry, x: i64, z: i64) -> VoxelBlock {
        let white = [255u8, 255, 255];
        let (tint, top_tint) = match self.tint_kind {
            1 | 2 => {
                let color = biome.grass_at(x as i32, z as i32);
                (color, color)
            }
            12 => {
                let color = biome.grass_at(x as i32, z as i32);
                (color, color)
            }
            3 => (biome.foliage_tint, biome.foliage_tint),
            7 => (biome.dry_foliage_tint, biome.dry_foliage_tint),
            6 => (biome.water_tint, biome.water_tint),
            0 => (white, white),
            _ => (self.fixed_tint, self.fixed_tint),
        };
        let fluid = match self.fluid {
            FluidKind::None => VoxelFluid::None,
            FluidKind::Water => VoxelFluid::Water,
            FluidKind::Lava => VoxelFluid::Lava,
        };
        VoxelBlock {
            color: self.color,
            air: self.air,
            opaque: self.opaque,
            full_cube: self.full_cube,
            fluid,
            face_tiles: self.face_tiles,
            plant_tile: self.plant_tile,
            tint,
            top_tint,
            cactus: self.cactus,
            model_id: self.model_id,
            waterlogged: self.waterlogged,
            emission: self.emission,
            fluid_tile: self.fluid_tile,
            layer: self.layer,
            tint_kind: self.tint_kind,
        }
    }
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

fn describe_block(
    registry: &BlockRegistry,
    state: BlockState,
    textures: Option<&BlockTextures>,
    models: &mut Vec<Arc<BlockModel>>,
) -> BlockEntry {
    let info = registry.block_info_of(state);
    let path = info.name.path();
    let flags = registry.flags(state);
    let air = flags.is_air();
    let properties = registry.properties(state);
    let appearance = textures
        .map(|atlas| atlas.appearance_state(path, &properties))
        .unwrap_or_default();
    let plant = appearance.plant_tile != 0 && !air;
    let waterlogged = !plant
        && !air
        && properties
            .iter()
            .any(|(name, value)| *name == "waterlogged" && *value == "true");
    let fluid = if waterlogged {
        FluidKind::None
    } else if flags.is_water_fluid() {
        FluidKind::Water
    } else if flags.is_lava_fluid() {
        FluidKind::Lava
    } else {
        FluidKind::None
    };
    let cactus = path == "cactus";
    let textured_cube = appearance.cube && !plant && (flags.is_shape_full_block() || cactus);
    let full_cube = !air
        && !plant
        && fluid == FluidKind::None
        && (flags.is_shape_full_block() || textured_cube)
        && !cactus
        && appearance.model.is_none();
    let opaque = full_cube && !is_leaves(path) && !waterlogged && flags.can_occlude() && !plant;
    let model_id = if let Some(model) = appearance.model.as_ref() {
        if let Some(index) = models
            .iter()
            .position(|existing| Arc::ptr_eq(existing, model))
        {
            index as u16
        } else {
            models.push(model.clone());
            (models.len() - 1) as u16
        }
    } else {
        0
    };
    let fluid_tile = if fluid == FluidKind::None {
        0
    } else {
        textures
            .and_then(|atlas| {
                atlas.tile(match fluid {
                    FluidKind::Lava => "lava_still",
                    _ => "water_still",
                })
            })
            .unwrap_or(0)
    };
    let layer = match path {
        "end_portal" => 1,
        "end_gateway" => 2,
        "beacon" => 3,
        "conduit" => 4,
        "campfire" | "soul_campfire" => 5,
        _ => 0,
    };
    let (mut tint_kind, fixed_tint) = tint_info(path, &properties);
    if tint_kind == 1
        && properties
            .iter()
            .any(|(name, value)| *name == "snowy" && *value == "true")
    {
        tint_kind = 0;
    }
    BlockEntry {
        state: state.id(),
        name: info.name.to_string(),
        color: block_color(registry, state, path),
        air,
        opaque,
        full_cube,
        fluid,
        face_tiles: if plant { [0; 6] } else { appearance.face_tiles },
        plant_tile: if plant { appearance.plant_tile } else { 0 },
        cactus,
        model_id,
        waterlogged,
        emission: if air { 0 } else { flags.light_emission() },
        fluid_tile,
        layer,
        tint_kind,
        fixed_tint,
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
        let (tint, top_tint) = self.entry_tints(entry, local_x, y, local_z);
        Some(VoxelBlock {
            color: entry.color,
            air: entry.air,
            opaque: entry.opaque,
            full_cube: entry.full_cube,
            fluid,
            face_tiles: entry.face_tiles,
            plant_tile: entry.plant_tile,
            tint,
            top_tint,
            cactus: entry.cactus,
            model_id: entry.model_id,
            waterlogged: entry.waterlogged,
            emission: entry.emission,
            fluid_tile: entry.fluid_tile,
            layer: entry.layer,
            tint_kind: entry.tint_kind,
        })
    }

    fn biome_tint(&self, local_x: i32, y: i32, local_z: i32, kind: u8) -> Option<[u8; 3]> {
        ChunkData::biome_tint(self, local_x, y, local_z, kind)
    }

    fn model(&self, id: u16) -> Option<&BlockModel> {
        self.models.get(id as usize).map(|model| model.as_ref())
    }

    fn banner(&self, local_x: i32, y: i32, local_z: i32) -> Option<BannerInfo> {
        self.block_entities
            .iter()
            .find(|entry| entry.x == local_x && entry.y == y && entry.z == local_z)
            .and_then(|entry| entry.banner.clone())
    }

    fn entities(&self) -> &[SimpleEntity] {
        &self.entities
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OpenVersionCacheKey {
    version: String,
    jar_path: PathBuf,
    jar_len: u64,
    jar_sha1: [u8; 20],
    textures: usize,
}

struct OpenVersionCacheEntry {
    key: OpenVersionCacheKey,
    data: Arc<Java263Data>,
}

fn hash_file_sha1(path: &Path) -> Option<[u8; 20]> {
    use sha1::{Digest, Sha1};
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha1::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut out = [0u8; 20];
    out.copy_from_slice(&digest);
    Some(out)
}

fn open_version_cache_key(
    version: McVersion,
    jar: &Path,
    textures: Option<&Arc<BlockTextures>>,
) -> Option<OpenVersionCacheKey> {
    let metadata = std::fs::metadata(jar).ok()?;
    Some(OpenVersionCacheKey {
        version: version.id().to_string(),
        jar_path: jar.to_path_buf(),
        jar_len: metadata.len(),
        jar_sha1: hash_file_sha1(jar)?,
        textures: textures
            .map(|textures| Arc::as_ptr(textures) as usize)
            .unwrap_or(0),
    })
}

fn open_version_cache() -> &'static Mutex<Vec<OpenVersionCacheEntry>> {
    static CACHE: OnceLock<Mutex<Vec<OpenVersionCacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

impl Java263Data {
    pub fn open(
        cache_dir: &Path,
        server_jar: Option<&Path>,
        allow_download: bool,
    ) -> Result<Arc<Self>> {
        Self::open_with_textures(cache_dir, server_jar, allow_download, None)
    }

    pub fn open_with_textures(
        cache_dir: &Path,
        server_jar: Option<&Path>,
        allow_download: bool,
        textures: Option<Arc<BlockTextures>>,
    ) -> Result<Arc<Self>> {
        Self::open_version(
            cache_dir,
            McVersion::V26_3,
            server_jar,
            allow_download,
            textures,
        )
    }

    pub fn open_version(
        cache_dir: &Path,
        version: McVersion,
        server_jar: Option<&Path>,
        allow_download: bool,
        textures: Option<Arc<BlockTextures>>,
    ) -> Result<Arc<Self>> {
        let Some(key) =
            server_jar.and_then(|jar| open_version_cache_key(version, jar, textures.as_ref()))
        else {
            return Self::open_version_uncached(
                cache_dir,
                version,
                server_jar,
                allow_download,
                textures,
            );
        };
        let mut cache = match open_version_cache().lock() {
            Ok(cache) => cache,
            Err(_) => {
                return Self::open_version_uncached(
                    cache_dir,
                    version,
                    server_jar,
                    allow_download,
                    textures,
                );
            }
        };
        if let Some(entry) = cache.iter().find(|entry| entry.key == key) {
            return Ok(entry.data.clone());
        }
        let data =
            Self::open_version_uncached(cache_dir, version, server_jar, allow_download, textures)?;
        if cache.len() >= 4 {
            cache.remove(0);
        }
        cache.push(OpenVersionCacheEntry {
            key,
            data: data.clone(),
        });
        Ok(data)
    }

    fn open_version_uncached(
        cache_dir: &Path,
        version: McVersion,
        server_jar: Option<&Path>,
        allow_download: bool,
        textures: Option<Arc<BlockTextures>>,
    ) -> Result<Arc<Self>> {
        let jar = vanilla::locate(version, server_jar, None, cache_dir, allow_download)
            .with_context(|| format!("locating the Minecraft {} server jar", version.id()))?;
        let origin = jar.origin.clone();
        let mut packs = DataPacks::new();
        packs.push(jar.vanilla_pack()?);
        if let Some(pack) = jar.generated_worldgen_pack()? {
            packs.push(pack);
        }
        let registries = Arc::new(WorldgenRegistries::new(
            packs,
            BlockRegistry::for_version(version),
        ));
        let biomes = BiomeRegistry::load(&registries.packs)?;
        let env = BlockEnv::load(&registries)?;
        Ok(Arc::new(Self {
            version,
            registries,
            biomes,
            env,
            jar_origin: origin,
            textures,
            structure_data: std::sync::OnceLock::new(),
        }))
    }

    pub fn version(&self) -> McVersion {
        self.version
    }

    pub fn jar_origin(&self) -> &str {
        &self.jar_origin
    }

    pub fn block_state_string(&self, entry: &BlockEntry) -> String {
        let state = BlockState(entry.state);
        let info = self.registries.blocks.block_info_of(state);
        if info.default_state == state {
            return info.name.to_string();
        }
        let props: Vec<String> = self
            .registries
            .blocks
            .properties(state)
            .into_iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        format!("{}[{}]", info.name, props.join(","))
    }

    fn structure_data(&self) -> Result<(Arc<StructureRegistry>, Arc<TemplateManager>), String> {
        self.structure_data
            .get_or_init(|| {
                let registry = StructureRegistry::load(&self.registries, &self.biomes)
                    .map_err(|err| format!("{err:#}"))?;
                let templates = TemplateManager::new(
                    Arc::new(self.registries.packs.clone()),
                    self.registries.blocks.clone(),
                );
                Ok((Arc::new(registry), Arc::new(templates)))
            })
            .clone()
    }

    pub fn textures(&self) -> Option<Arc<BlockTextures>> {
        self.textures.clone()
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
            settings.legacy_random_source,
        ));
        let source = Arc::new(BiomeSource::parse(
            &self.registries,
            &self.biomes,
            &spec.source,
        )?);
        let possible = source.possible_biomes();
        let generator = TerrainGenerator::new(
            &self.registries,
            self.biomes.clone(),
            settings,
            random_state,
            source,
            self.env.clone(),
        )?;
        let dimension_id = Identifier::vanilla(match dimension {
            Dimension::Overworld => "overworld",
            Dimension::Nether => "the_nether",
            Dimension::End => "the_end",
        });
        let dimension_type = self
            .registries
            .packs
            .require_json("dimension_type", &dimension_id)
            .with_context(|| format!("loading dimension type {dimension_id}"))?;
        let has_skylight = dimension_type
            .get("has_skylight")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(dimension == Dimension::Overworld);
        let feature_registry = Arc::new(FeatureRegistry::load(
            &self.registries,
            &self.biomes,
            &possible,
        )?);
        let mut features = FeatureEnv::new(
            self.registries.clone(),
            &generator,
            self.env.clone(),
            feature_registry,
            spec.min_y,
            spec.height,
            has_skylight,
            dimension_id,
            &dimension_type,
        )?;
        let (registry, templates) = self.structure_data().map_err(anyhow::Error::msg)?;
        features.templates = templates.clone();
        let structures = Some(StructureGenerator::new(registry, templates, &generator));
        Ok(Java263Generator {
            data: self.clone(),
            seed,
            dimension,
            min_y: spec.min_y,
            height: spec.height,
            generator,
            features,
            structures,
            starts: StartCache::new(spec.min_y, spec.height),
        })
    }
}

#[derive(Clone, Debug)]
pub struct StructureLocation {
    pub kind: StructureKind,
    pub id: String,
    pub x: i64,
    pub y: i64,
    pub z: i64,
    pub distance: f64,
}

#[derive(Clone, Debug)]
pub struct StructureEvidence {
    pub chunks_scanned: usize,
    pub matched_blocks: Vec<(String, usize)>,
    pub block_entities: usize,
}

fn structure_signature_matches(kind: StructureKind, path: &str) -> bool {
    let names: &[&str] = match kind {
        StructureKind::Village => &[
            "bell",
            "composter",
            "dirt_path",
            "farmland",
            "hay_block",
            "oak_planks",
            "spruce_planks",
            "acacia_planks",
            "sandstone",
            "terracotta",
        ],
        StructureKind::Stronghold => &[
            "end_portal_frame",
            "iron_bars",
            "stone_bricks",
            "mossy_stone_bricks",
            "cracked_stone_bricks",
            "chiseled_stone_bricks",
            "infested_stone_bricks",
            "stone_brick_stairs",
            "mossy_stone_brick_stairs",
        ],
        StructureKind::DesertPyramid => &[
            "blue_terracotta",
            "orange_terracotta",
            "chiseled_sandstone",
            "cut_sandstone",
            "smooth_sandstone",
            "sandstone_stairs",
        ],
        StructureKind::JungleTemple => &[
            "mossy_cobblestone",
            "cobblestone",
            "chiseled_stone_bricks",
            "dispenser",
        ],
        StructureKind::SwampHut => &["oak_planks", "oak_log", "oak_fence", "cauldron"],
        StructureKind::Igloo => &[
            "white_wool",
            "packed_ice",
            "brewing_stand",
            "cauldron",
            "snow_block",
        ],
        StructureKind::OceanRuin => &[
            "stone_bricks",
            "mossy_stone_bricks",
            "cracked_stone_bricks",
            "chiseled_stone_bricks",
            "sandstone",
            "cut_sandstone",
            "chiseled_sandstone",
            "smooth_sandstone",
            "sandstone_stairs",
            "suspicious_sand",
            "suspicious_gravel",
        ],
        StructureKind::Shipwreck => &[
            "oak_planks",
            "spruce_planks",
            "dark_oak_planks",
            "jungle_planks",
            "oak_log",
            "spruce_log",
            "oak_fence",
            "spruce_fence",
            "chest",
        ],
        StructureKind::Monument => &[
            "prismarine",
            "prismarine_bricks",
            "dark_prismarine",
            "sea_lantern",
            "wet_sponge",
            "gold_block",
        ],
        StructureKind::Mansion => &[
            "dark_oak_planks",
            "birch_planks",
            "dark_oak_log",
            "red_carpet",
            "white_carpet",
            "glass_pane",
            "rail",
        ],
        StructureKind::Outpost => &[
            "dark_oak_log",
            "dark_oak_planks",
            "dark_oak_fence",
            "white_wool",
            "cobblestone",
            "birch_planks",
            "oak_planks",
        ],
        StructureKind::RuinedPortal => &[
            "obsidian",
            "crying_obsidian",
            "netherrack",
            "magma_block",
            "gold_block",
            "chest",
        ],
        StructureKind::RuinedPortalNether => &[
            "obsidian",
            "crying_obsidian",
            "gold_block",
            "chest",
            "nether_bricks",
        ],
        StructureKind::AncientCity => &[
            "sculk",
            "sculk_vein",
            "sculk_catalyst",
            "sculk_shrieker",
            "sculk_sensor",
            "reinforced_deepslate",
            "bone_block",
        ],
        StructureKind::BuriedTreasure => &["chest"],
        StructureKind::Mineshaft => &[
            "oak_planks",
            "oak_fence",
            "rail",
            "cobweb",
            "mob_spawner",
            "spawner",
        ],
        StructureKind::Fortress => &["nether_bricks", "nether_brick_fence", "nether_brick_stairs"],
        StructureKind::Bastion => &[
            "polished_blackstone_bricks",
            "polished_blackstone",
            "chiseled_polished_blackstone",
            "gilded_blackstone",
            "gold_block",
            "blackstone",
        ],
        StructureKind::EndCity => &[
            "purpur_block",
            "purpur_pillar",
            "end_stone_bricks",
            "magenta_stained_glass",
            "end_rod",
        ],
        StructureKind::TrailRuins => &[
            "mud_bricks",
            "mud",
            "mud_brick_stairs",
            "suspicious_gravel",
            "decorated_pot",
            "terracotta",
        ],
        StructureKind::TrialChambers => &[
            "trial_spawner",
            "vault",
            "tuff_bricks",
            "polished_tuff",
            "chiseled_tuff",
            "copper_bulb",
            "waxed_copper_bulb",
            "oxidized_copper_bulb",
            "copper_grate",
            "chiseled_copper",
        ],
        StructureKind::AbandonedCamp => &[
            "campfire",
            "soul_campfire",
            "white_wool",
            "brown_wool",
            "red_wool",
            "barrel",
            "crafting_table",
            "fletching_table",
            "smithing_table",
            "lantern",
            "oak_planks",
            "spruce_planks",
            "dark_oak_planks",
        ],
        StructureKind::WorldSpawn => &[],
        StructureKind::DesertWell
        | StructureKind::Geode
        | StructureKind::EndGateway
        | StructureKind::EndIsland
        | StructureKind::Dungeon
        | StructureKind::Ravine
        | StructureKind::BlueIceIceberg => &[],
    };
    names.contains(&path)
}

#[derive(Clone, Debug)]
pub struct StructureDefinitionDetails {
    pub id: String,
    pub biomes: Vec<String>,
    pub step: String,
    pub terrain_adaptation: String,
    pub height_rule: String,
}

#[derive(Clone, Debug)]
pub struct StructureSetEntryDetails {
    pub id: String,
    pub weight: i32,
}

#[derive(Clone, Debug)]
pub struct StructureSetDetails {
    pub id: String,
    pub placement: &'static str,
    pub spacing: Option<i32>,
    pub separation: Option<i32>,
    pub salt: i32,
    pub frequency: f32,
    pub frequency_reduction: &'static str,
    pub spread: Option<&'static str>,
    pub exclusion: Option<String>,
    pub ring_distance: Option<i32>,
    pub ring_spread: Option<i32>,
    pub ring_count: Option<i32>,
    pub entries: Vec<StructureSetEntryDetails>,
}

#[derive(Clone, Debug)]
pub struct StructureKindDetails {
    pub kind: StructureKind,
    pub dimension: Dimension,
    pub structures: Vec<StructureDefinitionDetails>,
    pub sets: Vec<StructureSetDetails>,
    pub source: String,
}

fn frequency_reduction_name(method: FrequencyReduction) -> &'static str {
    match method {
        FrequencyReduction::Default => "default",
        FrequencyReduction::LegacyType1 => "legacy_type_1",
        FrequencyReduction::LegacyType2 => "legacy_type_2",
        FrequencyReduction::LegacyType3 => "legacy_type_3",
    }
}

fn spread_name(spread: SpreadType) -> &'static str {
    match spread {
        SpreadType::Linear => "linear",
        SpreadType::Triangular => "triangular",
    }
}

fn height_rule_text(structure: &chunker_worldgen::structure::Structure) -> String {
    use chunker_worldgen::structure::registry::StructureKind as RegistryKind;
    match &structure.kind {
        RegistryKind::Jigsaw(config) => {
            let project = config
                .project_start_to_heightmap
                .map(|heightmap| heightmap.key())
                .unwrap_or("none");
            format!(
                "jar jigsaw start_height {:?}; project_start_to_heightmap {}; expansion_hack {}; max_distance horizontal {}, vertical {}; dimension_padding {:?}; liquid {:?}",
                config.start_height,
                project,
                config.use_expansion_hack,
                config.max_distance_horizontal,
                config.max_distance_vertical,
                config.dimension_padding,
                config.liquid_settings
            )
        }
        RegistryKind::NetherFossil { height } => {
            format!("jar nether fossil height provider {height:?}")
        }
        RegistryKind::Mineshaft { mesa } => format!(
            "jar mineshaft generation rule, mineshaft_type {}",
            if *mesa { "mesa" } else { "normal" }
        ),
        _ => format!(
            "jar placement rule for {}; terrain adaptation {:?}",
            structure.id, structure.terrain_adaptation
        ),
    }
}

impl Java263Data {
    pub fn structure_inventory(&self) -> Result<Vec<StructureKindDetails>> {
        let (registry, _) = self.structure_data().map_err(anyhow::Error::msg)?;
        let mut out = Vec::new();
        for kind in StructureKind::ALL {
            if kind.is_world_spawn() || kind.is_non_structure() {
                continue;
            }
            let mut indices = Vec::new();
            for (index, structure) in registry.structures.iter().enumerate() {
                if structure_family_matches(kind, structure.id.path()) {
                    indices.push(index);
                }
            }
            if indices.is_empty() {
                continue;
            }
            let structure_set: HashSet<usize> = indices.iter().copied().collect();
            let structures = indices
                .iter()
                .map(|&index| {
                    let structure = &registry.structures[index];
                    let mut biomes: Vec<String> = structure
                        .biomes
                        .iter()
                        .map(|biome| self.biomes.name(*biome).to_string())
                        .collect();
                    biomes.sort();
                    StructureDefinitionDetails {
                        id: structure.id.to_string(),
                        biomes,
                        step: structure.step.name().to_string(),
                        terrain_adaptation: format!("{:?}", structure.terrain_adaptation),
                        height_rule: height_rule_text(structure),
                    }
                })
                .collect();
            let mut sets = Vec::new();
            for set in &registry.sets {
                if !set
                    .structures
                    .iter()
                    .any(|(structure, _)| structure_set.contains(structure))
                {
                    continue;
                }
                let mut spacing = None;
                let mut separation = None;
                let mut spread = None;
                let mut ring_distance = None;
                let mut ring_spread = None;
                let mut ring_count = None;
                let placement = match &set.placement.kind {
                    PlacementKind::RandomSpread {
                        spacing: s,
                        separation: sep,
                        spread: sp,
                    } => {
                        spacing = Some(*s);
                        separation = Some(*sep);
                        spread = Some(spread_name(*sp));
                        "random_spread"
                    }
                    PlacementKind::ConcentricRings {
                        distance,
                        spread: sp,
                        count,
                        ..
                    } => {
                        ring_distance = Some(*distance);
                        ring_spread = Some(*sp);
                        ring_count = Some(*count);
                        "concentric_rings"
                    }
                };
                let exclusion = set.placement.exclusion_zone.map(|(other, chunks)| {
                    format!("{} (chunk_count {})", registry.sets[other].id, chunks)
                });
                let entries = set
                    .structures
                    .iter()
                    .map(|(index, weight)| StructureSetEntryDetails {
                        id: registry.structures[*index].id.to_string(),
                        weight: *weight,
                    })
                    .collect();
                sets.push(StructureSetDetails {
                    id: set.id.to_string(),
                    placement,
                    spacing,
                    separation,
                    salt: set.placement.salt,
                    frequency: set.placement.frequency,
                    frequency_reduction: frequency_reduction_name(
                        set.placement.frequency_reduction,
                    ),
                    spread,
                    exclusion,
                    ring_distance,
                    ring_spread,
                    ring_count,
                    entries,
                });
            }
            out.push(StructureKindDetails {
                kind,
                dimension: kind.default_dimension(),
                structures,
                sets,
                source: self.jar_origin.clone(),
            });
        }
        Ok(out)
    }
}

fn structure_family_matches(kind: StructureKind, path: &str) -> bool {
    match kind {
        StructureKind::WorldSpawn
        | StructureKind::Dungeon
        | StructureKind::Ravine
        | StructureKind::BlueIceIceberg => false,
        StructureKind::Village => path.starts_with("village"),
        StructureKind::Stronghold => path == "stronghold",
        StructureKind::DesertPyramid => path == "desert_pyramid",
        StructureKind::JungleTemple => path == "jungle_pyramid" || path == "jungle_temple",
        StructureKind::SwampHut => path == "swamp_hut",
        StructureKind::Igloo => path == "igloo",
        StructureKind::OceanRuin => path.starts_with("ocean_ruin"),
        StructureKind::Shipwreck => path.starts_with("shipwreck"),
        StructureKind::Monument => path.contains("monument"),
        StructureKind::Mansion => path.contains("mansion"),
        StructureKind::Outpost => path.contains("outpost"),
        StructureKind::RuinedPortal => {
            path.starts_with("ruined_portal") && !path.contains("nether")
        }
        StructureKind::RuinedPortalNether => path.contains("ruined_portal_nether"),
        StructureKind::AncientCity => path.contains("ancient_city"),
        StructureKind::BuriedTreasure => path.contains("buried_treasure"),
        StructureKind::Mineshaft => path.starts_with("mineshaft"),
        StructureKind::DesertWell => path.contains("desert_well"),
        StructureKind::Geode => path.contains("geode"),
        StructureKind::Fortress => path.contains("fortress"),
        StructureKind::Bastion => path.contains("bastion"),
        StructureKind::EndCity => path.contains("end_city"),
        StructureKind::EndGateway => path.contains("end_gateway"),
        StructureKind::EndIsland => path.contains("end_island"),
        StructureKind::TrailRuins => path.contains("trail_ruins"),
        StructureKind::TrialChambers => path.contains("trial_chambers"),
        StructureKind::AbandonedCamp => path.contains("abandoned_camp"),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SurfaceColumn {
    pub ground: VoxelBlock,
    pub plant: Option<VoxelBlock>,
    pub floor: Option<VoxelBlock>,
    pub height: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldSpawn {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

#[derive(Debug, Clone, Copy)]
struct SpawnParam {
    min: i64,
    max: i64,
}

impl SpawnParam {
    fn distance(self, value: i64) -> i64 {
        let above = value - self.max;
        let below = self.min - value;
        if above > 0 { above } else { below.max(0) }
    }
}

fn quantize_climate(value: f32) -> i64 {
    (value * 10000.0) as i64
}

fn spawn_fitness(
    ctx: &mut SamplerContext,
    points: &[Vec<(SamplerRef, SpawnParam)>],
    block_x: i32,
    block_z: i32,
) -> WorldSpawnResult {
    let quart_x = (block_x >> 2) << 2;
    let quart_z = (block_z >> 2) << 2;
    let mut min_fitness = i64::MAX;
    for point in points {
        let mut fitness = 0i64;
        for (sampler, param) in point {
            let sampled = sampler.sample_value(ctx, quart_x, 0, quart_z);
            let quantized = quantize_climate(sampled);
            let distance = param.distance(quantized);
            fitness = fitness.wrapping_add(distance.wrapping_mul(distance));
        }
        min_fitness = min_fitness.min(fitness);
    }
    let distance_sq = (block_x as i64)
        .wrapping_mul(block_x as i64)
        .wrapping_add((block_z as i64).wrapping_mul(block_z as i64));
    let fitness = min_fitness
        .wrapping_mul(2048i64.wrapping_mul(2048))
        .wrapping_add(distance_sq);
    WorldSpawnResult {
        x: block_x,
        z: block_z,
        fitness,
    }
}

struct WorldSpawnResult {
    x: i32,
    z: i32,
    fitness: i64,
}

fn radial_spawn_search(
    ctx: &mut SamplerContext,
    points: &[Vec<(SamplerRef, SpawnParam)>],
    result: &mut WorldSpawnResult,
    max_radius: f32,
    radius_increment: f32,
) {
    let mut angle = 0.0f32;
    let mut radius = radius_increment;
    while radius <= max_radius {
        let candidate_x = result.x + ((angle as f64).sin() * radius as f64) as i32;
        let candidate_z = result.z + ((angle as f64).cos() * radius as f64) as i32;
        let candidate = spawn_fitness(ctx, points, candidate_x, candidate_z);
        if candidate.fitness < result.fitness {
            *result = candidate;
        }
        angle += radius_increment / radius;
        if angle > std::f32::consts::TAU {
            angle = 0.0;
            radius += radius_increment;
        }
    }
}

#[derive(Clone, Debug)]
pub struct SurfaceTile {
    pub base_block_x: i64,
    pub base_block_z: i64,
    pub size: usize,
    pub columns: Vec<SurfaceColumn>,
    pub entities: Vec<SimpleEntity>,
}

#[derive(Clone, Copy)]
struct SurfaceBlock {
    color: [u8; 3],
    air: bool,
    opaque: bool,
    full_cube: bool,
    fluid: FluidKind,
    face_tiles: [u16; 6],
    plant_tile: u16,
    emission: u8,
    fluid_tile: u16,
    waterlogged: bool,
    layer: u8,
    tint_kind: u8,
    fixed_tint: [u8; 3],
}

impl SurfaceBlock {
    fn from_entry(entry: &BlockEntry) -> Self {
        Self {
            color: entry.color,
            air: entry.air,
            opaque: entry.opaque,
            full_cube: entry.full_cube,
            fluid: entry.fluid,
            face_tiles: entry.face_tiles,
            plant_tile: entry.plant_tile,
            emission: entry.emission,
            fluid_tile: entry.fluid_tile,
            waterlogged: entry.waterlogged,
            layer: entry.layer,
            tint_kind: entry.tint_kind,
            fixed_tint: entry.fixed_tint,
        }
    }

    fn tinted(self, color: [u8; 3]) -> VoxelBlock {
        let white = [255u8, 255, 255];
        let (tint, top_tint) = if self.tint_kind == 0 {
            (white, white)
        } else if matches!(self.tint_kind, 1 | 2 | 3 | 6 | 7 | 12) {
            (color, color)
        } else {
            (self.fixed_tint, self.fixed_tint)
        };
        VoxelBlock {
            color: self.color,
            air: self.air,
            opaque: self.opaque,
            full_cube: self.full_cube,
            fluid: match self.fluid {
                FluidKind::None => VoxelFluid::None,
                FluidKind::Water => VoxelFluid::Water,
                FluidKind::Lava => VoxelFluid::Lava,
            },
            face_tiles: self.face_tiles,
            plant_tile: self.plant_tile,
            tint,
            top_tint,
            cactus: false,
            model_id: 0,
            waterlogged: self.waterlogged,
            emission: self.emission,
            fluid_tile: self.fluid_tile,
            layer: self.layer,
            tint_kind: self.tint_kind,
        }
    }
}

pub struct Java263Generator {
    data: Arc<Java263Data>,
    seed: Seed,
    dimension: Dimension,
    min_y: i32,
    height: i32,
    generator: TerrainGenerator,
    features: FeatureEnv,
    structures: Option<StructureGenerator>,
    starts: StartCache,
}

impl Java263Generator {
    fn biome_entry(&self, id: chunker_worldgen::biome::BiomeId) -> BiomeEntry {
        let data = self.data.biomes.data(id);
        let name = self.data.biomes.name(id).to_string();
        let climate = &data.climate;
        let effects = data.json.get("effects");
        let textures = self.data.textures.as_deref();
        let default_grass = textures
            .map(|textures| textures.grass_color(climate.temperature, climate.downfall))
            .unwrap_or([145, 189, 89]);
        let default_foliage = textures
            .map(|textures| textures.foliage_color(climate.temperature, climate.downfall))
            .unwrap_or([119, 171, 47]);
        let default_dry_foliage = textures
            .map(|textures| textures.dry_foliage_color(climate.temperature, climate.downfall))
            .unwrap_or([92, 105, 66]);
        let grass_override = effects
            .and_then(|effects| effects.get("grass_color"))
            .and_then(parse_hex_color);
        let foliage_override = effects
            .and_then(|effects| effects.get("foliage_color"))
            .and_then(parse_hex_color);
        let dry_foliage_override = effects
            .and_then(|effects| effects.get("dry_foliage_color"))
            .and_then(parse_hex_color);
        let water_override = effects
            .and_then(|effects| effects.get("water_color"))
            .and_then(parse_hex_color);
        let modifier = effects
            .and_then(|effects| effects.get("grass_color_modifier"))
            .and_then(Value::as_str)
            .unwrap_or("none");
        let mut grass_tint = grass_override.unwrap_or(default_grass);
        if modifier == "dark_forest" {
            grass_tint = dark_forest_grass(grass_tint);
        }
        BiomeEntry {
            registry_id: id.0 as i32,
            name,
            grass_tint,
            foliage_tint: foliage_override.unwrap_or(default_foliage),
            dry_foliage_tint: dry_foliage_override.unwrap_or(default_dry_foliage),
            water_tint: water_override.unwrap_or([63, 118, 228]),
            swamp_grass: modifier == "swamp",
        }
    }

    fn biome_at_world(
        &self,
        chunk: &ProtoChunk,
        block_x: i32,
        block_y: i32,
        block_z: i32,
        cache: &mut HashMap<u16, BiomeEntry>,
    ) -> BiomeEntry {
        let id = chunk.noise_biome(block_x >> 2, block_y >> 2, block_z >> 2);
        if let Some(entry) = cache.get(&id.0) {
            return entry.clone();
        }
        let entry = self.biome_entry(id);
        cache.insert(id.0, entry.clone());
        entry
    }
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

    fn build_proto<'a>(
        &self,
        chunk_cx: i32,
        chunk_cz: i32,
        neighbor: impl Fn(i32, i32) -> &'a BiomeResolver,
    ) -> ProtoChunk {
        let mut chunk = ProtoChunk::new(
            self.data.env.clone(),
            chunk_cx,
            chunk_cz,
            self.min_y,
            self.height,
        );
        let mut beard = None;
        if let Some(structures) = &self.structures {
            let own = self
                .starts
                .starts(structures, &self.generator, chunk_cx, chunk_cz);
            let references =
                self.starts
                    .references(structures, &self.generator, chunk_cx, chunk_cz);
            beard = beardifier(structures, &references, chunk_cx, chunk_cz)
                .map(|value| value.into_sampler());
            chunk.structures_nbt = Some(structures_nbt(structures, &own, &references));
        }
        chunk.status = ChunkStatus::StructureReferences;
        chunk.fill_biomes(neighbor(0, 0));
        chunk.status = ChunkStatus::Biomes;
        let neighbors = NeighborBiomes {
            center_x: chunk_cx,
            center_z: chunk_cz,
            chunks: std::array::from_fn(|index| {
                neighbor(index as i32 % 3 - 1, index as i32 / 3 - 1)
            }),
            beardifier: beard,
        };
        self.generator.build_terrain(&mut chunk, &neighbors);
        chunk.status = ChunkStatus::Terrain;
        chunk
    }

    fn decorate_region(&self, region: &mut FeatureRegion, center_x: i32, center_z: i32) {
        if let Some(structures) = &self.structures {
            let references =
                self.starts
                    .references(structures, &self.generator, center_x, center_z);
            let mut chunk_bb = writable_area(region);
            decorate(
                region,
                |region, step, random, seed| {
                    decorate_step(
                        region,
                        structures,
                        &references,
                        step,
                        random,
                        seed,
                        &mut chunk_bb,
                        None,
                    )
                },
                None,
            );
        } else {
            decorate(region, |_, _, _, _| {}, None);
        }
    }

    pub fn generate(&self, chunk_x: i64, chunk_z: i64) -> Result<ChunkData> {
        self.generate_mode(chunk_x, chunk_z, true)
    }

    pub fn generate_terrain_only(&self, chunk_x: i64, chunk_z: i64) -> Result<ChunkData> {
        self.generate_mode(chunk_x, chunk_z, false)
    }

    pub fn lod_tile_from_chunk(&self, chunk: &ChunkData) -> LodTile {
        chunk_to_lod_tile(chunk)
    }

    pub fn far_palette(&self) -> FarPalette {
        let registry = &self.data.registries.blocks;
        let textures = self.data.textures.as_deref();
        let mut entries: HashMap<&'static str, BlockEntry> = HashMap::new();
        for name in [
            "water",
            "grass_block",
            "sand",
            "red_sand",
            "snow_block",
            "snow",
            "ice",
            "stone",
            "gravel",
            "mud",
            "terracotta",
            "podzol",
            "mycelium",
            "lava",
            "oak_leaves",
            "spruce_leaves",
            "birch_leaves",
            "jungle_leaves",
            "acacia_leaves",
            "dark_oak_leaves",
            "cherry_leaves",
            "mangrove_leaves",
            "sandstone",
            "red_sandstone",
            "oak_planks",
            "spruce_planks",
            "dark_oak_planks",
            "cobblestone",
            "bricks",
            "white_terracotta",
            "orange_terracotta",
            "packed_mud",
        ] {
            let id = Identifier::vanilla(name);
            if let Some(state) = registry.default_state(&id) {
                let mut ignored = Vec::new();
                entries.insert(
                    name,
                    describe_block(registry, state, textures, &mut ignored),
                );
            }
        }
        FarPalette { entries }
    }

    pub fn generate_far_lod_tile(
        &self,
        tile_x: i64,
        tile_z: i64,
        cells: usize,
        cell_size: i32,
    ) -> Result<LodTile> {
        let palette = self.far_palette();
        self.generate_far_lod_tile_with_palette(tile_x, tile_z, cells, cell_size, &palette)
    }

    pub fn generate_far_lod_tile_with_palette(
        &self,
        tile_x: i64,
        tile_z: i64,
        cells: usize,
        cell_size: i32,
        palette: &FarPalette,
    ) -> Result<LodTile> {
        let side = cells as i64 * cell_size as i64;
        if !(-2_000_000..=2_000_000).contains(&tile_x)
            || !(-2_000_000..=2_000_000).contains(&tile_z)
        {
            bail!("far LOD tile is outside the supported range");
        }
        let origin_x = tile_x * side;
        let origin_z = tile_z * side;
        let sea_level = self.generator.settings.sea_level;
        let palette = &palette.entries;
        let pad = (16 / cell_size.clamp(1, 32)).clamp(1, 4) as usize;
        let grid = cells + 1 + 2 * pad;
        let col_min_y = self.min_y.max(0);
        let col_height = (self.min_y + self.height - col_min_y).min(192);
        let mut ctx = chunker_worldgen::density::SamplerContext::cached(Default::default());
        let qy = sea_level >> 2;
        let mut heights = vec![f32::NEG_INFINITY; grid * grid];
        let mut water_corner = vec![false; grid * grid];
        let mut biome_ids: Vec<chunker_worldgen::biome::BiomeId> = Vec::with_capacity(grid * grid);
        let mut colors = vec![[0u8; 3]; grid * grid];
        let mut biome_cache: std::collections::HashMap<u16, BiomeEntry> =
            std::collections::HashMap::new();
        for gz in 0..grid {
            for gx in 0..grid {
                let index = gz * grid + gx;
                let x = origin_x as i32 + (gx as i32 - pad as i32) * cell_size;
                let z = origin_z as i32 + (gz as i32 - pad as i32) * cell_size;
                let biome_id = self.generator.biome_source.noise_biome(
                    &self.generator.climate,
                    &mut ctx,
                    x >> 2,
                    qy,
                    z >> 2,
                );
                biome_ids.push(biome_id);
                let biome = biome_cache
                    .entry(biome_id.0)
                    .or_insert_with(|| self.biome_entry(biome_id))
                    .clone();
                let (mut height, _) = self.generator.noise.iterate_column(
                    x,
                    z,
                    col_min_y,
                    col_height,
                    Some(chunker_worldgen::chunk::HeightmapKind::WorldSurface),
                    None,
                );
                if height.is_none() {
                    let (full, _) = self.generator.noise.iterate_column(
                        x,
                        z,
                        self.min_y,
                        self.height,
                        Some(chunker_worldgen::chunk::HeightmapKind::WorldSurface),
                        None,
                    );
                    height = full;
                }
                let Some(height) = height else {
                    continue;
                };
                let water = height <= sea_level + 1;
                water_corner[index] = water;
                if water {
                    heights[index] = sea_level as f32 + 8.0 / 9.0;
                    colors[index] = biome.water_tint;
                    continue;
                }
                heights[index] = height as f32;
            }
        }
        let mut grid_query = vec![usize::MAX; grid * grid];
        let mut grid_queries = Vec::new();
        for gz in 0..grid {
            for gx in 0..grid {
                let index = gz * grid + gx;
                if water_corner[index] || !heights[index].is_finite() {
                    continue;
                }
                let x = origin_x as i32 + (gx as i32 - pad as i32) * cell_size;
                let z = origin_z as i32 + (gz as i32 - pad as i32) * cell_size;
                let y =
                    ((heights[index] as i32) - 1).clamp(self.min_y, self.min_y + self.height - 1);
                let left = if gx > 0 && heights[index - 1].is_finite() {
                    heights[index - 1]
                } else {
                    heights[index]
                };
                let right = if gx + 1 < grid && heights[index + 1].is_finite() {
                    heights[index + 1]
                } else {
                    heights[index]
                };
                let up = if gz > 0 && heights[index - grid].is_finite() {
                    heights[index - grid]
                } else {
                    heights[index]
                };
                let down = if gz + 1 < grid && heights[index + grid].is_finite() {
                    heights[index + grid]
                } else {
                    heights[index]
                };
                grid_query[index] = grid_queries.len();
                grid_queries.push(SurfaceQuery {
                    x,
                    y,
                    z,
                    gradient_x: (right - left).round() as i32,
                    gradient_z: (down - up).round() as i32,
                    water_height: i32::MIN,
                });
            }
        }
        let mut grid_states = Vec::new();
        if !grid_queries.is_empty() {
            let gen_ctx = self
                .generator
                .generation_context_for(self.min_y, self.height);
            let mut rule_ctx = SamplerContext::cached(Default::default());
            let mut biome_ctx = SamplerContext::cached(Default::default());
            let mut getter = |x: i32, y: i32, z: i32| {
                self.generator.biome_source.noise_biome(
                    &self.generator.climate,
                    &mut biome_ctx,
                    x >> 2,
                    y >> 2,
                    z >> 2,
                )
            };
            grid_states = self.generator.material.surface_blocks(
                &mut rule_ctx,
                &mut getter,
                gen_ctx,
                &grid_queries,
            );
        }
        let registry = &self.generator.state.registries.blocks;
        let textures = self.data.textures.as_deref();
        let mut extra_entries: HashMap<String, BlockEntry> = HashMap::new();
        let resolve_entry =
            |name: &str, extra: &mut HashMap<String, BlockEntry>| -> Option<BlockEntry> {
                if let Some(found) = palette.get(name) {
                    return Some(found.clone());
                }
                if let Some(found) = extra.get(name) {
                    return Some(found.clone());
                }
                let state = registry.default_state(&Identifier::vanilla(name))?;
                let mut ignored = Vec::new();
                let found = describe_block(registry, state, textures, &mut ignored);
                extra.insert(name.to_string(), found.clone());
                Some(found)
            };
        for gz in 0..grid {
            for gx in 0..grid {
                let index = gz * grid + gx;
                let biome_id = biome_ids[index];
                let biome = biome_cache
                    .entry(biome_id.0)
                    .or_insert_with(|| self.biome_entry(biome_id))
                    .clone();
                if water_corner[index] {
                    colors[index] = biome.water_tint;
                    continue;
                }
                let x = origin_x as i32 + (gx as i32 - pad as i32) * cell_size;
                let z = origin_z as i32 + (gz as i32 - pad as i32) * cell_size;
                let name = grid_states
                    .get(grid_query[index])
                    .copied()
                    .flatten()
                    .map(|state| registry.name_of(state).path().to_string())
                    .unwrap_or_else(|| {
                        far_surface_name(&biome.name, heights[index] as i32, sea_level, false)
                            .to_string()
                    });
                let entry = resolve_entry(&name, &mut extra_entries)
                    .or_else(|| palette.get("stone").cloned());
                if let Some(entry) = entry {
                    colors[index] = far_surface_rgb(&entry, &biome, x as i64, z as i64);
                }
            }
        }
        let mut smooth = vec![[0u8; 3]; grid * grid];
        for gz in 0..grid {
            for gx in 0..grid {
                let index = gz * grid + gx;
                let water = water_corner[index];
                let mut sum = [0u32; 3];
                let mut count = 0u32;
                for dz in -(pad as i32)..=(pad as i32) {
                    for dx in -(pad as i32)..=(pad as i32) {
                        let nx = (gx as i32 + dx).clamp(0, grid as i32 - 1) as usize;
                        let nz = (gz as i32 + dz).clamp(0, grid as i32 - 1) as usize;
                        let nindex = nz * grid + nx;
                        if water_corner[nindex] != water {
                            continue;
                        }
                        let weight = if dx == 0 && dz == 0 {
                            6
                        } else if dx.abs() <= 1 && dz.abs() <= 1 {
                            2
                        } else {
                            1
                        };
                        for channel in 0..3 {
                            sum[channel] += colors[nindex][channel] as u32 * weight;
                        }
                        count += weight;
                    }
                }
                let divisor = count.max(1);
                smooth[index] = [
                    (sum[0] / divisor) as u8,
                    (sum[1] / divisor) as u8,
                    (sum[2] / divisor) as u8,
                ];
            }
        }
        let cell_count = cells * cells;
        let mut cell_water = vec![false; cell_count];
        let mut cell_heights = vec![[f32::NEG_INFINITY; 4]; cell_count];
        let mut cell_biome_ids = Vec::with_capacity(cell_count);
        for iz in 0..cells {
            for ix in 0..cells {
                let cell_index = iz * cells + ix;
                let g00 = (iz + pad) * grid + ix + pad;
                let g10 = g00 + 1;
                let g01 = g00 + grid;
                let g11 = g01 + 1;
                let corners = [g00, g10, g11, g01];
                let cell_h = [heights[g00], heights[g10], heights[g11], heights[g01]];
                cell_heights[cell_index] = cell_h;
                let water = corners.iter().all(|index| water_corner[*index]);
                cell_water[cell_index] = water;
                let biome_id = biome_ids[g00];
                cell_biome_ids.push(biome_id);
            }
        }
        let mut columns = Vec::with_capacity(cell_count);
        for iz in 0..cells {
            for ix in 0..cells {
                let cell_index = iz * cells + ix;
                let x = origin_x as i32 + ix as i32 * cell_size;
                let z = origin_z as i32 + iz as i32 * cell_size;
                let g00 = (iz + pad) * grid + ix + pad;
                let g10 = g00 + 1;
                let g01 = g00 + grid;
                let g11 = g01 + 1;
                let cell_colors = [smooth[g00], smooth[g10], smooth[g11], smooth[g01]];
                let water = cell_water[cell_index];
                let cell_h = cell_heights[cell_index];
                let biome_id = cell_biome_ids[cell_index];
                let biome = biome_cache
                    .entry(biome_id.0)
                    .or_insert_with(|| self.biome_entry(biome_id))
                    .clone();
                let mid_height = cell_h
                    .iter()
                    .filter(|value| value.is_finite())
                    .copied()
                    .sum::<f32>()
                    / 4.0;
                let entry = if water {
                    palette.get("water").cloned()
                } else {
                    let name = grid_states
                        .get(grid_query[g00])
                        .copied()
                        .flatten()
                        .map(|state| registry.name_of(state).path().to_string())
                        .unwrap_or_else(|| {
                            far_surface_name(&biome.name, mid_height as i32, sea_level, false)
                                .to_string()
                        });
                    resolve_entry(&name, &mut extra_entries)
                        .or_else(|| palette.get("stone").cloned())
                };
                let Some(entry) = entry else {
                    columns.push(LodColumn::empty());
                    continue;
                };
                let mut block = BlockEntry::to_voxel(&entry, &biome, x as i64, z as i64);
                if water {
                    block.fluid = VoxelFluid::Water;
                    block.tint = biome.water_tint;
                }
                let mut cover = VoxelBlock::air();
                let mut cover_base = 0.0f32;
                let mut cover_top = f32::NEG_INFINITY;
                if !water
                    && mid_height.is_finite()
                    && let Some((leaf_name, density)) = far_forest_leaves(&biome.name)
                {
                    let center_x = origin_x + ix as i64 * cell_size as i64 + cell_size as i64 / 2;
                    let center_z = origin_z + iz as i64 * cell_size as i64 + cell_size as i64 / 2;
                    if let Some((top_off, base_off)) =
                        far_crown(&biome.name, density, center_x, center_z, cell_size)
                        && let Some(leaf_entry) = palette.get(leaf_name)
                    {
                        let mut leaf = BlockEntry::to_voxel(leaf_entry, &biome, x as i64, z as i64);
                        leaf.air = false;
                        cover_base = mid_height + base_off;
                        cover_top = mid_height + top_off;
                        cover = leaf;
                    }
                }
                columns.push(LodColumn {
                    height: if water {
                        sea_level as f32 + 8.0 / 9.0
                    } else {
                        mid_height
                    },
                    block,
                    cover_base,
                    cover_top,
                    cover,
                    corner_heights: if water {
                        [sea_level as f32 + 8.0 / 9.0; 4]
                    } else {
                        cell_h
                    },
                    corner_colors: if water {
                        [biome.water_tint; 4]
                    } else {
                        cell_colors
                    },
                });
            }
        }
        let tile_center_x = origin_x as f64 + side as f64 * 0.5;
        let tile_center_z = origin_z as f64 + side as f64 * 0.5;
        let site_list: Vec<(i64, i64)> = if self.dimension == Dimension::Overworld {
            let region = 4i64;
            let region_x = tile_x.div_euclid(region);
            let region_z = tile_z.div_euclid(region);
            let key = (self.seed.bits(), region_x, region_z);
            let cached = FAR_VILLAGE_CACHE
                .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
                .lock()
                .ok()
                .and_then(|cache| cache.get(&key).cloned());
            if let Some(list) = cached {
                list
            } else {
                let region_origin_x = region_x * region * side;
                let region_origin_z = region_z * region * side;
                let list: Vec<(i64, i64)> = self
                    .find_structures(
                        StructureKind::Village,
                        region_origin_x as f64 + side as f64 * region as f64 * 0.5,
                        region_origin_z as f64 + side as f64 * region as f64 * 0.5,
                        side as f64 * region as f64 * 0.5 + 72.0,
                        0.0,
                        24,
                    )
                    .map(|found| found.into_iter().map(|site| (site.x, site.z)).collect())
                    .unwrap_or_default();
                if let Ok(mut cache) = FAR_VILLAGE_CACHE
                    .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
                    .lock()
                {
                    cache.insert(key, list.clone());
                }
                list
            }
        } else {
            Vec::new()
        };
        let local_sites: Vec<(i64, i64)> = site_list
            .into_iter()
            .filter(|(sx, sz)| {
                let dx = *sx as f64 - tile_center_x;
                let dz = *sz as f64 - tile_center_z;
                (dx * dx + dz * dz).sqrt() <= side as f64 * 0.5 + 72.0
            })
            .collect();
        if !local_sites.is_empty() {
            let roofs = [
                "sandstone",
                "red_sandstone",
                "oak_planks",
                "spruce_planks",
                "cobblestone",
                "bricks",
                "terracotta",
                "packed_mud",
            ];
            for (site_x, site_z) in local_sites {
                let site_hash = far_hash(site_x, site_z);
                let houses = 5 + (site_hash % 3) as i32;
                for house in 0..houses {
                    let h = far_hash(site_x + house as i64 * 31, site_z - house as i64 * 17);
                    let ox = ((h & 0x1f) as i32) * 4 - 48;
                    let oz = (((h >> 5) & 0x1f) as i32) * 4 - 48;
                    let width = 1 + ((h >> 10) % 2) as i32;
                    let depth = 1 + ((h >> 11) % 2) as i32;
                    let bx = site_x as i32 + ox;
                    let bz = site_z as i32 + oz;
                    let roof = roofs[((h >> 12) % roofs.len() as u64) as usize];
                    let Some(roof_entry) = palette.get(roof) else {
                        continue;
                    };
                    let ix0 = (bx - origin_x as i32).div_euclid(cell_size);
                    let iz0 = (bz - origin_z as i32).div_euclid(cell_size);
                    let ix1 = (bx + width * cell_size - 1 - origin_x as i32).div_euclid(cell_size);
                    let iz1 = (bz + depth * cell_size - 1 - origin_z as i32).div_euclid(cell_size);
                    if ix1 < 0 || iz1 < 0 || ix0 >= cells as i32 || iz0 >= cells as i32 {
                        continue;
                    }
                    let wall_height = 5.0 + ((h >> 16) % 4) as f32;
                    let hx0 = ix0.max(0) as usize;
                    let hz0 = iz0.max(0) as usize;
                    let hx1 = (ix1.min(cells as i32 - 1)) as usize;
                    let hz1 = (iz1.min(cells as i32 - 1)) as usize;
                    for hz in hz0..=hz1 {
                        for hx in hx0..=hx1 {
                            let column = &mut columns[hz * cells + hx];
                            if column.block.fluid == VoxelFluid::Water || !column.height.is_finite()
                            {
                                continue;
                            }
                            let site_biome_id = biome_ids[(hz + pad) * grid + hx + pad];
                            let biome = biome_cache
                                .entry(site_biome_id.0)
                                .or_insert_with(|| self.biome_entry(site_biome_id))
                                .clone();
                            let mut block =
                                BlockEntry::to_voxel(roof_entry, &biome, bx as i64, bz as i64);
                            block.air = false;
                            column.cover_base = column.height;
                            column.cover_top = column.height + wall_height;
                            column.cover = block;
                        }
                    }
                }
            }
        }
        Ok(LodTile {
            origin_x,
            origin_z,
            cell_size: cell_size as f32,
            cells,
            min_y: self.min_y,
            columns,
        })
    }

    pub fn find_structures(
        &self,
        kind: StructureKind,
        center_x: f64,
        center_z: f64,
        radius: f64,
        min_distance: f64,
        limit: usize,
    ) -> Result<Vec<StructureLocation>> {
        if let Some(note) = kind.non_structure_note() {
            bail!(note);
        }
        if !center_x.is_finite()
            || !center_z.is_finite()
            || !radius.is_finite()
            || !min_distance.is_finite()
        {
            bail!("structure search inputs must be finite numbers");
        }
        if limit == 0 || radius < 0.0 {
            return Ok(Vec::new());
        }
        let center_cx_f = (center_x / 16.0).floor();
        let center_cz_f = (center_z / 16.0).floor();
        let radius_chunks_f = (radius / 16.0).ceil().max(0.0);
        if !(-100_000_000.0..=100_000_000.0).contains(&center_cx_f)
            || !(-100_000_000.0..=100_000_000.0).contains(&center_cz_f)
            || radius_chunks_f > 2_000_000.0
        {
            bail!("structure search area is outside the supported range");
        }
        let center_cx = center_cx_f as i32;
        let center_cz = center_cz_f as i32;
        let radius_chunks = radius_chunks_f as i32;
        if kind.is_world_spawn() {
            let spawn = self.world_spawn()?;
            let x = i64::from(spawn.x);
            let z = i64::from(spawn.z);
            let distance = {
                let dx = x as f64 - center_x;
                let dz = z as f64 - center_z;
                (dx * dx + dz * dz).sqrt()
            };
            if distance > radius || distance < min_distance || limit == 0 {
                return Ok(Vec::new());
            }
            return Ok(vec![StructureLocation {
                kind,
                id: "world_spawn".to_string(),
                x,
                y: i64::from(spawn.y),
                z,
                distance,
            }]);
        }
        let Some(structures) = &self.structures else {
            return Ok(Vec::new());
        };
        let registry = &structures.registry;
        let possible = self.generator.biome_source.possible_biomes();
        let matching: HashSet<usize> = registry
            .structures
            .iter()
            .enumerate()
            .filter(|(_, structure)| structure_family_matches(kind, structure.id.path()))
            .filter(|(_, structure)| structure.biomes.iter().any(|b| possible.contains(b)))
            .map(|(index, _)| index)
            .collect();
        if matching.is_empty() {
            bail!(
                "the loaded jar has no {} structure for this dimension",
                kind.label()
            );
        }
        let mut candidates: HashSet<(i32, i32)> = HashSet::new();
        let mut grid_cells = 0usize;
        for (set_index, set) in registry.sets.iter().enumerate() {
            if !set
                .structures
                .iter()
                .any(|(structure, _)| matching.contains(structure))
            {
                continue;
            }
            match &set.placement.kind {
                PlacementKind::RandomSpread { spacing, .. } => {
                    let spacing = (*spacing).max(1);
                    let min_gx = (center_cx - radius_chunks).div_euclid(spacing);
                    let max_gx = (center_cx + radius_chunks).div_euclid(spacing);
                    let min_gz = (center_cz - radius_chunks).div_euclid(spacing);
                    let max_gz = (center_cz + radius_chunks).div_euclid(spacing);
                    let cells = i64::from(max_gx - min_gx + 1)
                        .checked_mul(i64::from(max_gz - min_gz + 1))
                        .unwrap_or(i64::MAX);
                    let cells = usize::try_from(cells).unwrap_or(usize::MAX);
                    grid_cells = grid_cells.saturating_add(cells);
                    if grid_cells > 2_500_000 {
                        bail!("search area is too large; reduce the radius");
                    }
                    for gz in min_gz..=max_gz {
                        for gx in min_gx..=max_gx {
                            let Some((cx, cz)) = set.placement.potential_chunk(
                                structures.seed,
                                gx * spacing,
                                gz * spacing,
                            ) else {
                                continue;
                            };
                            if structures.is_structure_chunk(&self.generator, set_index, cx, cz) {
                                candidates.insert((cx, cz));
                            }
                        }
                    }
                }
                PlacementKind::ConcentricRings { .. } => {
                    if let Some(list) = structures.ring_positions(&self.generator).get(&set_index) {
                        for &(cx, cz) in list {
                            if (cx - center_cx).abs() <= radius_chunks + 32
                                && (cz - center_cz).abs() <= radius_chunks + 32
                            {
                                candidates.insert((cx, cz));
                            }
                        }
                    }
                }
            }
        }
        let mut sites: Vec<StructureLocation> = Vec::new();
        let mut seen: HashSet<(i64, i64, String)> = HashSet::new();
        for (cx, cz) in candidates {
            let starts = self.starts.starts(structures, &self.generator, cx, cz);
            for start in starts.iter() {
                if !matching.contains(&start.structure) {
                    continue;
                }
                let center = start.bbox.center();
                let x = center.x as i64;
                let z = center.z as i64;
                let id = structures.structure_id(start).to_string();
                if !seen.insert((x, z, id.clone())) {
                    continue;
                }
                let distance = {
                    let dx = x as f64 - center_x;
                    let dz = z as f64 - center_z;
                    (dx * dx + dz * dz).sqrt()
                };
                if distance > radius || distance < min_distance {
                    continue;
                }
                sites.push(StructureLocation {
                    kind,
                    id,
                    x,
                    y: center.y as i64,
                    z,
                    distance,
                });
            }
        }
        sites.sort_by(|a, b| {
            a.distance
                .partial_cmp(&b.distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        sites.truncate(limit);
        Ok(sites)
    }

    pub fn find_structure_attempts(
        &self,
        kind: StructureKind,
        center_x: f64,
        center_z: f64,
        radius: f64,
        limit: usize,
    ) -> Result<Vec<StructureLocation>> {
        if let Some(note) = kind.non_structure_note() {
            bail!(note);
        }
        if !center_x.is_finite() || !center_z.is_finite() || !radius.is_finite() {
            bail!("structure search inputs must be finite numbers");
        }
        if limit == 0 || radius < 0.0 {
            return Ok(Vec::new());
        }
        if kind.is_world_spawn() {
            return self.find_structures(kind, center_x, center_z, radius, 0.0, limit);
        }
        let center_cx_f = (center_x / 16.0).floor();
        let center_cz_f = (center_z / 16.0).floor();
        let radius_chunks_f = (radius / 16.0).ceil().max(0.0);
        if !(-100_000_000.0..=100_000_000.0).contains(&center_cx_f)
            || !(-100_000_000.0..=100_000_000.0).contains(&center_cz_f)
            || radius_chunks_f > 2_000_000.0
        {
            bail!("structure search area is outside the supported range");
        }
        let center_cx = center_cx_f as i32;
        let center_cz = center_cz_f as i32;
        let radius_chunks = radius_chunks_f as i32;
        let Some(structures) = &self.structures else {
            return Ok(Vec::new());
        };
        let registry = &structures.registry;
        let possible = self.generator.biome_source.possible_biomes();
        let matching: HashSet<usize> = registry
            .structures
            .iter()
            .enumerate()
            .filter(|(_, structure)| structure_family_matches(kind, structure.id.path()))
            .filter(|(_, structure)| structure.biomes.iter().any(|b| possible.contains(b)))
            .map(|(index, _)| index)
            .collect();
        if matching.is_empty() {
            bail!(
                "the loaded jar has no {} structure for this dimension",
                kind.label()
            );
        }
        let mut candidates: HashSet<(i32, i32)> = HashSet::new();
        let mut grid_cells = 0usize;
        for (set_index, set) in registry.sets.iter().enumerate() {
            if !set
                .structures
                .iter()
                .any(|(structure, _)| matching.contains(structure))
            {
                continue;
            }
            match &set.placement.kind {
                PlacementKind::RandomSpread { spacing, .. } => {
                    let spacing = (*spacing).max(1);
                    let min_gx = (center_cx - radius_chunks).div_euclid(spacing);
                    let max_gx = (center_cx + radius_chunks).div_euclid(spacing);
                    let min_gz = (center_cz - radius_chunks).div_euclid(spacing);
                    let max_gz = (center_cz + radius_chunks).div_euclid(spacing);
                    let cells = i64::from(max_gx - min_gx + 1)
                        .checked_mul(i64::from(max_gz - min_gz + 1))
                        .unwrap_or(i64::MAX);
                    let cells = usize::try_from(cells).unwrap_or(usize::MAX);
                    grid_cells = grid_cells.saturating_add(cells);
                    if grid_cells > 2_500_000 {
                        bail!("search area is too large; reduce the radius");
                    }
                    for gz in min_gz..=max_gz {
                        for gx in min_gx..=max_gx {
                            if let Some((cx, cz)) = set.placement.potential_chunk(
                                structures.seed,
                                gx * spacing,
                                gz * spacing,
                            ) {
                                candidates.insert((cx, cz));
                            }
                        }
                    }
                }
                PlacementKind::ConcentricRings { .. } => {
                    if let Some(list) = structures.ring_positions(&self.generator).get(&set_index) {
                        for &(cx, cz) in list {
                            if (cx - center_cx).abs() <= radius_chunks + 32
                                && (cz - center_cz).abs() <= radius_chunks + 32
                            {
                                candidates.insert((cx, cz));
                            }
                        }
                    }
                }
            }
        }
        let id = format!("minecraft:{}", kind.id());
        let mut attempts: Vec<StructureLocation> = Vec::new();
        for (cx, cz) in candidates {
            let x = i64::from(cx) * 16 + 8;
            let z = i64::from(cz) * 16 + 8;
            let distance = {
                let dx = x as f64 - center_x;
                let dz = z as f64 - center_z;
                (dx * dx + dz * dz).sqrt()
            };
            if distance > radius {
                continue;
            }
            attempts.push(StructureLocation {
                kind,
                id: id.clone(),
                x,
                y: 0,
                z,
                distance,
            });
        }
        attempts.sort_by(|a, b| {
            a.distance
                .partial_cmp(&b.distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        attempts.truncate(limit);
        Ok(attempts)
    }

    pub fn verify_structure_location(
        &self,
        kind: StructureKind,
        site: &StructureLocation,
    ) -> Result<StructureEvidence> {
        if let Some(note) = kind.non_structure_note() {
            bail!(note);
        }
        let center_cx = site.x.div_euclid(16);
        let center_cz = site.z.div_euclid(16);
        let mut chunks = Vec::new();
        let mut matched = BTreeMap::new();
        let mut block_entities = 0usize;
        let max_radius: i32 = if kind == StructureKind::WorldSpawn {
            0
        } else {
            2
        };
        for radius in 0..=max_radius {
            for dz in -radius..=radius {
                for dx in -radius..=radius {
                    if radius > 0 && dx.abs() < radius && dz.abs() < radius {
                        continue;
                    }
                    let chunk =
                        self.generate(center_cx + i64::from(dx), center_cz + i64::from(dz))?;
                    block_entities += chunk.block_entities.len();
                    for (index, entry) in chunk.block_palette.iter().enumerate() {
                        let path = entry.name.strip_prefix("minecraft:").unwrap_or(&entry.name);
                        if !structure_signature_matches(kind, path) {
                            continue;
                        }
                        let count = chunk
                            .blocks
                            .iter()
                            .filter(|&&b| b as usize == index)
                            .count();
                        if count > 0 {
                            *matched.entry(entry.name.clone()).or_insert(0) += count;
                        }
                    }
                    chunks.push(chunk);
                }
            }
            if !matched.is_empty() || kind == StructureKind::WorldSpawn {
                break;
            }
        }
        if kind == StructureKind::WorldSpawn {
            let local_x = ((site.x.rem_euclid(16)) as i32).clamp(0, 15);
            let local_z = ((site.z.rem_euclid(16)) as i32).clamp(0, 15);
            if let Some(chunk) = chunks.iter().find(|chunk| {
                chunk.position.block_x() == center_cx * 16
                    && chunk.position.block_z() == center_cz * 16
            }) {
                for offset in [-1, 0, 1] {
                    if let Some(block) = chunk.block_at(local_x, site.y as i32 + offset, local_z)
                        && !block.air
                    {
                        matched.insert(block.name.clone(), 1);
                        break;
                    }
                }
            }
        }
        Ok(StructureEvidence {
            chunks_scanned: chunks.len(),
            matched_blocks: matched.into_iter().collect(),
            block_entities,
        })
    }

    pub fn generate_tile(&self, tile_x: i64, tile_z: i64) -> Result<Vec<ChunkData>> {
        if !(-50_000_000..=50_000_000).contains(&tile_x)
            || !(-50_000_000..=50_000_000).contains(&tile_z)
        {
            bail!("chunk coordinate is outside the supported range");
        }
        let base_x = tile_x * 2;
        let base_z = tile_z * 2;
        let cx0 = base_x as i32;
        let cz0 = base_z as i32;
        let mut resolvers = Vec::with_capacity(64);
        for dz in -3i32..=4 {
            for dx in -3i32..=4 {
                resolvers.push(self.generator.resolve_biomes(
                    cx0 + dx,
                    cz0 + dz,
                    self.min_y,
                    self.height,
                ));
            }
        }
        let mut slots: Vec<Option<ProtoChunk>> = (0..36).map(|_| None).collect();
        for dz in -2i32..=3 {
            for dx in -2i32..=3 {
                let chunk_cx = cx0 + dx;
                let chunk_cz = cz0 + dz;
                let proto = self.build_proto(chunk_cx, chunk_cz, |ndx, ndz| {
                    &resolvers[((dz + ndz + 3) * 8 + (dx + ndx + 3)) as usize]
                });
                slots[((dz + 2) * 6 + (dx + 2)) as usize] = Some(proto);
            }
        }
        for dcz in -1i32..=2 {
            for dcx in -1i32..=2 {
                let mut indices = [0usize; 9];
                let mut cursor = 0usize;
                for nz in -1i32..=1 {
                    for nx in -1i32..=1 {
                        let sx = (dcx + nx + 2) as usize;
                        let sz = (dcz + nz + 2) as usize;
                        indices[cursor] = sz * 6 + sx;
                        cursor += 1;
                    }
                }
                let mut taken: Vec<ProtoChunk> = indices
                    .iter()
                    .map(|&index| slots[index].take().expect("terrain slot missing"))
                    .collect();
                {
                    let refs: Vec<&mut ProtoChunk> = taken.iter_mut().collect();
                    let mut region =
                        FeatureRegion::new(&self.features, cx0 + dcx, cz0 + dcz, refs, [true; 9]);
                    self.decorate_region(&mut region, cx0 + dcx, cz0 + dcz);
                }
                for (&index, proto) in indices.iter().zip(taken) {
                    slots[index] = Some(proto);
                }
            }
        }
        let mut outputs: Vec<ProtoChunk> = Vec::with_capacity(4);
        for oz in 0..2 {
            for ox in 0..2 {
                let index = ((oz + 2) * 6 + (ox + 2)) as usize;
                outputs.push(slots[index].take().expect("center chunk missing"));
            }
        }
        drop(slots);
        let mut result = Vec::with_capacity(4);
        for (position, proto) in outputs.iter_mut().enumerate() {
            let ox = (position % 2) as i64;
            let oz = (position / 2) as i64;
            result.push(self.extract_chunk(proto, base_x + ox, base_z + oz)?);
        }
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    fn blended_surface_tint(
        &self,
        slots: &[Option<ProtoChunk>],
        terrain_side: i32,
        cx0: i32,
        cz0: i32,
        tile_chunks: i32,
        world_x: i32,
        world_y: i32,
        world_z: i32,
        kind: u8,
        fixed_tint: [u8; 3],
        biome_cache: &mut HashMap<u16, BiomeEntry>,
    ) -> [u8; 3] {
        let white = [255u8, 255, 255];
        if kind == 0 {
            return white;
        }
        if !matches!(kind, 1 | 2 | 3 | 6 | 7 | 12) {
            return fixed_tint;
        }
        let sample_y = if kind == 12 { world_y - 1 } else { world_y };
        let color_kind = if kind == 12 { 1 } else { kind };
        let mut sum = [0u32; 3];
        let mut total = 0u32;
        for dz in -2..=2i32 {
            for dx in -2..=2i32 {
                let bx = world_x + dx;
                let bz = world_z + dz;
                let chunk_dx = bx.div_euclid(16) - cx0;
                let chunk_dz = bz.div_euclid(16) - cz0;
                if chunk_dx < -2
                    || chunk_dx > tile_chunks + 1
                    || chunk_dz < -2
                    || chunk_dz > tile_chunks + 1
                {
                    continue;
                }
                let index = ((chunk_dz + 2) * terrain_side + (chunk_dx + 2)) as usize;
                let Some(chunk) = slots.get(index).and_then(|slot| slot.as_ref()) else {
                    continue;
                };
                let biome = self.biome_at_world(chunk, bx, sample_y, bz, biome_cache);
                let color = block_tint_color(color_kind, fixed_tint, &biome, bx, bz);
                sum[0] += color[0] as u32;
                sum[1] += color[1] as u32;
                sum[2] += color[2] as u32;
                total += 1;
            }
        }
        match (
            sum[0].checked_div(total),
            sum[1].checked_div(total),
            sum[2].checked_div(total),
        ) {
            (Some(r), Some(g), Some(b)) => [r as u8, g as u8, b as u8],
            _ => white,
        }
    }

    pub fn generate_surface_tile(
        &self,
        base_chunk_x: i64,
        base_chunk_z: i64,
        tile_chunks: i32,
        dimension: Dimension,
    ) -> Result<SurfaceTile> {
        if !(1..=8).contains(&tile_chunks) {
            bail!("surface tile size must be between 1 and 8 chunks");
        }
        let last_x = base_chunk_x + tile_chunks as i64 - 1;
        let last_z = base_chunk_z + tile_chunks as i64 - 1;
        if !(-50_000_000..=50_000_000).contains(&base_chunk_x)
            || !(-50_000_000..=50_000_000).contains(&base_chunk_z)
            || !(-50_000_000..=50_000_000).contains(&last_x)
            || !(-50_000_000..=50_000_000).contains(&last_z)
        {
            bail!("chunk coordinate is outside the supported range");
        }
        let t = tile_chunks;
        let cx0 = base_chunk_x as i32;
        let cz0 = base_chunk_z as i32;
        let resolver_side = t + 6;
        let terrain_side = t + 4;
        let mut resolvers = Vec::with_capacity((resolver_side * resolver_side) as usize);
        for dz in -3i32..=t + 2 {
            for dx in -3i32..=t + 2 {
                resolvers.push(self.generator.resolve_biomes(
                    cx0 + dx,
                    cz0 + dz,
                    self.min_y,
                    self.height,
                ));
            }
        }
        let mut slots: Vec<Option<ProtoChunk>> = (0..(terrain_side * terrain_side) as usize)
            .map(|_| None)
            .collect();
        for dz in -2i32..=t + 1 {
            for dx in -2i32..=t + 1 {
                let chunk_cx = cx0 + dx;
                let chunk_cz = cz0 + dz;
                let proto = self.build_proto(chunk_cx, chunk_cz, |ndx, ndz| {
                    &resolvers[((dz + ndz + 3) * resolver_side + (dx + ndx + 3)) as usize]
                });
                slots[((dz + 2) * terrain_side + (dx + 2)) as usize] = Some(proto);
            }
        }
        for dcz in -1i32..=t {
            for dcx in -1i32..=t {
                let mut indices = [0usize; 9];
                let mut cursor = 0usize;
                for nz in -1i32..=1 {
                    for nx in -1i32..=1 {
                        let sx = (dcx + nx + 2) as usize;
                        let sz = (dcz + nz + 2) as usize;
                        indices[cursor] = sz * terrain_side as usize + sx;
                        cursor += 1;
                    }
                }
                let mut taken: Vec<ProtoChunk> = indices
                    .iter()
                    .map(|&index| slots[index].take().expect("terrain slot missing"))
                    .collect();
                {
                    let refs: Vec<&mut ProtoChunk> = taken.iter_mut().collect();
                    let mut region =
                        FeatureRegion::new(&self.features, cx0 + dcx, cz0 + dcz, refs, [true; 9]);
                    self.decorate_region(&mut region, cx0 + dcx, cz0 + dcz);
                }
                for (&index, proto) in indices.iter().zip(taken) {
                    slots[index] = Some(proto);
                }
            }
        }
        let registry = &self.data.registries.blocks;
        let textures = self.data.textures.as_deref();
        let mut cache: HashMap<u16, SurfaceBlock> = HashMap::new();
        let mut biome_cache: HashMap<u16, BiomeEntry> = HashMap::new();
        let mut ignored_models: Vec<Arc<BlockModel>> = vec![Arc::new(BlockModel::default())];
        let side = (t * 16) as usize;
        let fallback = SurfaceColumn {
            ground: VoxelBlock::untextured([10, 14, 22], false, false, VoxelFluid::None),
            plant: None,
            floor: None,
            height: self.min_y,
        };
        let mut columns = vec![fallback; side * side];
        let mut entities = Vec::new();
        let top_y = self.min_y + self.height - 1;
        for oz in 0..t {
            for ox in 0..t {
                let slot_index = ((oz + 2) * terrain_side + (ox + 2)) as usize;
                let chunk = slots[slot_index].as_ref().expect("center chunk missing");
                for tag in &chunk.entities {
                    let id = tag.get_str("id").unwrap_or("");
                    let kind = id.strip_prefix("minecraft:").unwrap_or(id);
                    if kind.is_empty() {
                        continue;
                    }
                    let Some(pos) = tag.get_list("Pos") else {
                        continue;
                    };
                    let px = pos.get(0).and_then(Tag::as_f64).unwrap_or(f64::NAN);
                    let py = pos.get(1).and_then(Tag::as_f64).unwrap_or(f64::NAN);
                    let pz = pos.get(2).and_then(Tag::as_f64).unwrap_or(f64::NAN);
                    if !px.is_finite() || !py.is_finite() || !pz.is_finite() {
                        continue;
                    }
                    let yaw = tag
                        .get_list("Rotation")
                        .and_then(|list| list.get(0))
                        .and_then(Tag::as_f64)
                        .unwrap_or(0.0) as f32;
                    let collar = if kind == "cat" || kind == "wolf" {
                        parse_collar(tag)
                    } else {
                        255
                    };
                    entities.push(parse_entity_look(
                        tag, kind, px as f32, py as f32, pz as f32, yaw, 255, collar,
                    ));
                }
                for z in 0..16 {
                    for x in 0..16 {
                        let world_x = (cx0 + ox) * 16 + x;
                        let world_z = (cz0 + oz) * 16 + z;
                        let mut start_y =
                            (chunk.highest_section_position() + 15).clamp(self.min_y, top_y);
                        if dimension == Dimension::Nether {
                            start_y = start_y.min(100);
                        }
                        let mut plant: Option<(SurfaceBlock, i32)> = None;
                        let mut water: Option<(SurfaceBlock, i32)> = None;
                        let mut ground: Option<(SurfaceBlock, i32)> = None;
                        let mut floor: Option<(SurfaceBlock, i32)> = None;
                        for y in (self.min_y..=start_y).rev() {
                            let state = chunk.get_block(x, y, z);
                            let state_id = state.id();
                            let block = match cache.get(&state_id) {
                                Some(block) => *block,
                                None => {
                                    let entry = describe_block(
                                        registry,
                                        state,
                                        textures,
                                        &mut ignored_models,
                                    );
                                    let block = SurfaceBlock::from_entry(&entry);
                                    cache.insert(state_id, block);
                                    block
                                }
                            };
                            if block.air {
                                continue;
                            }
                            if block.plant_tile != 0 {
                                if plant.is_none() {
                                    plant = Some((block, y));
                                }
                                continue;
                            }
                            if block.fluid == FluidKind::Water {
                                if water.is_none() {
                                    water = Some((block, y));
                                }
                                continue;
                            }
                            if water.is_some() {
                                floor = Some((block, y));
                            } else {
                                ground = Some((block, y));
                            }
                            break;
                        }
                        let (ground_block, height) = match (ground, water) {
                            (Some((block, y)), _) => {
                                let color = self.blended_surface_tint(
                                    &slots,
                                    terrain_side,
                                    cx0,
                                    cz0,
                                    t,
                                    world_x,
                                    y,
                                    world_z,
                                    block.tint_kind,
                                    block.fixed_tint,
                                    &mut biome_cache,
                                );
                                (block.tinted(color), y)
                            }
                            (None, Some((block, y))) => {
                                let color = self.blended_surface_tint(
                                    &slots,
                                    terrain_side,
                                    cx0,
                                    cz0,
                                    t,
                                    world_x,
                                    y,
                                    world_z,
                                    block.tint_kind,
                                    block.fixed_tint,
                                    &mut biome_cache,
                                );
                                (block.tinted(color), y)
                            }
                            (None, None) => (
                                VoxelBlock::untextured(
                                    [10, 14, 22],
                                    false,
                                    false,
                                    VoxelFluid::None,
                                ),
                                self.min_y,
                            ),
                        };
                        let plant_block = plant.map(|(block, y)| {
                            let color = self.blended_surface_tint(
                                &slots,
                                terrain_side,
                                cx0,
                                cz0,
                                t,
                                world_x,
                                y,
                                world_z,
                                block.tint_kind,
                                block.fixed_tint,
                                &mut biome_cache,
                            );
                            block.tinted(color)
                        });
                        let floor_block = floor.map(|(block, y)| {
                            let color = self.blended_surface_tint(
                                &slots,
                                terrain_side,
                                cx0,
                                cz0,
                                t,
                                world_x,
                                y,
                                world_z,
                                block.tint_kind,
                                block.fixed_tint,
                                &mut biome_cache,
                            );
                            block.tinted(color)
                        });
                        let column_index = ((oz as usize * 16 + z as usize) * side)
                            + (ox as usize * 16 + x as usize);
                        columns[column_index] = SurfaceColumn {
                            ground: ground_block,
                            plant: plant_block,
                            floor: floor_block,
                            height,
                        };
                    }
                }
            }
        }
        Ok(SurfaceTile {
            base_block_x: base_chunk_x * 16,
            base_block_z: base_chunk_z * 16,
            size: side,
            columns,
            entities,
        })
    }

    fn generate_proto_full(&self, cx: i32, cz: i32) -> Result<ProtoChunk> {
        let mut resolvers = Vec::with_capacity(49);
        for dz in -3..=3 {
            for dx in -3..=3 {
                resolvers.push(self.generator.resolve_biomes(
                    cx + dx,
                    cz + dz,
                    self.min_y,
                    self.height,
                ));
            }
        }
        let mut slots: Vec<Option<ProtoChunk>> = (0..25).map(|_| None).collect();
        for dz in -2i32..=2 {
            for dx in -2i32..=2 {
                let chunk_cx = cx + dx;
                let chunk_cz = cz + dz;
                let proto = self.build_proto(chunk_cx, chunk_cz, |ndx, ndz| {
                    &resolvers[((dz + ndz + 3) * 7 + (dx + ndx + 3)) as usize]
                });
                slots[((dz + 2) * 5 + (dx + 2)) as usize] = Some(proto);
            }
        }
        for dcz in -1i32..=1 {
            for dcx in -1i32..=1 {
                let mut indices = [0usize; 9];
                let mut cursor = 0usize;
                for nz in -1i32..=1 {
                    for nx in -1i32..=1 {
                        let sx = (dcx + nx + 2) as usize;
                        let sz = (dcz + nz + 2) as usize;
                        indices[cursor] = sz * 5 + sx;
                        cursor += 1;
                    }
                }
                let mut taken: Vec<ProtoChunk> = indices
                    .iter()
                    .map(|&index| slots[index].take().expect("terrain slot missing"))
                    .collect();
                {
                    let refs: Vec<&mut ProtoChunk> = taken.iter_mut().collect();
                    let mut region =
                        FeatureRegion::new(&self.features, cx + dcx, cz + dcz, refs, [true; 9]);
                    self.decorate_region(&mut region, cx + dcx, cz + dcz);
                }
                for (&index, proto) in indices.iter().zip(taken) {
                    slots[index] = Some(proto);
                }
            }
        }
        Ok(slots[12].take().expect("center chunk missing"))
    }

    fn generate_mode(
        &self,
        chunk_x: i64,
        chunk_z: i64,
        decorate_features: bool,
    ) -> Result<ChunkData> {
        if !(-100_000_000..=100_000_000).contains(&chunk_x)
            || !(-100_000_000..=100_000_000).contains(&chunk_z)
        {
            bail!("chunk coordinate is outside the supported range");
        }
        let cx = chunk_x as i32;
        let cz = chunk_z as i32;
        if !decorate_features {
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
            let mut proto = ProtoChunk::new(self.data.env.clone(), cx, cz, self.min_y, self.height);
            proto.fill_biomes(&resolvers[4]);
            proto.status = ChunkStatus::Biomes;
            self.generator.build_terrain(&mut proto, &neighbors);
            proto.status = ChunkStatus::Terrain;
            return self.extract_chunk(&mut proto, chunk_x, chunk_z);
        }
        let mut chunk = self.generate_proto_full(cx, cz)?;
        self.extract_chunk(&mut chunk, chunk_x, chunk_z)
    }

    fn spawn_density(&self, key: &str) -> Result<Df> {
        let short = key.rsplit('/').next().unwrap_or(key);
        let router = &self.generator.settings.router;
        match short {
            "continents" | "continentalness" => Ok(router.continents.clone()),
            "erosion" => Ok(router.erosion.clone()),
            "ridges" | "weirdness" => Ok(router.ridges.clone()),
            "temperature" => Ok(router.temperature.clone()),
            "vegetation" | "humidity" => Ok(router.vegetation.clone()),
            "depth" | "offset" => Ok(Arc::new(
                chunker_worldgen::density::DensityFunction::Constant(0.0),
            )),
            _ => {
                let id = Identifier::parse(key)
                    .with_context(|| format!("invalid spawn target density function {key}"))?;
                self.data.registries.density_function(&id)
            }
        }
    }

    fn spawn_target_points(&self) -> Result<Vec<Vec<(SamplerRef, SpawnParam)>>> {
        let mut points = Vec::new();
        let Some(targets) = self.generator.settings.spawn_target.as_array() else {
            return Ok(points);
        };
        for target in targets {
            let Some(map) = target.as_object() else {
                continue;
            };
            let mut entries = Vec::new();
            for (key, value) in map {
                let Some(range) = value.as_array().filter(|range| range.len() == 2) else {
                    continue;
                };
                let Some(min) = range[0].as_f64() else {
                    continue;
                };
                let Some(max) = range[1].as_f64() else {
                    continue;
                };
                let function = self.spawn_density(key)?;
                let sampler = self.generator.state.sampler(&function);
                entries.push((
                    sampler,
                    SpawnParam {
                        min: quantize_climate(min as f32),
                        max: quantize_climate(max as f32),
                    },
                ));
            }
            if !entries.is_empty() {
                points.push(entries);
            }
        }
        Ok(points)
    }

    fn spawn_origin_chunk(&self) -> Result<(i64, i64)> {
        let points = self.spawn_target_points()?;
        if points.is_empty() {
            return Ok((0, 0));
        }
        let mut ctx = SamplerContext::cached(Default::default());
        let mut result = spawn_fitness(&mut ctx, &points, 0, 0);
        radial_spawn_search(&mut ctx, &points, &mut result, 2048.0, 512.0);
        radial_spawn_search(&mut ctx, &points, &mut result, 512.0, 32.0);
        Ok((
            (result.x as i64).div_euclid(16),
            (result.z as i64).div_euclid(16),
        ))
    }

    fn spawn_in_chunk(&self, chunk: &mut ProtoChunk, cx: i64, cz: i64) -> Option<(i32, i32, i32)> {
        let registry = &self.data.registries.blocks;
        let has_ceiling = self.dimension == Dimension::Nether;
        let min_y = self.min_y;
        let max_y = self.min_y + self.height;
        for local_x in 0..16 {
            for local_z in 0..16 {
                let height = if has_ceiling {
                    64
                } else {
                    chunk.height_at(HeightmapKind::MotionBlocking, local_x, local_z)
                };
                if height < min_y {
                    continue;
                }
                let world_surface = chunk.height_at(HeightmapKind::WorldSurface, local_x, local_z);
                let ocean_floor = chunk.height_at(HeightmapKind::OceanFloor, local_x, local_z);
                if world_surface <= height && world_surface > ocean_floor {
                    continue;
                }
                let block_x = (cx * 16 + local_x as i64) as i32;
                let block_z = (cz * 16 + local_z as i64) as i32;
                let mut y = (height + 1).min(max_y);
                while y >= min_y {
                    if y < max_y {
                        let state = chunk.get_block(local_x, y, local_z);
                        let flags = registry.flags(state);
                        if !flags.has_fluid() && flags.collision_face_full_up() {
                            return Some((block_x, y + 1, block_z));
                        }
                    }
                    y -= 1;
                }
            }
        }
        None
    }

    pub fn world_spawn(&self) -> Result<WorldSpawn> {
        let (origin_cx, origin_cz) = self.spawn_origin_chunk()?;
        let mut spawn = WorldSpawn {
            x: (origin_cx * 16 + 8) as i32,
            y: 64,
            z: (origin_cz * 16 + 8) as i32,
        };
        let mut j = 0i32;
        let mut k = 0i32;
        let mut l = 0i32;
        let mut i1 = -1i32;
        for _ in 0..121 {
            if (-5..=5).contains(&j) && (-5..=5).contains(&k) {
                let cx = origin_cx + j as i64;
                let cz = origin_cz + k as i64;
                if (-100_000_000..=100_000_000).contains(&cx)
                    && (-100_000_000..=100_000_000).contains(&cz)
                {
                    let mut proto = self.generate_proto_full(cx as i32, cz as i32)?;
                    if let Some((x, y, z)) = self.spawn_in_chunk(&mut proto, cx, cz) {
                        spawn = WorldSpawn { x, y, z };
                        break;
                    }
                }
            }
            if j == k || (j < 0 && j == -k) || (j > 0 && j == 1 - k) {
                let tmp = l;
                l = -i1;
                i1 = tmp;
            }
            j += l;
            k += i1;
        }
        Ok(spawn)
    }

    fn extract_chunk(
        &self,
        chunk: &mut ProtoChunk,
        chunk_x: i64,
        chunk_z: i64,
    ) -> Result<ChunkData> {
        let cx = chunk_x as i32;
        let cz = chunk_z as i32;
        let registry = &self.data.registries.blocks;
        place_bubble_columns(chunk, registry);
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
        let mut models: Vec<Arc<BlockModel>> = vec![Arc::new(BlockModel::default())];
        let block_palette: Vec<BlockEntry> = state_ids
            .iter()
            .map(|state_id| {
                describe_block(
                    registry,
                    BlockState(*state_id),
                    self.data.textures.as_deref(),
                    &mut models,
                )
            })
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
            .map(|key| self.biome_entry(chunker_worldgen::biome::BiomeId(*key)))
            .collect();

        let mut surface_heights = Vec::with_capacity(256);
        for z in 0..16 {
            for x in 0..16 {
                surface_heights.push(chunk.height_at(HeightmapKind::WorldSurfaceWg, x, z));
            }
        }

        let mut block_entities = Vec::new();
        let registry = &self.data.registries.blocks;
        for (&(bx, by, bz), tag) in &chunk.block_entities {
            if (bx >> 4) != cx || (bz >> 4) != cz {
                continue;
            }
            if by < self.min_y || by >= self.min_y + self.height {
                continue;
            }
            let local_x = (bx & 15) as usize;
            let local_z = (bz & 15) as usize;
            let index = ((by - self.min_y) as usize) * 256 + local_z * 16 + local_x;
            let Some(&palette_index) = blocks.get(index) else {
                continue;
            };
            let palette = block_palette.get(palette_index as usize);
            let kind = palette.map(|entry| entry.name.clone()).unwrap_or_default();
            let banner = palette.and_then(|entry| {
                let raw = kind.strip_prefix("minecraft:").unwrap_or(&kind);
                if !raw.ends_with("banner") {
                    return None;
                }
                let wall = raw.ends_with("wall_banner");
                let base_name = if wall {
                    raw.strip_suffix("_wall_banner")
                } else {
                    raw.strip_suffix("_banner")
                }?;
                let base = dye_color_index(base_name)?;
                let mut facing = 0u8;
                let mut rotation = 0u8;
                for (key, value) in registry.properties(BlockState(entry.state)) {
                    if key == "facing" {
                        facing = match value {
                            "east" => 1,
                            "south" => 2,
                            "west" => 3,
                            _ => 0,
                        };
                    } else if key == "rotation" {
                        rotation = value.parse().unwrap_or(0);
                    }
                }
                let mut patterns = Vec::new();
                for layer in tag
                    .get_list("patterns")
                    .into_iter()
                    .flat_map(|list| list.compounds())
                {
                    let Some(pattern) = layer.get_str("pattern").and_then(banner_pattern_index)
                    else {
                        continue;
                    };
                    let color = layer
                        .get_str("color")
                        .and_then(dye_color_index)
                        .or_else(|| {
                            layer
                                .get_i32("color")
                                .and_then(|value| u8::try_from(value).ok())
                                .filter(|value| *value < 16)
                        })
                        .unwrap_or(0);
                    patterns.push(BannerPattern { pattern, color });
                }
                Some(BannerInfo {
                    base,
                    wall,
                    facing,
                    rotation,
                    patterns,
                })
            });
            block_entities.push(BlockEntityEntry {
                x: local_x as i32,
                y: by,
                z: local_z as i32,
                kind,
                banner,
            });
        }
        let mut entities = Vec::new();
        let mut biome_cache: HashMap<u16, BiomeEntry> = HashMap::new();
        for tag in &chunk.entities {
            let kind = tag
                .get_str("id")
                .unwrap_or("")
                .strip_prefix("minecraft:")
                .unwrap_or_else(|| tag.get_str("id").unwrap_or(""));
            if kind.is_empty() {
                continue;
            }
            let base_kind = kind.to_string();
            let mut kind = base_kind.clone();
            if kind == "villager" {
                let profession = tag
                    .get_compound("VillagerData")
                    .and_then(|data| data.get_str("profession"))
                    .unwrap_or("")
                    .strip_prefix("minecraft:")
                    .unwrap_or("");
                if matches!(
                    profession,
                    "armorer"
                        | "butcher"
                        | "cartographer"
                        | "cleric"
                        | "farmer"
                        | "fisherman"
                        | "fletcher"
                        | "leatherworker"
                        | "librarian"
                        | "mason"
                        | "nitwit"
                        | "shepherd"
                        | "toolsmith"
                        | "weaponsmith"
                ) {
                    kind = format!("villager_{profession}");
                }
            }
            let Some(pos) = tag.get_list("Pos") else {
                continue;
            };
            let px = pos.get(0).and_then(Tag::as_f64).unwrap_or(f64::NAN);
            let py = pos.get(1).and_then(Tag::as_f64).unwrap_or(f64::NAN);
            let pz = pos.get(2).and_then(Tag::as_f64).unwrap_or(f64::NAN);
            if !px.is_finite() || !py.is_finite() || !pz.is_finite() {
                continue;
            }
            if (px.floor() as i64).div_euclid(16) != chunk_x
                || (pz.floor() as i64).div_euclid(16) != chunk_z
            {
                continue;
            }
            let yaw = tag
                .get_list("Rotation")
                .and_then(|list| list.get(0))
                .and_then(Tag::as_f64)
                .unwrap_or(0.0) as f32;
            let mut biome = 255u8;
            if base_kind == "villager" {
                let entry = self.biome_at_world(
                    chunk,
                    px.floor() as i32,
                    py.floor() as i32,
                    pz.floor() as i32,
                    &mut biome_cache,
                );
                biome = villager_biome_type(&entry.name);
            }
            let collar = if base_kind == "cat" || base_kind == "wolf" {
                parse_collar(tag)
            } else {
                255
            };
            entities.push(parse_entity_look(
                tag,
                &kind,
                (px - (chunk_x * 16) as f64) as f32,
                py as f32,
                (pz - (chunk_z * 16) as f64) as f32,
                yaw,
                biome,
                collar,
            ));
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
            models,
            block_entities,
            entities,
        })
    }
}

fn place_bubble_columns(chunk: &mut ProtoChunk, registry: &chunker_data::blocks::BlockRegistry) {
    let Some(bubble) = registry.default_state(&Identifier::vanilla("bubble_column")) else {
        return;
    };
    let Some(magma) = registry.block_by_name(&Identifier::vanilla("magma_block")) else {
        return;
    };
    let soul = registry.block_by_name(&Identifier::vanilla("soul_sand"));
    let drag_true = registry
        .with_property(bubble, "drag", "true")
        .unwrap_or(bubble);
    let drag_false = registry
        .with_property(bubble, "drag", "false")
        .unwrap_or(bubble);
    let top = chunk.min_y + chunk.height;
    for z in 0..16 {
        for x in 0..16 {
            for y in chunk.min_y..top - 1 {
                let base = chunk.get_block(x, y, z);
                let id = registry.block_of(base);
                let is_soul = soul == Some(id);
                if id != magma && !is_soul {
                    continue;
                }
                let above = chunk.get_block(x, y + 1, z);
                if !registry.flags(above).is_water_fluid() {
                    continue;
                }
                let column = if id == magma { drag_true } else { drag_false };
                for yy in y + 1..top {
                    let state = chunk.get_block(x, yy, z);
                    if !registry.flags(state).is_water_fluid() {
                        break;
                    }
                    chunk.set_block_raw(x, yy, z, column);
                }
            }
        }
    }
}

fn villager_biome_type(name: &str) -> u8 {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    if name == "desert" {
        0
    } else if name == "jungle" || name == "sparse_jungle" || name == "bamboo_jungle" {
        1
    } else if name == "savanna" || name == "savanna_plateau" || name == "windswept_savanna" {
        3
    } else if name == "swamp" || name == "mangrove_swamp" {
        5
    } else if name == "taiga"
        || name == "old_growth_pine_taiga"
        || name == "old_growth_spruce_taiga"
    {
        6
    } else if name.contains("snow") || name.contains("frozen") || name == "ice_spikes" {
        4
    } else if name == "plains" || name == "sunflower_plains" || name == "meadow" {
        2
    } else {
        255
    }
}

fn dye_color_index(name: &str) -> Option<u8> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    Some(match name {
        "white" => 0,
        "orange" => 1,
        "magenta" => 2,
        "light_blue" => 3,
        "yellow" => 4,
        "lime" => 5,
        "pink" => 6,
        "gray" => 7,
        "light_gray" => 8,
        "cyan" => 9,
        "purple" => 10,
        "blue" => 11,
        "brown" => 12,
        "green" => 13,
        "red" => 14,
        "black" => 15,
        _ => return None,
    })
}

fn nbt_bool(tag: &chunker_nbt::Compound, key: &str) -> bool {
    matches!(tag.get(key), Some(Tag::Byte(value)) if *value != 0)
        || tag.get_i32(key).is_some_and(|value| value != 0)
}

fn dye_name_index(name: &str) -> Option<u8> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let name = name
        .strip_suffix("_carpet")
        .or_else(|| name.strip_suffix("_wool"))
        .unwrap_or(name);
    dye_color_index(name)
}

fn item_code(id: &str) -> u8 {
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    if let Some(color) = dye_name_index(id)
        && id.contains("carpet")
    {
        return 16 + color;
    }
    match id {
        "iron_helmet" | "iron_chestplate" | "iron_leggings" | "iron_boots" => 1,
        "golden_helmet" | "golden_chestplate" | "golden_leggings" | "golden_boots"
        | "golden_axe" => 2,
        "diamond_helmet" | "diamond_chestplate" | "diamond_leggings" | "diamond_boots" => 3,
        "chainmail_helmet" | "chainmail_chestplate" | "chainmail_leggings" | "chainmail_boots" => 4,
        "leather_helmet" | "leather_chestplate" | "leather_leggings" | "leather_boots" => 5,
        "copper_helmet" | "copper_chestplate" | "copper_leggings" | "copper_boots" => 6,
        "netherite_helmet" | "netherite_chestplate" | "netherite_leggings" | "netherite_boots" => 7,
        "turtle_helmet" => 8,
        "trident" => 11,
        "fishing_rod" => 12,
        "nautilus_shell" => 13,
        "saddle" => 50,
        "leather_horse_armor" => 80,
        "copper_horse_armor" => 81,
        "iron_horse_armor" => 82,
        "golden_horse_armor" => 83,
        "diamond_horse_armor" => 84,
        "netherite_horse_armor" => 85,
        "bow" => 14,
        "crossbow" => 15,
        "iron_sword" => 60,
        "stone_axe" | "stone_sword" => 61,
        "wooden_axe" => 62,
        "diamond_pickaxe" => 63,
        "stone_pickaxe" => 64,
        "wooden_sword" => 65,
        "diamond_sword" => 66,
        "iron_pickaxe" => 67,
        "wooden_pickaxe" => 68,
        "oak_planks" => 69,
        "torch" => 70,
        "apple" => 71,
        "bread" => 72,
        "stick" => 73,
        "iron_axe" => 74,
        _ => 0,
    }
}

fn equipment_id(tag: &chunker_nbt::Compound, slot: &str) -> Option<String> {
    tag.get_compound("equipment")
        .and_then(|equipment| equipment.get_compound(slot))
        .and_then(|stack| stack.get_str("id"))
        .map(str::to_string)
}

fn equipment_item(tag: &chunker_nbt::Compound, slot: &str) -> u8 {
    equipment_id(tag, slot)
        .map(|id| item_code(&id))
        .unwrap_or(0)
}

fn variant_name_index(name: &str) -> Option<u8> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let index = match name {
        "all_black" => 0,
        "black" => 1,
        "british_shorthair" => 2,
        "calico" => 3,
        "jellie" => 4,
        "persian" => 5,
        "ragdoll" => 6,
        "red" => 7,
        "siamese" => 8,
        "tabby" => 9,
        "white" => 10,
        _ => return None,
    };
    Some(index)
}

#[allow(clippy::too_many_arguments)]
fn parse_entity_look(
    tag: &chunker_nbt::Compound,
    kind: &str,
    x: f32,
    y: f32,
    z: f32,
    yaw: f32,
    biome: u8,
    collar: u8,
) -> SimpleEntity {
    let mut entity = SimpleEntity::new(kind, x, y, z, yaw);
    entity.biome = biome;
    entity.collar = collar;
    let variant_raw = tag
        .get_i32("Variant")
        .or_else(|| tag.get_i32("variant"))
        .unwrap_or(0);
    match kind {
        "mooshroom" => {
            entity.variant = if tag.get_i32("Type").unwrap_or(0) == 1
                || tag
                    .get_str("variant")
                    .is_some_and(|value| value.contains("brown"))
            {
                1
            } else {
                0
            };
        }
        "horse" => {
            entity.variant = (variant_raw & 0xff) as u8;
            entity.marking = ((variant_raw >> 8) & 0xff) as u8;
        }
        "llama" | "trader_llama" => {
            entity.variant = (variant_raw & 3) as u8;
            entity.strength = tag.get_i32("Strength").unwrap_or(1).clamp(0, 5) as u8;
        }
        "sheep" => {
            entity.color = tag.get_i32("Color").unwrap_or(0).clamp(0, 15) as u8;
            if nbt_bool(tag, "Sheared") {
                entity.flags |= mcseedr_core::ENTITY_FLAG_SHEARED;
            }
        }
        "rabbit" => {
            entity.variant = match tag.get_i32("RabbitType").unwrap_or(0) {
                1 => 1,
                2 => 2,
                3 => 3,
                4 => 4,
                5 => 5,
                99 => 6,
                _ => 0,
            };
        }
        "parrot" => {
            entity.variant = (variant_raw & 7).min(4) as u8;
        }
        "fox" => {
            entity.variant = u8::from(
                tag.get_str("Type")
                    .is_some_and(|value| value.contains("snow"))
                    || tag
                        .get_str("variant")
                        .is_some_and(|value| value.contains("snow")),
            );
        }
        "panda" => {
            entity.variant = tag.get_i32("MainGene").unwrap_or(0).clamp(0, 6) as u8;
        }
        "cat" => {
            entity.variant = tag
                .get_str("variant")
                .or_else(|| tag.get_str("Variant"))
                .and_then(variant_name_index)
                .unwrap_or(1);
        }
        _ => {}
    }
    if tag.get_i32("Age").is_some_and(|age| age < 0) || nbt_bool(tag, "IsBaby") {
        entity.flags |= mcseedr_core::ENTITY_FLAG_BABY;
    }
    if nbt_bool(tag, "Tame") || nbt_bool(tag, "tame") {
        entity.flags |= mcseedr_core::ENTITY_FLAG_TAME;
    }
    if nbt_bool(tag, "Saddle") || nbt_bool(tag, "saddle") {
        entity.flags |= mcseedr_core::ENTITY_FLAG_SADDLE;
    }
    if nbt_bool(tag, "Chest") || nbt_bool(tag, "chest") {
        entity.flags |= mcseedr_core::ENTITY_FLAG_CHEST;
    }
    for (index, slot) in [
        "head", "chest", "legs", "feet", "mainhand", "offhand", "body", "saddle",
    ]
    .into_iter()
    .enumerate()
    {
        entity.equipment[index] = equipment_item(tag, slot);
    }
    for (index, slot) in ["mainhand", "offhand"].into_iter().enumerate() {
        if let Some(id) = equipment_id(tag, slot) {
            entity.held_items[index] = mcseedr_core::item_model_code(&id);
        }
    }
    if entity.saddle() {
        entity.equipment[7] = 50;
    }
    entity
}

fn parse_collar(tag: &chunker_nbt::Compound) -> u8 {
    for key in ["CollarColor", "collar"] {
        if let Some(value) = tag.get_i32(key)
            && (0..16).contains(&value)
        {
            return value as u8;
        }
        if let Some(name) = tag.get_str(key)
            && let Some(index) = dye_color_index(name)
        {
            return index;
        }
    }
    255
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk_cache::StructureCacheRequest;
    use mcseedr_core::default_cache_dir;

    #[test]
    fn open_version_cache_key_hashes_jar_contents() {
        let dir = std::env::temp_dir().join(format!("mcseedr-jarhash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let jar = dir.join("server.jar");
        std::fs::write(&jar, b"first-jar-contents").unwrap();
        let first = open_version_cache_key(McVersion::V26_3, &jar, None).unwrap();
        let same = open_version_cache_key(McVersion::V26_3, &jar, None).unwrap();
        assert_eq!(first, same);
        std::fs::write(&jar, b"other-jar-contents").unwrap();
        let second = open_version_cache_key(McVersion::V26_3, &jar, None).unwrap();
        assert_ne!(first.jar_sha1, second.jar_sha1);
        assert_ne!(first, second);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn block_colors_are_stable() {
        assert_eq!(fallback_color("water"), [52, 104, 220]);
        assert_eq!(fallback_color("lava"), [235, 110, 25]);
        assert!(is_leaves("oak_leaves"));
        assert!(!is_leaves("oak_log"));
    }

    #[test]
    fn block_tints_follow_biome_rules() {
        let white = [255u8, 255, 255];
        let plains = BiomeEntry {
            registry_id: 0,
            name: "minecraft:plains".to_string(),
            grass_tint: [145, 189, 89],
            foliage_tint: [119, 171, 47],
            dry_foliage_tint: [92, 105, 66],
            water_tint: [63, 118, 228],
            swamp_grass: false,
        };
        assert_eq!(
            block_tint_for("grass_block", &plains, 0, 0),
            ([145, 189, 89], [145, 189, 89])
        );
        assert_eq!(
            block_tint_for("short_grass", &plains, 0, 0),
            ([145, 189, 89], [145, 189, 89])
        );
        assert_eq!(
            block_tint_for("sugar_cane", &plains, 0, 0),
            ([145, 189, 89], [145, 189, 89])
        );
        assert_eq!(
            block_tint_for("oak_leaves", &plains, 0, 0),
            ([119, 171, 47], [119, 171, 47])
        );
        assert_eq!(
            block_tint_for("spruce_leaves", &plains, 0, 0),
            ([97, 153, 97], [97, 153, 97])
        );
        assert_eq!(
            block_tint_for("cherry_leaves", &plains, 0, 0),
            (white, white)
        );
        assert_eq!(
            block_tint_for("water", &plains, 0, 0),
            ([63, 118, 228], [63, 118, 228])
        );
        assert_eq!(
            block_tint_for("water_cauldron", &plains, 0, 0),
            ([63, 118, 228], [63, 118, 228])
        );
        assert_eq!(
            block_tint_for("leaf_litter", &plains, 0, 0),
            ([92, 105, 66], [92, 105, 66])
        );
        assert_eq!(
            block_tint_for("bush", &plains, 0, 0),
            ([145, 189, 89], [145, 189, 89])
        );
        for path in ["pink_petals", "wildflowers"] {
            assert_eq!(block_tint_for(path, &plains, 0, 0), (white, white));
        }
        for path in [
            "pale_oak_leaves",
            "azalea_leaves",
            "flowering_azalea_leaves",
        ] {
            assert_eq!(block_tint_for(path, &plains, 0, 0), (white, white));
        }
        let swamp = BiomeEntry {
            registry_id: 1,
            name: "minecraft:swamp".to_string(),
            grass_tint: [145, 189, 89],
            foliage_tint: [106, 112, 57],
            dry_foliage_tint: [123, 83, 52],
            water_tint: [97, 123, 100],
            swamp_grass: true,
        };
        let (tint, top) = block_tint_for("grass_block", &swamp, 0, 0);
        assert_eq!(tint, top);
        assert!(top == [76, 118, 60] || top == [106, 112, 57]);
        assert_eq!(swamp.grass_at(0, 0), top);
        assert_eq!(block_tint_kind("grass_block"), 1);
        assert_eq!(block_tint_kind("pink_petals"), 0);
        assert_eq!(block_tint_kind("wildflowers"), 0);
        assert_eq!(block_tint_kind("oak_leaves"), 3);
        assert_eq!(block_tint_kind("spruce_leaves"), 4);
        assert_eq!(block_tint_kind("birch_leaves"), 5);
        assert_eq!(block_tint_kind("water_cauldron"), 6);
        assert_eq!(block_tint_kind("leaf_litter"), 7);
        assert_eq!(block_tint_kind("pale_oak_leaves"), 0);
        assert_eq!(
            block_tint_for("lily_pad", &plains, 0, 0),
            ([113, 195, 92], [113, 195, 92])
        );
        assert_eq!(
            block_tint_for("attached_melon_stem", &plains, 0, 0),
            ([224, 199, 28], [224, 199, 28])
        );
        assert_eq!(tint_info("tall_grass", &[("half", "upper")]).0, 12);
        assert_eq!(
            tint_info("melon_stem", &[("age", "7")]),
            (10, [224, 199, 28])
        );
        assert_eq!(
            tint_info("redstone_wire", &[("power", "0")]),
            (11, [76, 0, 0])
        );
    }

    #[test]
    fn real_chunk_voxels_carry_biome_and_block_tints() {
        let cache = default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.is_file() {
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V26_3, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
        let chunk = generator.generate(0, 0).unwrap();
        let mut checked_grass = false;
        let mut checked_water = false;
        for z in 0..16 {
            for x in 0..16 {
                let Some(height) = chunk.surface_y(x, z) else {
                    continue;
                };
                let wildcard = [255u8, 255, 255];
                let (_, top_tint) = chunk.block_tints(x, height, z, "minecraft:grass_block");
                if top_tint != wildcard {
                    checked_grass = true;
                }
                for y in
                    (height - 8).max(chunk.min_y)..=(height + 2).min(chunk.min_y + chunk.height - 1)
                {
                    if let Some(voxel) = chunk.voxel(x, y, z) {
                        let entry = chunk.block_at(x, y, z).unwrap();
                        if entry.name == "minecraft:water" {
                            let biome = chunk.biome_at(x, y, z).unwrap();
                            assert_eq!(voxel.tint, biome.water_tint);
                            checked_water = true;
                        }
                    }
                }
            }
        }
        assert!(checked_grass || checked_water);
    }

    #[test]
    fn dasboot_desert_village_meeting_point_keeps_all_template_blocks() {
        let cache = default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.is_file() {
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V26_3, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
        let count_named = |chunk: &ChunkData, names: &[&str]| -> Vec<usize> {
            let mut counts = vec![0usize; names.len()];
            for y in chunk.min_y..chunk.min_y + chunk.height {
                for z in 0..16 {
                    for x in 0..16 {
                        if let Some(entry) = chunk.block_at(x, y, z)
                            && let Some(index) = names.iter().position(|name| entry.name == *name)
                        {
                            counts[index] += 1;
                        }
                    }
                }
            }
            counts
        };
        let stalls = generator.generate(1, 10).unwrap();
        let counts = count_named(
            &stalls,
            &[
                "minecraft:smooth_sandstone",
                "minecraft:smooth_sandstone_slab",
                "minecraft:sandstone_wall",
                "minecraft:white_glazed_terracotta",
                "minecraft:bell",
            ],
        );
        assert!(counts[0] >= 47, "smooth sandstone walls/floors {counts:?}");
        assert!(counts[1] >= 34, "roof slabs {counts:?}");
        assert!(counts[2] >= 36, "stall corner posts {counts:?}");
        assert!(counts[3] >= 8, "glazed terracotta floor {counts:?}");
        assert!(counts[4] >= 1, "bell {counts:?}");
        let farm = generator.generate(2, 9).unwrap();
        let farm_counts = count_named(
            &farm,
            &[
                "minecraft:water",
                "minecraft:farmland",
                "minecraft:wheat",
                "minecraft:composter",
            ],
        );
        assert!(farm_counts[0] >= 6, "farm water channel {farm_counts:?}");
        assert!(farm_counts[1] >= 8, "farmland {farm_counts:?}");
        assert!(farm_counts[2] >= 1, "wheat {farm_counts:?}");
        assert!(farm_counts[3] >= 1, "composter {farm_counts:?}");
    }

    #[test]
    fn dasboot_desert_village_surface_matches_official_chunks() {
        let cache = default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.is_file() {
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V26_3, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
        let samples: &[(i64, i64, i32, i32, i32, &str)] = &[
            (2, 10, 0, 65, 0, "sand"),
            (2, 10, 2, 66, 0, "cut_sandstone"),
            (2, 10, 10, 63, 4, "sandstone"),
            (2, 10, 5, 64, 5, "smooth_sandstone"),
            (2, 9, 0, 66, 0, "sand"),
            (2, 9, 15, 67, 15, "sand"),
            (1, 10, 0, 66, 0, "smooth_sandstone"),
            (1, 10, 15, 63, 15, "smooth_sandstone"),
            (3, 10, 0, 67, 0, "sand"),
            (3, 10, 8, 66, 0, "sand"),
            (3, 10, 15, 65, 15, "sand"),
        ];
        for &(cx, cz, x, y, z, name) in samples {
            let chunk = generator.generate(cx, cz).unwrap();
            let expected = format!("minecraft:{name}");
            let found = chunk.block_at(x, y, z).map(|entry| entry.name.as_str());
            assert_eq!(
                found,
                Some(expected.as_str()),
                "chunk ({cx},{cz}) cell ({x},{y},{z})"
            );
        }
    }

    #[test]
    fn cached_chunks_match_fresh_generation_block_for_block() {
        let cache = default_cache_dir();
        let jar = cache.join("26.3").join("server-26.3.jar");
        if !jar.is_file() {
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V26_3, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
        let cache_dir = std::env::temp_dir().join(format!(
            "mcseedr-cache-correctness-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&cache_dir);
        let disk = ChunkDiskCache::new(&cache_dir, 64 * 1024 * 1024);
        let fingerprint = jar_fingerprint(&jar);
        let samples = [
            (-78, -109),
            (-77, -109),
            (-78, -108),
            (-79, -110),
            (-80, -111),
            (-76, -107),
        ];
        let mut compared = 0usize;
        for (chunk_x, chunk_z) in samples {
            let fresh = generator.generate(chunk_x, chunk_z).unwrap();
            let pos = ChunkPos::new(chunk_x, chunk_z);
            let key = chunk_cache_key(
                "26.3|correctness",
                seed,
                Dimension::Overworld,
                pos,
                CHUNK_CACHE_REVISION,
                fingerprint,
            );
            disk.store(&key, &fresh);
            let cached = disk.load(&key).expect("cached chunk decodes");
            assert_eq!(cached.position, fresh.position);
            assert_eq!(cached.dimension, fresh.dimension);
            assert_eq!(cached.min_y, fresh.min_y);
            assert_eq!(cached.height, fresh.height);
            assert_eq!(cached.blocks, fresh.blocks);
            assert_eq!(cached.block_palette, fresh.block_palette);
            assert_eq!(cached.biome_quarts, fresh.biome_quarts);
            assert_eq!(cached.biome_palette, fresh.biome_palette);
            assert_eq!(cached.surface_heights, fresh.surface_heights);
            assert_eq!(cached.models, fresh.models);
            assert_eq!(cached.block_entities, fresh.block_entities);
            assert_eq!(cached.entities, fresh.entities);
            for y in fresh.min_y..fresh.min_y + fresh.height {
                for z in 0..16 {
                    for x in 0..16 {
                        assert_eq!(
                            cached.block_at(x, y, z),
                            fresh.block_at(x, y, z),
                            "chunk ({chunk_x},{chunk_z}) block ({x},{y},{z})"
                        );
                    }
                }
            }
            compared += 1;
        }
        assert_eq!(compared, samples.len());
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn disk_chunk_cache_round_trips_and_validates() {
        let cache_dir =
            std::env::temp_dir().join(format!("mcseedr-chunk-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        let cache = ChunkDiskCache::new(&cache_dir, 1_000_000);
        let chunk = ChunkData {
            position: ChunkPos::new(3, -4),
            dimension: Dimension::Overworld,
            min_y: -64,
            height: 4,
            blocks: vec![0, 1, 0, 0],
            block_palette: vec![
                BlockEntry {
                    state: 0,
                    name: "minecraft:air".to_string(),
                    color: [0, 0, 0],
                    air: true,
                    opaque: false,
                    full_cube: false,
                    fluid: FluidKind::None,
                    face_tiles: [0; 6],
                    plant_tile: 0,
                    cactus: false,
                    model_id: 0,
                    waterlogged: false,
                    emission: 0,
                    fluid_tile: 0,
                    layer: 0,
                    tint_kind: 0,
                    fixed_tint: [255, 255, 255],
                },
                BlockEntry {
                    state: 1,
                    name: "minecraft:grass_block".to_string(),
                    color: [110, 170, 70],
                    air: false,
                    opaque: true,
                    full_cube: true,
                    fluid: FluidKind::None,
                    face_tiles: [1; 6],
                    plant_tile: 0,
                    cactus: false,
                    model_id: 0,
                    waterlogged: false,
                    emission: 0,
                    fluid_tile: 0,
                    layer: 0,
                    tint_kind: 1,
                    fixed_tint: [255, 255, 255],
                },
            ],
            biome_quarts: vec![0],
            biome_palette: vec![BiomeEntry {
                registry_id: 1,
                name: "minecraft:plains".to_string(),
                grass_tint: [145, 189, 89],
                foliage_tint: [119, 171, 47],
                dry_foliage_tint: [92, 105, 66],
                water_tint: [63, 118, 228],
                swamp_grass: false,
            }],
            surface_heights: vec![-63; 256],
            models: vec![Arc::new(BlockModel::default())],
            block_entities: vec![BlockEntityEntry {
                x: 3,
                y: -63,
                z: 7,
                kind: "minecraft:white_wall_banner".to_string(),
                banner: Some(BannerInfo {
                    base: 0,
                    wall: true,
                    facing: 3,
                    rotation: 0,
                    patterns: vec![
                        BannerPattern {
                            pattern: 22,
                            color: 9,
                        },
                        BannerPattern {
                            pattern: 0,
                            color: 15,
                        },
                    ],
                }),
            }],
            entities: vec![SimpleEntity {
                kind: "cow".to_string(),
                x: 1.0,
                y: 2.0,
                z: 3.0,
                yaw: 90.0,
                biome: 255,
                collar: 255,
                variant: 0,
                marking: 0,
                color: 0,
                flags: 0,
                strength: 0,
                equipment: [0; 8],
                held_items: [0; 2],
                held_use: [0.0; 2],
                held_charge: [0; 2],
                carried: 0,
                age: 0.0,
            }],
        };
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let key = chunk_cache_key(
            "26.3",
            seed,
            Dimension::Overworld,
            chunk.position,
            CHUNK_CACHE_REVISION,
            7,
        );
        assert_ne!(
            key,
            chunk_cache_key(
                "26.3",
                seed,
                Dimension::Overworld,
                chunk.position,
                CHUNK_CACHE_REVISION + 1,
                7
            )
        );
        assert_ne!(
            key,
            chunk_cache_key(
                "26.4",
                seed,
                Dimension::Overworld,
                chunk.position,
                CHUNK_CACHE_REVISION,
                7
            )
        );
        cache.store(&key, &chunk);
        let entity_path = cache_dir
            .join("entity-captures")
            .join(&key[0..2])
            .join(format!("{key}.ent"));
        assert!(entity_path.is_file());
        let _ = std::fs::remove_dir_all(cache_dir.join("entity-captures"));
        let loaded = cache.load(&key).expect("cached chunk");
        assert!(entity_path.is_file());
        assert_eq!(loaded.position, chunk.position);
        assert_eq!(loaded.blocks, chunk.blocks);
        assert_eq!(loaded.block_palette, chunk.block_palette);
        assert_eq!(loaded.biome_palette, chunk.biome_palette);
        assert_eq!(loaded.entities.len(), 1);
        assert_eq!(loaded.entities[0].kind, "cow");
        assert_eq!(loaded.block_entities, chunk.block_entities);
        let stats = cache.stats();
        assert_eq!(stats.files, 1);
        assert!(stats.bytes > 0);
        let path = cache.root().join(&key[0..2]).join(format!("{key}.mcc"));
        let mut corrupt = std::fs::read(&path).unwrap();
        corrupt[10] ^= 0xff;
        std::fs::write(&path, corrupt).unwrap();
        assert!(cache.load(&key).is_none());
        cache.clear().unwrap();
        assert_eq!(cache.stats().files, 0);
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn structure_cache_round_trips_and_trim_bounds() {
        let cache_dir = std::env::temp_dir().join(format!(
            "mcseedr-structure-cache-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&cache_dir);
        let cache = ChunkDiskCache::new(&cache_dir, 900);
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let request = |center_x: f64, revision: u32| StructureCacheRequest {
            version_id: "26.3",
            seed,
            dimension: Dimension::Overworld,
            kind: "village",
            center: [center_x, 0.0],
            radius: 1500.0,
            min_distance: 0.0,
            limit: 10,
            revision,
            jar_fingerprint: 7,
        };
        let key = structure_cache_key(&request(0.0, CHUNK_CACHE_REVISION));
        let locations = vec![
            StructureLocation {
                kind: StructureKind::Village,
                id: "village_plains".to_string(),
                x: 128,
                y: 64,
                z: -64,
                distance: 143.108,
            },
            StructureLocation {
                kind: StructureKind::Village,
                id: "village_desert".to_string(),
                x: -512,
                y: 70,
                z: 256,
                distance: 572.433,
            },
        ];
        cache.store_structures(&key, &locations);
        let loaded = cache.load_structures(&key).expect("cached structures");
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].kind, StructureKind::Village);
        assert_eq!(loaded[0].id, "village_plains");
        assert_eq!((loaded[1].x, loaded[1].y, loaded[1].z), (-512, 70, 256));
        assert!((loaded[1].distance - 572.433).abs() < 1e-9);
        assert_ne!(
            key,
            structure_cache_key(&request(0.0, CHUNK_CACHE_REVISION + 1))
        );
        for index in 0..8 {
            let extra = structure_cache_key(&request(index as f64 * 100.0, CHUNK_CACHE_REVISION));
            cache.store_structures(&extra, &locations);
        }
        assert!(cache.stats().bytes > 900);
        let trimmed = cache.trim();
        assert!(trimmed.bytes <= 900);
        assert!(trimmed.files >= 1);
        let _ = std::fs::remove_dir_all(&cache_dir);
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
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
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
        let spawn = generator.world_spawn().unwrap();
        eprintln!("dasboot world spawn: {spawn:?}");
        assert!(spawn.x.abs() < 10_000);
        assert!(spawn.z.abs() < 10_000);
        assert!(spawn.y > -64 && spawn.y <= 320);
        let villages = generator
            .find_structures(StructureKind::Village, 0.0, 0.0, 2048.0, 0.0, 8)
            .unwrap();
        assert!(!villages.is_empty());
        for village in &villages {
            assert!(village.distance <= 2048.0);
            assert!(village.id.contains("village"));
        }
    }

    #[test]
    fn real_1_21_4_chunks_when_data_is_present() {
        let cache = default_cache_dir();
        let jar = cache.join("1.21.4").join("server-1.21.4.jar");
        if !jar.is_file() {
            eprintln!(
                "skipping 1.21.4 generation check: {} not found",
                jar.display()
            );
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V1_21_4, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
        let chunk = generator.generate(-47, 312).unwrap();
        assert_eq!(chunk.position, ChunkPos::new(-47, 312));
        assert_eq!(chunk.blocks.len(), 384 * 256);
        assert_eq!(chunk.surface_heights.len(), 256);
        assert_eq!(chunk.biome_quarts.len(), 96 * 16);
        assert!(
            chunk
                .block_palette
                .iter()
                .any(|entry| entry.name == "minecraft:air")
        );
        assert!(chunk.non_air_count() > 20_000);
        assert!(
            chunk
                .biome_palette
                .iter()
                .any(|entry| entry.name.contains("snowy_plains"))
        );
        assert!(!chunk.surface_biome_counts().is_empty());
        assert!(!chunk.block_entities.is_empty());
        let (low, high) = chunk.surface_height_range().unwrap();
        assert!(low >= -64 && high < 320);
        assert!(high > 40);
    }

    #[test]
    fn real_1_21_4_features_on_dasboot_when_data_is_present() {
        let cache = default_cache_dir();
        let jar = cache.join("1.21.4").join("server-1.21.4.jar");
        if !jar.is_file() {
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V1_21_4, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let count = |chunk: &ChunkData, name: &str| -> usize {
            chunk
                .block_palette
                .iter()
                .enumerate()
                .filter(|(_, e)| e.name == name)
                .map(|(i, _)| chunk.blocks.iter().filter(|&&b| b as usize == i).count())
                .sum()
        };
        let nether = data.generator(seed, Dimension::Nether).unwrap();
        let chunk = nether.generate(-250, -512).unwrap();
        let terrain = nether.generate_terrain_only(-250, -512).unwrap();
        assert!(count(&chunk, "minecraft:basalt") > count(&terrain, "minecraft:basalt"));
        assert!(
            chunk
                .surface_biome_counts()
                .keys()
                .any(|k| k.contains("basalt_deltas"))
        );
        let chunk = nether.generate(-512, -512).unwrap();
        assert!(count(&chunk, "minecraft:glowstone") > 0);
        let chunk = nether.generate(-448, -512).unwrap();
        assert!(count(&chunk, "minecraft:crimson_roots") > 0);
        assert!(count(&chunk, "minecraft:crimson_fungus") > 0);
        assert!(count(&chunk, "minecraft:weeping_vines") > 0);
        assert!(count(&chunk, "minecraft:weeping_vines_plant") > 0);
        let chunk = nether.generate(-432, -512).unwrap();
        assert!(count(&chunk, "minecraft:warped_roots") > 0);
        assert!(count(&chunk, "minecraft:warped_fungus") > 0);
        assert!(count(&chunk, "minecraft:twisting_vines") > 0);
        assert!(count(&chunk, "minecraft:twisting_vines_plant") > 0);
        let overworld = data.generator(seed, Dimension::Overworld).unwrap();
        let chunk = overworld.generate(-160, -256).unwrap();
        assert!(count(&chunk, "minecraft:kelp") > 0);
        assert!(count(&chunk, "minecraft:kelp_plant") > 0);
        assert!(count(&chunk, "minecraft:seagrass") > 0);
        assert!(count(&chunk, "minecraft:tall_seagrass") > 0);
        let chunk = overworld.generate(14, -90).unwrap();
        assert!(count(&chunk, "minecraft:sea_pickle") > 0);
        let chunk = overworld.generate(1923, -2045).unwrap();
        assert_eq!(count(&chunk, "minecraft:suspicious_sand"), 2);
        assert_eq!(count(&chunk, "minecraft:sandstone_slab"), 12);
        assert_eq!(
            chunk
                .block_entities
                .iter()
                .filter(|be| be.kind == "minecraft:suspicious_sand")
                .count(),
            2
        );
        let end = data.generator(seed, Dimension::End).unwrap();
        let chunk = end.generate(6, 0).unwrap();
        assert!(count(&chunk, "minecraft:obsidian") > 0);
        let chunk = end.generate(0, 0).unwrap();
        assert_eq!(count(&chunk, "minecraft:cobblestone"), 0);
    }

    #[test]
    fn real_woodland_mansion_at_400_3008_when_data_is_present() {
        let cache = default_cache_dir();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let count = |chunk: &ChunkData, name: &str| -> usize {
            chunk
                .block_palette
                .iter()
                .enumerate()
                .filter(|(_, e)| e.name == name)
                .map(|(i, _)| chunk.blocks.iter().filter(|&&b| b as usize == i).count())
                .sum()
        };
        for (version, name) in [
            (McVersion::V1_18_2, "1.18.2"),
            (McVersion::V1_20_4, "1.20.4"),
            (McVersion::V1_21_4, "1.21.4"),
            (McVersion::V26_3, "26.3"),
        ] {
            let jar = cache.join(name).join(format!("server-{name}.jar"));
            if !jar.is_file() {
                continue;
            }
            let data = Java263Data::open_version(&cache, version, Some(&jar), false, None).unwrap();
            let generator = data.generator(seed, Dimension::Overworld).unwrap();
            let sites = generator
                .find_structures(StructureKind::Mansion, 400.0, 3008.0, 64.0, 0.0, 4)
                .unwrap();
            assert!(
                sites.iter().any(|site| {
                    site.id.contains("mansion")
                        && (site.x - 400).abs() <= 30
                        && (site.z - 3008).abs() <= 30
                }),
                "{name} mansion site missing: {sites:?}"
            );
            let chunk = generator.generate(25, 188).unwrap();
            assert!(
                count(&chunk, "minecraft:dark_oak_planks") > 500,
                "{name} dark_oak_planks"
            );
            assert!(
                count(&chunk, "minecraft:birch_planks") > 300,
                "{name} birch_planks"
            );
            assert!(
                count(&chunk, "minecraft:dark_oak_log") > 50,
                "{name} dark_oak_log"
            );
            assert!(
                count(&chunk, "minecraft:red_carpet") > 100,
                "{name} red_carpet"
            );
            assert!(
                count(&chunk, "minecraft:cobblestone") > 150,
                "{name} cobblestone"
            );
            assert!(
                count(&chunk, "minecraft:glass_pane") > 20,
                "{name} glass_pane"
            );
            assert!(count(&chunk, "minecraft:rail") >= 6, "{name} rail");
            assert!(count(&chunk, "minecraft:water") >= 6, "{name} water");
        }
    }

    #[test]
    fn real_chunk_block_models_at_origin_and_mansion() {
        let cache = default_cache_dir();
        let server = cache.join("26.3").join("server-26.3.jar");
        let client = std::env::var_os("LOCALAPPDATA").map(|base| {
            std::path::PathBuf::from(base)
                .join("MCSEEDR")
                .join("jars")
                .join("26.3")
                .join("client-26.3.jar")
        });
        let Some(client) = client.filter(|path| path.is_file()) else {
            eprintln!("skipping block model chunk check: no 26.3 client jar");
            return;
        };
        if !server.is_file() {
            eprintln!("skipping block model chunk check: no 26.3 server jar");
            return;
        }
        let Some(textures) = BlockTextures::load_from_client_jar(&client) else {
            eprintln!("skipping block model chunk check: client jar has no assets");
            return;
        };
        let data = Java263Data::open_version(
            &cache,
            McVersion::V26_3,
            Some(&server),
            false,
            Some(textures),
        )
        .unwrap();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
        let summarize = |chunk: &ChunkData| {
            let mut model_blocks = 0usize;
            let mut plant_blocks = 0usize;
            let mut cube_blocks = 0usize;
            let mut model_names = std::collections::BTreeMap::new();
            for (index, entry) in chunk.block_palette.iter().enumerate() {
                if entry.air {
                    continue;
                }
                let count = chunk
                    .blocks
                    .iter()
                    .filter(|&&b| b as usize == index)
                    .count();
                if count == 0 {
                    continue;
                }
                if entry.model_id != 0 {
                    model_blocks += count;
                    *model_names.entry(entry.name.clone()).or_insert(0usize) += count;
                } else if entry.plant_tile != 0 {
                    plant_blocks += count;
                } else if entry.full_cube {
                    cube_blocks += count;
                }
            }
            (model_blocks, plant_blocks, cube_blocks, model_names)
        };
        let origin = generator.generate(0, 0).unwrap();
        let (origin_models, origin_plants, origin_cubes, origin_names) = summarize(&origin);
        eprintln!(
            "BLOCK MODEL CHUNK origin model_blocks={} plant_blocks={} cube_blocks={} model_kinds={} top={:?}",
            origin_models,
            origin_plants,
            origin_cubes,
            origin_names.len(),
            origin_names.iter().take(8).collect::<Vec<_>>()
        );
        assert!(origin_models > 0, "origin model blocks");
        assert!(origin_plants > 0, "origin plant blocks");
        assert!(origin_cubes > 0, "origin cube blocks");
        let mansion = generator.generate(25, 188).unwrap();
        let (mansion_models, mansion_plants, mansion_cubes, mansion_names) = summarize(&mansion);
        eprintln!(
            "BLOCK MODEL CHUNK mansion model_blocks={} plant_blocks={} cube_blocks={} model_kinds={} top={:?}",
            mansion_models,
            mansion_plants,
            mansion_cubes,
            mansion_names.len(),
            mansion_names.iter().take(12).collect::<Vec<_>>()
        );
        assert!(mansion_models > 0, "mansion model blocks");
        assert!(mansion_cubes > 0, "mansion cube blocks");
        for required in [
            "minecraft:dark_oak_stairs",
            "minecraft:glass_pane",
            "minecraft:rail",
        ] {
            assert!(
                mansion_names.contains_key(required),
                "mansion model missing {required}"
            );
        }
        let _ = mansion_plants;
    }

    #[test]
    fn real_mansion_trees_features_and_entities_when_data_is_present() {
        let cache = default_cache_dir();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let count = |chunk: &ChunkData, name: &str| -> usize {
            chunk
                .block_palette
                .iter()
                .enumerate()
                .filter(|(_, e)| e.name == name)
                .map(|(i, _)| chunk.blocks.iter().filter(|&&b| b as usize == i).count())
                .sum()
        };
        for (version, name) in [(McVersion::V1_20_4, "1.20.4"), (McVersion::V26_3, "26.3")] {
            let jar = cache.join(name).join(format!("server-{name}.jar"));
            if !jar.is_file() {
                continue;
            }
            let data = Java263Data::open_version(&cache, version, Some(&jar), false, None).unwrap();
            let generator = data.generator(seed, Dimension::Overworld).unwrap();
            let forest = generator.generate(23, 187).unwrap();
            assert!(
                count(&forest, "minecraft:dark_oak_log") > 50,
                "{name} dark_oak_log"
            );
            assert!(
                count(&forest, "minecraft:dark_oak_leaves") > 50,
                "{name} dark_oak_leaves"
            );
            assert!(count(&forest, "minecraft:short_grass") > 5, "{name} grass");
            assert!(count(&forest, "minecraft:water") > 0, "{name} water");
            if name == "26.3" {
                assert!(
                    count(&forest, "minecraft:leaf_litter") > 0,
                    "{name} leaf_litter"
                );
                assert!(count(&forest, "minecraft:oak_log") > 0, "{name} oak_log");
            }
            let lava = generator.generate(25, 190).unwrap();
            assert!(count(&lava, "minecraft:lava") > 0, "{name} lava");
            let hall = generator.generate(23, 190).unwrap();
            let outside = generator.generate(22, 189).unwrap();
            let mut vindicators = 0usize;
            let mut evokers = 0usize;
            let mut allays = 0usize;
            for chunk in [&hall, &outside] {
                for entity in &chunk.entities {
                    if entity.kind.contains("vindicator") {
                        vindicators += 1;
                    }
                    if entity.kind.contains("evoker") {
                        evokers += 1;
                    }
                    if entity.kind.contains("allay") {
                        allays += 1;
                    }
                }
            }
            assert!(vindicators >= 7, "{name} vindicators {vindicators}");
            assert!(evokers >= 1, "{name} evokers {evokers}");
            assert!(allays >= 8, "{name} allays {allays}");
            if name == "26.3" {
                let near = |kind: &str, x: f32, z: f32| {
                    hall.entities
                        .iter()
                        .chain(outside.entities.iter())
                        .any(|e| {
                            e.kind.contains(kind)
                                && ((e.x + 23.0 * 16.0 - x).abs() < 0.01
                                    || (e.x + 22.0 * 16.0 - x).abs() < 0.01)
                                && ((e.z + 190.0 * 16.0 - z).abs() < 0.01
                                    || (e.z + 189.0 * 16.0 - z).abs() < 0.01)
                        })
                };
                assert!(near("vindicator", 375.5, 3049.5), "{name} hall vindicator");
                assert!(near("evoker", 370.5, 3050.5), "{name} hall evoker");
                assert!(near("allay", 357.5, 3035.5), "{name} outside allay");
                let forest_entities = generator.generate(22, 187).unwrap();
                let v1 = forest_entities.entities.iter().any(|e| {
                    e.kind.contains("vindicator")
                        && (e.x + 22.0 * 16.0 - 355.5).abs() < 0.01
                        && (e.z + 187.0 * 16.0 - 3001.5).abs() < 0.01
                });
                let v2 = forest_entities.entities.iter().any(|e| {
                    e.kind.contains("vindicator")
                        && (e.x + 22.0 * 16.0 - 355.5).abs() < 0.01
                        && (e.z + 187.0 * 16.0 - 3003.5).abs() < 0.01
                });
                let ev = forest_entities.entities.iter().any(|e| {
                    e.kind.contains("evoker")
                        && (e.x + 22.0 * 16.0 - 362.5).abs() < 0.01
                        && (e.z + 187.0 * 16.0 - 3002.5).abs() < 0.01
                });
                assert!(v1 && v2 && ev, "{name} mansion entity positions");
            }
        }
    }

    #[test]
    fn void_start_platform_places_platform_in_start_chunks() {
        let cache = default_cache_dir();
        let jar = cache.join("1.21.4").join("server-1.21.4.jar");
        if !jar.is_file() {
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V1_21_4, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::End).unwrap();
        let mut chunks: Vec<ProtoChunk> = Vec::new();
        for dz in -1..=1 {
            for dx in -1..=1 {
                chunks.push(ProtoChunk::new(
                    data.env.clone(),
                    dx,
                    dz,
                    generator.min_y,
                    generator.height,
                ));
            }
        }
        let refs: Vec<&mut ProtoChunk> = chunks.iter_mut().collect();
        let mut region = FeatureRegion::new(&generator.features, 0, 0, refs, [true; 9]);
        let origin = chunker_worldgen::structure::geom::BlockPos::new(8, 64, 8);
        assert!(chunker_worldgen::feature::kinds::void_start_platform(
            &mut region,
            origin
        ));
        let blocks = &data.registries.blocks;
        let cobblestone = blocks
            .block_by_name(&Identifier::vanilla("cobblestone"))
            .unwrap();
        let stone = blocks.block_by_name(&Identifier::vanilla("stone")).unwrap();
        assert_eq!(
            region.block_of(chunker_worldgen::structure::geom::BlockPos::new(8, 67, 8)),
            cobblestone
        );
        assert_eq!(
            region.block_of(chunker_worldgen::structure::geom::BlockPos::new(9, 67, 8)),
            stone
        );
        assert_eq!(
            region.block_of(chunker_worldgen::structure::geom::BlockPos::new(15, 67, 15)),
            stone
        );
        let edge = chunker_worldgen::structure::geom::BlockPos::new(16, 64, 0);
        assert!(chunker_worldgen::feature::kinds::void_start_platform(
            &mut region,
            edge
        ));
        assert_eq!(
            region.block_of(chunker_worldgen::structure::geom::BlockPos::new(24, 67, 8)),
            stone
        );
        assert!(region.is_empty_block(chunker_worldgen::structure::geom::BlockPos::new(25, 67, 8)));
    }

    #[test]
    fn official_chunk_slice_fixtures_when_data_is_present() {
        let cache = default_cache_dir();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let fixtures = [
            (
                McVersion::V1_18_2,
                "1.18.2",
                0x234b254318338f52u64,
                0xa51ad34bb1bab7cdu64,
            ),
            (
                McVersion::V1_19,
                "1.19",
                0x234b254318338f52u64,
                0xa51ad34bb1bab7cdu64,
            ),
            (
                McVersion::V1_19_3,
                "1.19.3",
                0x234b254318338f52u64,
                0xa51ad34bb1bab7cdu64,
            ),
            (
                McVersion::V1_19_4,
                "1.19.4",
                0x234b254318338f52u64,
                0xa51ad34bb1bab7cdu64,
            ),
            (
                McVersion::V1_20_1,
                "1.20.1",
                0x234b254318338f52u64,
                0xa51ad34bb1bab7cdu64,
            ),
            (
                McVersion::V1_20_4,
                "1.20.4",
                0x470217d140b33a48u64,
                0x292ea79ab43d6eb7u64,
            ),
            (
                McVersion::V1_20_6,
                "1.20.6",
                0x470217d140b33a48u64,
                0x292ea79ab43d6eb7u64,
            ),
            (
                McVersion::V1_21_1,
                "1.21.1",
                0x470217d140b33a48u64,
                0xf3cb387d91799451u64,
            ),
            (
                McVersion::V1_21_3,
                "1.21.3",
                0x470217d140b33a48u64,
                0x0a25f98470037689u64,
            ),
            (
                McVersion::V1_21_4,
                "1.21.4",
                0x470217d140b33a48u64,
                0x0a25f98470037689u64,
            ),
            (
                McVersion::V1_21_5,
                "1.21.5",
                0x470217d140b33a48,
                0x0a25f98470037689,
            ),
            (
                McVersion::V1_21_6,
                "1.21.6",
                0x470217d140b33a48,
                0x0a25f98470037689,
            ),
            (
                McVersion::V1_21_7,
                "1.21.7",
                0x470217d140b33a48,
                0x0a25f98470037689,
            ),
            (
                McVersion::V1_21_8,
                "1.21.8",
                0x470217d140b33a48,
                0x0a25f98470037689,
            ),
            (
                McVersion::V1_21_9,
                "1.21.9",
                0x470217d140b33a48,
                0x0a25f98470037689,
            ),
            (
                McVersion::V1_21_10,
                "1.21.10",
                0x470217d140b33a48,
                0x0a25f98470037689,
            ),
            (
                McVersion::V1_21_11,
                "1.21.11",
                0x470217d140b33a48,
                0x0a25f98470037689,
            ),
            (
                McVersion::V26_1,
                "26.1",
                0x470217d140b33a48,
                0x0a25f98470037689,
            ),
            (
                McVersion::V26_2,
                "26.2",
                0x470217d140b33a48,
                0x0a25f98470037689,
            ),
            (
                McVersion::V26_3,
                "26.3",
                0x470217d140b33a48,
                0x0a25f98470037689,
            ),
            (
                McVersion::V26_4,
                "26.4",
                0x180e27f7663d3aaf,
                0xf7445d2df9f15445,
            ),
        ];
        let slice_hash = |chunk: &ChunkData, min_y: i32, max_y: i32| -> u64 {
            let mut hash = 0xcbf29ce484222325u64;
            for y in min_y..=max_y {
                for z in 0..16 {
                    for x in 0..16 {
                        let name = chunk.block_at(x, y, z).unwrap().name.as_str();
                        for byte in name
                            .as_bytes()
                            .iter()
                            .copied()
                            .chain(std::iter::once(b'\n'))
                        {
                            hash ^= byte as u64;
                            hash = hash.wrapping_mul(0x100000001b3);
                        }
                    }
                }
            }
            hash
        };
        for (version, name, hash_origin, hash_meadow) in fixtures {
            let jar = cache.join(name).join(format!("server-{name}.jar"));
            if !jar.is_file() {
                continue;
            }
            let data = Java263Data::open_version(&cache, version, Some(&jar), false, None).unwrap();
            let generator = data.generator(seed, Dimension::Overworld).unwrap();
            let origin = generator.generate(0, 0).unwrap();
            assert_eq!(
                slice_hash(&origin, 20, 30),
                hash_origin,
                "{name} chunk (0,0) slice 20..30"
            );
            let meadow = generator.generate(-47, 312).unwrap();
            let (min_y, max_y) = if name == "1.21.1" {
                (36, 45)
            } else if [
                "1.20.6", "1.20.4", "1.20.1", "1.19.4", "1.19.3", "1.19", "1.18.2",
            ]
            .contains(&name)
            {
                (38, 45)
            } else {
                (24, 45)
            };
            assert_eq!(
                slice_hash(&meadow, min_y, max_y),
                hash_meadow,
                "{name} chunk (-47,312) slice {min_y}..{max_y}"
            );
        }
    }

    #[test]
    fn broader_chunk_fixture_hashes_when_data_is_present() {
        let cache = default_cache_dir();
        let full_hash = |chunk: &ChunkData| -> u64 {
            let mut hash = 0xcbf29ce484222325u64;
            for y in chunk.min_y..chunk.min_y + chunk.height {
                for z in 0..16 {
                    for x in 0..16 {
                        let name = chunk.block_at(x, y, z).unwrap().name.as_str();
                        for byte in name
                            .as_bytes()
                            .iter()
                            .copied()
                            .chain(std::iter::once(b'\n'))
                        {
                            hash ^= byte as u64;
                            hash = hash.wrapping_mul(0x100000001b3);
                        }
                    }
                }
            }
            hash
        };
        let fixtures: [(&str, McVersion, &str, Dimension, i64, i64, u64); 22] = [
            (
                "26.3",
                McVersion::V26_3,
                "dasboot",
                Dimension::Overworld,
                0,
                0,
                0xbf4806a9aebcfc0b,
            ),
            (
                "26.3",
                McVersion::V26_3,
                "dasboot",
                Dimension::Overworld,
                -47,
                312,
                0xdfbbf8d8d644c8b9,
            ),
            (
                "26.3",
                McVersion::V26_3,
                "dasboot",
                Dimension::Overworld,
                -22,
                -61,
                0x30816ff7cba2276b,
            ),
            (
                "26.3",
                McVersion::V26_3,
                "dasboot",
                Dimension::Overworld,
                1,
                12,
                0x33c6fef04f37742d,
            ),
            (
                "26.3",
                McVersion::V26_3,
                "dasboot",
                Dimension::Overworld,
                8,
                83,
                0x6ce43cd51a1cea87,
            ),
            (
                "26.3",
                McVersion::V26_3,
                "dasboot",
                Dimension::Overworld,
                1,
                16,
                0x9e43b82b75bdb41e,
            ),
            (
                "26.3",
                McVersion::V26_3,
                "dasboot",
                Dimension::Overworld,
                25,
                188,
                0xe9f9b2f9f0504301,
            ),
            (
                "1.20.4",
                McVersion::V1_20_4,
                "dasboot",
                Dimension::Overworld,
                0,
                0,
                0x64f1cb809e59dee3,
            ),
            (
                "1.20.4",
                McVersion::V1_20_4,
                "dasboot",
                Dimension::Overworld,
                -47,
                312,
                0x73ffb1d251d2a0a6,
            ),
            (
                "1.20.4",
                McVersion::V1_20_4,
                "dasboot",
                Dimension::Overworld,
                -22,
                -61,
                0x304dc862971cef0c,
            ),
            (
                "1.20.4",
                McVersion::V1_20_4,
                "dasboot",
                Dimension::Overworld,
                1,
                12,
                0x9ec6bf650653e0a1,
            ),
            (
                "1.20.4",
                McVersion::V1_20_4,
                "dasboot",
                Dimension::Overworld,
                8,
                83,
                0xd66e9077a96dbf27,
            ),
            (
                "1.20.4",
                McVersion::V1_20_4,
                "dasboot",
                Dimension::Overworld,
                25,
                188,
                0x196ba6c307b589c7,
            ),
            (
                "26.3",
                McVersion::V26_3,
                "12345",
                Dimension::Nether,
                0,
                0,
                0x675c0cb046392c7e,
            ),
            (
                "26.3",
                McVersion::V26_3,
                "12345",
                Dimension::End,
                0,
                0,
                0x96a25d8febd68f74,
            ),
            (
                "1.20.4",
                McVersion::V1_20_4,
                "12345",
                Dimension::Nether,
                0,
                0,
                0xe9bfb14d08aa53ec,
            ),
            (
                "1.20.4",
                McVersion::V1_20_4,
                "12345",
                Dimension::End,
                0,
                0,
                0xdfd9dcd0d57c2325,
            ),
            (
                "26.3",
                McVersion::V26_3,
                "12345",
                Dimension::Overworld,
                0,
                0,
                0x8e01286a1f53820f,
            ),
            (
                "26.3",
                McVersion::V26_3,
                "12345",
                Dimension::Overworld,
                -1,
                -1,
                0xd2c593efbb988653,
            ),
            (
                "26.3",
                McVersion::V26_3,
                "12345",
                Dimension::Overworld,
                2,
                -2,
                0xcc12808bba4cd292,
            ),
            (
                "1.20.4",
                McVersion::V1_20_4,
                "12345",
                Dimension::Overworld,
                0,
                0,
                0xaaa0d2afeb897be1,
            ),
            (
                "1.20.4",
                McVersion::V1_20_4,
                "12345",
                Dimension::Overworld,
                -1,
                -1,
                0x482916706a14658f,
            ),
        ];
        let mut mismatches = Vec::new();
        for (name, version, seed_text, dimension, cx, cz, expected) in fixtures {
            let jar = cache.join(name).join(format!("server-{name}.jar"));
            if !jar.is_file() {
                continue;
            }
            let data = Java263Data::open_version(&cache, version, Some(&jar), false, None).unwrap();
            let seed = Seed::parse(mcseedr_core::Edition::Java, seed_text).unwrap();
            let generator = data.generator(seed, dimension).unwrap();
            let chunk = generator.generate(cx, cz).unwrap();
            let hash = full_hash(&chunk);
            eprintln!(
                "CHUNK FIXTURE version={name} seed={seed_text} dim={} chunk=({cx},{cz}) hash={hash:#018x}",
                dimension.id()
            );
            if expected != 0 && hash != expected {
                mismatches.push((name, seed_text, dimension.id(), cx, cz, hash, expected));
            }
        }
        assert!(mismatches.is_empty(), "{mismatches:?}");
    }

    #[test]
    fn bubble_columns_form_over_magma_when_data_is_present() {
        let cache = default_cache_dir();
        let jar = cache.join("1.21.10").join("server-1.21.10.jar");
        if !jar.is_file() {
            return;
        }
        let data = Java263Data::open_version(&cache, McVersion::V1_21_10, Some(&jar), false, None)
            .unwrap();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
        let chunk = generator.generate(0, 0).unwrap();
        let bubbles: usize = chunk
            .block_palette
            .iter()
            .enumerate()
            .filter(|(_, e)| e.name == "minecraft:bubble_column")
            .map(|(i, _)| chunk.blocks.iter().filter(|&&b| b as usize == i).count())
            .sum();
        assert!(bubbles >= 60, "only {bubbles} bubble columns");
        let block = chunk.block_at(7, 33, 11).unwrap();
        assert_eq!(block.name, "minecraft:bubble_column");
        let registry = BlockRegistry::for_version(McVersion::V1_21_10);
        assert_eq!(
            registry.get_property(BlockState(block.state), "drag"),
            Some("true")
        );
    }

    #[test]
    fn real_26_4_ice_features_when_data_is_present() {
        let cache = default_cache_dir();
        let jar = cache.join("26.4").join("server-26.4.jar");
        if !jar.is_file() {
            eprintln!(
                "skipping 26.4 ice feature check: {} not found",
                jar.display()
            );
            return;
        }
        let data =
            Java263Data::open_version(&cache, McVersion::V26_4, Some(&jar), false, None).unwrap();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
        let count = |chunk: &ChunkData, name: &str| -> usize {
            chunk
                .block_palette
                .iter()
                .enumerate()
                .filter(|(_, e)| e.name == name)
                .map(|(i, _)| chunk.blocks.iter().filter(|&&b| b as usize == i).count())
                .sum()
        };
        let chunk = generator.generate(-14, 284).unwrap();
        assert!(count(&chunk, "minecraft:brittle_ice") > 0);
        assert!(count(&chunk, "minecraft:packed_ice") > 0);
        let chunk = generator.generate(-22, 284).unwrap();
        let blocks = BlockRegistry::for_version(McVersion::V26_4);
        let icicle_states: Vec<String> = chunk
            .block_palette
            .iter()
            .filter(|e| e.name == "minecraft:icicle")
            .map(|e| blocks.describe(BlockState(e.state)))
            .collect();
        assert!(!icicle_states.is_empty());
        assert!(
            icicle_states
                .iter()
                .all(|state| state.contains("vertical_direction=down"))
        );
        assert!(
            icicle_states
                .iter()
                .any(|state| state.contains("attached=true"))
        );
        assert!(
            icicle_states
                .iter()
                .any(|state| state.contains("attached=false"))
        );
    }

    fn collect_biome_json_names<R: std::io::Read + std::io::Seek>(
        archive: &mut zip::ZipArchive<R>,
    ) -> Vec<String> {
        archive
            .file_names()
            .flatten()
            .filter(|name| {
                name.starts_with("data/minecraft/worldgen/biome/") && name.ends_with(".json")
            })
            .filter_map(|name| {
                name.rsplit('/')
                    .next()
                    .and_then(|file| file.strip_suffix(".json"))
                    .map(|stem| format!("minecraft:{stem}"))
            })
            .collect()
    }

    fn biome_json_names_in_jar(path: &std::path::Path) -> Vec<String> {
        use std::io::Read as _;
        let Ok(file) = std::fs::File::open(path) else {
            return Vec::new();
        };
        let Ok(mut archive) = zip::ZipArchive::new(file) else {
            return Vec::new();
        };
        let names = collect_biome_json_names(&mut archive);
        if !names.is_empty() {
            return names;
        }
        let inner = archive
            .file_names()
            .flatten()
            .find(|name| name.starts_with("META-INF/versions/") && name.ends_with(".jar"))
            .map(String::from);
        let Some(inner) = inner else {
            return Vec::new();
        };
        let mut bytes = Vec::new();
        if archive
            .by_name(&inner)
            .ok()
            .and_then(|mut entry| entry.read_to_end(&mut bytes).ok())
            .is_none()
        {
            return Vec::new();
        }
        let Ok(mut inner_archive) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else {
            return Vec::new();
        };
        collect_biome_json_names(&mut inner_archive)
    }

    fn generated_biome_json_names(version: McVersion) -> Vec<String> {
        let Some(bytes) = chunker_data::vanilla::generated_worldgen_bytes(version) else {
            return Vec::new();
        };
        let Ok(mut archive) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else {
            return Vec::new();
        };
        collect_biome_json_names(&mut archive)
    }

    fn cached_server_jar(
        cache: &std::path::Path,
        jars: &std::path::Path,
        version_id: &str,
    ) -> Option<(std::path::PathBuf, McVersion)> {
        for id in mcseedr_core::jar_version_ids(version_id) {
            let Some(version) = McVersion::parse(&id) else {
                continue;
            };
            for path in [
                cache.join(&id).join(format!("server-{id}.jar")),
                jars.join(&id).join(format!("server-{id}.jar")),
            ] {
                if path.is_file() {
                    return Some((path, version));
                }
            }
        }
        None
    }

    #[test]
    fn every_cached_terrain_version_loads_its_jar_biome_set() {
        let cache = default_cache_dir();
        let jars = mcseedr_core::cache::default_jars_dir();
        let mut checked = 0usize;
        for entry in mcseedr_core::for_edition(mcseedr_core::Edition::Java)
            .filter(|entry| entry.backend == "chunker-worldgen")
        {
            let Some((jar, version)) = cached_server_jar(&cache, &jars, entry.id) else {
                continue;
            };
            let mut expected = biome_json_names_in_jar(&jar);
            if expected.is_empty() {
                expected = generated_biome_json_names(version);
            }
            if expected.is_empty() {
                continue;
            }
            expected.sort();
            let data = Java263Data::open_version(&cache, version, Some(&jar), false, None).unwrap();
            let mut actual: Vec<String> = (0..data.biomes.len())
                .map(|index| {
                    data.biomes
                        .name(chunker_worldgen::biome::BiomeId(index as u16))
                        .to_string()
                })
                .collect();
            actual.sort();
            assert_eq!(
                actual,
                expected,
                "biome set mismatch for {} from {}",
                entry.id,
                jar.display()
            );
            checked += 1;
        }
        assert!(checked > 0, "no cached terrain server jars to audit");
    }

    fn audit_biome_entries_against_jar(version_id: &str) {
        let cache = default_cache_dir();
        let jars = mcseedr_core::cache::default_jars_dir();
        let Some((server, version)) = cached_server_jar(&cache, &jars, version_id) else {
            return;
        };
        let client = jars
            .join(version.id())
            .join(format!("client-{}.jar", version.id()));
        if !client.is_file() {
            return;
        }
        let Some(textures) = BlockTextures::load_from_client_jar(&client) else {
            return;
        };
        let data = Java263Data::open_version(
            &cache,
            version,
            Some(&server),
            false,
            Some(textures.clone()),
        )
        .unwrap();
        let seed = Seed::parse(mcseedr_core::Edition::Java, "dasboot").unwrap();
        let generator = data.generator(seed, Dimension::Overworld).unwrap();
        let mut found_plains = false;
        let mut found_swamp = false;
        let mut found_badlands = false;
        for index in 0..data.biomes.len() {
            let id = chunker_worldgen::biome::BiomeId(index as u16);
            let entry = generator.biome_entry(id);
            let parsed = data.biomes.data(id);
            assert_eq!(entry.name, data.biomes.name(id).to_string());
            let effects = parsed.json.get("effects");
            let override_color = |key: &str| {
                effects
                    .and_then(|effects| effects.get(key))
                    .and_then(parse_hex_color)
            };
            let climate = &parsed.climate;
            let default_grass = textures.grass_color(climate.temperature, climate.downfall);
            let default_foliage = textures.foliage_color(climate.temperature, climate.downfall);
            let default_dry = textures.dry_foliage_color(climate.temperature, climate.downfall);
            let modifier = effects
                .and_then(|effects| effects.get("grass_color_modifier"))
                .and_then(Value::as_str)
                .unwrap_or("none");
            let mut expected_grass = override_color("grass_color").unwrap_or(default_grass);
            if modifier == "dark_forest" {
                expected_grass = dark_forest_grass(expected_grass);
            }
            assert_eq!(entry.grass_tint, expected_grass, "grass {}", entry.name);
            assert_eq!(
                entry.foliage_tint,
                override_color("foliage_color").unwrap_or(default_foliage),
                "foliage {}",
                entry.name
            );
            assert_eq!(
                entry.dry_foliage_tint,
                override_color("dry_foliage_color").unwrap_or(default_dry),
                "dry foliage {}",
                entry.name
            );
            assert_eq!(
                entry.water_tint,
                override_color("water_color").unwrap_or([63, 118, 228]),
                "water {}",
                entry.name
            );
            assert_eq!(entry.swamp_grass, modifier == "swamp");
            if entry.name == "minecraft:plains" {
                found_plains = true;
                assert_eq!(entry.grass_tint, [145, 189, 89]);
            }
            if entry.name == "minecraft:swamp" {
                found_swamp = true;
                assert_eq!(entry.foliage_tint, [106, 112, 57]);
            }
            if entry.name == "minecraft:badlands" {
                found_badlands = true;
                assert_eq!(entry.grass_tint, [144, 129, 77]);
            }
        }
        assert!(found_plains && found_swamp && found_badlands);
    }

    #[test]
    fn biome_entries_match_jar_effects_and_colormaps() {
        audit_biome_entries_against_jar("26.3");
        audit_biome_entries_against_jar("1.20.1");
    }
    #[test]
    fn capture_reads_mooshroom_variant() {
        let mut tag = chunker_nbt::Compound::new();
        tag.insert("Type", 1i32);
        assert_eq!(
            parse_entity_look(&tag, "mooshroom", 0.0, 0.0, 0.0, 0.0, 255, 255).variant,
            1
        );
    }

    #[test]
    fn capture_reads_horse_marking_and_saddle() {
        let mut tag = chunker_nbt::Compound::new();
        tag.insert("Variant", 4i32 | (2i32 << 8));
        tag.insert("Saddle", true);
        let entity = parse_entity_look(&tag, "horse", 0.0, 0.0, 0.0, 0.0, 255, 255);
        assert_eq!(entity.variant, 4);
        assert_eq!(entity.marking, 2);
        assert!(entity.saddle());
    }

    #[test]
    fn capture_reads_llama_variant_strength_and_carpet() {
        let mut tag = chunker_nbt::Compound::new();
        tag.insert("Variant", 2i32);
        tag.insert("Strength", 4i32);
        let mut equipment = chunker_nbt::Compound::new();
        let mut stack = chunker_nbt::Compound::new();
        stack.insert("id", "minecraft:red_carpet");
        equipment.insert("body", stack);
        tag.insert("equipment", equipment);
        let entity = parse_entity_look(&tag, "trader_llama", 0.0, 0.0, 0.0, 0.0, 255, 255);
        assert_eq!(entity.variant, 2);
        assert_eq!(entity.strength, 4);
        assert_eq!(entity.equipment[6], 16 + 14);
    }

    #[test]
    fn capture_reads_sheep_colour_and_sheared() {
        let mut tag = chunker_nbt::Compound::new();
        tag.insert("Color", 12i32);
        tag.insert("Sheared", true);
        let entity = parse_entity_look(&tag, "sheep", 0.0, 0.0, 0.0, 0.0, 255, 255);
        assert_eq!(entity.color, 12);
        assert!(entity.sheared());
    }

    #[test]
    fn capture_reads_wolf_collar_and_tame() {
        let mut tag = chunker_nbt::Compound::new();
        tag.insert("CollarColor", 14i32);
        tag.insert("Tame", true);
        let collar = parse_collar(&tag);
        let entity = parse_entity_look(&tag, "wolf", 0.0, 0.0, 0.0, 0.0, 255, collar);
        assert_eq!(entity.collar, 14);
        assert!(entity.tame());
    }

    #[test]
    fn capture_reads_cat_variant_collar_and_tame() {
        let mut tag = chunker_nbt::Compound::new();
        tag.insert("variant", "minecraft:calico");
        tag.insert("CollarColor", 10i32);
        tag.insert("Tame", true);
        let collar = parse_collar(&tag);
        let entity = parse_entity_look(&tag, "cat", 0.0, 0.0, 0.0, 0.0, 255, collar);
        assert_eq!(entity.variant, 3);
        assert_eq!(entity.collar, 10);
        assert!(entity.tame());
    }

    #[test]
    fn capture_reads_fox_type() {
        let mut tag = chunker_nbt::Compound::new();
        tag.insert("Type", "snow");
        assert_eq!(
            parse_entity_look(&tag, "fox", 0.0, 0.0, 0.0, 0.0, 255, 255).variant,
            1
        );
    }

    #[test]
    fn capture_reads_panda_gene() {
        let mut tag = chunker_nbt::Compound::new();
        tag.insert("MainGene", 6i32);
        assert_eq!(
            parse_entity_look(&tag, "panda", 0.0, 0.0, 0.0, 0.0, 255, 255).variant,
            6
        );
    }

    #[test]
    fn capture_reads_rabbit_type() {
        let mut tag = chunker_nbt::Compound::new();
        tag.insert("RabbitType", 3i32);
        assert_eq!(
            parse_entity_look(&tag, "rabbit", 0.0, 0.0, 0.0, 0.0, 255, 255).variant,
            3
        );
    }

    #[test]
    fn capture_reads_parrot_colour() {
        let mut tag = chunker_nbt::Compound::new();
        tag.insert("Variant", 2i32);
        assert_eq!(
            parse_entity_look(&tag, "parrot", 0.0, 0.0, 0.0, 0.0, 255, 255).variant,
            2
        );
    }

    #[test]
    fn capture_reads_equipment_and_held_item() {
        let mut tag = chunker_nbt::Compound::new();
        let mut equipment = chunker_nbt::Compound::new();
        let mut axe = chunker_nbt::Compound::new();
        axe.insert("id", "minecraft:iron_axe");
        equipment.insert("mainhand", axe);
        let mut helmet = chunker_nbt::Compound::new();
        helmet.insert("id", "minecraft:iron_helmet");
        equipment.insert("head", helmet);
        tag.insert("equipment", equipment);
        let entity = parse_entity_look(&tag, "vindicator", 0.0, 0.0, 0.0, 0.0, 255, 255);
        assert_eq!(entity.equipment[4], 74);
        assert_eq!(entity.equipment[0], 1);
    }
}
