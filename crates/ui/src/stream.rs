use chunker_data::McVersion;
use mcseedr_core::{AtlasMapping, ChunkPos, Dimension, Seed, VoxelSource};
use mcseedr_java::{
    BiomeEntry, BlockTextures, CHUNK_CACHE_REVISION, ChunkData, ChunkDiskCache,
    DEFAULT_CHUNK_CACHE_BYTES, FluidKind, Java263Data, Java263Generator, chunk_cache_key,
    jar_fingerprint,
};
use mcseedr_renderer::{
    GpuChunkMesh, GpuMeshOptions, LightingMode, RenderChunk, mesh_gpu_chunk, mesh_gpu_lod_with,
    model_version_key,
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
        key: DataKey,
    },
    MeshNear {
        epoch: u64,
        mesh_key: MeshKey,
        neighbors: [Option<Arc<ChunkData>>; 9],
        options: GpuMeshOptions,
    },
    MeshLod {
        epoch: u64,
        mesh_key: MeshKey,
        neighbors: [Option<Arc<ChunkData>>; 9],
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
    },
    GeneratedLod {
        epoch: u64,
        key: DataKey,
        data: ChunkData,
        gen_ms: f32,
    },
    Meshed {
        epoch: u64,
        mesh_key: MeshKey,
        mesh: GpuChunkMesh,
        mesh_ms: f32,
    },
    Failed {
        epoch: u64,
        data_key: Option<DataKey>,
        mesh_key: Option<MeshKey>,
        message: String,
    },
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
}

impl Queue {
    fn push(&self, job: Job) {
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

    fn len(&self) -> usize {
        self.jobs.lock().map(|guard| guard.len()).unwrap_or(0)
    }
}

impl Job {
    fn priority(&self) -> u8 {
        match self {
            Job::MeshNear { .. } | Job::MeshLod { .. } => 0,
            Job::GenerateTile { .. } => 1,
            Job::GenerateLod { .. } => 2,
        }
    }

