use chunker_data::McVersion;
use mcseedr_core::{
    AtlasMapping, BlockModel, ChunkPos, Dimension, LodTile, Seed, SimpleEntity, VoxelBlock,
    VoxelFluid, VoxelSource,
};
use mcseedr_java::{
    BiomeEntry, BlockEntry, BlockTextures, CHUNK_CACHE_REVISION, ChunkData, ChunkDiskCache,
    DEFAULT_CHUNK_CACHE_BYTES, FarPalette, FluidKind, Java263Data, Java263Generator,
    MESH_CACHE_REVISION, chunk_cache_key, chunk_to_lod_tile, jar_fingerprint,
};
use mcseedr_renderer::{
    FAR_LEVELS, FAR_TILE_WORDS, GpuChunkMesh, GpuMesh, GpuMeshOptions, LightingMode,
    RAYMARCH_BRICK_VOXELS, RAYMARCH_FLAG_BOX, RAYMARCH_FLAG_BOX_TWO, RAYMARCH_FLAG_ENTITY,
    RAYMARCH_FLAG_FAR, RAYMARCH_FLAG_FULL_CUBE, RAYMARCH_FLAG_LAVA, RAYMARCH_FLAG_LAYER,
    RAYMARCH_FLAG_MODEL, RAYMARCH_FLAG_OPAQUE, RAYMARCH_FLAG_PLANT, RAYMARCH_FLAG_WATER,
    RAYMARCH_FLAG_WATERLOGGED, RayBox, RayQuad, RaymarchMaterial, RaymarchWorld,
    RaymarchWorldBuilder, RenderChunk, Vertex, banner_ray_quads, emitter_boxes, emitter_quads,
    emitter_uvs, entity_ray_quads_entity_at, mesh_gpu_chunk, mesh_gpu_lod_tile, model_ray_quads,
    model_version_key, pack_ray_boxes, plant_ray_quads,
};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Instant;

const MAX_DATA_CACHE: usize = 1800;
const MAX_MESH_CACHE: usize = 1800;
const MAX_LOD_TILES: usize = 1600;
const MAX_FAR_TILES: usize = 6000;
pub const LOD_RANGE_MIN: i32 = 512;
pub const LOD_RANGE_MAX: i32 = 32768;
pub const LOD_RANGE_DEFAULT: i32 = 16384;
const LOD_TILE_CELLS: usize = 16;
const LOD_TILE_CHUNKS: i64 = 8;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DataKey {
    pub seed: u64,
    pub dimension: Dimension,
    pub pos: ChunkPos,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MeshKey {
    pub data: DataKey,
    pub max_y: Option<i32>,
    pub lod: bool,
    pub lighting: LightingMode,
}

impl MeshKey {
    pub fn gpu_id(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FarLodKey {
    pub seed: u64,
    pub dimension: Dimension,
    pub tile_x: i64,
    pub tile_z: i64,
    pub cell_size: i32,
}

impl FarLodKey {
    pub fn gpu_id(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        "far-lod".hash(&mut hasher);
        self.hash(&mut hasher);
        hasher.finish()
    }
}

fn lod_data_gpu_id(key: &DataKey) -> u64 {
    let mut hasher = DefaultHasher::new();
    "inner-lod".hash(&mut hasher);
    key.hash(&mut hasher);
    hasher.finish()
}

fn mapping_fingerprint(mapping: Option<AtlasMapping>) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    let mut bytes = |value: &[u8]| {
        for byte in value {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    };
    let Some(mapping) = mapping else {
        bytes(b"none");
        return hash;
    };
    bytes(b"atlas");
    bytes(&mapping.width.to_le_bytes());
    bytes(&mapping.height.to_le_bytes());
    bytes(&mapping.tile_size.to_le_bytes());
    bytes(&mapping.cell_size.to_le_bytes());
    bytes(&mapping.pad.to_le_bytes());
    bytes(&mapping.white_uv[0].to_bits().to_le_bytes());
    bytes(&mapping.white_uv[1].to_bits().to_le_bytes());
    for word in mapping.entity_mask {
        bytes(&word.to_le_bytes());
    }
    for word in mapping.entity_tall_mask {
        bytes(&word.to_le_bytes());
    }
    hash
}

#[allow(clippy::too_many_arguments)]
fn mesh_cache_key(
    version_id: &str,
    seed: Seed,
    dimension: Dimension,
    pos: ChunkPos,
    max_y: Option<i32>,
    lighting: LightingMode,
    mapping: Option<AtlasMapping>,
    jar_fp: u64,
    model_version: Option<&str>,
    lod: bool,
) -> String {
    let y_tag = match max_y {
        Some(value) => value.to_string(),
        None => "all".to_string(),
    };
    let light_tag = match lighting {
        LightingMode::Full15 => "full",
        LightingMode::Simple => "simple",
    };
    let version_tag = format!(
        "mesh|{}|{}|{:016x}|{}|{}|{}|{:016x}",
        version_id,
        model_version.unwrap_or("none"),
        mapping_fingerprint(mapping),
        y_tag,
        light_tag,
        lod,
        jar_fp
    );
    chunk_cache_key(
        &version_tag,
        seed,
        dimension,
        pos,
        MESH_CACHE_REVISION,
        jar_fp,
    )
}

#[derive(Clone)]
struct GenConfig {
    seed: Seed,
    dimension: Dimension,
    version_id: String,
    cache_dir: PathBuf,
    jar_path: PathBuf,
    textures: Option<Arc<BlockTextures>>,
    chunk_cache: ChunkDiskCache,
    jar_fp: u64,
    map_fp: u64,
}

enum Job {
    GenerateTile {
        epoch: u64,
        config: GenConfig,
        config_id: u64,
        keys: [DataKey; 4],
    },
    GenerateLod {
        epoch: u64,
        config: GenConfig,
        config_id: u64,
        keys: [DataKey; 4],
    },
    GenerateFarLod {
        epoch: u64,
        config: GenConfig,
        config_id: u64,
        key: FarLodKey,
    },
    MeshNear {
        epoch: u64,
        mesh_key: MeshKey,
        neighbors: [Option<Arc<ChunkData>>; 9],
        options: GpuMeshOptions,
        cache: ChunkDiskCache,
        cache_key: String,
        cache_enabled: bool,
    },
    MeshLod {
        epoch: u64,
        key: DataKey,
        neighbors: [Option<Arc<LodTile>>; 9],
        mapping: Option<AtlasMapping>,
        max_y: Option<i32>,
    },
    MeshFarLod {
        epoch: u64,
        key: FarLodKey,
        neighbors: [Option<Arc<LodTile>>; 9],
        mapping: Option<AtlasMapping>,
        max_y: Option<i32>,
    },
}

enum JobResult {
    GeneratedTile {
        epoch: u64,
        keys: [DataKey; 4],
        chunks: Vec<ChunkData>,
        gen_ms: f32,
        hits: u32,
        load_ms: f32,
        generate_ms: f32,
        store_ms: f32,
        jar_ms: f32,
    },
    GeneratedLod {
        epoch: u64,
        tiles: Vec<(DataKey, LodTile)>,
        gen_ms: f32,
        hits: u32,
        load_ms: f32,
        generate_ms: f32,
        store_ms: f32,
        jar_ms: f32,
    },
    GeneratedFarLod {
        epoch: u64,
        key: FarLodKey,
        tile: LodTile,
        gen_ms: f32,
    },
    Meshed {
        epoch: u64,
        mesh_key: MeshKey,
        mesh: GpuChunkMesh,
        mesh_ms: f32,
        cached: bool,
    },
    MeshedLod {
        epoch: u64,
        key: DataKey,
        mesh: GpuChunkMesh,
        mesh_ms: f32,
    },
    MeshedFar {
        epoch: u64,
        key: FarLodKey,
        mesh: GpuChunkMesh,
        mesh_ms: f32,
    },
    FailedFar {
        epoch: u64,
        key: FarLodKey,
        message: String,
    },
    Failed {
        epoch: u64,
        data_key: Option<DataKey>,
        mesh_key: Option<MeshKey>,
        message: String,
    },
}

impl JobResult {
    fn epoch(&self) -> u64 {
        match self {
            JobResult::GeneratedTile { epoch, .. }
            | JobResult::GeneratedLod { epoch, .. }
            | JobResult::GeneratedFarLod { epoch, .. }
            | JobResult::Meshed { epoch, .. }
            | JobResult::MeshedLod { epoch, .. }
            | JobResult::MeshedFar { epoch, .. }
            | JobResult::FailedFar { epoch, .. }
            | JobResult::Failed { epoch, .. } => *epoch,
        }
    }
}

struct JobQueue {
    high: VecDeque<Job>,
    mid: VecDeque<Job>,
    low: VecDeque<Job>,
}

impl JobQueue {
    fn pop(&mut self) -> Option<Job> {
        self.high
            .pop_front()
            .or_else(|| self.mid.pop_front())
            .or_else(|| self.low.pop_front())
    }

    fn len(&self) -> usize {
        self.high.len() + self.mid.len() + self.low.len()
    }

    fn clear(&mut self) {
        self.high.clear();
        self.mid.clear();
        self.low.clear();
    }
}

struct Queue {
    jobs: Mutex<JobQueue>,
    cv: Condvar,
    epoch: AtomicU64,
    shutdown: AtomicBool,
    pushed: AtomicU64,
}

impl Queue {
    fn push(&self, job: Job) {
        self.pushed.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut guard) = self.jobs.lock() {
            match job.priority() {
                0 => guard.high.push_back(job),
                1 => guard.mid.push_back(job),
                _ => guard.low.push_back(job),
            }
            self.cv.notify_one();
        }
    }

    fn clear_jobs(&self) {
        if let Ok(mut guard) = self.jobs.lock() {
            guard.clear();
        }
    }

    fn retain_mesh(&self, allowed: &HashSet<MeshKey>) -> Vec<MeshKey> {
        let mut removed = Vec::new();
        if let Ok(mut guard) = self.jobs.lock() {
            guard.high.retain(|job| match job {
                Job::MeshNear { mesh_key, .. } => {
                    if allowed.contains(mesh_key) {
                        true
                    } else {
                        removed.push(mesh_key.clone());
                        false
                    }
                }
                _ => true,
            });
        }
        removed
    }

    fn len(&self) -> usize {
        self.jobs.lock().map(|guard| guard.len()).unwrap_or(0)
    }
}

impl Job {
    fn priority(&self) -> u8 {
        match self {
            Job::MeshNear { .. } | Job::MeshLod { .. } | Job::MeshFarLod { .. } => 0,
            Job::GenerateTile { .. } => 1,
            Job::GenerateLod { .. } | Job::GenerateFarLod { .. } => 2,
        }
    }

    fn epoch(&self) -> u64 {
        match self {
            Job::GenerateTile { epoch, .. }
            | Job::GenerateLod { epoch, .. }
            | Job::GenerateFarLod { epoch, .. }
            | Job::MeshNear { epoch, .. }
            | Job::MeshLod { epoch, .. }
            | Job::MeshFarLod { epoch, .. } => *epoch,
        }
    }
}

struct LocalGenerator {
    config_id: u64,
    generator: Java263Generator,
    far_palette: FarPalette,
}

#[derive(Clone, Debug)]
struct RayFixtureBlock {
    x: i32,
    y: i32,
    z: i32,
    block: VoxelBlock,
    boxes: Vec<RayBox>,
    uvs: [u32; 2],
    quads: Vec<RayQuad>,
}

pub(crate) type RayFixtureEntry = (
    i32,
    i32,
    i32,
    VoxelBlock,
    Vec<RayBox>,
    [u32; 2],
    Vec<RayQuad>,
);

fn ensure_generator<'a>(
    slot: &'a mut Option<LocalGenerator>,
    config: &GenConfig,
    config_id: u64,
) -> Result<&'a LocalGenerator, String> {
    if slot.as_ref().map(|local| local.config_id) == Some(config_id) {
        return Ok(slot.as_ref().expect("checked local generator presence"));
    }
    let version = McVersion::parse(&config.version_id)
        .ok_or_else(|| format!("unsupported chunker version {}", config.version_id))?;
    let data = Java263Data::open_version(
        &config.cache_dir,
        version,
        Some(&config.jar_path),
        false,
        config.textures.clone(),
    )
    .map_err(|err| format!("{err:#}"))?;
    let generator = data
        .generator(config.seed, config.dimension)
        .map_err(|err| format!("{err:#}"))?;
    let far_palette = generator.far_palette();
    *slot = Some(LocalGenerator {
        config_id,
        generator,
        far_palette,
    });
    Ok(slot.as_ref().expect("local generator was just stored"))
}

