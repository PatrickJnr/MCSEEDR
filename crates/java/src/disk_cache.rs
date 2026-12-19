use crate::{BiomeEntry, BlockEntityEntry, BlockEntry, ChunkData, FluidKind, StructureLocation};
use mcseedr_core::{BlockModel, ChunkPos, Dimension, ModelQuad, Seed, SimpleEntity, StructureKind};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

pub const CHUNK_CACHE_REVISION: u32 = 8;
pub const DEFAULT_CHUNK_CACHE_BYTES: u64 = 512 * 1024 * 1024;
const MAGIC: &[u8; 4] = b"MCS1";
const FORMAT: u32 = 5;
const MAX_STRING: usize = 1 << 20;
const MAX_BLOCKS: usize = 4_000_000;
const MAX_PALETTE: usize = 65_536;
const MAX_MODELS: usize = 65_536;
const MAX_QUADS: usize = 1_000_000;
const MAX_ENTRIES: usize = 1_000_000;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChunkCacheStats {
    pub files: u64,
    pub bytes: u64,
}

#[derive(Clone, Debug)]
pub struct ChunkDiskCache {
    root: PathBuf,
    max_bytes: u64,
    ops: Arc<AtomicU64>,
}

fn fnv_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn fnv_u64(hash: u64, value: u64) -> u64 {
    fnv_bytes(hash, &value.to_le_bytes())
}

pub fn chunk_cache_key(
    version_id: &str,
    seed: Seed,
    dimension: Dimension,
    pos: ChunkPos,
    revision: u32,
    jar_fingerprint: u64,
) -> String {
    let dimension_tag = match dimension {
        Dimension::Overworld => 0u64,
        Dimension::Nether => 1,
        Dimension::End => 2,
    };
    let mut hash = 0xcbf29ce484222325u64;
    hash = fnv_bytes(hash, version_id.as_bytes());
    hash = fnv_bytes(hash, b"|");
    hash = fnv_u64(hash, seed.bits());
    hash = fnv_u64(hash, dimension_tag);
    hash = fnv_u64(hash, pos.x as u64);
    hash = fnv_u64(hash, pos.z as u64);
    hash = fnv_u64(hash, u64::from(revision));
    hash = fnv_bytes(hash, b"|");
    hash = fnv_u64(hash, jar_fingerprint);
    format!("{hash:016x}")
}

pub fn jar_fingerprint(path: &Path) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    hash = fnv_bytes(hash, path.to_string_lossy().as_bytes());
    if let Ok(metadata) = fs::metadata(path) {
        hash = fnv_u64(hash, metadata.len());
        if let Ok(modified) = metadata.modified()
            && let Ok(duration) = modified.duration_since(UNIX_EPOCH)
        {
            hash = fnv_u64(hash, duration.as_secs());
            hash = fnv_u64(hash, u64::from(duration.subsec_nanos()));
        }
    }
    hash
}