    fn epoch(&self) -> u64 {
        match self {
            Job::GenerateTile { epoch, .. }
            | Job::GenerateLod { epoch, .. }
            | Job::MeshNear { epoch, .. }
            | Job::MeshLod { epoch, .. } => *epoch,
        }
    }
}

struct LocalGenerator {
    config_id: u64,
    generator: Java263Generator,
}

fn ensure_generator<'a>(
    slot: &'a mut Option<LocalGenerator>,
    config: &GenConfig,
    config_id: u64,
) -> Result<&'a Java263Generator, String> {
    if slot.as_ref().map(|local| local.config_id) == Some(config_id) {
        return Ok(&slot
            .as_ref()
            .expect("checked local generator presence")
            .generator);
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
    *slot = Some(LocalGenerator {
        config_id,
        generator,
    });
    Ok(&slot
        .as_ref()
        .expect("local generator was just stored")
        .generator)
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
                let started = Instant::now();
                let cache_key = |key: &DataKey| {
                    chunk_cache_key(
                        &config.version_id,
                        config.seed,
                        config.dimension,
                        key.pos,
                        CHUNK_CACHE_REVISION,
                        config.jar_fp,
                    )
                };
                let mut by_pos: HashMap<(i64, i64), ChunkData> = HashMap::new();
                for key in &keys {
                    if let Some(data) = config.chunk_cache.load(&cache_key(key)) {
                        by_pos.insert((key.pos.x, key.pos.z), data);
                    }
                }
                if by_pos.len() < keys.len() {
                    let tile_x = keys[0].pos.x.div_euclid(2);
                    let tile_z = keys[0].pos.z.div_euclid(2);
                    match generator.generate_tile(tile_x, tile_z) {
                        Ok(chunks) => {
                            for (key, chunk) in keys.iter().zip(chunks) {
                                config.chunk_cache.store(&cache_key(key), &chunk);
                                by_pos.insert((key.pos.x, key.pos.z), chunk);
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
                key,
            } => {
                let generator = match ensure_generator(&mut local, &config, config_id) {
                    Ok(generator) => generator,
                    Err(message) => {
                        let _ = results.send(JobResult::Failed {
                            epoch,
                            data_key: Some(key),
                            mesh_key: None,
                            message,
                        });
                        continue;
                    }
                };
                let started = Instant::now();
                let lod_version = format!("{}|terrain", config.version_id);
                let cache_key = chunk_cache_key(
                    &lod_version,
                    config.seed,
                    config.dimension,
                    key.pos,
                    CHUNK_CACHE_REVISION,
                    config.jar_fp,
                );
                if let Some(data) = config.chunk_cache.load(&cache_key) {
                    if queue.epoch.load(Ordering::Relaxed) == epoch {
                        let _ = results.send(JobResult::GeneratedLod {
                            epoch,
                            key,
                            data,
                            gen_ms: started.elapsed().as_secs_f32() * 1000.0,
                        });
                    }
                    continue;
                }
                match generator.generate_terrain_only(key.pos.x, key.pos.z) {
                    Ok(data) => {
                        config.chunk_cache.store(&cache_key, &data);
                        let gen_ms = started.elapsed().as_secs_f32() * 1000.0;
                        if queue.epoch.load(Ordering::Relaxed) == epoch {
                            let _ = results.send(JobResult::GeneratedLod {
                                epoch,
                                key,
                                data,
                                gen_ms,
                            });
                        }
                    }
                    Err(err) => {
                        let _ = results.send(JobResult::Failed {
                            epoch,
                            data_key: Some(key),
                            mesh_key: None,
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
            } => {
                if queue.epoch.load(Ordering::Relaxed) != epoch {
                    continue;
                }
                let started = Instant::now();
                let refs: [Option<&dyn VoxelSource>; 9] = std::array::from_fn(|index| {
                    neighbors[index]
                        .as_deref()
                        .map(|chunk| chunk as &dyn VoxelSource)
                });
                let mesh = mesh_gpu_chunk(&refs, &options);
                if queue.epoch.load(Ordering::Relaxed) == epoch {
                    let _ = results.send(JobResult::Meshed {
                        epoch,
                        mesh_key,
                        mesh,
                        mesh_ms: started.elapsed().as_secs_f32() * 1000.0,
                    });
                }
            }
            Job::MeshLod {
                epoch,
                mesh_key,
                neighbors,
                mapping,
                max_y,
            } => {
                if queue.epoch.load(Ordering::Relaxed) != epoch {
                    continue;
                }
                let started = Instant::now();
                let refs: [Option<&dyn VoxelSource>; 9] = std::array::from_fn(|index| {
                    neighbors[index]
                        .as_deref()
                        .map(|chunk| chunk as &dyn VoxelSource)
                });
                let mesh = mesh_gpu_lod_with(&refs, mapping, max_y);
                if queue.epoch.load(Ordering::Relaxed) == epoch {
                    let _ = results.send(JobResult::Meshed {
                        epoch,
                        mesh_key,
                        mesh,
                        mesh_ms: started.elapsed().as_secs_f32() * 1000.0,
                    });
                }
            }
        }
    }
}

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
}

struct Wanted {
    near_render: Vec<DataKey>,
    data_all: Vec<DataKey>,
    lod_cells: Vec<DataKey>,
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
    data_order: VecDeque<DataKey>,
    meshes: HashMap<MeshKey, Arc<GpuChunkMesh>>,
    mesh_order: VecDeque<MeshKey>,
    inflight_data: HashSet<DataKey>,
    inflight_tiles: HashSet<(i64, i64)>,
    inflight_mesh: HashSet<MeshKey>,
    wanted_data: HashSet<DataKey>,
    wanted_mesh: HashSet<MeshKey>,
    wanted_near_render: Vec<MeshKey>,
    wanted_lod_mesh: Vec<(MeshKey, DataKey)>,
    fallback_mesh: HashSet<MeshKey>,
    last_center: Option<ChunkPos>,
    last_radius: i32,
    last_lod: bool,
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
}

impl ChunkStreamer {
    pub fn new() -> Self {
        let workers = thread::available_parallelism()
            .map(|value| value.get())
            .unwrap_or(4)
            .clamp(2, 6);
        let queue = Arc::new(Queue {
            jobs: Mutex::new(JobQueue {
                high: VecDeque::new(),
                mid: VecDeque::new(),
                low: VecDeque::new(),
            }),
            cv: Condvar::new(),
            epoch: AtomicU64::new(0),
            shutdown: AtomicBool::new(false),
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
            data_order: VecDeque::new(),
            meshes: HashMap::new(),
            mesh_order: VecDeque::new(),
            inflight_data: HashSet::new(),
            inflight_tiles: HashSet::new(),
            inflight_mesh: HashSet::new(),
            wanted_data: HashSet::new(),
            wanted_mesh: HashSet::new(),
            wanted_near_render: Vec::new(),
            wanted_lod_mesh: Vec::new(),
            fallback_mesh: HashSet::new(),
            last_center: None,
            last_radius: 0,
            last_lod: true,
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
        }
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
        self.config = Some(ActiveConfig {
            seed,
            dimension,
            version_id,
            cache_dir,
            jar_path,
            textures,
            chunk_cache,
            jar_fp,
        });
        self.bump_epoch();
        self.data.clear();
        self.data_order.clear();
        self.meshes.clear();
        self.mesh_order.clear();
        self.inflight_data.clear();
        self.inflight_tiles.clear();
        self.inflight_mesh.clear();
        self.wanted_data.clear();
        self.wanted_mesh.clear();
        self.wanted_near_render.clear();
        self.wanted_lod_mesh.clear();
        self.fallback_mesh.clear();
        self.failed_keys.clear();
        self.last_center = None;
        self.generated = 0;
        self.meshed = 0;
        self.gen_ms_total = 0.0;
        self.mesh_ms_total = 0.0;
        self.gen_samples = 0;
        self.mesh_samples = 0;
        self.last_error = None;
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
        self.wanted_lod_mesh.clear();
        self.fallback_mesh.clear();
        self.last_center = None;
    }

    pub fn stop(&mut self) {
        self.config = None;
        self.bump_epoch();
        self.data.clear();
        self.data_order.clear();
        self.meshes.clear();
        self.mesh_order.clear();
        self.inflight_data.clear();
        self.inflight_tiles.clear();
        self.inflight_mesh.clear();
        self.wanted_data.clear();
        self.wanted_mesh.clear();
        self.wanted_near_render.clear();
        self.wanted_lod_mesh.clear();
        self.fallback_mesh.clear();
        self.last_center = None;
        self.failed_keys.clear();
        self.last_error = None;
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

    fn compute_wanted(
        &self,
        center: ChunkPos,
        radius: i32,
        lod: bool,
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
        let mut lod_cells = Vec::new();
        if lod {
            let reach = (center.x - min_x)
                .abs()
                .max((max_x - center.x).abs())
                .max((center.z - min_z).abs())
                .max((max_z - center.z).abs());
            let extent = reach + radius as i64 + 1;
            let mut samples: Vec<(i64, i64)> = Vec::new();
            for dz in -extent..=extent {
                for dx in -extent..=extent {
                    let cx = center.x + dx;
                    let cz = center.z + dz;
                    if cx >= min_x && cx <= max_x && cz >= min_z && cz <= max_z {
                        continue;
                    }
                    samples.push((cx, cz));
                }
            }
            samples.sort_by_key(|(cx, cz)| {
                let dx = cx - center.x;
                let dz = cz - center.z;
                (dx * dx + dz * dz, *cx, *cz)
            });
            for (cx, cz) in samples {
                if let Some(key) = self.make_data_key(ChunkPos::new(cx, cz)) {
                    lod_cells.push(key);
                }
            }
        }
        Wanted {
            near_render,
            data_all,
            lod_cells,
        }
    }

    fn recenter(
        &mut self,
        center: ChunkPos,
        radius: i32,
        lod: bool,
        max_y: Option<i32>,
        lighting: LightingMode,
    ) {
        let Some(config) = self.config.as_ref() else {
            return;
        };
        let config = GenConfig {
            seed: config.seed,
            dimension: config.dimension,
            version_id: config.version_id.clone(),
            cache_dir: config.cache_dir.clone(),
            jar_path: config.jar_path.clone(),
            textures: config.textures.clone(),
            chunk_cache: config.chunk_cache.clone(),
            jar_fp: config.jar_fp,
        };
        let config_id = self.config_id;
        let radius = radius.clamp(1, 8);
        let wanted = self.compute_wanted(center, radius, lod, max_y);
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
        let mut new_lod_mesh = Vec::with_capacity(wanted.lod_cells.len());
        for key in &wanted.lod_cells {
            let mesh_key = MeshKey {
                data: key.clone(),
                max_y,
                lod: true,
                lighting: LightingMode::Simple,
            };
            new_wanted_mesh.insert(mesh_key.clone());
            new_lod_mesh.push((mesh_key, key.clone()));
        }
        let mut candidate_old: Vec<MeshKey> = Vec::new();
        candidate_old.extend(self.wanted_near_render.iter().cloned());
        candidate_old.extend(self.wanted_lod_mesh.iter().map(|(key, _)| key.clone()));
        candidate_old.extend(self.fallback_mesh.iter().cloned());
        let mut new_fallback = HashSet::new();
        for key in candidate_old {
            if new_wanted_mesh.contains(&key) || !self.meshes.contains_key(&key) {
                continue;
            }
            if key.max_y != max_y {
                continue;
            }
            if key.lod && !lod {
                continue;
            }
            if key.lighting
                != if key.lod {
                    LightingMode::Simple
                } else {
                    lighting
                }
            {
                continue;
            }
            let pos = key.data.pos;
            if (pos.x - center.x).abs() <= extent && (pos.z - center.z).abs() <= extent {
                new_fallback.insert(key);
            }
        }
        self.fallback_mesh = new_fallback;
        self.wanted_data = wanted.data_all.iter().cloned().collect();
        for (_, data_key) in &new_lod_mesh {
            self.wanted_data.insert(data_key.clone());
        }
        self.wanted_mesh = new_wanted_mesh;
        self.wanted_near_render = new_near_render;
        self.wanted_lod_mesh = new_lod_mesh;
        self.last_center = Some(center);
        self.last_radius = radius;
        self.last_lod = lod;
        self.last_cut = max_y;
        self.last_lighting = lighting;
        let epoch = self.epoch;
        let mut tiles: Vec<(i64, i64)> = Vec::new();
        let mut seen_tiles: HashSet<(i64, i64)> = HashSet::new();
        for key in &wanted.data_all {
            if self.data.contains_key(key)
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
            let keys = tile_keys(tile_x, tile_z, config.seed.bits(), config.dimension);
            if keys.iter().any(|key| self.failed_keys.contains(key)) {
                continue;
            }
            let mut any_missing = false;
            for key in &keys {
                if !self.data.contains_key(key) {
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
                config: config.clone(),
                config_id,
                keys,
            });
        }
        for (mesh_key, data_key) in &self.wanted_lod_mesh {
            if self.meshes.contains_key(mesh_key) || self.failed_keys.contains(data_key) {
                continue;
            }
            if !self.data.contains_key(data_key) && self.inflight_data.insert(data_key.clone()) {
                self.queue.push(Job::GenerateLod {
                    epoch,
                    config: config.clone(),
                    config_id,
                    key: data_key.clone(),
                });
            }
        }
    }

    fn drain_results(&mut self) {
        while let Ok(result) = self.results.try_recv() {
            let epoch = match &result {
                JobResult::GeneratedTile { epoch, .. }
                | JobResult::GeneratedLod { epoch, .. }
                | JobResult::Meshed { epoch, .. }
                | JobResult::Failed { epoch, .. } => *epoch,
            };
            if epoch != self.epoch {
                continue;
            }
            match result {
                JobResult::GeneratedTile {
                    epoch: _,
                    keys,
                    chunks,
                    gen_ms,
                } => {
                    let tile = (keys[0].pos.x.div_euclid(2), keys[0].pos.z.div_euclid(2));
                    self.inflight_tiles.remove(&tile);
                    self.record_gen(gen_ms);
                    for (key, data) in keys.into_iter().zip(chunks) {
                        self.inflight_data.remove(&key);
                        self.insert_data(key, Arc::new(data));
                        self.generated += 1;
                    }
                }
                JobResult::GeneratedLod {
                    epoch: _,
                    key,
                    data,
                    gen_ms,
                } => {
                    self.inflight_data.remove(&key);
                    self.record_gen(gen_ms);
                    self.generated += 1;
                    self.insert_data(key, Arc::new(data));
                }
                JobResult::Meshed {
                    epoch: _,
                    mesh_key,
                    mesh,
                    mesh_ms,
                } => {
                    self.inflight_mesh.remove(&mesh_key);
                    self.record_mesh(mesh_ms);
                    self.meshed += 1;
                    self.insert_mesh(mesh_key, Arc::new(mesh));
                }
                JobResult::Failed {
                    epoch: _,
                    data_key,
                    mesh_key,
                    message,
                } => {
                    if let Some(key) = data_key {
                        self.inflight_data.remove(&key);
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

    fn insert_data(&mut self, key: DataKey, data: Arc<ChunkData>) {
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

    fn schedule_meshing(&mut self, max_y: Option<i32>) {
        let Some(config) = self.config.as_ref() else {
            return;
        };
        let seed = config.seed.bits();
        let dimension = config.dimension;
        let epoch = self.epoch;
        let mapping = self.atlas_mapping();
        for mesh_key in self.wanted_near_render.clone() {
            if self.meshes.contains_key(&mesh_key) || self.inflight_mesh.contains(&mesh_key) {
                continue;
            }
            let center_key = mesh_key.data.clone();
            let Some(center) = self.data.get(&center_key).cloned() else {
                continue;
            };
            let mut neighbors: [Option<Arc<ChunkData>>; 9] = std::array::from_fn(|_| None);
            neighbors[4] = Some(center);
            let mut complete = true;
            for dz in -1..=1 {
                for dx in -1..=1 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let index = ((dz + 1) * 3 + (dx + 1)) as usize;
                    let neighbor_key = DataKey {
                        seed,
                        dimension,
                        pos: ChunkPos::new(
                            center_key.pos.x + dx as i64,
                            center_key.pos.z + dz as i64,
                        ),
                    };
                    match self.data.get(&neighbor_key) {
                        Some(neighbor) => neighbors[index] = Some(neighbor.clone()),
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
                        model_version: model_version_key(&config.version_id),
                    },
                });
            }
        }
        for (mesh_key, data_key) in self.wanted_lod_mesh.clone() {
            if self.meshes.contains_key(&mesh_key) || self.inflight_mesh.contains(&mesh_key) {
                continue;
            }
            let Some(center) = self.data.get(&data_key).cloned() else {
                continue;
            };
            let mut neighbors: [Option<Arc<ChunkData>>; 9] = std::array::from_fn(|_| None);
            neighbors[4] = Some(center);
            let mut complete = true;
            for dz in -1..=1 {
                for dx in -1..=1 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let index = ((dz + 1) * 3 + (dx + 1)) as usize;
                    let neighbor_key = DataKey {
                        seed,
                        dimension,
                        pos: ChunkPos::new(data_key.pos.x + dx as i64, data_key.pos.z + dz as i64),
                    };
                    match self.data.get(&neighbor_key) {
                        Some(neighbor) => neighbors[index] = Some(neighbor.clone()),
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
            let lod_cut = mesh_key.max_y;
            if self.inflight_mesh.insert(mesh_key.clone()) {
                self.queue.push(Job::MeshLod {
                    epoch,
                    mesh_key,
                    neighbors,
                    mapping,
                    max_y: lod_cut,
                });
            }
        }
    }

    pub fn update(
        &mut self,
        center: ChunkPos,
        radius: i32,
        lod: bool,
        max_y: Option<i32>,
        lighting: LightingMode,
    ) -> StreamStatus {
        self.drain_results();
        let radius = radius.clamp(1, 8);
        let changed = self.last_center != Some(center)
            || self.last_radius != radius
            || self.last_lod != lod
            || self.last_cut != max_y
            || self.last_lighting != lighting;
        if changed {
            self.recenter(center, radius, lod, max_y, lighting);
        }
        self.schedule_meshing(max_y);
        let queued_jobs = self.queue.len();
        let inflight = self.inflight_data.len() + self.inflight_mesh.len();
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
            .wanted_lod_mesh
            .iter()
            .filter(|(_, data_key)| !self.failed_keys.contains(data_key))
            .count();
        let lod_loaded = self
            .wanted_lod_mesh
            .iter()
            .filter(|(key, data_key)| {
                self.meshes.contains_key(key) || self.failed_keys.contains(data_key)
            })
            .count();
        let near_pending = self
            .wanted_near_render
            .iter()
            .filter(|key| !self.meshes.contains_key(*key) && !self.failed_keys.contains(&key.data))
            .count();
        let lod_pending = self
            .wanted_lod_mesh
            .iter()
            .filter(|(mesh_key, data_key)| {
                !self.meshes.contains_key(mesh_key) && !self.failed_keys.contains(data_key)
            })
            .count();
        let busy = near_pending > 0 || lod_pending > 0 || queued_jobs > 0 || inflight > 0;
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
            workers: self.workers,
            last_error: self.last_error.clone(),
        }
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
        for (mesh_key, _) in &self.wanted_lod_mesh {
            add(mesh_key, 2);
        }
        for mesh_key in &self.fallback_mesh {
            if mesh_key.lod {
                add(mesh_key, 1);
            }
        }
        drop(add);
        let mut out: Vec<RenderChunk> = chosen.into_values().map(|(_, chunk)| chunk).collect();
        out.sort_by(|a, b| {
            a.origin[0]
                .total_cmp(&b.origin[0])
                .then_with(|| a.origin[2].total_cmp(&b.origin[2]))
        });
        out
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