fn worker_loop(queue: Arc<Queue>, results: mpsc::Sender<JobResult>) {
    let mut local: Option<LocalGenerator> = None;
    loop {
        let job = {
            let mut guard = match queue.jobs.lock() {
                Ok(guard) => guard,
                Err(_) => return,
            };
            loop {
                if queue.shutdown.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(job) = guard.pop() {
                    break job;
                }
                guard = match queue.cv.wait(guard) {
                    Ok(guard) => guard,
                    Err(_) => return,
                };
            }
        };
        if queue.shutdown.load(Ordering::Relaxed)
            || queue.epoch.load(Ordering::Relaxed) != job.epoch()
        {
            continue;
        }
        match job {
            Job::GenerateTile {
                epoch,
                config,
                config_id,
                keys,
            } => {
                let jar_started = Instant::now();
                let generator = match ensure_generator(&mut local, &config, config_id) {
                    Ok(generator) => generator,
                    Err(message) => {
                        for key in keys {
                            let _ = results.send(JobResult::Failed {
                                epoch,
                                data_key: Some(key),
                                mesh_key: None,
                                message: message.clone(),
                            });
                        }
                        continue;
                    }
                };
                let jar_ms = jar_started.elapsed().as_secs_f32() * 1000.0;
                let started = Instant::now();
                let cache_version = format!("{}|map={:016x}", config.version_id, config.map_fp);
                let cache_key = |key: &DataKey| {
                    chunk_cache_key(
                        &cache_version,
                        config.seed,
                        config.dimension,
                        key.pos,
                        CHUNK_CACHE_REVISION,
                        config.jar_fp,
                    )
                };
                let load_started = Instant::now();
                let mut by_pos: HashMap<(i64, i64), ChunkData> = HashMap::new();
                for key in &keys {
                    if let Some(data) = config.chunk_cache.load(&cache_key(key)) {
                        by_pos.insert((key.pos.x, key.pos.z), data);
                    }
                }
                let load_ms = load_started.elapsed().as_secs_f32() * 1000.0;
                let all_hits = by_pos.len() == keys.len();
                let hits = if all_hits { keys.len() as u32 } else { 0 };
                let mut generate_ms = 0.0f32;
                let mut store_ms = 0.0f32;
                if !all_hits {
                    let tile_x = keys[0].pos.x.div_euclid(2);
                    let tile_z = keys[0].pos.z.div_euclid(2);
                    let generate_started = Instant::now();
                    match generator.generator.generate_tile(tile_x, tile_z) {
                        Ok(chunks) => {
                            generate_ms = generate_started.elapsed().as_secs_f32() * 1000.0;
                            let store_started = Instant::now();
                            for (key, chunk) in keys.iter().zip(chunks) {
                                config.chunk_cache.store(&cache_key(key), &chunk);
                                by_pos.insert((key.pos.x, key.pos.z), chunk);
                            }
                            store_ms = store_started.elapsed().as_secs_f32() * 1000.0;
                        }
                        Err(err) => {
                            let message = format!("{err:#}");
                            for key in keys {
                                let _ = results.send(JobResult::Failed {
                                    epoch,
                                    data_key: Some(key),
                                    mesh_key: None,
                                    message: message.clone(),
                                });
                            }
                            continue;
                        }
                    }
                }
                let chunks: Vec<ChunkData> = keys
                    .iter()
                    .filter_map(|key| by_pos.remove(&(key.pos.x, key.pos.z)))
                    .collect();
                if chunks.len() == keys.len() {
                    if queue.epoch.load(Ordering::Relaxed) == epoch {
                        let elapsed = started.elapsed().as_secs_f32() * 1000.0;
                        let per_chunk = elapsed / chunks.len().max(1) as f32;
                        let _ = results.send(JobResult::GeneratedTile {
                            epoch,
                            keys,
                            chunks,
                            gen_ms: per_chunk,
                            hits,
                            load_ms,
                            generate_ms,
                            store_ms,
                            jar_ms,
                        });
                    }
                } else {
                    let message = "chunk cache returned incomplete tile".to_string();
                    for key in keys {
                        let _ = results.send(JobResult::Failed {
                            epoch,
                            data_key: Some(key),
                            mesh_key: None,
                            message: message.clone(),
                        });
                    }
                }
            }
            Job::GenerateLod {
                epoch,
                config,
                config_id,
                keys,
            } => {
                let jar_started = Instant::now();
                let generator = match ensure_generator(&mut local, &config, config_id) {
                    Ok(generator) => generator,
                    Err(message) => {
                        for key in keys {
                            let _ = results.send(JobResult::Failed {
                                epoch,
                                data_key: Some(key),
                                mesh_key: None,
                                message: message.clone(),
                            });
                        }
                        continue;
                    }
                };
                let jar_ms = jar_started.elapsed().as_secs_f32() * 1000.0;
                let started = Instant::now();
                let lod_version = format!("{}|map={:016x}", config.version_id, config.map_fp);
                let cache_key = |key: &DataKey| {
                    chunk_cache_key(
                        &lod_version,
                        config.seed,
                        config.dimension,
                        key.pos,
                        CHUNK_CACHE_REVISION,
                        config.jar_fp,
                    )
                };
                let load_started = Instant::now();
                let mut cached = Vec::with_capacity(4);
                for key in &keys {
                    cached.push(config.chunk_cache.load(&cache_key(key)));
                }
                let load_ms = load_started.elapsed().as_secs_f32() * 1000.0;
                let all_hits = cached.iter().all(|entry| entry.is_some());
                if all_hits {
                    let tiles: Vec<(DataKey, LodTile)> = keys
                        .iter()
                        .zip(cached)
                        .map(|(key, data)| {
                            (
                                key.clone(),
                                chunk_to_lod_tile(data.as_ref().expect("cached chunk present")),
                            )
                        })
                        .collect();
                    if queue.epoch.load(Ordering::Relaxed) == epoch {
                        let _ = results.send(JobResult::GeneratedLod {
                            epoch,
                            tiles,
                            gen_ms: started.elapsed().as_secs_f32() * 1000.0,
                            hits: 4,
                            load_ms,
                            generate_ms: 0.0,
                            store_ms: 0.0,
                            jar_ms,
                        });
                    }
                    continue;
                }
                let generate_started = Instant::now();
                let tile_x = keys[0].pos.x.div_euclid(2);
                let tile_z = keys[0].pos.z.div_euclid(2);
                let generated = generator.generator.generate_tile(tile_x, tile_z);
                let generate_ms = generate_started.elapsed().as_secs_f32() * 1000.0;
                match generated {
                    Ok(chunks) => {
                        let store_started = Instant::now();
                        let mut tiles = Vec::with_capacity(4);
                        for (key, chunk) in keys.iter().cloned().zip(chunks) {
                            config.chunk_cache.store(&cache_key(&key), &chunk);
                            let tile = chunk_to_lod_tile(&chunk);
                            tiles.push((key, tile));
                        }
                        let store_ms = store_started.elapsed().as_secs_f32() * 1000.0;
                        let gen_ms = started.elapsed().as_secs_f32() * 1000.0;
                        if queue.epoch.load(Ordering::Relaxed) == epoch {
                            let _ = results.send(JobResult::GeneratedLod {
                                epoch,
                                tiles,
                                gen_ms,
                                hits: 0,
                                load_ms,
                                generate_ms,
                                store_ms,
                                jar_ms,
                            });
                        }
                    }
                    Err(err) => {
                        let message = format!("{err:#}");
                        for key in keys {
                            let _ = results.send(JobResult::Failed {
                                epoch,
                                data_key: Some(key),
                                mesh_key: None,
                                message: message.clone(),
                            });
                        }
                    }
                }
            }
            Job::GenerateFarLod {
                epoch,
                config,
                config_id,
                key,
            } => {
                let jar_started = Instant::now();
                let generator = match ensure_generator(&mut local, &config, config_id) {
                    Ok(generator) => generator,
                    Err(message) => {
                        let _ = results.send(JobResult::FailedFar {
                            epoch,
                            key,
                            message,
                        });
                        continue;
                    }
                };
                let jar_ms = jar_started.elapsed().as_secs_f32() * 1000.0;
                let started = Instant::now();
                match generator.generator.generate_far_lod_tile_with_palette(
                    key.tile_x,
                    key.tile_z,
                    LOD_TILE_CELLS,
                    key.cell_size,
                    &generator.far_palette,
                ) {
                    Ok(tile) => {
                        let gen_ms = started.elapsed().as_secs_f32() * 1000.0 + jar_ms;
                        if queue.epoch.load(Ordering::Relaxed) == epoch {
                            let _ = results.send(JobResult::GeneratedFarLod {
                                epoch,
                                key,
                                tile,
                                gen_ms,
                            });
                        }
                    }
                    Err(err) => {
                        let _ = results.send(JobResult::FailedFar {
                            epoch,
                            key,
                            message: format!("{err:#}"),
                        });
                    }
                }
            }
            Job::MeshNear {
                epoch,
                mesh_key,
                neighbors,
                options,
                cache,
                cache_key,
                cache_enabled,
            } => {
                if queue.epoch.load(Ordering::Relaxed) != epoch {
                    continue;
                }
                let cached_started = Instant::now();
                if cache_enabled
                    && let Some(payload) = cache.load_mesh(&cache_key)
                    && let Some(mesh) = decode_mesh(&payload)
                {
                    if queue.epoch.load(Ordering::Relaxed) == epoch {
                        let _ = results.send(JobResult::Meshed {
                            epoch,
                            mesh_key,
                            mesh,
                            mesh_ms: cached_started.elapsed().as_secs_f32() * 1000.0,
                            cached: true,
                        });
                    }
                    continue;
                }
                let started = Instant::now();
                let refs: [Option<&dyn VoxelSource>; 9] = std::array::from_fn(|index| {
                    neighbors[index]
                        .as_deref()
                        .map(|chunk| chunk as &dyn VoxelSource)
                });
                let mesh = mesh_gpu_chunk(&refs, &options);
                let mesh_ms = started.elapsed().as_secs_f32() * 1000.0;
                if cache_enabled {
                    let payload = encode_mesh(&mesh);
                    cache.store_mesh(&cache_key, &payload);
                }
                if queue.epoch.load(Ordering::Relaxed) == epoch {
                    let _ = results.send(JobResult::Meshed {
                        epoch,
                        mesh_key,
                        mesh,
                        mesh_ms,
                        cached: false,
                    });
                }
            }
            Job::MeshLod {
                epoch,
                key,
                neighbors,
                mapping,
                max_y,
            } => {
                if queue.epoch.load(Ordering::Relaxed) != epoch {
                    continue;
                }
                let started = Instant::now();
                let Some(center) = neighbors[4].as_deref() else {
                    let _ = results.send(JobResult::Failed {
                        epoch,
                        data_key: Some(key),
                        mesh_key: None,
                        message: "LOD tile was missing".to_string(),
                    });
                    continue;
                };
                let refs: [Option<&LodTile>; 9] =
                    std::array::from_fn(|index| neighbors[index].as_deref());
                let mesh = mesh_gpu_lod_tile(center, &refs, mapping, max_y);
                if queue.epoch.load(Ordering::Relaxed) == epoch {
                    let _ = results.send(JobResult::MeshedLod {
                        epoch,
                        key,
                        mesh,
                        mesh_ms: started.elapsed().as_secs_f32() * 1000.0,
                    });
                }
            }
            Job::MeshFarLod {
                epoch,
                key,
                neighbors,
                mapping,
                max_y,
            } => {
                if queue.epoch.load(Ordering::Relaxed) != epoch {
                    continue;
                }
                let started = Instant::now();
                let Some(center) = neighbors[4].as_deref() else {
                    let _ = results.send(JobResult::FailedFar {
                        epoch,
                        key,
                        message: "far LOD tile was missing".to_string(),
                    });
                    continue;
                };
                let refs: [Option<&LodTile>; 9] =
                    std::array::from_fn(|index| neighbors[index].as_deref());
                let mesh = mesh_gpu_lod_tile(center, &refs, mapping, max_y);
                if queue.epoch.load(Ordering::Relaxed) == epoch {
                    let _ = results.send(JobResult::MeshedFar {
                        epoch,
                        key,
                        mesh,
                        mesh_ms: started.elapsed().as_secs_f32() * 1000.0,
                    });
                }
            }
        }
    }
}

type RayQuadRange = (usize, usize);
type RaymarchEntityState = ([f32; 3], Vec<RayQuadRange>, Vec<SimpleEntity>, f32);
type RaymarchBuild = (
    RaymarchWorld,
    [f32; 3],
    Vec<RayQuadRange>,
    Vec<SimpleEntity>,
);

#[derive(Clone, Debug, Default)]
pub struct StreamStatus {
    pub busy: bool,
    pub near_loaded: usize,
    pub near_total: usize,
    pub lod_loaded: usize,
    pub lod_total: usize,
    pub queued_jobs: usize,
    pub generated: u64,
    pub meshed: u64,
    pub avg_gen_ms: f32,
    pub avg_mesh_ms: f32,
    pub started: u64,
    pub mesh_ms_total: f64,
    pub workers: usize,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct HoverHit {
    pub x: i64,
    pub y: i64,
    pub z: i64,
    pub biome: String,
    pub block: String,
}

struct ActiveConfig {
    seed: Seed,
    dimension: Dimension,
    version_id: String,
    cache_dir: PathBuf,
    jar_path: PathBuf,
    textures: Option<Arc<BlockTextures>>,
    chunk_cache: ChunkDiskCache,
    jar_fp: u64,
    map_fp: u64,
}

struct Wanted {
    near_render: Vec<DataKey>,
    data_all: Vec<DataKey>,
    lod_cells: Vec<DataKey>,
    far_cells: Vec<FarLodKey>,
    inner_tile_bounds: (i64, i64, i64, i64),
}

pub struct ChunkStreamer {
    queue: Arc<Queue>,
    results: mpsc::Receiver<JobResult>,
    workers: usize,
    worker_handles: Vec<thread::JoinHandle<()>>,
    epoch: u64,
    config: Option<ActiveConfig>,
    config_id: u64,
    data: HashMap<DataKey, Arc<ChunkData>>,
    terrain_only: HashSet<DataKey>,
    data_order: VecDeque<DataKey>,
    meshes: HashMap<MeshKey, Arc<GpuChunkMesh>>,
    mesh_order: VecDeque<MeshKey>,
    inflight_data: HashSet<DataKey>,
    inflight_tiles: HashSet<(i64, i64)>,
    inflight_mesh: HashSet<MeshKey>,
    wanted_data: HashSet<DataKey>,
    wanted_mesh: HashSet<MeshKey>,
    wanted_near_render: Vec<MeshKey>,
    wanted_lod_tiles: Vec<DataKey>,
    lod_tiles: HashMap<DataKey, Arc<LodTile>>,
    lod_tile_order: VecDeque<DataKey>,
    lod_meshes: HashMap<DataKey, Arc<GpuChunkMesh>>,
    lod_mesh_order: VecDeque<DataKey>,
    inflight_lod_tiles: HashSet<DataKey>,
    inflight_lod_mesh: HashSet<DataKey>,
    fallback_lod_mesh: HashSet<DataKey>,
    wanted_far: Vec<FarLodKey>,
    wanted_far_set: HashSet<FarLodKey>,
    far_tiles: HashMap<FarLodKey, Arc<LodTile>>,
    far_tile_order: VecDeque<FarLodKey>,
    far_meshes: HashMap<FarLodKey, Arc<GpuChunkMesh>>,
    far_mesh_order: VecDeque<FarLodKey>,
    inflight_far_tiles: HashSet<FarLodKey>,
    inflight_far_mesh: HashSet<FarLodKey>,
    fallback_far_mesh: HashSet<FarLodKey>,
    failed_far: HashSet<FarLodKey>,
    inner_tile_bounds: (i64, i64, i64, i64),
    fallback_mesh: HashSet<MeshKey>,
    last_center: Option<ChunkPos>,
    last_radius: i32,
    last_lod: bool,
    last_lod_range: i32,
    last_cut: Option<i32>,
    last_lighting: LightingMode,
    generated: u64,
    meshed: u64,
    gen_ms_total: f64,
    mesh_ms_total: f64,
    gen_samples: u64,
    mesh_samples: u64,
    last_error: Option<String>,
    failed_keys: HashSet<DataKey>,
    trace_enabled: bool,
    trace_started: Instant,
    trace_logged: bool,
    trace_first_data_ms: Option<f32>,
    trace_first_mesh_ms: Option<f32>,
    trace_hits: u64,
    trace_regenerated: u64,
    trace_load_ms: f64,
    trace_generate_ms: f64,
    trace_store_ms: f64,
    trace_jar_ms: f64,
    trace_mesh_near_ms: f64,
    trace_mesh_lod_ms: f64,
    trace_mesh_cache_ms: f64,
    trace_mesh_hits: u64,
    trace_mesh_regenerated: u64,
    raymarch_cache: Option<(u64, Arc<RaymarchWorld>)>,
    raymarch_entity_state: Option<RaymarchEntityState>,
    ray_fixture: Vec<RayFixtureBlock>,
    replace_entities: bool,
    render_fixture: Vec<RenderFixtureBlock>,
    fixture_entities: Vec<SimpleEntity>,
    fixture_anim_time: Option<f32>,
    fixture_anim_tick: u64,
}

#[derive(Clone)]
pub(crate) struct RenderFixtureBlock {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub entry: BlockEntry,
    pub model: Option<Arc<BlockModel>>,
}

impl ChunkStreamer {
    pub fn new() -> Self {
        let workers = crate::helpers::ui_stream_threads();
        let queue = Arc::new(Queue {
            jobs: Mutex::new(JobQueue {
                high: VecDeque::new(),
                mid: VecDeque::new(),
                low: VecDeque::new(),
            }),
            cv: Condvar::new(),
            epoch: AtomicU64::new(0),
            shutdown: AtomicBool::new(false),
            pushed: AtomicU64::new(0),
        });
        let (tx, results) = mpsc::channel();
        let mut worker_handles = Vec::with_capacity(workers);
        for index in 0..workers {
            let queue = queue.clone();
            let tx = tx.clone();
            if let Ok(handle) = thread::Builder::new()
                .name(format!("mcseedr-worker-{index}"))
                .spawn(move || worker_loop(queue, tx))
            {
                worker_handles.push(handle);
            }
        }
        Self {
            queue,
            results,
            workers,
            worker_handles,
            epoch: 0,
            config: None,
            config_id: 0,
            data: HashMap::new(),
            terrain_only: HashSet::new(),
            data_order: VecDeque::new(),
            meshes: HashMap::new(),
            mesh_order: VecDeque::new(),
            inflight_data: HashSet::new(),
            inflight_tiles: HashSet::new(),
            inflight_mesh: HashSet::new(),
            wanted_data: HashSet::new(),
            wanted_mesh: HashSet::new(),
            wanted_near_render: Vec::new(),
            wanted_lod_tiles: Vec::new(),
            lod_tiles: HashMap::new(),
            lod_tile_order: VecDeque::new(),
            lod_meshes: HashMap::new(),
            lod_mesh_order: VecDeque::new(),
            inflight_lod_tiles: HashSet::new(),
            inflight_lod_mesh: HashSet::new(),
            fallback_lod_mesh: HashSet::new(),
            wanted_far: Vec::new(),
            wanted_far_set: HashSet::new(),
            far_tiles: HashMap::new(),
            far_tile_order: VecDeque::new(),
            far_meshes: HashMap::new(),
            far_mesh_order: VecDeque::new(),
            inflight_far_tiles: HashSet::new(),
            inflight_far_mesh: HashSet::new(),
            fallback_far_mesh: HashSet::new(),
            failed_far: HashSet::new(),
            inner_tile_bounds: (0, 0, 0, 0),
            fallback_mesh: HashSet::new(),
            last_center: None,
            last_radius: 0,
            last_lod: true,
            last_lod_range: 0,
            last_cut: None,
            last_lighting: LightingMode::Simple,
            generated: 0,
            meshed: 0,
            gen_ms_total: 0.0,
            mesh_ms_total: 0.0,
            gen_samples: 0,
            mesh_samples: 0,
            last_error: None,
            failed_keys: HashSet::new(),
            trace_enabled: std::env::var_os("MCSEEDR_CACHE_TRACE").is_some(),
            trace_started: Instant::now(),
            trace_logged: false,
            trace_first_data_ms: None,
            trace_first_mesh_ms: None,
            trace_hits: 0,
            trace_regenerated: 0,
            trace_load_ms: 0.0,
            trace_generate_ms: 0.0,
            trace_store_ms: 0.0,
            trace_jar_ms: 0.0,
            trace_mesh_near_ms: 0.0,
            trace_mesh_lod_ms: 0.0,
            trace_mesh_cache_ms: 0.0,
            trace_mesh_hits: 0,
            trace_mesh_regenerated: 0,
            raymarch_cache: None,
            raymarch_entity_state: None,
            ray_fixture: Vec::new(),
            replace_entities: false,
            render_fixture: Vec::new(),
            fixture_entities: Vec::new(),
            fixture_anim_time: None,
            fixture_anim_tick: u64::MAX,
        }
    }

    fn reset_lod(&mut self) {
        self.wanted_lod_tiles.clear();
        self.lod_tiles.clear();
        self.lod_tile_order.clear();
        self.lod_meshes.clear();
        self.lod_mesh_order.clear();
        self.inflight_lod_tiles.clear();
        self.inflight_lod_mesh.clear();
        self.fallback_lod_mesh.clear();
        self.wanted_far.clear();
        self.wanted_far_set.clear();
        self.far_tiles.clear();
        self.far_tile_order.clear();
        self.far_meshes.clear();
        self.far_mesh_order.clear();
        self.inflight_far_tiles.clear();
        self.inflight_far_mesh.clear();
        self.fallback_far_mesh.clear();
        self.failed_far.clear();
        self.fallback_mesh.clear();
    }