impl ChunkDiskCache {
    pub fn new(base_cache_dir: &Path, max_bytes: u64) -> Self {
        Self {
            root: base_cache_dir.join("chunk-cache"),
            max_bytes,
            ops: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path_for(&self, key: &str) -> PathBuf {
        let shard = key.get(0..2).unwrap_or("00");
        self.root.join(shard).join(format!("{key}.mcc"))
    }

    pub fn load(&self, key: &str) -> Option<ChunkData> {
        if !valid_cache_key(key) {
            return None;
        }
        let bytes = fs::read(self.path_for(key)).ok()?;
        decode_chunk_file(&bytes)
    }

    pub fn store(&self, key: &str, chunk: &ChunkData) {
        if !valid_cache_key(key) {
            return;
        }
        let bytes = encode_chunk_file(chunk);
        let path = self.path_for(key);
        let Some(parent) = path.parent() else {
            return;
        };
        if fs::create_dir_all(parent).is_err() {
            return;
        }
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp = parent.join(format!("{key}.{}.{}.tmp", std::process::id(), counter));
        if fs::write(&temp, &bytes).is_err() {
            let _ = fs::remove_file(&temp);
            return;
        }
        if fs::rename(&temp, &path).is_err() {
            let _ = fs::remove_file(&path);
            if fs::rename(&temp, &path).is_err() {
                let _ = fs::remove_file(&temp);
            }
        }
        if self.ops.fetch_add(1, Ordering::Relaxed) % 64 == 63 {
            let _ = self.trim();
        }
    }

    fn structure_path(&self, key: &str) -> PathBuf {
        let shard = key.get(0..2).unwrap_or("00");
        self.root.join(shard).join(format!("{key}.msc"))
    }

    pub fn load_structures(&self, key: &str) -> Option<Vec<StructureLocation>> {
        if !valid_cache_key(key) {
            return None;
        }
        let bytes = fs::read(self.structure_path(key)).ok()?;
        let mut reader = Reader::new(&bytes);
        if reader.take(4)? != MAGIC {
            return None;
        }
        if reader.u32()? != FORMAT || reader.u32()? != CHUNK_CACHE_REVISION {
            return None;
        }
        let len = reader.u64()? as usize;
        let checksum = reader.u64()?;
        if len > 64 * 1024 * 1024 {
            return None;
        }
        let payload = reader.take(len)?;
        if reader.offset != bytes.len() {
            return None;
        }
        if fnv_bytes(0xcbf29ce484222325u64, payload) != checksum {
            return None;
        }
        let mut input = Reader::new(payload);
        let count = input.len(MAX_ENTRIES)?;
        let mut locations = Vec::with_capacity(count.min(input.remaining() / 16));
        for _ in 0..count {
            let kind = StructureKind::parse(&input.string()?)?;
            let id = input.string()?;
            let x = input.i64()?;
            let y = input.i64()?;
            let z = input.i64()?;
            let distance = f64::from_bits(input.u64()?);
            if !distance.is_finite() || distance < 0.0 {
                return None;
            }
            locations.push(StructureLocation {
                kind,
                id,
                x,
                y,
                z,
                distance,
            });
        }
        if input.offset != payload.len() {
            return None;
        }
        Some(locations)
    }

    pub fn store_structures(&self, key: &str, locations: &[StructureLocation]) {
        if !valid_cache_key(key) {
            return;
        }
        let mut payload = Writer::new();
        payload.u32(locations.len().min(u32::MAX as usize) as u32);
        for location in locations.iter().take(u32::MAX as usize) {
            payload.string(location.kind.id());
            payload.string(&location.id);
            payload.i64(location.x);
            payload.i64(location.y);
            payload.i64(location.z);
            payload.u64(location.distance.to_bits());
        }
        let checksum = fnv_bytes(0xcbf29ce484222325u64, &payload.bytes);
        let mut bytes = Vec::with_capacity(payload.bytes.len() + 28);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&FORMAT.to_le_bytes());
        bytes.extend_from_slice(&CHUNK_CACHE_REVISION.to_le_bytes());
        bytes.extend_from_slice(&(payload.bytes.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&checksum.to_le_bytes());
        bytes.extend_from_slice(&payload.bytes);
        let path = self.structure_path(key);
        let Some(parent) = path.parent() else {
            return;
        };
        if fs::create_dir_all(parent).is_err() {
            return;
        }
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp = parent.join(format!("{key}.{}.{}.tmp", std::process::id(), counter));
        if fs::write(&temp, &bytes).is_err() {
            let _ = fs::remove_file(&temp);
            return;
        }
        if fs::rename(&temp, &path).is_err() {
            let _ = fs::remove_file(&path);
            if fs::rename(&temp, &path).is_err() {
                let _ = fs::remove_file(&temp);
            }
        }
        if self.ops.fetch_add(1, Ordering::Relaxed) % 64 == 63 {
            let _ = self.trim();
        }
    }

    pub fn clear(&self) -> std::io::Result<()> {
        match fs::remove_dir_all(&self.root) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        }
    }

    pub fn stats(&self) -> ChunkCacheStats {
        let mut stats = ChunkCacheStats::default();
        let Ok(shards) = fs::read_dir(&self.root) else {
            return stats;
        };
        for shard in shards.flatten() {
            let Ok(files) = fs::read_dir(shard.path()) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                if !matches!(
                    path.extension().and_then(|value| value.to_str()),
                    Some("mcc") | Some("msc")
                ) {
                    continue;
                }
                if let Ok(metadata) = file.metadata() {
                    stats.files += 1;
                    stats.bytes = stats.bytes.saturating_add(metadata.len());
                }
            }
        }
        stats
    }

    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    pub fn prune_stale(&self) -> ChunkCacheStats {
        let mut removed = ChunkCacheStats::default();
        let Ok(shards) = fs::read_dir(&self.root) else {
            return removed;
        };
        for shard in shards.flatten() {
            let Ok(files) = fs::read_dir(shard.path()) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                let extension = path.extension().and_then(|value| value.to_str());
                let stale = match extension {
                    Some("tmp") => true,
                    Some("mcc") | Some("msc") => {
                        let Ok(bytes) = fs::read(&path) else {
                            continue;
                        };
                        let mut reader = Reader::new(&bytes);
                        reader.take(4) != Some(MAGIC.as_slice())
                            || reader.u32() != Some(FORMAT)
                            || reader.u32() != Some(CHUNK_CACHE_REVISION)
                    }
                    _ => false,
                };
                if !stale {
                    continue;
                }
                let size = file.metadata().map(|value| value.len()).unwrap_or(0);
                if fs::remove_file(&path).is_ok() {
                    removed.files += 1;
                    removed.bytes = removed.bytes.saturating_add(size);
                }
            }
        }
        removed
    }

    pub fn trim(&self) -> ChunkCacheStats {
        let _ = self.prune_stale();
        let mut entries: Vec<(std::time::SystemTime, u64, PathBuf)> = Vec::new();
        let mut total = 0u64;
        let Ok(shards) = fs::read_dir(&self.root) else {
            return ChunkCacheStats::default();
        };
        for shard in shards.flatten() {
            let Ok(files) = fs::read_dir(shard.path()) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                if !matches!(
                    path.extension().and_then(|value| value.to_str()),
                    Some("mcc") | Some("msc")
                ) {
                    continue;
                }
                let Ok(metadata) = file.metadata() else {
                    continue;
                };
                let modified = metadata.modified().unwrap_or(UNIX_EPOCH);
                total = total.saturating_add(metadata.len());
                entries.push((modified, metadata.len(), path));
            }
        }
        if total > self.max_bytes {
            entries.sort_by_key(|entry| entry.0);
            for (_, size, path) in entries {
                if total <= self.max_bytes {
                    break;
                }
                if fs::remove_file(&path).is_ok() {
                    total = total.saturating_sub(size);
                }
            }
        }
        self.stats()
    }
}

