use crate::{BiomeEntry, BlockEntityEntry, BlockEntry, ChunkData, FluidKind, StructureLocation};
use mcseedr_core::cache::{CacheSize, remove_folder};
use mcseedr_core::{
    BannerInfo, BannerPattern, BlockModel, BlockTraits, ChunkPos, Dimension, ModelOffset,
    ModelQuad, NO_FACE, Seed, SimpleEntity, StructureKind,
};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

pub const CHUNK_CACHE_REVISION: u32 = 19;
pub const DEFAULT_CHUNK_CACHE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAGIC: &[u8; 4] = b"MCS1";
const FORMAT: u32 = 6;
const MAX_PAYLOAD: u64 = 256 << 20;
const HASH_START: u64 = 0xcbf29ce484222325;
const OBSOLETE_FOLDERS: [&str; 3] = ["atlas-cache", "entity-captures", "mesh-cache"];
const MAX_STRING: usize = 1 << 20;
const MAX_BLOCKS: usize = 4_000_000;
const MAX_PALETTE: usize = 65_536;
const MAX_MODELS: usize = 65_536;
const MAX_QUADS: usize = 1_000_000;
const MAX_ENTRIES: usize = 1_000_000;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug)]
pub struct ChunkDiskCache {
    root: PathBuf,
    max_bytes: u64,
    ops: Arc<AtomicU64>,
    trim_lock: Arc<Mutex<()>>,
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
    let mut hash = HASH_START;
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
    let mut hash = HASH_START;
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

fn header() -> [u8; 12] {
    let mut header = [0; 12];
    header[..4].copy_from_slice(MAGIC);
    header[4..8].copy_from_slice(&FORMAT.to_le_bytes());
    header[8..].copy_from_slice(&CHUNK_CACHE_REVISION.to_le_bytes());
    header
}

fn unseal(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut reader = Reader::new(bytes.strip_prefix(&header())?);
    let len = reader.u64().filter(|len| *len <= MAX_PAYLOAD)?;
    let checksum = reader.u64()?;
    let packed = reader.take(reader.remaining())?;
    if fnv_bytes(HASH_START, packed) != checksum {
        return None;
    }
    let payload = lz4_flex::block::decompress(packed, len as usize).ok()?;
    (payload.len() as u64 == len).then_some(payload)
}

fn is_cache_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "mcc" || extension == "msc")
}

fn is_stale(path: &Path) -> bool {
    if path.extension().is_some_and(|extension| extension == "tmp") {
        return true;
    }
    let mut start = [0; 12];
    is_cache_file(path)
        && fs::File::open(path)
            .is_ok_and(|mut file| file.read_exact(&mut start).is_err() || start != header())
}

impl ChunkDiskCache {
    pub fn new(base_cache_dir: &Path, max_bytes: u64) -> Self {
        Self {
            root: base_cache_dir.join("chunk-cache"),
            max_bytes,
            ops: Arc::new(AtomicU64::new(0)),
            trim_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    fn path_for(&self, key: &str, extension: &str) -> Option<PathBuf> {
        let valid = key.len() == 16 && key.bytes().all(|byte| byte.is_ascii_hexdigit());
        valid.then(|| self.root.join(&key[..2]).join(format!("{key}.{extension}")))
    }

    fn write(&self, key: &str, extension: &str, payload: &[u8]) {
        let Some(path) = self.path_for(key, extension) else {
            return;
        };
        let packed = lz4_flex::block::compress(payload);
        let mut bytes = Vec::with_capacity(packed.len() + 28);
        bytes.extend_from_slice(&header());
        bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&fnv_bytes(HASH_START, &packed).to_le_bytes());
        bytes.extend_from_slice(&packed);
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp = path.with_extension(format!("{}.{counter}.tmp", std::process::id()));
        let _ = fs::create_dir_all(path.parent().unwrap_or(&self.root));
        if fs::write(&temp, &bytes).is_err() || fs::rename(&temp, &path).is_err() {
            let _ = fs::remove_file(&temp);
            return;
        }
        if self.ops.fetch_add(1, Ordering::Relaxed) % 256 == 255 {
            self.trim();
        }
    }

    pub fn load(&self, key: &str) -> Option<ChunkData> {
        let bytes = fs::read(self.path_for(key, "mcc")?).ok()?;
        decode_chunk(&unseal(&bytes)?)
    }

    pub fn store(&self, key: &str, chunk: &ChunkData) {
        self.write(key, "mcc", &encode_chunk(chunk));
    }

    pub fn load_structures(&self, key: &str) -> Option<Vec<StructureLocation>> {
        let bytes = fs::read(self.path_for(key, "msc")?).ok()?;
        let payload = unseal(&bytes)?;
        let mut input = Reader::new(&payload);
        let count = input.len(MAX_ENTRIES)?;
        let mut locations = Vec::with_capacity(count.min(input.remaining() / 16));
        for _ in 0..count {
            locations.push(StructureLocation {
                kind: StructureKind::parse(&input.string()?)?,
                id: input.string()?,
                x: input.i64()?,
                y: input.i64()?,
                z: input.i64()?,
                distance: Some(f64::from_bits(input.u64()?))
                    .filter(|distance| distance.is_finite() && *distance >= 0.0)?,
            });
        }
        (input.remaining() == 0).then_some(locations)
    }

    pub fn store_structures(&self, key: &str, locations: &[StructureLocation]) {
        let mut payload = Writer::new();
        payload.u32(locations.len() as u32);
        for location in locations {
            payload.string(location.kind.id());
            payload.string(&location.id);
            payload.i64(location.x);
            payload.i64(location.y);
            payload.i64(location.z);
            payload.u64(location.distance.to_bits());
        }
        self.write(key, "msc", &payload.bytes);
    }

    fn files(&self) -> impl Iterator<Item = (PathBuf, fs::Metadata)> {
        fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|shard| fs::read_dir(shard.path()).ok())
            .flatten()
            .flatten()
            .filter_map(|file| Some((file.path(), file.metadata().ok()?)))
    }