    pub fn begin(
        &mut self,
        seed: Seed,
        dimension: Dimension,
        version_id: String,
        cache_dir: PathBuf,
        jar_path: PathBuf,
        textures: Option<Arc<BlockTextures>>,
    ) {
        self.config_id += 1;
        let chunk_cache = ChunkDiskCache::new(&cache_dir, DEFAULT_CHUNK_CACHE_BYTES);
        let jar_fp = jar_fingerprint(&jar_path);
        let map_fp = mapping_fingerprint(textures.as_ref().map(|value| value.atlas.mapping()));
        self.config = Some(ActiveConfig {
            seed,
            dimension,
            version_id,
            cache_dir,
            jar_path,
            textures,
            chunk_cache,
            jar_fp,
            map_fp,
        });
        self.bump_epoch();
        self.data.clear();
        self.terrain_only.clear();
        self.data_order.clear();
        self.meshes.clear();
        self.mesh_order.clear();
        self.inflight_data.clear();
        self.inflight_tiles.clear();
        self.inflight_mesh.clear();
        self.wanted_data.clear();
        self.wanted_mesh.clear();
        self.wanted_near_render.clear();
        self.reset_lod();
        self.failed_keys.clear();
        self.last_center = None;
        self.generated = 0;
        self.meshed = 0;
        self.gen_ms_total = 0.0;
        self.mesh_ms_total = 0.0;
        self.gen_samples = 0;
        self.mesh_samples = 0;
        self.last_error = None;
        self.trace_started = Instant::now();
        self.trace_logged = false;
        self.trace_first_data_ms = None;
        self.trace_first_mesh_ms = None;
        self.trace_hits = 0;
        self.trace_regenerated = 0;
        self.trace_load_ms = 0.0;
        self.trace_generate_ms = 0.0;
        self.trace_store_ms = 0.0;
        self.trace_jar_ms = 0.0;
        self.trace_mesh_near_ms = 0.0;
        self.trace_mesh_lod_ms = 0.0;
        self.trace_mesh_cache_ms = 0.0;
        self.trace_mesh_hits = 0;
        self.trace_mesh_regenerated = 0;
        self.raymarch_cache = None;
    }

    pub fn invalidate_meshes(&mut self) {
        self.bump_epoch();
        self.meshes.clear();
        self.mesh_order.clear();
        self.inflight_mesh.clear();
        self.inflight_data.clear();
        self.inflight_tiles.clear();
        self.wanted_mesh.clear();
        self.wanted_near_render.clear();
        self.reset_lod();
        self.last_center = None;
    }

    pub fn stop(&mut self) {
        self.config = None;
        self.bump_epoch();
        self.data.clear();
        self.terrain_only.clear();
        self.data_order.clear();
        self.meshes.clear();
        self.mesh_order.clear();
        self.inflight_data.clear();
        self.inflight_tiles.clear();
        self.inflight_mesh.clear();
        self.wanted_data.clear();
        self.wanted_mesh.clear();
        self.wanted_near_render.clear();
        self.reset_lod();
        self.last_center = None;
        self.failed_keys.clear();
        self.last_error = None;
        self.raymarch_cache = None;
    }

    pub fn active_seed(&self) -> Option<(Seed, Dimension)> {
        self.config
            .as_ref()
            .map(|config| (config.seed, config.dimension))
    }

    pub fn is_solid(&self, x: i32, y: i32, z: i32) -> Option<bool> {
        let config = self.config.as_ref()?;
        let key = DataKey {
            seed: config.seed.bits(),
            dimension: config.dimension,
            pos: ChunkPos::new(i64::from(x.div_euclid(16)), i64::from(z.div_euclid(16))),
        };
        let chunk = self.data.get(&key)?;
        let block = chunk.block_at(x.rem_euclid(16), y, z.rem_euclid(16))?;
        Some(!block.air && block.fluid == FluidKind::None && (block.full_cube || block.opaque))
    }

    pub fn is_water(&self, x: i32, y: i32, z: i32) -> bool {
        let Some(config) = self.config.as_ref() else {
            return false;
        };
        let key = DataKey {
            seed: config.seed.bits(),
            dimension: config.dimension,
            pos: ChunkPos::new(i64::from(x.div_euclid(16)), i64::from(z.div_euclid(16))),
        };
        let Some(chunk) = self.data.get(&key) else {
            return false;
        };
        chunk
            .block_at(x.rem_euclid(16), y, z.rem_euclid(16))
            .is_some_and(|block| block.fluid == FluidKind::Water)
    }

    pub fn atlas_mapping(&self) -> Option<AtlasMapping> {
        self.config
            .as_ref()?
            .textures
            .as_ref()
            .map(|textures| textures.atlas.mapping())
    }

    fn bump_epoch(&mut self) {
        self.epoch += 1;
        self.queue.epoch.store(self.epoch, Ordering::Relaxed);
        self.queue.clear_jobs();
    }

    fn make_data_key(&self, pos: ChunkPos) -> Option<DataKey> {
        let config = self.config.as_ref()?;
        Some(DataKey {
            seed: config.seed.bits(),
            dimension: config.dimension,
            pos,
        })
    }

    fn make_far_key(&self, tile_x: i64, tile_z: i64, cell_size: i32) -> Option<FarLodKey> {
        let config = self.config.as_ref()?;
        Some(FarLodKey {
            seed: config.seed.bits(),
            dimension: config.dimension,
            tile_x,
            tile_z,
            cell_size,
        })
    }