pub struct StructureCacheRequest<'a> {
    pub version_id: &'a str,
    pub seed: Seed,
    pub dimension: Dimension,
    pub kind: &'a str,
    pub center: [f64; 2],
    pub radius: f64,
    pub min_distance: f64,
    pub limit: usize,
    pub revision: u32,
    pub jar_fingerprint: u64,
}

pub fn structure_cache_key(request: &StructureCacheRequest) -> String {
    let dimension_tag = match request.dimension {
        Dimension::Overworld => 0u64,
        Dimension::Nether => 1,
        Dimension::End => 2,
    };
    let mut hash = 0xcbf29ce484222325u64;
    hash = fnv_bytes(hash, request.version_id.as_bytes());
    hash = fnv_bytes(hash, b"|");
    hash = fnv_bytes(hash, request.kind.as_bytes());
    hash = fnv_u64(hash, request.seed.bits());
    hash = fnv_u64(hash, dimension_tag);
    hash = fnv_u64(hash, request.center[0].to_bits());
    hash = fnv_u64(hash, request.center[1].to_bits());
    hash = fnv_u64(hash, request.radius.to_bits());
    hash = fnv_u64(hash, request.min_distance.to_bits());
    hash = fnv_u64(hash, request.limit as u64);
    hash = fnv_u64(hash, u64::from(request.revision));
    hash = fnv_u64(hash, request.jar_fingerprint);
    format!("{hash:016x}")
}