    pub fn stats(&self) -> CacheSize {
        let mut size = CacheSize::default();
        for (_, metadata) in self.files().filter(|(path, _)| is_cache_file(path)) {
            size.files += 1;
            size.bytes += metadata.len();
        }
        size
    }

    pub fn prune_stale(&self) -> CacheSize {
        let mut removed = CacheSize::default();
        for (path, metadata) in self.files() {
            if is_stale(&path) && fs::remove_file(&path).is_ok() {
                removed.files += 1;
                removed.bytes += metadata.len();
            }
        }
        for name in OBSOLETE_FOLDERS {
            removed += remove_folder(&self.root.with_file_name(name));
        }
        removed
    }

    pub fn trim(&self) -> CacheSize {
        let _guard = self
            .trim_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut files: Vec<_> = self
            .files()
            .filter(|(path, _)| is_cache_file(path))
            .map(|(path, metadata)| {
                let modified = metadata.modified().unwrap_or(UNIX_EPOCH);
                (modified, metadata.len(), path)
            })
            .collect();
        files.sort();
        let mut left = CacheSize {
            files: files.len() as u64,
            bytes: files.iter().map(|(_, bytes, _)| bytes).sum(),
        };
        for (_, bytes, path) in files {
            if left.bytes <= self.max_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                left.files -= 1;
                left.bytes -= bytes;
            }
        }
        left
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
    let mut hash = HASH_START;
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

const MODEL_OFFSETS: [ModelOffset; 5] = [
    ModelOffset::None,
    ModelOffset::Flat,
    ModelOffset::FlatHalf,
    ModelOffset::Tall,
    ModelOffset::TallHalf,
];

fn encode_quads(writer: &mut Writer, quads: &[ModelQuad]) {
    writer.u32(quads.len() as u32);
    for quad in quads {
        for value in quad
            .corners
            .as_flattened()
            .iter()
            .chain(quad.uv.as_flattened())
        {
            writer.f32(*value);
        }
        writer.u16(quad.tile);
        writer.f32(quad.shade);
        writer.u8(quad.dir);
        writer.u8(quad.cull);
        writer.u8(quad.emission);
        writer.u8(quad.tint_index as u8);
        writer.bool(quad.translucent);
        writer.i16(quad.entity_slot);
    }
}

fn decode_quads(reader: &mut Reader) -> Option<Vec<ModelQuad>> {
    let count = reader.len(MAX_QUADS)?;
    let mut quads = Vec::with_capacity(count.min(reader.remaining() / 64));
    for _ in 0..count {
        let mut quad = ModelQuad::default();
        for value in quad
            .corners
            .as_flattened_mut()
            .iter_mut()
            .chain(quad.uv.as_flattened_mut())
        {
            *value = reader.f32().filter(|value| value.is_finite())?;
        }
        quad.tile = reader.u16()?;
        quad.shade = reader.f32().filter(|shade| shade.is_finite())?;
        quad.dir = reader.u8().filter(|dir| *dir < NO_FACE)?;
        quad.cull = reader.u8().filter(|cull| *cull <= NO_FACE)?;
        quad.emission = reader.u8()?;
        quad.tint_index = reader.u8()? as i8;
        quad.translucent = reader.bool()?;
        quad.entity_slot = reader.i16()?;
        quads.push(quad);
    }
    Some(quads)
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
        writer.u8(block.tinted);
        writer.u16(block.overlay_tile);
        writer.u16(block.plant_tile);
        writer.bool(block.cactus);
        writer.u16(block.model_id);
        writer.bool(block.waterlogged);
        writer.u8(block.emission);
        writer.u16(block.fluid_tile);
        writer.u8(block.layer);
        writer.u8(block.tint_kind);
        writer.rgb(block.fixed_tint);
        let traits = block.traits;
        writer.u8(traits.occlusion);
        writer.u8(traits.dampening);
        writer.u8(traits.fluid_level);
        writer.u8(traits.flags);
        writer.u16(traits.skip);
        writer.u8(MODEL_OFFSETS
            .iter()
            .position(|offset| *offset == traits.offset)
            .unwrap_or(0) as u8);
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
        writer.bool(model.multipart);
        writer.bool(model.ambient_occlusion);
        encode_quads(&mut writer, &model.quads);
        writer.u32(model.parts.len() as u32);
        for options in &model.parts {
            writer.u32(options.len() as u32);
            for (weight, quads) in options {
                writer.u32(*weight);
                encode_quads(&mut writer, quads);
            }
        }
    }
    writer.u32(chunk.block_entities.len() as u32);
    for entity in &chunk.block_entities {
        writer.i32(entity.x);
        writer.i32(entity.y);
        writer.i32(entity.z);
        writer.string(&entity.kind);
        writer.bool(entity.banner.is_some());
        if let Some(banner) = &entity.banner {
            writer.u8(banner.base);
            writer.bool(banner.wall);
            writer.u8(banner.facing);
            writer.u8(banner.rotation);
            writer.u32(banner.patterns.len() as u32);
            for pattern in &banner.patterns {
                writer.u8(pattern.pattern);
                writer.u8(pattern.color);
            }
        }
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
        writer.u8(entity.variant);
        writer.u8(entity.marking);
        writer.u8(entity.color);
        writer.u8(entity.flags);
        writer.u8(entity.strength);
        for item in entity.equipment {
            writer.u8(item);
        }
        for item in entity.held_items {
            writer.u32(item);
        }
        for item in entity.held_use {
            writer.f32(item);
        }
        for item in entity.held_charge {
            writer.u8(item);
        }
        writer.u32(entity.carried);
        writer.f32(entity.age);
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
        let tinted = reader.u8()?;
        let overlay_tile = reader.u16()?;
        let plant_tile = reader.u16()?;
        let cactus = reader.bool()?;
        let model_id = reader.u16()?;
        let waterlogged = reader.bool()?;
        let emission = reader.u8()?;
        let fluid_tile = reader.u16()?;
        let layer = reader.u8()?;
        let tint_kind = reader.u8()?;
        let fixed_tint = reader.rgb()?;
        let traits = BlockTraits {
            occlusion: reader.u8()?,
            dampening: reader.u8()?,
            fluid_level: reader.u8()?,
            flags: reader.u8()?,
            skip: reader.u16()?,
            offset: *MODEL_OFFSETS.get(reader.u8()? as usize)?,
        };
        block_palette.push(BlockEntry {
            state,
            name,
            color,
            air,
            opaque,
            full_cube,
            fluid,
            face_tiles,
            tinted,
            overlay_tile,
            plant_tile,
            cactus,
            model_id,
            waterlogged,
            emission,
            fluid_tile,
            layer,
            tint_kind,
            fixed_tint,
            traits,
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
        let multipart = reader.bool()?;
        let ambient_occlusion = reader.bool()?;
        let quads = decode_quads(&mut reader)?;
        let part_count = reader.len(MAX_QUADS)?;
        let mut parts = Vec::with_capacity(part_count.min(reader.remaining() / 8));
        for _ in 0..part_count {
            let option_count = reader.len(MAX_QUADS)?;
            let mut options = Vec::with_capacity(option_count.min(reader.remaining() / 8));
            for _ in 0..option_count {
                options.push((reader.u32()?, decode_quads(&mut reader)?));
            }
            parts.push(options);
        }
        models.push(Arc::new(BlockModel {
            quads,
            parts,
            multipart,
            ambient_occlusion,
        }));
    }
    let block_entities_len = reader.len(MAX_ENTRIES)?;
    let mut block_entities = Vec::with_capacity(block_entities_len.min(reader.remaining() / 12));
    for _ in 0..block_entities_len {
        let bx = reader.i32()?;
        let by = reader.i32()?;
        let bz = reader.i32()?;
        let kind = reader.string()?;
        let banner = if reader.bool()? {
            let base = reader.u8()?;
            let wall = reader.bool()?;
            let facing = reader.u8()?;
            let rotation = reader.u8()?;
            let pattern_count = reader.len(MAX_ENTRIES)?;
            let mut patterns = Vec::with_capacity(pattern_count.min(reader.remaining() / 2));
            for _ in 0..pattern_count {
                let pattern = reader.u8()?;
                let color = reader.u8()?;
                patterns.push(BannerPattern { pattern, color });
            }
            Some(BannerInfo {
                base,
                wall,
                facing,
                rotation,
                patterns,
            })
        } else {
            None
        };
        block_entities.push(BlockEntityEntry {
            x: bx,
            y: by,
            z: bz,
            kind,
            banner,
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
        let variant = reader.u8()?;
        let marking = reader.u8()?;
        let color = reader.u8()?;
        let flags = reader.u8()?;
        let strength = reader.u8()?;
        let mut equipment = [0u8; 8];
        for item in &mut equipment {
            *item = reader.u8()?;
        }
        let mut held_items = [0u32; 2];
        for item in &mut held_items {
            *item = reader.u32()?;
        }
        let mut held_use = [0.0f32; 2];
        for item in &mut held_use {
            *item = reader.f32()?;
        }
        let mut held_charge = [0u8; 2];
        for item in &mut held_charge {
            *item = reader.u8()?;
        }
        let carried = reader.u32()?;
        let age = reader.f32()?;
        if !ex.is_finite()
            || !ey.is_finite()
            || !ez.is_finite()
            || !yaw.is_finite()
            || !age.is_finite()
        {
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
            variant,
            marking,
            color,
            flags,
            strength,
            equipment,
            held_items,
            held_use,
            held_charge,
            carried,
            age,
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

#[cfg(test)]
mod tests {
    use super::*;
    use mcseedr_core::Edition;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mcseedr-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn village(x: i64) -> StructureLocation {
        StructureLocation {
            kind: StructureKind::Village,
            id: "village_plains".to_string(),
            x,
            y: 64,
            z: -64,
            distance: 143.108,
        }
    }

    #[test]
    fn stale_files_and_obsolete_folders_are_pruned() {
        let root = temp_root("cache-prune");
        let cache = ChunkDiskCache::new(&root, 1_000_000);
        cache.store_structures("ff00000000000000", &[village(1)]);
        let shard = cache.root().join("ff");
        let mut old = header();
        old[8] ^= 1;
        fs::write(shard.join("old.mcc"), old).unwrap();
        fs::write(shard.join("short.mcc"), [1u8; 3]).unwrap();
        fs::write(shard.join("left.tmp"), [7u8; 32]).unwrap();
        fs::create_dir_all(root.join("mesh-cache/ab")).unwrap();
        fs::write(root.join("mesh-cache/ab/one.mcm"), [7u8; 5]).unwrap();
        fs::create_dir_all(root.join("player-skins")).unwrap();
        let removed = cache.prune_stale();
        assert_eq!((removed.files, removed.bytes), (4, 12 + 3 + 32 + 5));
        assert!(!root.join("mesh-cache").exists());
        assert!(root.join("player-skins").exists());
        let kept = cache.load_structures("ff00000000000000").unwrap();
        assert_eq!((kept[0].x, kept[0].z, kept[0].distance), (1, -64, 143.108));
        assert_eq!(
            (kept[0].kind, kept[0].id.as_str()),
            (StructureKind::Village, "village_plains")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn trimming_removes_the_oldest_files_first() {
        let root = temp_root("cache-cap");
        let cache = ChunkDiskCache::new(&root, 300);
        let keys: Vec<String> = (0..8).map(|index| format!("{index:016x}")).collect();
        for key in &keys {
            cache.store_structures(key, &[village(0)]);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(cache.stats().bytes > 300);
        let left = cache.trim();
        assert!(left.bytes <= 300 && left.files >= 1);
        assert_eq!(left, cache.stats());
        assert!(cache.load_structures(&keys[0]).is_none());
        assert!(cache.load_structures(&keys[7]).is_some());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn keys_depend_on_every_part_and_never_leave_the_folder() {
        let request = |center: f64, revision: u32| StructureCacheRequest {
            version_id: "26.3",
            seed: Seed::parse(Edition::Java, "dasboot").unwrap(),
            dimension: Dimension::Overworld,
            kind: "village",
            center: [center, 0.0],
            radius: 1500.0,
            min_distance: 0.0,
            limit: 10,
            revision,
            jar_fingerprint: 7,
        };
        let key = structure_cache_key(&request(0.0, 1));
        assert_ne!(key, structure_cache_key(&request(0.0, 2)));
        assert_ne!(key, structure_cache_key(&request(16.0, 1)));
        let cache = ChunkDiskCache::new(&temp_root("cache-keys"), 1_000_000);
        assert!(cache.path_for(&key, "mcc").is_some());
        for bad in [
            "../0123456789abcd",
            "0123456789abcde",
            "0123456789abcdef0",
            "0123456789abcdeg",
        ] {
            assert!(cache.path_for(bad, "mcc").is_none(), "{bad}");
        }
    }
}