    fn compute_wanted(
        &self,
        center: ChunkPos,
        radius: i32,
        lod: bool,
        lod_range: i32,
        _max_y: Option<i32>,
    ) -> Wanted {
        let radius = radius.clamp(1, 8);
        let (min_x, max_x, min_z, max_z) = near_bounds(center, radius);
        let mut near_offsets: Vec<(i64, i64)> = Vec::new();
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                near_offsets.push((x - center.x, z - center.z));
            }
        }
        near_offsets.sort_by_key(|(dx, dz)| (dx * dx + dz * dz, *dx, *dz));
        let mut near_render = Vec::new();
        let mut data_all = Vec::new();
        for (dx, dz) in &near_offsets {
            if let Some(key) = self.make_data_key(ChunkPos::new(center.x + dx, center.z + dz)) {
                near_render.push(key.clone());
                data_all.push(key);
            }
        }
        let mut border_offsets: Vec<(i64, i64)> = Vec::new();
        for z in min_z - 1..=max_z + 1 {
            for x in min_x - 1..=max_x + 1 {
                if x >= min_x && x <= max_x && z >= min_z && z <= max_z {
                    continue;
                }
                border_offsets.push((x - center.x, z - center.z));
            }
        }
        border_offsets.sort_by_key(|(dx, dz)| (dx * dx + dz * dz, *dx, *dz));
        for (dx, dz) in &border_offsets {
            if let Some(key) = self.make_data_key(ChunkPos::new(center.x + dx, center.z + dz)) {
                data_all.push(key);
            }
        }
        let tx_min = min_x.div_euclid(LOD_TILE_CHUNKS);
        let tx_max = max_x.div_euclid(LOD_TILE_CHUNKS);
        let tz_min = min_z.div_euclid(LOD_TILE_CHUNKS);
        let tz_max = max_z.div_euclid(LOD_TILE_CHUNKS);
        let inner_tile_bounds = (tx_min, tx_max, tz_min, tz_max);
        let inner_min_x = tx_min * LOD_TILE_CHUNKS;
        let inner_max_x = (tx_max + 1) * LOD_TILE_CHUNKS - 1;
        let inner_min_z = tz_min * LOD_TILE_CHUNKS;
        let inner_max_z = (tz_max + 1) * LOD_TILE_CHUNKS - 1;
        let mut lod_cells = Vec::new();
        let mut far_cells = Vec::new();
        if lod {
            let mut inner_samples: Vec<(i64, i64)> = Vec::new();
            for cz in inner_min_z..=inner_max_z {
                for cx in inner_min_x..=inner_max_x {
                    if cx >= min_x && cx <= max_x && cz >= min_z && cz <= max_z {
                        continue;
                    }
                    inner_samples.push((cx, cz));
                }
            }
            inner_samples.sort_by_key(|(cx, cz)| {
                let dx = cx - center.x;
                let dz = cz - center.z;
                (dx * dx + dz * dz, *cx, *cz)
            });
            for (cx, cz) in inner_samples {
                if let Some(key) = self.make_data_key(ChunkPos::new(cx, cz)) {
                    lod_cells.push(key);
                }
            }
            let range = lod_range.clamp(LOD_RANGE_MIN, LOD_RANGE_MAX);
            let center_x = center.x as f64 * 16.0 + 8.0;
            let center_z = center.z as f64 * 16.0 + 8.0;
            let reach = range as f64;
            let reach_sq = reach * reach;
            let inner_min_bx = tx_min * LOD_TILE_CHUNKS * 16;
            let inner_max_bx = (tx_max + 1) * LOD_TILE_CHUNKS * 16;
            let inner_min_bz = tz_min * LOD_TILE_CHUNKS * 16;
            let inner_max_bz = (tz_max + 1) * LOD_TILE_CHUNKS * 16;
            let root_level = 9usize;
            let root_blocks = 16i64 << root_level;
            let root_min_x = ((center_x - reach).floor() as i64).div_euclid(root_blocks);
            let root_max_x = ((center_x + reach).ceil() as i64).div_euclid(root_blocks);
            let root_min_z = ((center_z - reach).floor() as i64).div_euclid(root_blocks);
            let root_max_z = ((center_z + reach).ceil() as i64).div_euclid(root_blocks);
            let mut stack: Vec<(usize, i64, i64)> = Vec::new();
            for tz in root_min_z..=root_max_z {
                for tx in root_min_x..=root_max_x {
                    stack.push((root_level, tx, tz));
                }
            }
            let keep_radius = |level: usize| -> f64 {
                match level {
                    1 => 256.0,
                    0 => 0.0,
                    _ => 384.0 * (1u64 << (level - 2)) as f64,
                }
            };
            while let Some((level, tx, tz)) = stack.pop() {
                let tile_blocks = 16i64 << level;
                let min_bx = tx * tile_blocks;
                let max_bx = min_bx + tile_blocks;
                let min_bz = tz * tile_blocks;
                let max_bz = min_bz + tile_blocks;
                if min_bx >= inner_min_bx
                    && max_bx <= inner_max_bx
                    && min_bz >= inner_min_bz
                    && max_bz <= inner_max_bz
                {
                    continue;
                }
                let overlaps_inner = min_bx < inner_max_bx
                    && max_bx > inner_min_bx
                    && min_bz < inner_max_bz
                    && max_bz > inner_min_bz;
                if overlaps_inner {
                    if level > 0 {
                        let next = level - 1;
                        stack.push((next, tx * 2, tz * 2));
                        stack.push((next, tx * 2 + 1, tz * 2));
                        stack.push((next, tx * 2, tz * 2 + 1));
                        stack.push((next, tx * 2 + 1, tz * 2 + 1));
                    }
                    continue;
                }
                let near_x = center_x.clamp(min_bx as f64, max_bx as f64);
                let near_z = center_z.clamp(min_bz as f64, max_bz as f64);
                let dx = near_x - center_x;
                let dz = near_z - center_z;
                let min_d2 = dx * dx + dz * dz;
                if min_d2 > reach_sq {
                    continue;
                }
                let radius = keep_radius(level);
                if level > 0 && min_d2 < radius * radius {
                    let next = level - 1;
                    stack.push((next, tx * 2, tz * 2));
                    stack.push((next, tx * 2 + 1, tz * 2));
                    stack.push((next, tx * 2, tz * 2 + 1));
                    stack.push((next, tx * 2 + 1, tz * 2 + 1));
                    continue;
                }
                let cell_size = 1i32 << level;
                if let Some(key) = self.make_far_key(tx, tz, cell_size) {
                    far_cells.push(key);
                }
            }
            far_cells.sort_by_key(|key| {
                let tile_blocks = 16.0 * key.cell_size as f64;
                let mid_x = (key.tile_x as f64 + 0.5) * tile_blocks - center_x;
                let mid_z = (key.tile_z as f64 + 0.5) * tile_blocks - center_z;
                let dist = mid_x * mid_x + mid_z * mid_z;
                (dist.round() as i64, key.cell_size, key.tile_x, key.tile_z)
            });
        }
        Wanted {
            near_render,
            data_all,
            lod_cells,
            far_cells,
            inner_tile_bounds,
        }
    }

    fn recenter(
        &mut self,
        center: ChunkPos,
        radius: i32,
        lod: bool,
        lod_range: i32,
        max_y: Option<i32>,
        lighting: LightingMode,
    ) {
        let radius = radius.clamp(1, 8);
        let lod_range = lod_range.clamp(LOD_RANGE_MIN, LOD_RANGE_MAX);
        let wanted = self.compute_wanted(center, radius, lod, lod_range, max_y);
        let (min_x, max_x, min_z, max_z) = near_bounds(center, radius);
        let reach = (center.x - min_x)
            .abs()
            .max((max_x - center.x).abs())
            .max((center.z - min_z).abs())
            .max((max_z - center.z).abs());
        let extent = reach + radius as i64 + 1;
        let mut new_wanted_mesh = HashSet::new();
        let mut new_near_render = Vec::with_capacity(wanted.near_render.len());
        for key in &wanted.near_render {
            let mesh_key = MeshKey {
                data: key.clone(),
                max_y,
                lod: false,
                lighting,
            };
            new_wanted_mesh.insert(mesh_key.clone());
            new_near_render.push(mesh_key);
        }
        let mut candidate_old: Vec<MeshKey> = Vec::new();
        candidate_old.extend(self.wanted_near_render.iter().cloned());
        candidate_old.extend(self.fallback_mesh.iter().cloned());
        let mut new_fallback = HashSet::new();
        for key in candidate_old {
            if new_wanted_mesh.contains(&key) || !self.meshes.contains_key(&key) {
                continue;
            }
            if key.max_y != max_y {
                continue;
            }
            if key.lighting != lighting {
                continue;
            }
            let pos = key.data.pos;
            if (pos.x - center.x).abs() <= extent && (pos.z - center.z).abs() <= extent {
                new_fallback.insert(key);
            }
        }
        self.fallback_mesh = new_fallback;
        let (tx_min, tx_max, tz_min, tz_max) = wanted.inner_tile_bounds;
        let inner_extent =
            (tx_max - tx_min + 1).max(tz_max - tz_min + 1) * LOD_TILE_CHUNKS + LOD_TILE_CHUNKS * 2;
        let mut candidate_lod: Vec<DataKey> = Vec::new();
        candidate_lod.extend(self.wanted_lod_tiles.iter().cloned());
        candidate_lod.extend(self.fallback_lod_mesh.iter().cloned());
        let mut new_lod_fallback = HashSet::new();
        if lod {
            for key in candidate_lod {
                if wanted.lod_cells.contains(&key)
                    || !self.lod_meshes.contains_key(&key)
                    || self.failed_keys.contains(&key)
                {
                    continue;
                }
                let pos = key.pos;
                if (pos.x - center.x).abs() * 2 <= inner_extent + 16
                    && (pos.z - center.z).abs() * 2 <= inner_extent + 16
                {
                    new_lod_fallback.insert(key);
                }
            }
        }
        self.fallback_lod_mesh = new_lod_fallback;
        let center_x = center.x as f64 * 16.0 + 8.0;
        let center_z = center.z as f64 * 16.0 + 8.0;
        let tile_blocks = (LOD_TILE_CHUNKS * 16) as f64;
        let far_reach = lod_range as f64 + tile_blocks;
        let mut candidate_far: Vec<FarLodKey> = Vec::new();
        candidate_far.extend(self.wanted_far.iter().cloned());
        candidate_far.extend(self.fallback_far_mesh.iter().cloned());
        let mut new_far_fallback = HashSet::new();
        if lod {
            let wanted_far_set: HashSet<FarLodKey> = wanted.far_cells.iter().cloned().collect();
            for key in candidate_far {
                if wanted_far_set.contains(&key) || !self.far_meshes.contains_key(&key) {
                    continue;
                }
                let mid_x = (key.tile_x as f64 + 0.5) * tile_blocks - center_x;
                let mid_z = (key.tile_z as f64 + 0.5) * tile_blocks - center_z;
                if mid_x * mid_x + mid_z * mid_z <= far_reach * far_reach {
                    new_far_fallback.insert(key);
                }
            }
        }
        self.fallback_far_mesh = new_far_fallback;
        self.wanted_data = wanted.data_all.iter().cloned().collect();
        self.wanted_mesh = new_wanted_mesh;
        self.wanted_near_render = new_near_render;
        self.wanted_lod_tiles = wanted.lod_cells;
        self.wanted_far_set = wanted.far_cells.iter().cloned().collect();
        self.wanted_far = wanted.far_cells;
        self.inner_tile_bounds = wanted.inner_tile_bounds;
        let allowed: HashSet<MeshKey> = self
            .wanted_mesh
            .union(&self.fallback_mesh)
            .cloned()
            .collect();
        for key in self.queue.retain_mesh(&allowed) {
            self.inflight_mesh.remove(&key);
        }
        self.last_center = Some(center);
        self.last_radius = radius;
        self.last_lod = lod;
        self.last_lod_range = lod_range;
        self.last_cut = max_y;
        self.last_lighting = lighting;
    }

    fn drain_results(&mut self) {
        while let Ok(result) = self.results.try_recv() {
            let epoch = match &result {
                JobResult::GeneratedTile { epoch, .. }
                | JobResult::GeneratedLod { epoch, .. }
                | JobResult::GeneratedFarLod { epoch, .. }
                | JobResult::Meshed { epoch, .. }
                | JobResult::MeshedLod { epoch, .. }
                | JobResult::MeshedFar { epoch, .. }
                | JobResult::FailedFar { epoch, .. }
                | JobResult::Failed { epoch, .. } => *epoch,
            };
            if epoch != self.epoch {
                continue;
            }
            if result.epoch() != self.epoch {
                continue;
            }
            match result {
                JobResult::GeneratedTile {
                    epoch: _,
                    keys,
                    chunks,
                    gen_ms,
                    hits,
                    load_ms,
                    generate_ms,
                    store_ms,
                    jar_ms,
                } => {
                    let tile = (keys[0].pos.x.div_euclid(2), keys[0].pos.z.div_euclid(2));
                    self.inflight_tiles.remove(&tile);
                    self.record_gen(gen_ms);
                    self.trace_hits += u64::from(hits);
                    self.trace_regenerated += u64::from(keys.len() as u32 - hits);
                    self.trace_load_ms += load_ms as f64;
                    self.trace_generate_ms += generate_ms as f64;
                    self.trace_store_ms += store_ms as f64;
                    self.trace_jar_ms += jar_ms as f64;
                    if self.trace_first_data_ms.is_none() {
                        self.trace_first_data_ms =
                            Some(self.trace_started.elapsed().as_secs_f32() * 1000.0);
                    }
                    for (key, data) in keys.into_iter().zip(chunks) {
                        self.inflight_data.remove(&key);
                        self.terrain_only.remove(&key);
                        self.insert_data(key, Arc::new(data));
                        self.generated += 1;
                    }
                }
                JobResult::GeneratedLod {
                    epoch: _,
                    tiles,
                    gen_ms,
                    hits,
                    load_ms,
                    generate_ms,
                    store_ms,
                    jar_ms,
                } => {
                    for (key, tile) in tiles {
                        self.inflight_lod_tiles.remove(&key);
                        self.generated += 1;
                        if self.wanted_lod_tiles.contains(&key) {
                            self.insert_lod_tile(key, Arc::new(tile));
                        }
                    }
                    self.record_gen(gen_ms);
                    self.trace_hits += u64::from(hits);
                    self.trace_regenerated += u64::from(4u32.saturating_sub(hits));
                    self.trace_load_ms += load_ms as f64;
                    self.trace_generate_ms += generate_ms as f64;
                    self.trace_store_ms += store_ms as f64;
                    self.trace_jar_ms += jar_ms as f64;
                    if self.trace_first_data_ms.is_none() {
                        self.trace_first_data_ms =
                            Some(self.trace_started.elapsed().as_secs_f32() * 1000.0);
                    }
                }
                JobResult::GeneratedFarLod {
                    epoch: _,
                    key,
                    tile,
                    gen_ms,
                } => {
                    self.inflight_far_tiles.remove(&key);
                    self.record_gen(gen_ms);
                    self.trace_regenerated += 1;
                    if self.trace_first_data_ms.is_none() {
                        self.trace_first_data_ms =
                            Some(self.trace_started.elapsed().as_secs_f32() * 1000.0);
                    }
                    self.generated += 1;
                    if self.wanted_far_set.contains(&key) {
                        self.insert_far_tile(key, Arc::new(tile));
                    }
                }
                JobResult::Meshed {
                    epoch: _,
                    mesh_key,
                    mesh,
                    mesh_ms,
                    cached,
                } => {
                    self.inflight_mesh.remove(&mesh_key);
                    if cached {
                        self.trace_mesh_hits += 1;
                        self.trace_mesh_cache_ms += mesh_ms as f64;
                    } else {
                        self.trace_mesh_regenerated += 1;
                        self.record_mesh(mesh_ms);
                        if mesh_key.lod {
                            self.trace_mesh_lod_ms += mesh_ms as f64;
                        } else {
                            self.trace_mesh_near_ms += mesh_ms as f64;
                        }
                    }
                    if self.trace_first_mesh_ms.is_none() {
                        self.trace_first_mesh_ms =
                            Some(self.trace_started.elapsed().as_secs_f32() * 1000.0);
                    }
                    self.meshed += 1;
                    if self.wanted_mesh.contains(&mesh_key)
                        || self.fallback_mesh.contains(&mesh_key)
                    {
                        self.insert_mesh(mesh_key, Arc::new(mesh));
                    }
                }
                JobResult::MeshedLod {
                    epoch: _,
                    key,
                    mesh,
                    mesh_ms,
                } => {
                    self.inflight_lod_mesh.remove(&key);
                    self.record_mesh(mesh_ms);
                    self.trace_mesh_lod_ms += mesh_ms as f64;
                    self.trace_mesh_regenerated += 1;
                    if self.trace_first_mesh_ms.is_none() {
                        self.trace_first_mesh_ms =
                            Some(self.trace_started.elapsed().as_secs_f32() * 1000.0);
                    }
                    self.meshed += 1;
                    if self.wanted_lod_tiles.contains(&key) || self.fallback_lod_mesh.contains(&key)
                    {
                        self.insert_lod_mesh(key, Arc::new(mesh));
                    }
                }
                JobResult::MeshedFar {
                    epoch: _,
                    key,
                    mesh,
                    mesh_ms,
                } => {
                    self.inflight_far_mesh.remove(&key);
                    self.record_mesh(mesh_ms);
                    self.trace_mesh_lod_ms += mesh_ms as f64;
                    self.trace_mesh_regenerated += 1;
                    if self.trace_first_mesh_ms.is_none() {
                        self.trace_first_mesh_ms =
                            Some(self.trace_started.elapsed().as_secs_f32() * 1000.0);
                    }
                    self.meshed += 1;
                    if self.wanted_far_set.contains(&key) || self.fallback_far_mesh.contains(&key) {
                        self.insert_far_mesh(key, Arc::new(mesh));
                    }
                }
                JobResult::FailedFar {
                    epoch: _,
                    key,
                    message,
                } => {
                    self.inflight_far_tiles.remove(&key);
                    self.inflight_far_mesh.remove(&key);
                    self.failed_far.insert(key);
                    self.last_error = Some(message);
                }
                JobResult::Failed {
                    epoch: _,
                    data_key,
                    mesh_key,
                    message,
                } => {
                    if let Some(key) = data_key {
                        self.inflight_data.remove(&key);
                        self.inflight_lod_tiles.remove(&key);
                        self.inflight_lod_mesh.remove(&key);
                        self.inflight_tiles
                            .remove(&(key.pos.x.div_euclid(2), key.pos.z.div_euclid(2)));
                        self.failed_keys.insert(key);
                    }
                    if let Some(key) = mesh_key {
                        self.inflight_mesh.remove(&key);
                    }
                    self.last_error = Some(message);
                }
            }
        }
    }

    fn record_gen(&mut self, ms: f32) {
        self.gen_ms_total += ms as f64;
        self.gen_samples += 1;
    }

    fn record_mesh(&mut self, ms: f32) {
        self.mesh_ms_total += ms as f64;
        self.mesh_samples += 1;
    }

    fn insert_data(&mut self, key: DataKey, mut data: Arc<ChunkData>) {
        if !self.render_fixture.is_empty() || !self.fixture_entities.is_empty() {
            let mut owned = (*data).clone();
            apply_render_fixture(&mut owned, &self.render_fixture);
            if self.replace_entities {
                owned.entities.clear();
            }
            apply_fixture_entities(&mut owned, &self.fixture_entities);
            data = Arc::new(owned);
        }
        if self.data.insert(key.clone(), data).is_none() {
            self.data_order.push_back(key);
        }
        while self.data.len() > MAX_DATA_CACHE {
            let mut removed = false;
            for _ in 0..self.data_order.len() {
                let Some(oldest) = self.data_order.pop_front() else {
                    break;
                };
                if self.wanted_data.contains(&oldest) {
                    self.data_order.push_back(oldest);
                    continue;
                }
                self.data.remove(&oldest);
                removed = true;
                break;
            }
            if !removed {
                break;
            }
        }
    }

    fn insert_mesh(&mut self, key: MeshKey, mesh: Arc<GpuChunkMesh>) {
        if self.meshes.insert(key.clone(), mesh).is_none() {
            self.mesh_order.push_back(key);
        }
        while self.meshes.len() > MAX_MESH_CACHE {
            let mut removed = false;
            for _ in 0..self.mesh_order.len() {
                let Some(oldest) = self.mesh_order.pop_front() else {
                    break;
                };
                if self.wanted_mesh.contains(&oldest) || self.fallback_mesh.contains(&oldest) {
                    self.mesh_order.push_back(oldest);
                    continue;
                }
                self.meshes.remove(&oldest);
                removed = true;
                break;
            }
            if !removed {
                break;
            }
        }
    }

    fn insert_lod_tile(&mut self, key: DataKey, tile: Arc<LodTile>) {
        if self.lod_tiles.insert(key.clone(), tile).is_none() {
            self.lod_tile_order.push_back(key);
        }
        while self.lod_tiles.len() > MAX_LOD_TILES {
            let mut removed = false;
            for _ in 0..self.lod_tile_order.len() {
                let Some(oldest) = self.lod_tile_order.pop_front() else {
                    break;
                };
                if self.wanted_lod_tiles.contains(&oldest) {
                    self.lod_tile_order.push_back(oldest);
                    continue;
                }
                self.lod_tiles.remove(&oldest);
                removed = true;
                break;
            }
            if !removed {
                break;
            }
        }
    }

    fn insert_lod_mesh(&mut self, key: DataKey, mesh: Arc<GpuChunkMesh>) {
        if self.lod_meshes.insert(key.clone(), mesh).is_none() {
            self.lod_mesh_order.push_back(key);
        }
        while self.lod_meshes.len() > MAX_LOD_TILES {
            let mut removed = false;
            for _ in 0..self.lod_mesh_order.len() {
                let Some(oldest) = self.lod_mesh_order.pop_front() else {
                    break;
                };
                if self.wanted_lod_tiles.contains(&oldest)
                    || self.fallback_lod_mesh.contains(&oldest)
                {
                    self.lod_mesh_order.push_back(oldest);
                    continue;
                }
                self.lod_meshes.remove(&oldest);
                removed = true;
                break;
            }
            if !removed {
                break;
            }
        }
    }

    fn insert_far_tile(&mut self, key: FarLodKey, tile: Arc<LodTile>) {
        if self.far_tiles.insert(key.clone(), tile).is_none() {
            self.far_tile_order.push_back(key);
        }
        while self.far_tiles.len() > MAX_FAR_TILES {
            let mut removed = false;
            for _ in 0..self.far_tile_order.len() {
                let Some(oldest) = self.far_tile_order.pop_front() else {
                    break;
                };
                if self.wanted_far_set.contains(&oldest) {
                    self.far_tile_order.push_back(oldest);
                    continue;
                }
                self.far_tiles.remove(&oldest);
                removed = true;
                break;
            }
            if !removed {
                break;
            }
        }
    }

    fn insert_far_mesh(&mut self, key: FarLodKey, mesh: Arc<GpuChunkMesh>) {
        if self.far_meshes.insert(key.clone(), mesh).is_none() {
            self.far_mesh_order.push_back(key);
        }
        while self.far_meshes.len() > MAX_FAR_TILES {
            let mut removed = false;
            for _ in 0..self.far_mesh_order.len() {
                let Some(oldest) = self.far_mesh_order.pop_front() else {
                    break;
                };
                if self.wanted_far_set.contains(&oldest) || self.fallback_far_mesh.contains(&oldest)
                {
                    self.far_mesh_order.push_back(oldest);
                    continue;
                }
                self.far_meshes.remove(&oldest);
                removed = true;
                break;
            }
            if !removed {
                break;
            }
        }
    }

    fn schedule_meshing(&mut self, max_y: Option<i32>) {
        let Some(config) = self.config.as_ref() else {
            return;
        };
        let seed = config.seed.bits();
        let dimension = config.dimension;
        let epoch = self.epoch;
        let mapping = self.atlas_mapping();
        let model_version = model_version_key(&config.version_id);
        let jar_fp = config.jar_fp;
        let version_id = config.version_id.clone();
        let cache = config.chunk_cache.clone();
        let config_clone = GenConfig {
            seed: config.seed,
            dimension: config.dimension,
            version_id: config.version_id.clone(),
            cache_dir: config.cache_dir.clone(),
            jar_path: config.jar_path.clone(),
            textures: config.textures.clone(),
            chunk_cache: config.chunk_cache.clone(),
            jar_fp: config.jar_fp,
            map_fp: config.map_fp,
        };
        let config_id = self.config_id;
        let mut tiles: Vec<(i64, i64)> = Vec::new();
        let mut seen_tiles: HashSet<(i64, i64)> = HashSet::new();
        for key in &self.wanted_data {
            if (self.data.contains_key(key) && !self.terrain_only.contains(key))
                || self.failed_keys.contains(key)
                || self.inflight_data.contains(key)
            {
                continue;
            }
            let tile = (key.pos.x.div_euclid(2), key.pos.z.div_euclid(2));
            if !seen_tiles.insert(tile) || self.inflight_tiles.contains(&tile) {
                continue;
            }
            tiles.push(tile);
        }
        for (tile_x, tile_z) in tiles {
            let keys = tile_keys(tile_x, tile_z, seed, dimension);
            if keys.iter().any(|key| self.failed_keys.contains(key)) {
                continue;
            }
            let mut any_missing = false;
            for key in &keys {
                if !self.data.contains_key(key) || self.terrain_only.contains(key) {
                    self.inflight_data.insert(key.clone());
                    any_missing = true;
                }
            }
            if !any_missing {
                continue;
            }
            self.inflight_tiles.insert((tile_x, tile_z));
            self.queue.push(Job::GenerateTile {
                epoch,
                config: config_clone.clone(),
                config_id,
                keys,
            });
        }
        for mesh_key in self.wanted_near_render.clone() {
            if self.meshes.contains_key(&mesh_key) || self.inflight_mesh.contains(&mesh_key) {
                continue;
            }
            let center_key = mesh_key.data.clone();
            if self.terrain_only.contains(&center_key) {
                continue;
            }
            let Some(center) = self.data.get(&center_key).cloned() else {
                continue;
            };
            let mut neighbors: [Option<Arc<ChunkData>>; 9] = std::array::from_fn(|_| None);
            neighbors[4] = Some(center);
            let mut complete = true;
            for dz in -1i64..=1i64 {
                for dx in -1i64..=1i64 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let index = ((dz + 1) * 3 + (dx + 1)) as usize;
                    let neighbor_key = DataKey {
                        seed,
                        dimension,
                        pos: ChunkPos::new(center_key.pos.x + dx, center_key.pos.z + dz),
                    };
                    match self.data.get(&neighbor_key) {
                        Some(neighbor) => {
                            if self.terrain_only.contains(&neighbor_key)
                                && self.wanted_data.contains(&neighbor_key)
                            {
                                complete = false;
                            } else {
                                neighbors[index] = Some(neighbor.clone());
                            }
                        }
                        None => {
                            if self.wanted_data.contains(&neighbor_key) {
                                complete = false;
                            }
                        }
                    }
                }
            }
            if !complete {
                continue;
            }
            if self.inflight_mesh.insert(mesh_key.clone()) {
                let lighting = mesh_key.lighting;
                let cache_key = mesh_cache_key(
                    &version_id,
                    Seed::from_bits(seed),
                    dimension,
                    mesh_key.data.pos,
                    max_y,
                    lighting,
                    mapping,
                    jar_fp,
                    model_version,
                    false,
                );
                self.queue.push(Job::MeshNear {
                    epoch,
                    mesh_key,
                    neighbors,
                    options: GpuMeshOptions {
                        max_y,
                        lod_step: 1,
                        mapping,
                        lighting,
                        entity_variant: 0,
                        model_version,
                        anim_time: self.fixture_anim_time,
                    },
                    cache: cache.clone(),
                    cache_key,
                    cache_enabled: self.render_fixture.is_empty()
                        && self.fixture_entities.is_empty(),
                });
            }
        }
        let wanted_lod: HashSet<DataKey> = self.wanted_lod_tiles.iter().cloned().collect();
        let mut lod_tiles_wanted: Vec<(i64, i64)> = Vec::new();
        let mut seen_lod_tiles: HashSet<(i64, i64)> = HashSet::new();
        for data_key in self.wanted_lod_tiles.clone() {
            if self.lod_tiles.contains_key(&data_key) || self.failed_keys.contains(&data_key) {
                continue;
            }
            if let Some(chunk) = self.data.get(&data_key).cloned()
                && !self.terrain_only.contains(&data_key)
            {
                self.insert_lod_tile(data_key, Arc::new(chunk_to_lod_tile(&chunk)));
                continue;
            }
            let tile = (data_key.pos.x.div_euclid(2), data_key.pos.z.div_euclid(2));
            if !seen_lod_tiles.insert(tile) {
                continue;
            }
            let keys = tile_keys(tile.0, tile.1, seed, dimension);
            if keys.iter().any(|key| {
                !wanted_lod.contains(key)
                    || self.failed_keys.contains(key)
                    || self.inflight_lod_tiles.contains(key)
                    || self.lod_tiles.contains_key(key)
            }) {
                continue;
            }
            lod_tiles_wanted.push(tile);
        }
        for (tile_x, tile_z) in lod_tiles_wanted {
            let keys = tile_keys(tile_x, tile_z, seed, dimension);
            for key in &keys {
                self.inflight_lod_tiles.insert(key.clone());
            }
            self.queue.push(Job::GenerateLod {
                epoch,
                config: config_clone.clone(),
                config_id,
                keys,
            });
        }
        for data_key in self.wanted_lod_tiles.clone() {
            if self.lod_meshes.contains_key(&data_key)
                || self.inflight_lod_mesh.contains(&data_key)
                || self.failed_keys.contains(&data_key)
            {
                continue;
            }
            let Some(center) = self.lod_tiles.get(&data_key).cloned() else {
                continue;
            };
            let mut neighbors: [Option<Arc<LodTile>>; 9] = std::array::from_fn(|_| None);
            neighbors[4] = Some(center);
            let mut complete = true;
            for dz in -1i64..=1i64 {
                for dx in -1i64..=1i64 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let index = ((dz + 1) * 3 + (dx + 1)) as usize;
                    let neighbor_key = DataKey {
                        seed,
                        dimension,
                        pos: ChunkPos::new(data_key.pos.x + dx, data_key.pos.z + dz),
                    };
                    if !wanted_lod.contains(&neighbor_key) {
                        continue;
                    }
                    match self.lod_tiles.get(&neighbor_key) {
                        Some(tile) => neighbors[index] = Some(tile.clone()),
                        None => {
                            if !self.failed_keys.contains(&neighbor_key) {
                                complete = false;
                            }
                        }
                    }
                }
            }
            if !complete {
                continue;
            }
            if self.inflight_lod_mesh.insert(data_key.clone()) {
                self.queue.push(Job::MeshLod {
                    epoch,
                    key: data_key,
                    neighbors,
                    mapping,
                    max_y,
                });
            }
        }
        for key in self.wanted_far.clone() {
            if self.far_tiles.contains_key(&key)
                || self.failed_far.contains(&key)
                || self.inflight_far_tiles.contains(&key)
            {
                continue;
            }
            self.inflight_far_tiles.insert(key.clone());
            self.queue.push(Job::GenerateFarLod {
                epoch,
                config: config_clone.clone(),
                config_id,
                key,
            });
        }
        for key in self.wanted_far.clone() {
            if self.far_meshes.contains_key(&key)
                || self.inflight_far_mesh.contains(&key)
                || self.failed_far.contains(&key)
            {
                continue;
            }
            let Some(center) = self.far_tiles.get(&key).cloned() else {
                continue;
            };
            let mut neighbors: [Option<Arc<LodTile>>; 9] = std::array::from_fn(|_| None);
            neighbors[4] = Some(center);
            let mut complete = true;
            for dz in -1i64..=1i64 {
                for dx in -1i64..=1i64 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let index = ((dz + 1) * 3 + (dx + 1)) as usize;
                    let neighbor_key = FarLodKey {
                        seed: key.seed,
                        dimension: key.dimension,
                        tile_x: key.tile_x + dx,
                        tile_z: key.tile_z + dz,
                        cell_size: key.cell_size,
                    };
                    if !self.wanted_far_set.contains(&neighbor_key)
                        || self.failed_far.contains(&neighbor_key)
                    {
                        continue;
                    }
                    match self.far_tiles.get(&neighbor_key) {
                        Some(tile) => neighbors[index] = Some(tile.clone()),
                        None => complete = false,
                    }
                }
            }
            if !complete {
                continue;
            }
            if self.inflight_far_mesh.insert(key.clone()) {
                self.queue.push(Job::MeshFarLod {
                    epoch,
                    key,
                    neighbors,
                    mapping,
                    max_y,
                });
            }
        }
    }

    pub fn update(
        &mut self,
        center: ChunkPos,
        radius: i32,
        lod: bool,
        lod_range: i32,
        max_y: Option<i32>,
        lighting: LightingMode,
    ) -> StreamStatus {
        self.drain_results();
        let radius = radius.clamp(1, 8);
        let lod_range = lod_range.clamp(LOD_RANGE_MIN, LOD_RANGE_MAX);
        let changed = self.last_center != Some(center)
            || self.last_radius != radius
            || self.last_lod != lod
            || self.last_lod_range != lod_range
            || self.last_cut != max_y
            || self.last_lighting != lighting;
        if changed {
            self.recenter(center, radius, lod, lod_range, max_y, lighting);
        }
        self.schedule_meshing(max_y);
        let queued_jobs = self.queue.len();
        let inflight = self.inflight_data.len()
            + self.inflight_mesh.len()
            + self.inflight_lod_tiles.len()
            + self.inflight_lod_mesh.len()
            + self.inflight_far_tiles.len()
            + self.inflight_far_mesh.len();
        let near_total = self
            .wanted_near_render
            .iter()
            .filter(|key| !self.failed_keys.contains(&key.data))
            .count();
        let near_loaded = self
            .wanted_near_render
            .iter()
            .filter(|key| self.meshes.contains_key(*key) || self.failed_keys.contains(&key.data))
            .count();
        let lod_total = self
            .wanted_lod_tiles
            .iter()
            .filter(|key| !self.failed_keys.contains(key))
            .count()
            + self
                .wanted_far
                .iter()
                .filter(|key| !self.failed_far.contains(key))
                .count();
        let lod_loaded = self
            .wanted_lod_tiles
            .iter()
            .filter(|key| self.lod_meshes.contains_key(key) || self.failed_keys.contains(key))
            .count()
            + self
                .wanted_far
                .iter()
                .filter(|key| self.far_meshes.contains_key(key) || self.failed_far.contains(key))
                .count();
        let near_pending = self
            .wanted_near_render
            .iter()
            .filter(|key| !self.meshes.contains_key(*key) && !self.failed_keys.contains(&key.data))
            .count();
        let lod_pending = self
            .wanted_lod_tiles
            .iter()
            .filter(|key| !self.lod_meshes.contains_key(key) && !self.failed_keys.contains(key))
            .count()
            + self
                .wanted_far
                .iter()
                .filter(|key| !self.far_meshes.contains_key(key) && !self.failed_far.contains(key))
                .count();
        let busy = near_pending > 0 || lod_pending > 0 || queued_jobs > 0 || inflight > 0;
        if self.trace_enabled
            && !busy
            && !self.trace_logged
            && near_loaded >= near_total
            && lod_loaded >= lod_total
            && (near_loaded > 0 || lod_loaded > 0)
        {
            self.trace_logged = true;
            eprintln!(
                "CACHE TRACE load=1 total_ms={:.1} first_data_ms={:.1} first_mesh_ms={:.1} near={}/{} lod={}/{} hits={} regenerated={} meshes={} mesh_hits={} mesh_regenerated={} cache_load_ms={:.1} worldgen_ms={:.1} cache_store_ms={:.1} jar_ms={:.1} mesh_near_ms={:.1} mesh_lod_ms={:.1} mesh_cache_ms={:.1}",
                self.trace_started.elapsed().as_secs_f32() * 1000.0,
                self.trace_first_data_ms.unwrap_or(-1.0),
                self.trace_first_mesh_ms.unwrap_or(-1.0),
                near_loaded,
                near_total,
                lod_loaded,
                lod_total,
                self.trace_hits,
                self.trace_regenerated,
                self.meshed,
                self.trace_mesh_hits,
                self.trace_mesh_regenerated,
                self.trace_load_ms,
                self.trace_generate_ms,
                self.trace_store_ms,
                self.trace_jar_ms,
                self.trace_mesh_near_ms,
                self.trace_mesh_lod_ms,
                self.trace_mesh_cache_ms
            );
        }
        StreamStatus {
            busy,
            near_loaded,
            near_total,
            lod_loaded,
            lod_total,
            queued_jobs,
            generated: self.generated,
            meshed: self.meshed,
            avg_gen_ms: if self.gen_samples > 0 {
                (self.gen_ms_total / self.gen_samples as f64) as f32
            } else {
                0.0
            },
            avg_mesh_ms: if self.mesh_samples > 0 {
                (self.mesh_ms_total / self.mesh_samples as f64) as f32
            } else {
                0.0
            },
            started: self.queue.pushed.load(Ordering::Relaxed),
            mesh_ms_total: self.mesh_ms_total,
            workers: self.workers,
            last_error: self.last_error.clone(),
        }
    }

    pub fn surface_y(&self, x: i32, z: i32) -> Option<i32> {
        for chunk in self.data.values() {
            let ox = chunk.position.block_x() as i32;
            let oz = chunk.position.block_z() as i32;
            if x < ox || x >= ox + 16 || z < oz || z >= oz + 16 {
                continue;
            }
            for y in (chunk.min_y..chunk.min_y + chunk.height).rev() {
                if let Some(block) = chunk.block_at(x - ox, y, z - oz)
                    && !block.air
                {
                    return Some(y);
                }
            }
        }
        None
    }

    pub fn fixture_entities_front_present(
        &self,
        target_x: f32,
        target_z: f32,
        radius: f32,
    ) -> bool {
        let front: Vec<&SimpleEntity> = self
            .fixture_entities
            .iter()
            .filter(|e| (e.x - target_x).abs() <= radius && (e.z - target_z).abs() <= radius)
            .collect();
        !front.is_empty()
            && front.iter().all(|entity| {
                self.data
                    .values()
                    .any(|chunk| fixture_entity_in_chunk(chunk, entity))
            })
    }

    pub fn fixture_entities_present(&self) -> bool {
        !self.fixture_entities.is_empty()
            && self.fixture_entities.iter().all(|entity| {
                self.data
                    .values()
                    .any(|chunk| fixture_entity_in_chunk(chunk, entity))
            })
    }

    pub fn fixture_entity_summary(&self) -> Vec<String> {
        self.fixture_entities
            .iter()
            .map(|entity| {
                let loaded = self
                    .data
                    .values()
                    .any(|chunk| fixture_entity_in_chunk(chunk, entity));
                format!(
                    "{}@{:.1},{:.1},{:.1} loaded={} equip={:?}",
                    entity.kind, entity.x, entity.y, entity.z, loaded, entity.equipment
                )
            })
            .collect()
    }

    pub fn advance_fixture_animation(&mut self, time: f32) {
        if self.fixture_entities.is_empty() {
            return;
        }
        let animated = self
            .fixture_entities
            .iter()
            .any(|entity| mcseedr_renderer::gallery_keyframed(&entity.kind, entity.baby()));
        if !animated {
            return;
        }
        let tick = (time.max(0.0) * 10.0).floor() as u64;
        if tick == self.fixture_anim_tick {
            return;
        }
        self.fixture_anim_tick = tick;
        self.fixture_anim_time = Some(time);
        let fixture = &self.fixture_entities;
        let mut keys: Vec<DataKey> = Vec::new();
        for (key, chunk) in &self.data {
            if fixture
                .iter()
                .any(|entity| fixture_entity_in_chunk(chunk, entity))
            {
                keys.push(key.clone());
            }
        }
        self.meshes
            .retain(|mesh_key, _| !keys.contains(&mesh_key.data));
        self.mesh_order
            .retain(|mesh_key| self.meshes.contains_key(mesh_key));
        self.inflight_mesh
            .retain(|mesh_key| !keys.contains(&mesh_key.data));
        self.raymarch_cache = None;
    }

    pub fn set_fixture_entities(&mut self, entities: Vec<SimpleEntity>) {
        self.replace_entities = false;
        self.fixture_entities = entities;
        self.fixture_anim_time = None;
        self.fixture_anim_tick = u64::MAX;
        let fixture = self.fixture_entities.clone();
        for data in self.data.values_mut() {
            let chunk = Arc::make_mut(data);
            apply_fixture_entities(chunk, &fixture);
        }
        self.raymarch_cache = None;
        self.raymarch_entity_state = None;
        self.invalidate_meshes();
    }

    pub fn set_bench_entities(&mut self, entities: Vec<SimpleEntity>) {
        self.replace_entities = true;
        self.fixture_entities = entities;
        self.fixture_anim_time = None;
        self.fixture_anim_tick = u64::MAX;
        let fixture = self.fixture_entities.clone();
        for data in self.data.values_mut() {
            let chunk = Arc::make_mut(data);
            chunk.entities.clear();
            apply_fixture_entities(chunk, &fixture);
        }
        self.raymarch_cache = None;
        self.raymarch_entity_state = None;
        self.invalidate_meshes();
    }

    pub fn set_render_fixture(&mut self, blocks: Vec<RenderFixtureBlock>) {
        self.render_fixture = blocks;
        let fixture = self.render_fixture.clone();
        for data in self.data.values_mut() {
            let chunk = Arc::make_mut(data);
            apply_render_fixture(chunk, &fixture);
        }
        self.raymarch_cache = None;
        self.invalidate_meshes();
    }

    pub fn set_ray_fixture(&mut self, blocks: Vec<(i32, i32, i32, VoxelBlock)>) {
        self.set_ray_fixture_boxes(
            blocks
                .into_iter()
                .map(|(x, y, z, block)| (x, y, z, block, Vec::new(), [0, 0], Vec::new()))
                .collect(),
        );
    }

    pub fn set_ray_fixture_boxes(&mut self, blocks: Vec<RayFixtureEntry>) {
        self.ray_fixture = blocks
            .into_iter()
            .map(|(x, y, z, block, boxes, uvs, quads)| RayFixtureBlock {
                x,
                y,
                z,
                block,
                boxes,
                uvs,
                quads,
            })
            .collect();
        self.raymarch_cache = None;
    }

    pub fn raymarch_world(&mut self, cut: Option<i32>, time: f32) -> Arc<RaymarchWorld> {
        let Some(config) = self.config.as_ref() else {
            return Arc::new(RaymarchWorld::empty());
        };
        let tick = (time.max(0.0) * 20.0).floor() * 0.05;
        let seed = config.seed.bits();
        let dimension = config.dimension;
        let mut seen = HashSet::new();
        let mut chunks: Vec<Arc<ChunkData>> = Vec::new();
        for mesh_key in &self.wanted_near_render {
            let key = &mesh_key.data;
            if key.seed != seed
                || key.dimension != dimension
                || self.terrain_only.contains(key)
                || !seen.insert(key.pos)
            {
                continue;
            }
            if let Some(chunk) = self.data.get(key) {
                chunks.push(chunk.clone());
            }
        }
        chunks.sort_by_key(|chunk| (chunk.position.x, chunk.position.z));
        let mut far_keys: Vec<(i64, i64, i32)> = Vec::new();
        let mut far_seen = HashSet::new();
        for key in self.wanted_far.iter().chain(self.fallback_far_mesh.iter()) {
            if self.far_tiles.contains_key(key) {
                let tuple = (key.tile_x, key.tile_z, key.cell_size);
                if far_seen.insert(tuple) {
                    far_keys.push(tuple);
                }
            }
        }
        far_keys.sort();
        let mut far_lookup = HashMap::new();
        for key in self.wanted_far.iter().chain(self.fallback_far_mesh.iter()) {
            far_lookup
                .entry((key.tile_x, key.tile_z, key.cell_size))
                .or_insert(key);
        }
        let mut far_tiles: Vec<Arc<LodTile>> = Vec::with_capacity(far_keys.len());
        let mut lod_keys: Vec<(i64, i64)> = Vec::new();
        let mut lod_seen = HashSet::new();
        let mut lod_lookup = HashMap::new();
        for key in self
            .wanted_lod_tiles
            .iter()
            .chain(self.fallback_lod_mesh.iter())
        {
            if self.lod_tiles.contains_key(key) {
                let tuple = (key.pos.x, key.pos.z);
                if lod_seen.insert(tuple) {
                    lod_keys.push(tuple);
                }
                lod_lookup.entry(tuple).or_insert(key);
            }
        }
        lod_keys.sort();
        for tuple in &lod_keys {
            if let Some(key) = lod_lookup.get(tuple)
                && let Some(tile) = self.lod_tiles.get(*key)
            {
                far_tiles.push(tile.clone());
            }
        }
        for tuple in &far_keys {
            if let Some(key) = far_lookup.get(tuple)
                && let Some(tile) = self.far_tiles.get(*key)
            {
                far_tiles.push(tile.clone());
            }
        }
        let mut hasher = DefaultHasher::new();
        seed.hash(&mut hasher);
        dimension.hash(&mut hasher);
        cut.hash(&mut hasher);
        for chunk in &chunks {
            chunk.position.hash(&mut hasher);
        }
        for key in &far_keys {
            key.hash(&mut hasher);
        }
        for key in &lod_keys {
            key.hash(&mut hasher);
        }
        for fixture in &self.ray_fixture {
            fixture.x.hash(&mut hasher);
            fixture.y.hash(&mut hasher);
            fixture.z.hash(&mut hasher);
            fixture.block.color.hash(&mut hasher);
            fixture.block.face_tiles.hash(&mut hasher);
            fixture.block.emission.hash(&mut hasher);
            fixture.block.layer.hash(&mut hasher);
            fixture.boxes.len().hash(&mut hasher);
            for ray_box in &fixture.boxes {
                for value in ray_box.min.iter().chain(ray_box.max.iter()) {
                    value.to_bits().hash(&mut hasher);
                }
            }
            fixture.uvs.hash(&mut hasher);
            fixture.quads.len().hash(&mut hasher);
            for quad in &fixture.quads {
                for value in [
                    quad.c0[0],
                    quad.c0[1],
                    quad.c0[2],
                    quad.c1[0],
                    quad.c1[1],
                    quad.c1[2],
                    quad.c2[0],
                    quad.c2[1],
                    quad.c2[2],
                    quad.c3[0],
                    quad.c3[1],
                    quad.c3[2],
                    quad.uv0[0],
                    quad.uv0[1],
                    quad.uv0[2],
                    quad.uv0[3],
                    quad.uv1[0],
                    quad.uv1[1],
                    quad.uv1[2],
                    quad.uv1[3],
                    quad.shade,
                ] {
                    value.to_bits().hash(&mut hasher);
                }
                quad.tile.hash(&mut hasher);
                quad.tint.hash(&mut hasher);
                quad.qflags.hash(&mut hasher);
            }
        }
        let signature = hasher.finish();
        if let Some((cached, world)) = &mut self.raymarch_cache
            && *cached == signature
        {
            if let Some((origin, ranges, entities, cached_tick)) = &mut self.raymarch_entity_state
                && *cached_tick != tick
                && !entities.is_empty()
            {
                let started = std::time::Instant::now();
                let shift = *origin;
                let generated: Vec<Vec<RayQuad>> = entities
                    .iter()
                    .map(|entity| {
                        let mut quads = entity_ray_quads_entity_at(entity, tick);
                        for quad in &mut quads {
                            for corner in [&mut quad.c0, &mut quad.c1, &mut quad.c2, &mut quad.c3] {
                                corner[0] -= shift[0];
                                corner[1] -= shift[1];
                                corner[2] -= shift[2];
                            }
                        }
                        quads
                    })
                    .collect();
                let fits = ranges.len() == generated.len()
                    && ranges
                        .iter()
                        .zip(generated.iter())
                        .all(|((offset, count), quads)| {
                            *count == quads.len() && offset + count <= world.quads.len()
                        });
                if fits {
                    let updated = Arc::make_mut(world);
                    let mut total = 0usize;
                    for ((offset, count), quads) in ranges.iter().zip(generated.iter()) {
                        updated.quads[*offset..*offset + *count].copy_from_slice(quads);
                        total += *count;
                    }
                    updated.pose_generation = updated.pose_generation.wrapping_add(1);
                    *cached_tick = tick;
                    let ms = started.elapsed().as_secs_f32() * 1000.0;
                    if std::env::var_os("MCSEEDR_RAY_ENTITY_DEBUG").is_some() {
                        let shared = Arc::strong_count(world) > 1;
                        eprintln!(
                            "RAY_ENTITY_UPDATE ms={:.3} entities={} quads={} tick={:.2} reused_buffer=true cloned_world={}",
                            ms,
                            entities.len(),
                            total,
                            tick,
                            shared
                        );
                    }
                    let out = world.clone();
                    return out;
                }
                self.raymarch_cache = None;
                self.raymarch_entity_state = None;
                return self.raymarch_world(cut, time);
            }
            return world.clone();
        }
        let (built, origin, ranges, entities) =
            build_raymarch_world(&chunks, cut, &self.ray_fixture, tick, &far_tiles);
        let world = Arc::new(built);
        self.raymarch_entity_state = Some((origin, ranges, entities, tick));
        self.raymarch_cache = Some((signature, world.clone()));
        world
    }

    pub fn render_chunks(&self) -> Vec<RenderChunk> {
        let mut chosen: HashMap<(i64, i64), (u8, RenderChunk)> = HashMap::new();
        let mut add = |mesh_key: &MeshKey, priority: u8| {
            let Some(mesh) = self.meshes.get(mesh_key) else {
                return;
            };
            let pos = (mesh_key.data.pos.x, mesh_key.data.pos.z);
            let replace = chosen
                .get(&pos)
                .map(|(existing, _)| priority > *existing)
                .unwrap_or(true);
            if replace {
                chosen.insert(
                    pos,
                    (
                        priority,
                        RenderChunk {
                            id: mesh_key.gpu_id(),
                            origin: mesh.origin,
                            bounds_min: mesh.bounds_min,
                            bounds_max: mesh.bounds_max,
                            mesh: mesh.clone(),
                            fade_in: mesh_key.lod,
                        },
                    ),
                );
            }
        };
        for mesh_key in &self.wanted_near_render {
            add(mesh_key, 4);
        }
        for mesh_key in &self.fallback_mesh {
            if !mesh_key.lod {
                add(mesh_key, 3);
            }
        }
        drop(add);
        let mut out: Vec<RenderChunk> = chosen.into_values().map(|(_, chunk)| chunk).collect();
        for key in &self.wanted_lod_tiles {
            if let Some(mesh) = self.lod_meshes.get(key) {
                out.push(RenderChunk {
                    id: lod_data_gpu_id(key),
                    origin: mesh.origin,
                    bounds_min: mesh.bounds_min,
                    bounds_max: mesh.bounds_max,
                    mesh: mesh.clone(),
                    fade_in: true,
                });
            }
        }
        for key in &self.fallback_lod_mesh {
            if self.wanted_lod_tiles.contains(key) {
                continue;
            }
            if let Some(mesh) = self.lod_meshes.get(key) {
                out.push(RenderChunk {
                    id: lod_data_gpu_id(key),
                    origin: mesh.origin,
                    bounds_min: mesh.bounds_min,
                    bounds_max: mesh.bounds_max,
                    mesh: mesh.clone(),
                    fade_in: true,
                });
            }
        }
        for key in &self.wanted_far {
            if let Some(mesh) = self.far_meshes.get(key) {
                out.push(RenderChunk {
                    id: key.gpu_id(),
                    origin: mesh.origin,
                    bounds_min: mesh.bounds_min,
                    bounds_max: mesh.bounds_max,
                    mesh: mesh.clone(),
                    fade_in: true,
                });
            }
        }
        for key in &self.fallback_far_mesh {
            if self.wanted_far_set.contains(key) {
                continue;
            }
            if let Some(mesh) = self.far_meshes.get(key) {
                out.push(RenderChunk {
                    id: key.gpu_id(),
                    origin: mesh.origin,
                    bounds_min: mesh.bounds_min,
                    bounds_max: mesh.bounds_max,
                    mesh: mesh.clone(),
                    fade_in: true,
                });
            }
        }
        out.sort_by(|a, b| {
            a.origin[0]
                .total_cmp(&b.origin[0])
                .then_with(|| a.origin[2].total_cmp(&b.origin[2]))
        });
        out
    }

    pub fn trace_enabled(&self) -> bool {
        self.trace_enabled
    }

    pub fn load_elapsed_ms(&self) -> f32 {
        self.trace_started.elapsed().as_secs_f32() * 1000.0
    }

    pub fn chunk_data(&self, key: &DataKey) -> Option<&Arc<ChunkData>> {
        self.data.get(key)
    }

    pub fn biome_entry_at(&self, x: i32, y: i32, z: i32) -> Option<&BiomeEntry> {
        let config = self.config.as_ref()?;
        let chunk_x = (x as i64).div_euclid(16);
        let chunk_z = (z as i64).div_euclid(16);
        let key = DataKey {
            seed: config.seed.bits(),
            dimension: config.dimension,
            pos: ChunkPos::new(chunk_x, chunk_z),
        };
        let chunk = self.data.get(&key)?;
        let local_x = x - (chunk_x * 16) as i32;
        let local_z = z - (chunk_z * 16) as i32;
        chunk.biome_at(local_x, y, local_z)
    }

    pub fn biome_name_at(&self, x: i32, y: i32, z: i32) -> Option<String> {
        let config = self.config.as_ref()?;
        let chunk_x = (x as i64).div_euclid(16);
        let chunk_z = (z as i64).div_euclid(16);
        let key = DataKey {
            seed: config.seed.bits(),
            dimension: config.dimension,
            pos: ChunkPos::new(chunk_x, chunk_z),
        };
        let chunk = self.data.get(&key)?;
        let local_x = x - (chunk_x * 16) as i32;
        let local_z = z - (chunk_z * 16) as i32;
        chunk
            .biome_at(local_x, y, local_z)
            .map(|biome| biome.name.clone())
    }

    pub fn near_chunk_keys(&self) -> Vec<DataKey> {
        self.wanted_near_render
            .iter()
            .map(|key| key.data.clone())
            .collect()
    }

    pub fn raycast(&self, origin: [f64; 3], dir: [f64; 3], max_distance: f64) -> Option<HoverHit> {
        let config = self.config.as_ref()?;
        let mut x = origin[0].floor() as i64;
        let mut y = origin[1].floor() as i64;
        let mut z = origin[2].floor() as i64;
        let step_x = if dir[0] >= 0.0 { 1i64 } else { -1 };
        let step_y = if dir[1] >= 0.0 { 1i64 } else { -1 };
        let step_z = if dir[2] >= 0.0 { 1i64 } else { -1 };
        let delta_x = if dir[0].abs() < 1e-12 {
            f64::INFINITY
        } else {
            (1.0 / dir[0]).abs()
        };
        let delta_y = if dir[1].abs() < 1e-12 {
            f64::INFINITY
        } else {
            (1.0 / dir[1]).abs()
        };
        let delta_z = if dir[2].abs() < 1e-12 {
            f64::INFINITY
        } else {
            (1.0 / dir[2]).abs()
        };
        let next_boundary = |value: f64, cell: i64, step: i64| -> f64 {
            if step > 0 {
                (cell as f64 + 1.0 - value) / step as f64
            } else {
                (value - cell as f64) / (-step) as f64
            }
        };
        let mut t_max_x;
        let mut t_max_y;
        let mut t_max_z;
        if dir[0].abs() < 1e-12 {
            t_max_x = f64::INFINITY;
        } else {
            t_max_x = next_boundary(origin[0], x, step_x) / dir[0].abs();
        }
        if dir[1].abs() < 1e-12 {
            t_max_y = f64::INFINITY;
        } else {
            t_max_y = next_boundary(origin[1], y, step_y) / dir[1].abs();
        }
        if dir[2].abs() < 1e-12 {
            t_max_z = f64::INFINITY;
        } else {
            t_max_z = next_boundary(origin[2], z, step_z) / dir[2].abs();
        }
        let mut travelled;
        for _ in 0..640 {
            let chunk_x = x.div_euclid(16);
            let chunk_z = z.div_euclid(16);
            let key = DataKey {
                seed: config.seed.bits(),
                dimension: config.dimension,
                pos: ChunkPos::new(chunk_x, chunk_z),
            };
            if let Some(chunk) = self.data.get(&key) {
                let local_x = x - chunk_x * 16;
                let local_z = z - chunk_z * 16;
                if let Some(entry) = chunk.block_at(local_x as i32, y as i32, local_z as i32)
                    && !entry.air
                {
                    let biome = chunk
                        .biome_at(local_x as i32, y as i32, local_z as i32)
                        .map(|biome| biome.name.clone())
                        .unwrap_or_else(|| "unknown".to_string());
                    return Some(HoverHit {
                        x,
                        y,
                        z,
                        biome,
                        block: entry.name.clone(),
                    });
                }
            }
            if t_max_x <= t_max_y && t_max_x <= t_max_z {
                travelled = t_max_x;
                x = x.saturating_add(step_x);
                t_max_x += delta_x;
            } else if t_max_y <= t_max_z {
                travelled = t_max_y;
                y = y.saturating_add(step_y);
                t_max_y += delta_y;
            } else {
                travelled = t_max_z;
                z = z.saturating_add(step_z);
                t_max_z += delta_z;
            }
            if travelled > max_distance {
                break;
            }
        }
        None
    }
}