fn valid_cache_key(key: &str) -> bool {
    key.len() == 16 && key.bytes().all(|byte| byte.is_ascii_hexdigit())
}

struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    fn bool(&mut self, value: bool) {
        self.u8(u8::from(value));
    }

    fn u16(&mut self, value: u16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn i16(&mut self, value: i16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn i32(&mut self, value: i32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn i64(&mut self, value: i64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn f32(&mut self, value: f32) {
        self.u32(value.to_bits());
    }

    fn string(&mut self, value: &str) {
        self.u32(value.len() as u32);
        self.bytes.extend_from_slice(value.as_bytes());
    }

    fn rgb(&mut self, value: [u8; 3]) {
        self.bytes.extend_from_slice(&value);
    }

    fn fluid(&mut self, value: FluidKind) {
        self.u8(match value {
            FluidKind::None => 0,
            FluidKind::Water => 1,
            FluidKind::Lava => 2,
        });
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.offset.checked_add(len)?;
        let slice = self.bytes.get(self.offset..end)?;
        self.offset = end;
        Some(slice)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn bool(&mut self) -> Option<bool> {
        match self.u8()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    fn i16(&mut self) -> Option<i16> {
        Some(i16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_bits(self.u32()?))
    }

    fn len(&mut self, limit: usize) -> Option<usize> {
        let len = self.u32()? as usize;
        if len > limit {
            return None;
        }
        Some(len)
    }

    fn string(&mut self) -> Option<String> {
        let len = self.len(MAX_STRING)?;
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).ok()
    }

    fn rgb(&mut self) -> Option<[u8; 3]> {
        let bytes = self.take(3)?;
        Some([bytes[0], bytes[1], bytes[2]])
    }

    fn fluid(&mut self) -> Option<FluidKind> {
        match self.u8()? {
            0 => Some(FluidKind::None),
            1 => Some(FluidKind::Water),
            2 => Some(FluidKind::Lava),
            _ => None,
        }
    }
}

fn encode_chunk(chunk: &ChunkData) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.i64(chunk.position.x);
    writer.i64(chunk.position.z);
    writer.u8(match chunk.dimension {
        Dimension::Overworld => 0,
        Dimension::Nether => 1,
        Dimension::End => 2,
    });
    writer.i32(chunk.min_y);
    writer.i32(chunk.height);
    writer.u32(chunk.blocks.len() as u32);
    for value in &chunk.blocks {
        writer.u16(*value);
    }
    writer.u32(chunk.block_palette.len() as u32);
    for block in &chunk.block_palette {
        writer.u16(block.state);
        writer.string(&block.name);
        writer.rgb(block.color);
        writer.bool(block.air);
        writer.bool(block.opaque);
        writer.bool(block.full_cube);
        writer.fluid(block.fluid);
        for tile in block.face_tiles {
            writer.u16(tile);
        }
        writer.u16(block.plant_tile);
        writer.bool(block.cactus);
        writer.u16(block.model_id);
        writer.bool(block.waterlogged);
        writer.u8(block.emission);
        writer.u16(block.fluid_tile);
        writer.u8(block.layer);
        writer.u8(block.tint_kind);
        writer.rgb(block.fixed_tint);
    }
    writer.u32(chunk.biome_quarts.len() as u32);
    for value in &chunk.biome_quarts {
        writer.u16(*value);
    }
    writer.u32(chunk.biome_palette.len() as u32);
    for biome in &chunk.biome_palette {
        writer.i32(biome.registry_id);
        writer.string(&biome.name);
        writer.rgb(biome.grass_tint);
        writer.rgb(biome.foliage_tint);
        writer.rgb(biome.dry_foliage_tint);
        writer.rgb(biome.water_tint);
        writer.bool(biome.swamp_grass);
    }
    writer.u32(chunk.surface_heights.len() as u32);
    for value in &chunk.surface_heights {
        writer.i32(*value);
    }
    writer.u32(chunk.models.len() as u32);
    for model in &chunk.models {
        writer.u32(model.quads.len() as u32);
        for quad in &model.quads {
            for corner in quad.corners {
                for value in corner {
                    writer.f32(value);
                }
            }
            writer.u16(quad.tile);
            for uv in quad.uv {
                writer.f32(uv[0]);
                writer.f32(uv[1]);
            }
            writer.f32(quad.shade);
            writer.u8(quad.anim);
            writer.u8(quad.tint_index as u8);
            writer.bool(quad.translucent);
            writer.i16(quad.entity_slot);
        }
    }
    writer.u32(chunk.block_entities.len() as u32);
    for entity in &chunk.block_entities {
        writer.i32(entity.x);
        writer.i32(entity.y);
        writer.i32(entity.z);
        writer.string(&entity.kind);
    }
    writer.u32(chunk.entities.len() as u32);
    for entity in &chunk.entities {
        writer.string(&entity.kind);
        writer.f32(entity.x);
        writer.f32(entity.y);
        writer.f32(entity.z);
        writer.f32(entity.yaw);
        writer.u8(entity.biome);
        writer.u8(entity.collar);
    }
    writer.bytes
}

fn decode_chunk(bytes: &[u8]) -> Option<ChunkData> {
    let mut reader = Reader::new(bytes);
    let x = reader.i64()?;
    let z = reader.i64()?;
    let dimension = match reader.u8()? {
        0 => Dimension::Overworld,
        1 => Dimension::Nether,
        2 => Dimension::End,
        _ => return None,
    };
    let min_y = reader.i32()?;
    let height = reader.i32()?;
    if !(0..=1024).contains(&height) {
        return None;
    }
    let blocks_len = reader.len(MAX_BLOCKS)?;
    let mut blocks = Vec::with_capacity(blocks_len.min(reader.remaining() / 2));
    for _ in 0..blocks_len {
        blocks.push(reader.u16()?);
    }
    let palette_len = reader.len(MAX_PALETTE)?;
    if palette_len == 0 && blocks_len > 0 {
        return None;
    }
    let mut block_palette = Vec::with_capacity(palette_len.min(reader.remaining() / 8));
    for _ in 0..palette_len {
        let state = reader.u16()?;
        let name = reader.string()?;
        let color = reader.rgb()?;
        let air = reader.bool()?;
        let opaque = reader.bool()?;
        let full_cube = reader.bool()?;
        let fluid = reader.fluid()?;
        let mut face_tiles = [0u16; 6];
        for tile in &mut face_tiles {
            *tile = reader.u16()?;
        }
        let plant_tile = reader.u16()?;
        let cactus = reader.bool()?;
        let model_id = reader.u16()?;
        let waterlogged = reader.bool()?;
        let emission = reader.u8()?;
        let fluid_tile = reader.u16()?;
        let layer = reader.u8()?;
        let tint_kind = reader.u8()?;
        let fixed_tint = reader.rgb()?;
        block_palette.push(BlockEntry {
            state,
            name,
            color,
            air,
            opaque,
            full_cube,
            fluid,
            face_tiles,
            plant_tile,
            cactus,
            model_id,
            waterlogged,
            emission,
            fluid_tile,
            layer,
            tint_kind,
            fixed_tint,
        });
    }
    if blocks
        .iter()
        .any(|index| *index as usize >= block_palette.len())
    {
        return None;
    }
    let quarts_len = reader.len(MAX_BLOCKS)?;
    let mut biome_quarts = Vec::with_capacity(quarts_len.min(reader.remaining() / 2));
    for _ in 0..quarts_len {
        biome_quarts.push(reader.u16()?);
    }
    let biomes_len = reader.len(MAX_PALETTE)?;
    if biomes_len == 0 && quarts_len > 0 {
        return None;
    }
    let mut biome_palette = Vec::with_capacity(biomes_len.min(reader.remaining() / 16));
    for _ in 0..biomes_len {
        let registry_id = reader.i32()?;
        let name = reader.string()?;
        let grass_tint = reader.rgb()?;
        let foliage_tint = reader.rgb()?;
        let dry_foliage_tint = reader.rgb()?;
        let water_tint = reader.rgb()?;
        let swamp_grass = reader.bool()?;
        biome_palette.push(BiomeEntry {
            registry_id,
            name,
            grass_tint,
            foliage_tint,
            dry_foliage_tint,
            water_tint,
            swamp_grass,
        });
    }
    if biome_quarts
        .iter()
        .any(|index| *index as usize >= biome_palette.len())
    {
        return None;
    }
    let heights_len = reader.len(4096)?;
    let mut surface_heights = Vec::with_capacity(heights_len.min(reader.remaining() / 4));
    for _ in 0..heights_len {
        surface_heights.push(reader.i32()?);
    }
    let models_len = reader.len(MAX_MODELS)?;
    let mut models = Vec::with_capacity(models_len.min(reader.remaining() / 4));
    for _ in 0..models_len {
        let quad_count = reader.len(MAX_QUADS)?;
        let mut quads = Vec::with_capacity(quad_count.min(reader.remaining() / 64));
        for _ in 0..quad_count {
            let mut corners = [[0.0f32; 3]; 4];
            for corner in &mut corners {
                for value in corner {
                    *value = reader.f32()?;
                    if !value.is_finite() {
                        return None;
                    }
                }
            }
            let tile = reader.u16()?;
            let mut uv = [[0.0f32; 2]; 4];
            for pair in &mut uv {
                pair[0] = reader.f32()?;
                pair[1] = reader.f32()?;
                if !pair[0].is_finite() || !pair[1].is_finite() {
                    return None;
                }
            }
            let shade = reader.f32()?;
            if !shade.is_finite() {
                return None;
            }
            let anim = reader.u8()?;
            let tint_index = reader.u8()? as i8;
            let translucent = reader.bool()?;
            let entity_slot = reader.i16()?;
            quads.push(ModelQuad {
                corners,
                tile,
                uv,
                shade,
                anim,
                tint_index,
                translucent,
                entity_slot,
            });
        }
        models.push(Arc::new(BlockModel { quads }));
    }
    let block_entities_len = reader.len(MAX_ENTRIES)?;
    let mut block_entities = Vec::with_capacity(block_entities_len.min(reader.remaining() / 12));
    for _ in 0..block_entities_len {
        let bx = reader.i32()?;
        let by = reader.i32()?;
        let bz = reader.i32()?;
        let kind = reader.string()?;
        block_entities.push(BlockEntityEntry {
            x: bx,
            y: by,
            z: bz,
            kind,
        });
    }
    let entities_len = reader.len(MAX_ENTRIES)?;
    let mut entities = Vec::with_capacity(entities_len.min(reader.remaining() / 20));
    for _ in 0..entities_len {
        let kind = reader.string()?;
        let ex = reader.f32()?;
        let ey = reader.f32()?;
        let ez = reader.f32()?;
        let yaw = reader.f32()?;
        let biome = reader.u8()?;
        let collar = reader.u8()?;
        if !ex.is_finite() || !ey.is_finite() || !ez.is_finite() || !yaw.is_finite() {
            return None;
        }
        entities.push(SimpleEntity {
            kind,
            x: ex,
            y: ey,
            z: ez,
            yaw,
            biome,
            collar,
        });
    }
    if reader.offset != bytes.len() {
        return None;
    }
    Some(ChunkData {
        position: ChunkPos::new(x, z),
        dimension,
        min_y,
        height,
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

fn encode_chunk_file(chunk: &ChunkData) -> Vec<u8> {
    let payload = encode_chunk(chunk);
    let checksum = fnv_bytes(0xcbf29ce484222325u64, &payload);
    let mut bytes = Vec::with_capacity(payload.len() + 28);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&FORMAT.to_le_bytes());
    bytes.extend_from_slice(&CHUNK_CACHE_REVISION.to_le_bytes());
    bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    bytes.extend_from_slice(&checksum.to_le_bytes());
    bytes.extend_from_slice(&payload);
    bytes
}

fn decode_chunk_file(bytes: &[u8]) -> Option<ChunkData> {
    let mut reader = Reader::new(bytes);
    if reader.take(4)? != MAGIC {
        return None;
    }
    if reader.u32()? != FORMAT || reader.u32()? != CHUNK_CACHE_REVISION {
        return None;
    }
    let len = reader.u64()? as usize;
    let checksum = reader.u64()?;
    if len > 256 * 1024 * 1024 {
        return None;
    }
    let payload = reader.take(len)?;
    if reader.offset != bytes.len() {
        return None;
    }
    if fnv_bytes(0xcbf29ce484222325u64, payload) != checksum {
        return None;
    }
    decode_chunk(payload)
}
#[cfg(test)]
mod round34_cache_tests {
    use super::*;
    use mcseedr_core::{Dimension, Edition, Seed, StructureKind};

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mcseedr-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn old_revision_entries_prune_and_tmp_files_go() {
        let root = temp_root("cache-prune");
        let cache = ChunkDiskCache::new(&root, 1_000_000);
        let shard = cache.root().join("ff");
        fs::create_dir_all(&shard).unwrap();
        let stale = shard.join("ffold.mcc");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&FORMAT.to_le_bytes());
        bytes.extend_from_slice(&(CHUNK_CACHE_REVISION - 1).to_le_bytes());
        bytes.extend_from_slice(&0u64.to_le_bytes());
        bytes.extend_from_slice(&0u64.to_le_bytes());
        fs::write(&stale, &bytes).unwrap();
        fs::write(shard.join("fftmp.tmp"), [7u8; 32]).unwrap();
        let removed = cache.prune_stale();
        assert_eq!(removed.files, 2);
        assert_eq!(removed.bytes, bytes.len() as u64 + 32);
        assert!(!stale.exists());
        assert!(!shard.join("fftmp.tmp").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn total_cap_holds_oldest_first_and_clear_works() {
        let root = temp_root("cache-cap");
        let cache = ChunkDiskCache::new(&root, 700);
        let seed = Seed::parse(Edition::Java, "dasboot").unwrap();
        let locations = vec![StructureLocation {
            kind: StructureKind::Village,
            id: "village_plains".to_string(),
            x: 128,
            y: 64,
            z: -64,
            distance: 143.108,
        }];
        for index in 0..8 {
            let request = StructureCacheRequest {
                version_id: "26.3",
                seed,
                dimension: Dimension::Overworld,
                kind: "village",
                center: [index as f64 * 100.0, 0.0],
                radius: 1500.0,
                min_distance: 0.0,
                limit: 10,
                revision: CHUNK_CACHE_REVISION,
                jar_fingerprint: 7,
            };
            let key = structure_cache_key(&request);
            cache.store_structures(&key, &locations);
            thread_sleep();
        }
        assert!(cache.stats().bytes > 700);
        let trimmed = cache.trim();
        assert!(trimmed.bytes <= 700);
        assert!(trimmed.files >= 1);
        cache.clear().unwrap();
        assert_eq!(cache.stats().files, 0);
        let _ = fs::remove_dir_all(&root);
    }

    fn thread_sleep() {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }

    #[test]
    fn invalid_cache_keys_are_rejected() {
        assert!(valid_cache_key("0123456789abcdef"));
        assert!(valid_cache_key("ABCDEF0123456789"));
        assert!(!valid_cache_key("../0123456789abcd"));
        assert!(!valid_cache_key("0123456789abcde"));
        assert!(!valid_cache_key("0123456789abcdef0"));
        assert!(!valid_cache_key("0123456789abcdeg"));
        let root = temp_root("cache-keys");
        let cache = ChunkDiskCache::new(&root, 1_000_000);
        assert!(cache.load("../../outside").is_none());
        assert!(cache.load_structures("../../outside").is_none());
        let _ = fs::remove_dir_all(&root);
    }
}