impl Drop for ChunkStreamer {
    fn drop(&mut self) {
        self.queue.shutdown.store(true, Ordering::Relaxed);
        self.queue.epoch.fetch_add(1, Ordering::Relaxed);
        self.queue.clear_jobs();
        self.queue.cv.notify_all();
        for handle in self.worker_handles.drain(..) {
            let _ = handle.join();
        }
    }
}

fn pack_rgb(color: [u8; 3]) -> u32 {
    (u32::from(color[0]) << 16) | (u32::from(color[1]) << 8) | u32::from(color[2])
}

fn far_uv_scale(cell_size: f32) -> f32 {
    let n = if cell_size <= 2.0 {
        cell_size.max(1.0)
    } else if cell_size <= 8.0 {
        2.0
    } else {
        1.0
    };
    n / cell_size.max(0.5)
}

fn build_ray_far(builder: &mut RaymarchWorldBuilder, tiles: &[Arc<LodTile>], origin: [i32; 3]) {
    let mut levels = [[0i32; 4]; FAR_LEVELS];
    let mut bases = [[0u32; 4]; FAR_LEVELS];
    let mut tiles_info: Vec<(usize, i32, i64, i64, f32, i64, i64)> = Vec::new();
    let mut min_x = [i64::MAX; FAR_LEVELS];
    let mut max_x = [i64::MIN; FAR_LEVELS];
    let mut min_z = [i64::MAX; FAR_LEVELS];
    let mut max_z = [i64::MIN; FAR_LEVELS];
    for (index, tile) in tiles.iter().enumerate() {
        let cell_size = tile.cell_size.max(1.0);
        let level = (cell_size.round() as u32).trailing_zeros() as usize;
        if level >= FAR_LEVELS || tile.columns.is_empty() {
            continue;
        }
        let side = 16i64 * cell_size.round() as i64;
        let tx = tile.origin_x.div_euclid(side);
        let tz = tile.origin_z.div_euclid(side);
        min_x[level] = min_x[level].min(tx);
        max_x[level] = max_x[level].max(tx);
        min_z[level] = min_z[level].min(tz);
        max_z[level] = max_z[level].max(tz);
        tiles_info.push((
            level,
            index as i32,
            tx,
            tz,
            cell_size,
            tile.origin_x,
            tile.origin_z,
        ));
    }
    let mut ids: Vec<u32> = Vec::new();
    for level in 0..FAR_LEVELS {
        if min_x[level] > max_x[level] {
            continue;
        }
        let width = (max_x[level] - min_x[level] + 1) as usize;
        let height = (max_z[level] - min_z[level] + 1) as usize;
        let base = ids.len();
        levels[level] = [
            min_x[level] as i32,
            min_z[level] as i32,
            width as i32,
            height as i32,
        ];
        bases[level] = [base as u32, 0, 0, 0];
        ids.resize(base + width * height, u32::MAX);
    }
    let id_count = ids.len();
    for (new_id, &(level, _tile_index, tx, tz, _cell_size, _origin_x, _origin_z)) in
        tiles_info.iter().enumerate()
    {
        let width = levels[level][2] as usize;
        let lx = (tx - levels[level][0] as i64) as usize;
        let lz = (tz - levels[level][1] as i64) as usize;
        if lx < width && lz < levels[level][3] as usize {
            ids[bases[level][0] as usize + lz * width + lx] = new_id as u32;
        }
    }
    let mut cells: Vec<u32> = Vec::with_capacity(tiles.len() * 256 * 10);
    let mut descriptors: Vec<u32> = Vec::with_capacity(tiles.len() * FAR_TILE_WORDS);
    let min_y = origin[1] as f32;
    let mut max_reach = 0.0f32;
    let mut global_max = 0.0f32;
    for (level, tile_index, tx, tz, cell_size, origin_x, origin_z) in tiles_info {
        let tile = &tiles[tile_index as usize];
        let cells_offset = id_count + cells.len();
        let mut max_height = f32::NEG_INFINITY;
        let uv_scale = far_uv_scale(cell_size);
        let cover_uv_scale = 1.0 / cell_size;
        for iz in 0..16usize {
            for ix in 0..16usize {
                let column = if tile.cells == 16 {
                    tile.columns.get(iz * 16 + ix)
                } else {
                    None
                };
                let Some(column) = column else {
                    cells.extend_from_slice(&[0x8000_0000; 10]);
                    continue;
                };
                if !column.height.is_finite() || column.block.air {
                    cells.extend_from_slice(&[0x8000_0000; 10]);
                    continue;
                }
                let cover = column.has_cover();
                let water = !cover && column.block.fluid == VoxelFluid::Water;
                let block = if cover { &column.cover } else { &column.block };
                let heights: [f32; 4] = if cover {
                    [column.cover_top; 4]
                } else if water {
                    [column.height; 4]
                } else {
                    let ch = column.corner_heights;
                    let fallback = column.height;
                    [
                        if ch[3].is_finite() { ch[3] } else { fallback },
                        if ch[2].is_finite() { ch[2] } else { fallback },
                        if ch[1].is_finite() { ch[1] } else { fallback },
                        if ch[0].is_finite() { ch[0] } else { fallback },
                    ]
                };
                let colors: [[u8; 3]; 4] = if cover {
                    [block.top_tint; 4]
                } else if water {
                    [column.corner_colors[0]; 4]
                } else {
                    [
                        column.corner_colors[3],
                        column.corner_colors[2],
                        column.corner_colors[1],
                        column.corner_colors[0],
                    ]
                };
                let mut flags = RAYMARCH_FLAG_FAR | ((u32::from(block.emission) & 0xff) << 8);
                if water || (block.fluid == VoxelFluid::Water && !cover) {
                    flags |= RAYMARCH_FLAG_WATER;
                }
                if block.fluid == VoxelFluid::Lava && !cover {
                    flags |= RAYMARCH_FLAG_LAVA;
                }
                let material = RaymarchMaterial {
                    base_color: pack_rgb(block.color),
                    tint: pack_rgb(block.tint),
                    top_tint: pack_rgb(block.top_tint),
                    tiles0: u32::from(block.face_tiles[0]) | (u32::from(block.face_tiles[1]) << 16),
                    tiles1: u32::from(block.face_tiles[2]) | (u32::from(block.face_tiles[3]) << 16),
                    tiles2: u32::from(block.face_tiles[4]) | (u32::from(block.face_tiles[5]) << 16),
                    plant_tile: 0,
                    fluid_tile: u32::from(block.fluid_tile),
                    flags,
                    pad0: 0,
                    pad1: 0,
                    pad2: 0,
                    geom_offset: 0,
                    geom_count: 0,
                };
                let material_id = builder.intern_material(material);
                for h in heights {
                    let rel = h - min_y;
                    max_height = max_height.max(rel);
                    cells.push(rel.to_bits());
                }
                for color in colors {
                    cells.push(pack_rgb(color));
                }
                cells.push(material_id);
                let uv = if cover { cover_uv_scale } else { uv_scale };
                cells.push(uv.to_bits());
            }
        }
        if !max_height.is_finite() {
            max_height = 0.0;
        }
        global_max = global_max.max(max_height);
        let side = 16.0 * cell_size;
        descriptors.push(((origin_x as f32) - origin[0] as f32).to_bits());
        descriptors.push(((origin_z as f32) - origin[2] as f32).to_bits());
        descriptors.push(cell_size.to_bits());
        descriptors.push(0);
        descriptors.push(cells_offset as u32);
        descriptors.push(max_height.to_bits());
        descriptors.push(side.to_bits());
        descriptors.push(0);
        let corners = [
            origin_x as f32 - origin[0] as f32,
            origin_z as f32 - origin[2] as f32,
            origin_x as f32 - origin[0] as f32 + side,
            origin_z as f32 - origin[2] as f32 + side,
        ];
        for cx in [corners[0], corners[2]] {
            for cz in [corners[1], corners[3]] {
                max_reach = max_reach.max((cx * cx + cz * cz).sqrt());
            }
        }
        let _ = (level, tx, tz);
    }
    if descriptors.is_empty() {
        return;
    }
    let cell_base = id_count;
    let tile_base = id_count + cells.len();
    let far_offset = builder.brick_word_count();
    let mut words = Vec::with_capacity(id_count + cells.len() + descriptors.len());
    words.extend_from_slice(&ids);
    words.extend_from_slice(&cells);
    words.extend_from_slice(&descriptors);
    let count = descriptors.len() / FAR_TILE_WORDS;
    builder.set_far(
        words,
        levels,
        bases,
        [far_offset, tile_base as u32, cell_base as u32, count as u32],
        [max_reach + 64.0, global_max + 2.0, 0.0, 0.0],
    );
}

fn fixture_entity_in_chunk(chunk: &ChunkData, entity: &SimpleEntity) -> bool {
    let origin_x = chunk.position.block_x() as f32;
    let origin_z = chunk.position.block_z() as f32;
    let local_x = entity.x - origin_x;
    let local_z = entity.z - origin_z;
    chunk.entities.iter().any(|existing| {
        existing.kind == entity.kind
            && (existing.x - local_x).abs() < 0.01
            && (existing.z - local_z).abs() < 0.01
    })
}

fn apply_fixture_entities(chunk: &mut ChunkData, entities: &[SimpleEntity]) {
    let origin_x = chunk.position.block_x() as f32;
    let origin_z = chunk.position.block_z() as f32;
    for entity in entities {
        if entity.x.floor() < origin_x
            || entity.x.floor() >= origin_x + 16.0
            || entity.z.floor() < origin_z
            || entity.z.floor() >= origin_z + 16.0
        {
            continue;
        }
        if fixture_entity_in_chunk(chunk, entity) {
            continue;
        }
        let mut local = entity.clone();
        local.x -= origin_x;
        local.z -= origin_z;
        chunk.entities.push(local);
    }
}

fn apply_render_fixture(chunk: &mut ChunkData, fixture: &[RenderFixtureBlock]) {
    let origin_x = chunk.position.block_x();
    let origin_z = chunk.position.block_z();
    for block in fixture {
        let local_x = i64::from(block.x) - origin_x;
        let local_z = i64::from(block.z) - origin_z;
        if !(0..16).contains(&local_x) || !(0..16).contains(&local_z) {
            continue;
        }
        if block.y < chunk.min_y || block.y >= chunk.min_y + chunk.height {
            continue;
        }
        let mut entry = block.entry.clone();
        if let Some(model) = &block.model {
            let index = chunk
                .models
                .iter()
                .position(|existing| Arc::ptr_eq(existing, model))
                .unwrap_or_else(|| {
                    chunk.models.push(model.clone());
                    chunk.models.len() - 1
                });
            entry.model_id = index as u16;
        }
        let palette_index = chunk.block_palette.len() as u16;
        chunk.block_palette.push(entry);
        let index =
            (block.y - chunk.min_y) as usize * 256 + local_z as usize * 16 + local_x as usize;
        if let Some(slot) = chunk.blocks.get_mut(index) {
            *slot = palette_index;
        }
    }
}

fn build_raymarch_world(
    chunks: &[Arc<ChunkData>],
    cut: Option<i32>,
    fixture: &[RayFixtureBlock],
    time: f32,
    far: &[Arc<LodTile>],
) -> RaymarchBuild {
    let Some(first) = chunks.first() else {
        return (RaymarchWorld::empty(), [0.0; 3], Vec::new(), Vec::new());
    };
    let min_cx = chunks
        .iter()
        .map(|chunk| chunk.position.x)
        .min()
        .unwrap_or(0);
    let max_cx = chunks
        .iter()
        .map(|chunk| chunk.position.x)
        .max()
        .unwrap_or(0);
    let min_cz = chunks
        .iter()
        .map(|chunk| chunk.position.z)
        .min()
        .unwrap_or(0);
    let max_cz = chunks
        .iter()
        .map(|chunk| chunk.position.z)
        .max()
        .unwrap_or(0);
    let min_y = first.min_y;
    let height = first.height.max(16) as u32;
    let size_x = ((max_cx - min_cx + 1) * 16).max(16) as u32;
    let size_z = ((max_cz - min_cz + 1) * 16).max(16) as u32;
    let origin_x = (min_cx * 16).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    let origin_z = (min_cz * 16).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    let entity_origin = [origin_x as f32, min_y as f32, origin_z as f32];
    let total = size_x as usize * height as usize * size_z as usize;
    let mut opaque = vec![false; total];
    let mut block_light = vec![0u8; total];
    let mut light_queue: VecDeque<u32> = VecDeque::new();
    for chunk in chunks {
        let max_y = chunk.min_y + chunk.height;
        let palette = &chunk.block_palette;
        let blocks = &chunk.blocks;
        if palette.is_empty() || blocks.len() < (chunk.height.max(0) as usize) * 256 {
            continue;
        }
        let off_x = ((chunk.position.x - min_cx) * 16) as usize;
        let off_z = ((chunk.position.z - min_cz) * 16) as usize;
        for y in chunk.min_y..max_y {
            if cut.is_some_and(|limit| y > limit) {
                break;
            }
            if y < min_y {
                continue;
            }
            let wy = (y - min_y) as usize;
            for lz in 0..16usize {
                for lx in 0..16usize {
                    let index = ((y - chunk.min_y) as usize) * 256 + lz * 16 + lx;
                    let Some(&palette_index) = blocks.get(index) else {
                        continue;
                    };
                    let Some(entry) = palette.get(palette_index as usize) else {
                        continue;
                    };
                    if entry.air {
                        continue;
                    }
                    let wx = off_x + lx;
                    let wz = off_z + lz;
                    if wx >= size_x as usize || wz >= size_z as usize {
                        continue;
                    }
                    let wi = (wy * size_z as usize + wz) * size_x as usize + wx;
                    let lava = entry.fluid == FluidKind::Lava;
                    opaque[wi] = entry.opaque || lava;
                    let emission = entry.emission.max(if lava { 15 } else { 0 });
                    if emission > 0 {
                        block_light[wi] = emission;
                        light_queue.push_back(wi as u32);
                    }
                }
            }
        }
    }
    let sx = size_x as usize;
    let sz = size_z as usize;
    let sy = height as usize;
    let light_y_max = cut
        .map(|limit| (limit - min_y).clamp(0, height as i32 - 1) as usize)
        .unwrap_or(sy - 1);
    while let Some(packed) = light_queue.pop_front() {
        let i = packed as usize;
        let level = block_light[i];
        if level <= 1 {
            continue;
        }
        let next = level - 1;
        let x = i % sx;
        let rem = i / sx;
        let z = rem % sz;
        let y = rem / sz;
        let mut spread = |ni: usize| {
            if opaque[ni] {
                if block_light[ni] < next {
                    block_light[ni] = next;
                }
            } else if block_light[ni] < next {
                block_light[ni] = next;
                light_queue.push_back(ni as u32);
            }
        };
        if x > 0 {
            spread(i - 1);
        }
        if x + 1 < sx {
            spread(i + 1);
        }
        if z > 0 {
            spread(i - sx);
        }
        if z + 1 < sz {
            spread(i + sx);
        }
        if y > 0 {
            spread(i - sx * sz);
        }
        if y < light_y_max {
            spread(i + sx * sz);
        }
    }
    let mut sky_top = vec![-1i32; sx * sz];
    for wz in 0..sz {
        for wx in 0..sx {
            let mut top = -1i32;
            for wy in (0..=light_y_max).rev() {
                if opaque[(wy * sz + wz) * sx + wx] {
                    top = wy as i32;
                    break;
                }
            }
            sky_top[wz * sx + wx] = top;
        }
    }
    let mut sky_light = vec![0u8; total];
    let mut sky_queue: VecDeque<u32> = VecDeque::new();
    for wz in 0..sz {
        for wx in 0..sx {
            let top = sky_top[wz * sx + wx];
            for wy in ((top + 1) as usize)..=light_y_max {
                sky_light[(wy * sz + wz) * sx + wx] = 15;
            }
        }
    }
    for wy in 0..=light_y_max {
        for wz in 0..sz {
            for wx in 0..sx {
                let i = (wy * sz + wz) * sx + wx;
                if sky_light[i] != 15 || opaque[i] {
                    continue;
                }
                let mut seed = |ni: usize, nx: usize, nz: usize, ny: usize| {
                    if opaque[ni] {
                        if sky_light[ni] < 15 {
                            sky_light[ni] = 15;
                        }
                    } else if sky_light[ni] == 0 && ny <= sky_top[nz * sx + nx] as usize {
                        sky_light[ni] = 14;
                        sky_queue.push_back(ni as u32);
                    }
                };
                if wx + 1 < sx {
                    seed(i + 1, wx + 1, wz, wy);
                }
                if wx > 0 {
                    seed(i - 1, wx - 1, wz, wy);
                }
                if wz + 1 < sz {
                    seed(i + sx, wx, wz + 1, wy);
                }
                if wz > 0 {
                    seed(i - sx, wx, wz - 1, wy);
                }
                if wy < light_y_max {
                    seed(i + sx * sz, wx, wz, wy + 1);
                }
                if wy > 0 {
                    seed(i - sx * sz, wx, wz, wy - 1);
                }
            }
        }
    }
    while let Some(packed) = sky_queue.pop_front() {
        let i = packed as usize;
        let level = sky_light[i];
        if level <= 1 {
            continue;
        }
        let next = level - 1;
        let x = i % sx;
        let rem = i / sx;
        let z = rem % sz;
        let y = rem / sz;
        let mut spread = |ni: usize| {
            if sky_light[ni] < next {
                sky_light[ni] = next;
                if !opaque[ni] {
                    sky_queue.push_back(ni as u32);
                }
            }
        };
        if x > 0 {
            spread(i - 1);
        }
        if x + 1 < sx {
            spread(i + 1);
        }
        if z > 0 {
            spread(i - sx);
        }
        if z + 1 < sz {
            spread(i + sx);
        }
        if y > 0 {
            spread(i - sx * sz);
        }
        if y < light_y_max {
            spread(i + sx * sz);
        }
    }
    let mut builder = RaymarchWorldBuilder::new(origin_x, min_y, origin_z, size_x, height, size_z);
    let sections = height.div_ceil(16);
    let mut model_cache: HashMap<(usize, [u8; 3]), (u32, u32)> = HashMap::new();
    let mut plant_cache: HashMap<(u16, [u8; 3]), (u32, u32)> = HashMap::new();
    for chunk in chunks {
        let max_y = chunk.min_y + chunk.height;
        let palette = &chunk.block_palette;
        let blocks = &chunk.blocks;
        if palette.is_empty() || blocks.len() < (chunk.height.max(0) as usize) * 256 {
            continue;
        }
        let chunk_bx = (chunk.position.x - min_cx) as u32;
        let chunk_bz = (chunk.position.z - min_cz) as u32;
        for section in 0..sections {
            let mut brick = [0u32; RAYMARCH_BRICK_VOXELS];
            let mut any = false;
            let y0 = chunk.min_y + (section * 16) as i32;
            if cut.is_some_and(|limit| y0 > limit) {
                continue;
            }
            for ly in 0..16usize {
                let y = y0 + ly as i32;
                if y < chunk.min_y || y >= max_y || cut.is_some_and(|limit| y > limit) {
                    continue;
                }
                for lz in 0..16usize {
                    for lx in 0..16usize {
                        let index = ((y - chunk.min_y) as usize) * 256 + lz * 16 + lx;
                        let Some(&palette_index) = blocks.get(index) else {
                            continue;
                        };
                        let Some(entry) = palette.get(palette_index as usize) else {
                            continue;
                        };
                        if entry.air {
                            continue;
                        }
                        let path = entry.name.strip_prefix("minecraft:").unwrap_or(&entry.name);
                        let campfire = matches!(path, "campfire" | "soul_campfire");
                        let banner = if path.ends_with("banner") {
                            chunk.banner(lx as i32, y, lz as i32)
                        } else {
                            None
                        };
                        let model = chunk
                            .models
                            .get(entry.model_id as usize)
                            .map(|model| model.as_ref());
                        let (emitter_shape, uv_rects, mut quad_range) = if entry.emission > 0
                            && entry.fluid == FluidKind::None
                            && !entry.full_cube
                            && (entry.layer == 0 || campfire)
                        {
                            if let Some(quads) = emitter_quads(path, model) {
                                (Vec::new(), [0, 0], Some(builder.add_quads(&quads)))
                            } else {
                                (emitter_boxes(path, model), emitter_uvs(model), None)
                            }
                        } else {
                            (Vec::new(), [0, 0], None)
                        };
                        let packed_boxes = pack_ray_boxes(&emitter_shape);
                        if !entry.full_cube
                            && (entry.fluid == FluidKind::None || entry.plant_tile != 0)
                            && entry.layer == 0
                            && packed_boxes.is_none()
                            && quad_range.is_none()
                            && banner.is_none()
                            && model.is_none_or(|model| model.is_empty())
                            && entry.plant_tile == 0
                        {
                            continue;
                        }
                        let (tint, top_tint) = if entry.tint_kind == 0 {
                            ([255u8, 255, 255], [255u8, 255, 255])
                        } else {
                            chunk
                                .voxel(lx as i32, y, lz as i32)
                                .map(|block| (block.tint, block.top_tint))
                                .unwrap_or(([255, 255, 255], [255, 255, 255]))
                        };
                        if !entry.full_cube
                            && (entry.fluid == FluidKind::None || entry.plant_tile != 0)
                            && entry.layer == 0
                            && packed_boxes.is_none()
                            && quad_range.is_none()
                        {
                            if let Some(banner) = &banner {
                                let world_pos = [
                                    (chunk.position.block_x() + lx as i64) as i32,
                                    y,
                                    (chunk.position.block_z() + lz as i64) as i32,
                                ];
                                let quads = banner_ray_quads(banner, world_pos);
                                quad_range = Some(builder.add_quads(&quads));
                            } else if let Some(model) = model.filter(|model| !model.is_empty()) {
                                let key = (model as *const BlockModel as usize, tint);
                                let range = if let Some(range) = model_cache.get(&key) {
                                    *range
                                } else {
                                    let quads = model_ray_quads(model, tint);
                                    let range = builder.add_quads(&quads);
                                    model_cache.insert(key, range);
                                    range
                                };
                                quad_range = Some(range);
                            } else if entry.plant_tile != 0 {
                                let key = (entry.plant_tile, tint);
                                let range = if let Some(range) = plant_cache.get(&key) {
                                    *range
                                } else {
                                    let quads = plant_ray_quads(entry.plant_tile, tint);
                                    let range = builder.add_quads(&quads);
                                    plant_cache.insert(key, range);
                                    range
                                };
                                quad_range = Some(range);
                            }
                        }
                        let water = entry.fluid == FluidKind::Water && entry.plant_tile == 0;
                        let lava = entry.fluid == FluidKind::Lava;
                        let mut flags = (u32::from(entry.emission) & 0xFF) << 8;
                        if water {
                            flags |= RAYMARCH_FLAG_WATER;
                        }
                        if entry.plant_tile != 0 && entry.fluid != FluidKind::None {
                            flags |= RAYMARCH_FLAG_PLANT;
                        }
                        if lava {
                            flags |= RAYMARCH_FLAG_LAVA;
                        }
                        if entry.opaque {
                            flags |= RAYMARCH_FLAG_OPAQUE;
                        }
                        if entry.full_cube {
                            flags |= RAYMARCH_FLAG_FULL_CUBE;
                        }
                        if entry.waterlogged {
                            flags |= RAYMARCH_FLAG_WATERLOGGED;
                        }
                        let layer_material =
                            entry.layer != 0 && packed_boxes.is_none() && quad_range.is_none();
                        if layer_material {
                            flags |= RAYMARCH_FLAG_LAYER;
                        }
                        if quad_range.is_some() {
                            flags |= RAYMARCH_FLAG_MODEL;
                        }
                        let mut pad0 = if layer_material {
                            u32::from(entry.layer)
                        } else {
                            0
                        };
                        let mut pad1 = 0;
                        let mut pad2 = 0;
                        if let Some((box0, box1, box2)) = packed_boxes {
                            flags |= RAYMARCH_FLAG_BOX;
                            if emitter_shape.len() > 1 {
                                flags |= RAYMARCH_FLAG_BOX_TWO;
                            }
                            pad0 = box0;
                            pad1 = box1;
                            pad2 = box2;
                        }
                        let (plant_meta, fluid_meta) = if packed_boxes.is_some() {
                            (uv_rects[0], uv_rects[1])
                        } else {
                            (u32::from(entry.plant_tile), u32::from(entry.fluid_tile))
                        };
                        let material = RaymarchMaterial {
                            base_color: pack_rgb(entry.color),
                            tint: pack_rgb(tint),
                            top_tint: pack_rgb(top_tint),
                            tiles0: u32::from(entry.face_tiles[0])
                                | (u32::from(entry.face_tiles[1]) << 16),
                            tiles1: u32::from(entry.face_tiles[2])
                                | (u32::from(entry.face_tiles[3]) << 16),
                            tiles2: u32::from(entry.face_tiles[4])
                                | (u32::from(entry.face_tiles[5]) << 16),
                            plant_tile: plant_meta,
                            fluid_tile: fluid_meta,
                            flags,
                            pad0,
                            pad1,
                            pad2,
                            geom_offset: quad_range.map(|range| range.0).unwrap_or(0),
                            geom_count: quad_range.map(|range| range.1).unwrap_or(0),
                        };
                        let material_id = builder.intern_material(material);
                        if material_id == 0 {
                            continue;
                        }
                        let wx = (chunk_bx as usize) * 16 + lx;
                        let wz = (chunk_bz as usize) * 16 + lz;
                        let wy = (y - min_y) as usize;
                        let wi = (wy * size_z as usize + wz) * size_x as usize + wx;
                        let sky = if entry.emission > 0 || lava {
                            1.0
                        } else {
                            f32::from(sky_light[wi]) / 15.0
                        };
                        let sky_byte = (sky * 255.0).round() as u32;
                        let light_bits = (u32::from(block_light[wi]) & 0x0f) << 24;
                        brick[(ly * 16 + lz) * 16 + lx] =
                            material_id | (sky_byte << 16) | light_bits;
                        any = true;
                    }
                }
            }
            if any {
                builder.set_brick(chunk_bx, section, chunk_bz, &brick);
            }
        }
    }
    for fixture in fixture {
        let block = &fixture.block;
        if block.air {
            continue;
        }
        let water = matches!(block.fluid, VoxelFluid::Water) && block.plant_tile == 0;
        let lava = matches!(block.fluid, VoxelFluid::Lava);
        let mut flags = (u32::from(block.emission) & 0xFF) << 8;
        if water {
            flags |= RAYMARCH_FLAG_WATER;
        }
        if block.plant_tile != 0 && !matches!(block.fluid, VoxelFluid::None) {
            flags |= RAYMARCH_FLAG_PLANT;
        }
        if lava {
            flags |= RAYMARCH_FLAG_LAVA;
        }
        if block.opaque {
            flags |= RAYMARCH_FLAG_OPAQUE;
        }
        if block.full_cube {
            flags |= RAYMARCH_FLAG_FULL_CUBE;
        }
        if block.waterlogged {
            flags |= RAYMARCH_FLAG_WATERLOGGED;
        }
        let quad_range = if fixture.quads.is_empty() {
            None
        } else {
            Some(builder.add_quads(&fixture.quads))
        };
        let (fixture_boxes, fixture_uvs) = if quad_range.is_some() {
            (Vec::new(), [0, 0])
        } else {
            (fixture.boxes.clone(), fixture.uvs)
        };
        let packed_boxes = pack_ray_boxes(&fixture_boxes);
        let layer_material = block.layer != 0 && packed_boxes.is_none() && quad_range.is_none();
        if layer_material {
            flags |= RAYMARCH_FLAG_LAYER;
        }
        if quad_range.is_some() {
            flags |= RAYMARCH_FLAG_MODEL;
        }
        let mut pad0 = if layer_material {
            u32::from(block.layer)
        } else {
            0
        };
        let mut pad1 = 0;
        let mut pad2 = 0;
        if let Some((box0, box1, box2)) = packed_boxes {
            flags |= RAYMARCH_FLAG_BOX;
            if fixture_boxes.len() > 1 {
                flags |= RAYMARCH_FLAG_BOX_TWO;
            }
            pad0 = box0;
            pad1 = box1;
            pad2 = box2;
        }
        let (plant_meta, fluid_meta) = if packed_boxes.is_some() {
            (fixture_uvs[0], fixture_uvs[1])
        } else {
            (u32::from(block.plant_tile), u32::from(block.fluid_tile))
        };
        let material = RaymarchMaterial {
            base_color: pack_rgb(block.color),
            tint: pack_rgb(block.tint),
            top_tint: pack_rgb(block.top_tint),
            tiles0: u32::from(block.face_tiles[0]) | (u32::from(block.face_tiles[1]) << 16),
            tiles1: u32::from(block.face_tiles[2]) | (u32::from(block.face_tiles[3]) << 16),
            tiles2: u32::from(block.face_tiles[4]) | (u32::from(block.face_tiles[5]) << 16),
            plant_tile: plant_meta,
            fluid_tile: fluid_meta,
            flags,
            pad0,
            pad1,
            pad2,
            geom_offset: quad_range.map(|range| range.0).unwrap_or(0),
            geom_count: quad_range.map(|range| range.1).unwrap_or(0),
        };

        let material_id = builder.intern_material(material);
        if material_id == 0 {
            continue;
        }
        let sky: f32 = if block.emission > 0 || lava { 1.0 } else { 0.5 };
        let sky_byte = (sky * 255.0).round() as u32;
        let light_bits = (u32::from(block.emission) & 0x0f) << 24;
        builder.put_voxel(
            fixture.x,
            fixture.y,
            fixture.z,
            material_id | (sky_byte << 16) | light_bits,
        );
    }
    build_ray_far(&mut builder, far, [origin_x, min_y, origin_z]);
    let mut ray_ranges: Vec<(usize, usize)> = Vec::new();
    let mut ray_entities: Vec<SimpleEntity> = Vec::new();
    let mut used_entity_cells = HashSet::new();
    let mut entity_count = 0usize;
    let mut entity_quad_count = 0usize;
    for chunk in chunks {
        let chunk_x = chunk.position.block_x() as f32;
        let chunk_z = chunk.position.block_z() as f32;
        for entity in &chunk.entities {
            let mut world_entity = entity.clone();
            world_entity.x += chunk_x;
            world_entity.z += chunk_z;
            let quads = entity_ray_quads_entity_at(&world_entity, time);
            if quads.is_empty() {
                continue;
            }
            ray_entities.push(world_entity.clone());
            entity_count += 1;
            entity_quad_count += quads.len();
            let mut local_quads = quads.clone();
            for quad in &mut local_quads {
                for corner in [&mut quad.c0, &mut quad.c1, &mut quad.c2, &mut quad.c3] {
                    corner[0] -= entity_origin[0];
                    corner[1] -= entity_origin[1];
                    corner[2] -= entity_origin[2];
                }
            }
            let (offset, count) = builder.add_quads(&local_quads);
            ray_ranges.push((offset as usize, count as usize));
            let mut min = [f32::INFINITY; 3];
            let mut max = [f32::NEG_INFINITY; 3];
            for quad in &quads {
                for corner in [quad.c0, quad.c1, quad.c2, quad.c3] {
                    for axis in 0..3 {
                        min[axis] = min[axis].min(corner[axis]);
                        max[axis] = max[axis].max(corner[axis]);
                    }
                }
            }
            let mut lo = [
                (min[0] + 0.001).floor() as i32,
                (min[1] + 0.001).floor() as i32,
                (min[2] + 0.001).floor() as i32,
            ];
            let mut hi = [
                (max[0] - 0.001).ceil() as i32 - 1,
                (max[1] - 0.001).ceil() as i32 - 1,
                (max[2] - 0.001).ceil() as i32 - 1,
            ];
            for axis in 0..3 {
                if hi[axis] < lo[axis] {
                    let mid = ((min[axis] + max[axis]) * 0.5).floor() as i32;
                    lo[axis] = mid;
                    hi[axis] = mid;
                }
            }
            for cx in lo[0]..=hi[0] {
                for cy in lo[1]..=hi[1] {
                    for cz in lo[2]..=hi[2] {
                        let rx = cx - origin_x;
                        let ry = cy - min_y;
                        let rz = cz - origin_z;
                        if rx < 0
                            || ry < 0
                            || rz < 0
                            || rx as u32 >= size_x
                            || ry as u32 >= height
                            || rz as u32 >= size_z
                        {
                            continue;
                        }
                        if !used_entity_cells.insert((cx, cy, cz)) {
                            continue;
                        }
                        let flags = RAYMARCH_FLAG_MODEL | RAYMARCH_FLAG_ENTITY | (15u32 << 8);
                        let material = RaymarchMaterial {
                            base_color: pack_rgb([255, 255, 255]),
                            tint: pack_rgb([255, 255, 255]),
                            top_tint: pack_rgb([255, 255, 255]),
                            tiles0: 0,
                            tiles1: 0,
                            tiles2: 0,
                            plant_tile: 0,
                            fluid_tile: 0,
                            flags,
                            pad0: 0,
                            pad1: 0,
                            pad2: 0,
                            geom_offset: offset,
                            geom_count: count,
                        };
                        let material_id = builder.intern_material(material);
                        if material_id == 0 {
                            continue;
                        }
                        let wi = ((ry as usize) * size_z as usize + rz as usize) * size_x as usize
                            + rx as usize;
                        let sky = if wi < sky_light.len() {
                            f32::from(sky_light[wi]) / 15.0
                        } else {
                            1.0
                        };
                        let sky_byte = (sky * 255.0).round() as u32;
                        let light_bits = (u32::from(block_light[wi]) & 0x0f) << 24;
                        builder.put_voxel(cx, cy, cz, material_id | (sky_byte << 16) | light_bits);
                    }
                }
            }
        }
    }
    if std::env::var_os("MCSEEDR_RAY_ENTITY_DEBUG").is_some() {
        eprintln!(
            "RAY_ENTITY entities={} quads={} cells={}",
            entity_count,
            entity_quad_count,
            used_entity_cells.len()
        );
    }
    (builder.finish(), entity_origin, ray_ranges, ray_entities)
}

fn encode_mesh(mesh: &GpuChunkMesh) -> Vec<u8> {
    let mut out = Vec::with_capacity(
        64 + (mesh.opaque.vertices.len() + mesh.translucent.vertices.len()) * 92,
    );
    for value in mesh.origin {
        out.extend_from_slice(&value.to_bits().to_le_bytes());
    }
    for value in mesh.bounds_min.iter().chain(mesh.bounds_max.iter()) {
        out.extend_from_slice(&value.to_bits().to_le_bytes());
    }
    out.push(u8::from(mesh.has_entities));
    encode_mesh_part(&mut out, &mesh.opaque);
    encode_mesh_part(&mut out, &mesh.translucent);
    out
}

fn encode_mesh_part(out: &mut Vec<u8>, part: &GpuMesh) {
    out.extend_from_slice(&(part.vertices.len() as u32).to_le_bytes());
    for vertex in &part.vertices {
        for value in vertex.position {
            out.extend_from_slice(&value.to_bits().to_le_bytes());
        }
        out.extend_from_slice(&vertex.color);
        for value in vertex.uv {
            out.extend_from_slice(&value.to_bits().to_le_bytes());
        }
        for value in [vertex.anim, vertex.light, vertex.glow] {
            out.extend_from_slice(&value.to_bits().to_le_bytes());
        }
        for value in vertex.anim_pivot.iter().chain(vertex.anim_parent.iter()) {
            out.extend_from_slice(&value.to_bits().to_le_bytes());
        }
        for value in vertex.anim_entity.iter().chain(vertex.anim_params.iter()) {
            out.extend_from_slice(&value.to_bits().to_le_bytes());
        }
    }
    out.extend_from_slice(&(part.indices.len() as u32).to_le_bytes());
    for index in &part.indices {
        out.extend_from_slice(&index.to_le_bytes());
    }
}

struct MeshReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> MeshReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.offset.checked_add(len)?;
        let value = self.bytes.get(self.offset..end)?;
        self.offset = end;
        Some(value)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(*self.take(1)?.first()?)
    }

    fn u32(&mut self) -> Option<u32> {
        let mut bytes = [0u8; 4];
        bytes.copy_from_slice(self.take(4)?);
        Some(u32::from_le_bytes(bytes))
    }

    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_bits(self.u32()?))
    }

    fn f64(&mut self) -> Option<f64> {
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(self.take(8)?);
        Some(f64::from_le_bytes(bytes))
    }
}

fn decode_mesh(bytes: &[u8]) -> Option<GpuChunkMesh> {
    let mut reader = MeshReader::new(bytes);
    let origin = [reader.f64()?, reader.f64()?, reader.f64()?];
    let bounds_min = [reader.f32()?, reader.f32()?, reader.f32()?];
    let bounds_max = [reader.f32()?, reader.f32()?, reader.f32()?];
    let has_entities = reader.u8()? != 0;
    let opaque = decode_mesh_part(&mut reader)?;
    let translucent = decode_mesh_part(&mut reader)?;
    if reader.offset != bytes.len() {
        return None;
    }
    Some(GpuChunkMesh {
        origin,
        bounds_min,
        bounds_max,
        opaque,
        translucent,
        has_entities,
    })
}

fn decode_mesh_part(reader: &mut MeshReader<'_>) -> Option<GpuMesh> {
    let vertex_count = reader.u32()? as usize;
    if vertex_count > reader.bytes.len().saturating_sub(reader.offset) / 92 {
        return None;
    }
    let mut vertices = Vec::with_capacity(vertex_count);
    for _ in 0..vertex_count {
        let position = [reader.f32()?, reader.f32()?, reader.f32()?];
        let mut color = [0u8; 4];
        color.copy_from_slice(reader.take(4)?);
        let uv = [reader.f32()?, reader.f32()?];
        let anim = reader.f32()?;
        let light = reader.f32()?;
        let glow = reader.f32()?;
        let anim_pivot = [reader.f32()?, reader.f32()?, reader.f32()?];
        let anim_parent = [reader.f32()?, reader.f32()?, reader.f32()?];
        let anim_entity = [reader.f32()?, reader.f32()?, reader.f32()?, reader.f32()?];
        let anim_params = [reader.f32()?, reader.f32()?, reader.f32()?, reader.f32()?];
        vertices.push(Vertex {
            position,
            color,
            uv,
            anim,
            light,
            glow,
            anim_pivot,
            anim_parent,
            anim_entity,
            anim_params,
        });
    }
    let index_count = reader.u32()? as usize;
    if index_count > reader.bytes.len().saturating_sub(reader.offset) / 4 {
        return None;
    }
    let mut indices = Vec::with_capacity(index_count);
    for _ in 0..index_count {
        let index = reader.u32()?;
        if index as usize >= vertices.len() {
            return None;
        }
        indices.push(index);
    }
    Some(GpuMesh { vertices, indices })
}

fn tile_keys(tile_x: i64, tile_z: i64, seed: u64, dimension: Dimension) -> [DataKey; 4] {
    std::array::from_fn(|index| DataKey {
        seed,
        dimension,
        pos: ChunkPos::new(
            tile_x * 2 + (index % 2) as i64,
            tile_z * 2 + (index / 2) as i64,
        ),
    })
}

fn near_bounds(center: ChunkPos, radius: i32) -> (i64, i64, i64, i64) {
    let radius = radius.clamp(1, 8) as i64;
    let min_x = (center.x - radius).div_euclid(2) * 2;
    let max_x = ((center.x + radius).div_euclid(2) + 1) * 2 - 1;
    let min_z = (center.z - radius).div_euclid(2) * 2;
    let max_z = ((center.z + radius).div_euclid(2) + 1) * 2 - 1;
    (min_x, max_x, min_z, max_z)
}
