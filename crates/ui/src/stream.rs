use crate::map::VOID;
use crate::pool::{Pool, Work};
use chunker_data::McVersion;
use mcseedr_core::{
    AtlasImage, Cell, ChunkPos, Dimension, Seed, Spray, TRAIT_SOLID, VoxelFluid, VoxelSource,
};
use mcseedr_java::{
    BiomeEntry, BlockTextures, CHUNK_CACHE_REVISION, ChunkData, ChunkDiskCache,
    DEFAULT_CHUNK_CACHE_BYTES, Flowed, FluidKind, Java263Data, Java263Generator, Streams,
    chunk_cache_key, jar_fingerprint,
};
use mcseedr_renderer::{
    GpuChunkMesh, GpuMeshOptions, PackedMesh, RenderChunk, SolidTiles, mesh_far_chunks,
    mesh_gpu_chunk, mesh_id, mesh_lod_tile,
};
use rustc_hash::{FxHashMap, FxHashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

pub const LOD_RANGE_MIN: i32 = 512;
pub const LOD_RANGE_MAX: i32 = 32_768;
pub const LOD_RANGE_DEFAULT: i32 = 16_384;

const FAR_CELLS: i64 = 32;
const FAR_TOP: u8 = 10;
const FAR_SPARE: usize = 512;
const NEAR_LEVEL: u8 = 2;
const GROUP_LEVEL: u8 = 3;
const ALL_SIDES: u8 = 0x3F;
const KEEP_CHUNKS: i32 = 3;
const READY_CHUNKS: i32 = 2;
const CHUNK_STEP: f64 = 20.0;
const MESH_STEP: f64 = 40.0;
const BARE_STEP: f64 = 8.0;
const STAND_IN: u8 = 3;
const COARSER: f64 = 4.0;
const REPLAN_BLOCKS: f64 = 8.0;
const STAY: f64 = 1.08;

type At = (i64, i64);
type Far = (u8, i64, i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Job {
    Chunks(i64, i64),
    Mesh(i64, i64),
    Far(Far),
    Streams,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    max_y: Option<i32>,
    smooth_lighting: bool,
    turn: u32,
}

type Near = [Option<Arc<ChunkData>>; 9];

pub struct Task {
    job: Job,
    rank: f64,
    look: Look,
    near: Option<Box<Near>>,
}

pub enum Done {
    Chunks(Vec<ChunkData>),
    Mesh(PackedMesh, Look, Vec<i32>),
    Far(PackedMesh, Vec<i16>),
    Flowed(Flowed),
}

enum News {
    Loaded(Arc<ChunkData>),
    Dropped(ChunkPos),
}

pub struct WorldSpec {
    pub seed: Seed,
    pub dimension: Dimension,
    pub version_id: String,
    pub cache_dir: PathBuf,
    pub jar_path: PathBuf,
    pub textures: Option<Arc<BlockTextures>>,
    pub save: Option<(PathBuf, bool)>,
}

fn tile_colors(atlas: &AtlasImage) -> Vec<[u8; 3]> {
    let average = |tile: u32| {
        let [left, top] = [tile % atlas.tile_cols, tile / atlas.tile_cols]
            .map(|cell| cell * atlas.cell_size + atlas.pad);
        let mut sum = [0u32; 3];
        let mut weight = 0;
        for y in top..top + atlas.tile_size {
            for x in left..left + atlas.tile_size {
                let at = ((y * atlas.width + x) * 4) as usize;
                let Some([r, g, b, a]) = atlas.mip_levels[0].get(at..at + 4) else {
                    return [0; 3];
                };
                for (sum, value) in sum.iter_mut().zip([r, g, b]) {
                    *sum += u32::from(*value) * u32::from(*a);
                }
                weight += u32::from(*a);
            }
        }
        sum.map(|sum| sum.checked_div(weight).unwrap_or(0) as u8)
    };
    (0..atlas.tile_count).map(average).collect()
}

pub struct World {
    spec: WorldSpec,
    disk: ChunkDiskCache,
    cache_tag: String,
    jar_fingerprint: u64,
    solid: OnceLock<SolidTiles>,
    colors: OnceLock<Vec<[u8; 3]>>,
    generator: OnceLock<Result<Arc<Java263Generator>, String>>,
    streams: Mutex<Option<Streams>>,
    news: Mutex<Vec<News>>,
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl World {
    fn new(spec: WorldSpec) -> Self {
        let textures = spec.textures.as_ref().map(|entry| entry.fingerprint());
        Self {
            disk: ChunkDiskCache::new(&spec.cache_dir, DEFAULT_CHUNK_CACHE_BYTES),
            cache_tag: format!("{}|{textures:x?}", spec.version_id),
            jar_fingerprint: jar_fingerprint(&spec.jar_path),
            solid: OnceLock::new(),
            colors: OnceLock::new(),
            generator: OnceLock::new(),
            streams: Mutex::default(),
            news: Mutex::default(),
            spec,
        }
    }

    pub fn dimension(&self) -> Dimension {
        self.spec.dimension
    }

    pub fn tile_colors(&self) -> &[[u8; 3]] {
        let atlas = self.spec.textures.as_ref().map(|entry| &entry.atlas);
        self.colors
            .get_or_init(|| atlas.map(tile_colors).unwrap_or_default())
    }

    pub fn generator(&self) -> Result<&Arc<Java263Generator>, String> {
        let open = || {
            let spec = &self.spec;
            let version = McVersion::parse(&spec.version_id)
                .ok_or_else(|| format!("Java {} has no terrain generator", spec.version_id))?;
            Java263Data::open_version(
                &spec.cache_dir,
                version,
                Some(&spec.jar_path),
                false,
                spec.textures.clone(),
            )
            .and_then(|data| data.generator(spec.seed, spec.dimension))
            .map(|generator| match &spec.save {
                Some((folder, alone)) => generator.with_saved(folder, *alone),
                None => generator,
            })
            .map(Arc::new)
            .map_err(|err| format!("{err:#}"))
        };
        self.generator
            .get_or_init(open)
            .as_ref()
            .map_err(Clone::clone)
    }

    pub fn unknown_blocks(&self) -> Vec<String> {
        match self.generator.get() {
            Some(Ok(generator)) => generator.unknown_blocks(),
            _ => Vec::new(),
        }
    }

    fn chunks(&self, tile_x: i64, tile_z: i64) -> Result<Vec<ChunkData>, String> {
        if self.spec.save.is_none() {
            return self.made_chunks(tile_x, tile_z);
        }
        let saved = self.generator()?.saved_tile(tile_x, tile_z);
        if saved.iter().all(Option::is_some) {
            return Ok(saved.into_iter().flatten().collect());
        }
        let made = self.made_chunks(tile_x, tile_z)?;
        let pairs = saved.into_iter().zip(made);
        Ok(pairs.map(|(saved, made)| saved.unwrap_or(made)).collect())
    }

    fn made_chunks(&self, tile_x: i64, tile_z: i64) -> Result<Vec<ChunkData>, String> {
        let keys: [String; 4] = std::array::from_fn(|index| {
            let index = index as i64;
            chunk_cache_key(
                &self.cache_tag,
                self.spec.seed,
                self.spec.dimension,
                ChunkPos::new(tile_x * 2 + index % 2, tile_z * 2 + index / 2),
                CHUNK_CACHE_REVISION,
                self.jar_fingerprint,
            )
        });
        if let Some(chunks) = keys.iter().map(|key| self.disk.load(key)).collect() {
            return Ok(chunks);
        }
        let chunks = self
            .generator()?
            .generate_tile(tile_x, tile_z)
            .map_err(|err| format!("{err:#}"))?;
        for (key, chunk) in keys.iter().zip(&chunks) {
            self.disk.store(key, chunk);
        }
        Ok(chunks)
    }

    fn flow(&self) -> Result<Done, String> {
        let mut streams = lock(&self.streams);
        let streams = match &mut *streams {
            Some(streams) => streams,
            none => none.insert(self.generator()?.streams()),
        };
        let news = std::mem::take(&mut *lock(&self.news));
        for news in news {
            match news {
                News::Loaded(chunk) => streams.add(chunk),
                News::Dropped(at) => streams.remove(at),
            }
        }
        Ok(Done::Flowed(streams.flow()))
    }

    fn mesh(&self, near: &Near, look: Look) -> PackedMesh {
        let near = near.each_ref();
        let near = near.map(|chunk| chunk.as_deref().map(|chunk| chunk as &dyn VoxelSource));
        PackedMesh::new(&self.mesh_of(near, look), self.solid())
    }

    fn solid(&self) -> &SolidTiles {
        let atlas = self.spec.textures.as_ref().map(|entry| &entry.atlas);
        self.solid
            .get_or_init(|| atlas.map(SolidTiles::of).unwrap_or_default())
    }

    fn mesh_of(&self, near: [Option<&dyn VoxelSource>; 9], look: Look) -> GpuChunkMesh {
        let atlas = self.spec.textures.as_ref().map(|entry| &entry.atlas);
        let options = GpuMeshOptions {
            max_y: look.max_y,
            mapping: atlas.map(|atlas| atlas.mapping()),
            smooth_lighting: look.smooth_lighting,
        };
        mesh_gpu_chunk(&near, &options)
    }

    fn ring(&self, x: i64, z: i64, look: Look) -> Result<Done, String> {
        let across = FAR_CELLS / 16;
        let chunks = self.generator()?.far_chunks(x * across, z * across);
        let chunks = chunks.map_err(|err| format!("{err:#}"))?;
        let [across, row] = [across, across + 2].map(|side| side as usize);
        let look = Look {
            max_y: None,
            ..look
        };
        let place = |x: usize, z: usize| (z + 1) * row + x + 1;
        let inner = (0..across).flat_map(|z| (0..across).map(move |x| place(x, z)));
        let meshes: Vec<GpuChunkMesh> = inner
            .map(|at| {
                let near = std::array::from_fn(|slot| at + (slot / 3) * row + slot % 3 - row - 1);
                self.mesh_of(near.map(|at| Some(&chunks[at] as &dyn VoxelSource)), look)
            })
            .collect();
        let side = across * 16;
        let tops = (0..side * side).map(|cell| {
            let [x, z] = [cell % side, cell / side];
            let top = chunks[place(x / 16, z / 16)].surface_y(x as i32 % 16, z as i32 % 16);
            top.map_or(VOID, |top| top as i16 + 1)
        });
        let tops = tops.collect();
        let ground = |[x, y, z]: [i32; 3]| {
            let chunk = &chunks[place(x as usize / 16, z as usize / 16)];
            let cell = chunk.cell(x % 16, y, z % 16);
            cell.is_some_and(|cell| cell.traits.occlusion == ALL_SIDES)
        };
        let mesh = mesh_far_chunks(&meshes, self.solid(), ground);
        Ok(Done::Far(mesh, tops))
    }

    fn far(&self, (level, x, z): Far, look: Look) -> Result<Done, String> {
        if level == 0 && self.spec.dimension == Dimension::Overworld {
            return self.ring(x, z, look);
        }
        let size = FAR_CELLS << level;
        let tile = self
            .generator()?
            .far_tile(x * size, z * size, FAR_CELLS as usize, 1 << level)
            .map_err(|err| format!("{err:#}"))?;
        let tops = match self.spec.dimension {
            Dimension::Nether => tile.floors(),
            _ => tile.tops(),
        };
        let tops = tops.into_iter();
        let tops = tops
            .map(|top| top.map_or(VOID, |(top, _)| top.ceil() as i16))
            .collect();
        Ok(Done::Far(mesh_lod_tile(&tile), tops))
    }
}

impl Work for World {
    type Job = Job;
    type Task = Task;
    type Done = Done;

    fn job(task: &Task) -> Job {
        task.job
    }

    fn run(&self, task: Task) -> Result<Done, String> {
        match (task.job, &task.near) {
            (Job::Chunks(x, z), _) => self.chunks(x, z).map(Done::Chunks),
            (Job::Far(tile), _) => self.far(tile, task.look),
            (Job::Streams, _) => self.flow(),
            (Job::Mesh(..), Some(near)) => {
                let roofs = near[4].as_deref().map_or_else(Vec::new, roofs);
                Ok(Done::Mesh(self.mesh(near, task.look), task.look, roofs))
            }
            (Job::Mesh(..), None) => Err("a chunk mesh was asked for without chunks".to_string()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreamView {
    pub center: ChunkPos,
    pub eye: [f64; 3],
    pub ahead: [f64; 3],
    pub radius: i32,
    pub far_range: Option<i32>,
    pub far_detail: f64,
    pub max_y: Option<i32>,
    pub smooth_lighting: bool,
}

impl StreamView {
    fn rough(self) -> Self {
        Self {
            eye: self
                .eye
                .map(|value| (value / REPLAN_BLOCKS).round() * REPLAN_BLOCKS),
            ahead: self.ahead.map(|value| (value * 3.0).round() / 3.0),
            ..self
        }
    }

    fn rank(&self, step: f64, corner: [f64; 2], size: f64) -> f64 {
        let gap =
            |axis: usize, eye: f64| (corner[axis] - eye).max(eye - corner[axis] - size).max(0.0);
        let away = gap(0, self.eye[0]).hypot(gap(1, self.eye[2]));
        let toward = [
            corner[0] + size * 0.5 - self.eye[0],
            corner[1] + size * 0.5 - self.eye[2],
        ];
        let along = toward[0] * self.ahead[0] + toward[1] * self.ahead[2];
        let seen = away < 64.0 || along > 0.3 * toward[0].hypot(toward[1]);
        (away + 16.0) / step * if seen { 1.0 } else { 3.0 }
    }

    fn holds(&self, (x, z): At, radius: i32) -> bool {
        let reach = f64::from(radius) + 0.5;
        ((x - self.center.x) as f64).hypot((z - self.center.z) as f64) <= reach
    }
}

#[derive(Clone, Debug, Default)]
pub struct StreamStatus {
    pub near_loaded: usize,
    pub near_total: usize,
    pub far_loaded: usize,
    pub far_total: usize,
    pub queued: usize,
    pub chunk_ms: f32,
    pub mesh_ms: f32,
    pub far_ms: f32,
    pub error: Option<String>,
}

impl StreamStatus {
    pub fn settled(&self) -> bool {
        self.near_total > 0
            && self.near_loaded >= self.near_total
            && self.far_loaded >= self.far_total
            && self.queued == 0
    }

    pub fn progress(&self) -> f32 {
        let share = |loaded: usize, total: usize| {
            if total == 0 {
                1.0
            } else {
                loaded as f32 / total as f32
            }
        };
        share(self.near_loaded, self.near_total) * 0.6
            + share(self.far_loaded, self.far_total) * 0.4
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HoverHit {
    pub point: [f64; 3],
    pub x: i64,
    pub y: i64,
    pub z: i64,
    pub biome: String,
    pub block: String,
}

struct ChunkMesh {
    mesh: Arc<PackedMesh>,
    look: Look,
    roofs: Vec<i32>,
}

fn roofs(chunk: &ChunkData) -> Vec<i32> {
    let stops = |x: i32, y: i32, z: i32| {
        chunk
            .cell(x, y, z)
            .is_some_and(|cell| cell.has(TRAIT_SOLID) || cell.fluid != VoxelFluid::None)
    };
    let floor = chunk.min_y;
    (0..256)
        .map(|at| {
            let (x, z) = (at % 16, at / 16);
            (floor..floor + chunk.height)
                .rfind(|y| stops(x, *y, z))
                .map_or(floor, |y| y + 1)
        })
        .collect()
}

struct FarTile {
    mesh: Arc<PackedMesh>,
    tops: Vec<i16>,
    used: u64,
}

struct FarPlan<'a> {
    tiles: &'a mut FxHashMap<Far, FarTile>,
    before: &'a FxHashSet<Far>,
    over: FxHashSet<Far>,
    meshes: &'a FxHashMap<At, ChunkMesh>,
    view: StreamView,
    range: f64,
    stamp: u64,
    draw: Vec<Far>,
    want: Vec<Far>,
    bare: Vec<Far>,
    loaded: usize,
    total: usize,
}

fn children((level, x, z): Far) -> [Far; 4] {
    std::array::from_fn(|index| {
        let index = index as i64;
        (level - 1, x * 2 + index % 2, z * 2 + index / 2)
    })
}

fn ancestors(tiles: &FxHashSet<Far>) -> FxHashSet<Far> {
    let mut over = FxHashSet::default();
    for (level, x, z) in tiles {
        for up in 1..=FAR_TOP - level {
            if !over.insert((level + up, x >> up, z >> up)) {
                break;
            }
        }
    }
    over
}

fn far_group((level, x, z): Far) -> Far {
    let up = GROUP_LEVEL.saturating_sub(level);
    if level < NEAR_LEVEL {
        (GROUP_LEVEL, x >> up, z >> up)
    } else {
        (level, x, z)
    }
}

fn far_box((level, x, z): Far) -> ([f64; 2], f64) {
    let size = (FAR_CELLS << level) as f64;
    ([x as f64 * size, z as f64 * size], size)
}

impl<'a> FarPlan<'a> {
    fn new(
        tiles: &'a mut FxHashMap<Far, FarTile>,
        before: &'a FxHashSet<Far>,
        meshes: &'a FxHashMap<At, ChunkMesh>,
        view: StreamView,
        stamp: u64,
    ) -> Self {
        Self {
            tiles,
            before,
            over: ancestors(before),
            meshes,
            view,
            range: f64::from(view.far_range.unwrap_or(0)),
            stamp,
            draw: Vec::new(),
            want: Vec::new(),
            bare: Vec::new(),
            loaded: 0,
            total: 0,
        }
    }

    fn gaps(&self, tile: Far, from: [f64; 2]) -> [f64; 2] {
        let (corner, size) = far_box(tile);
        std::array::from_fn(|axis| {
            (corner[axis] - from[axis])
                .max(from[axis] - corner[axis] - size)
                .max(0.0)
        })
    }

    fn visible(&self, tile: Far) -> bool {
        let [x, z] = self.gaps(tile, [self.view.eye[0], self.view.eye[2]]);
        x.hypot(z) <= self.range
    }

    fn splits(&self, tile: Far) -> bool {
        let level = tile.0;
        if level == 0 {
            return false;
        }
        let middle = [self.view.center.x, self.view.center.z].map(|at| at as f64 * 16.0 + 8.0);
        let [x, z] = self.gaps(tile, middle);
        let real = f64::from(self.view.radius + KEEP_CHUNKS + 1) * 16.0;
        if level > NEAR_LEVEL && x.max(z) < real {
            return true;
        }
        if level <= NEAR_LEVEL && self.under_chunks(tile, middle) {
            return self.was_finer(tile) && !self.has_chunks(tile);
        }
        let split = children(tile)
            .iter()
            .any(|child| self.before.contains(child));
        let reach = self.view.far_detail * if split { STAY } else { 1.0 };
        self.distance(tile) < reach * f64::from(1u32 << level)
    }

    fn distance(&self, tile: Far) -> f64 {
        let [x, z] = self.gaps(tile, [self.view.eye[0], self.view.eye[2]]);
        let above = (self.view.eye[1] - 80.0).max(0.0) * 0.7;
        x.hypot(z).hypot(above)
    }

    fn stands_in(&self, tile: Far) -> bool {
        let reach = self.view.far_detail * f64::from(1u32 << tile.0) / COARSER;
        tile.0 <= STAND_IN || self.distance(tile) >= reach || self.before.contains(&tile)
    }

    fn under_chunks(&self, tile: Far, middle: [f64; 2]) -> bool {
        let (corner, size) = far_box(tile);
        let [x, z] = [0, 1].map(|axis| {
            let from = corner[axis] - middle[axis];
            from.abs().max((from + size).abs())
        });
        x.hypot(z) <= f64::from(self.view.radius) * 16.0
    }

    fn was_finer(&self, tile: Far) -> bool {
        self.over.contains(&tile)
    }

    fn has_chunks(&self, (level, x, z): Far) -> bool {
        let across = (FAR_CELLS / 16) << level;
        let mut places =
            (0..across * across).map(|at| (x * across + at % across, z * across + at / across));
        places.all(|at| self.meshes.contains_key(&at))
    }

    fn loaded(&mut self, tile: Far) -> bool {
        self.tiles.get_mut(&tile).is_some_and(|entry| {
            entry.used = self.stamp;
            true
        })
    }

    fn cover(&mut self, tile: Far) -> bool {
        if !self.visible(tile) {
            return true;
        }
        let [start, bare] = [self.draw.len(), self.bare.len()];
        if self.splits(tile) {
            let mut whole = true;
            for child in children(tile) {
                whole &= self.cover(child);
            }
            if whole || self.was_finer(tile) {
                return true;
            }
            if !self.stands_in(tile) {
                return false;
            }
            if self.loaded(tile) {
                self.bare.truncate(bare);
                self.draw.truncate(start);
                self.draw.push(tile);
                return true;
            }
            if tile.0 >= STAND_IN && tile.0 % 2 == STAND_IN % 2 {
                self.bare.truncate(bare);
                self.bare.push(tile);
                self.want.push(tile);
            }
            return false;
        }
        self.total += 1;
        if self.loaded(tile) {
            self.loaded += 1;
            self.draw.push(tile);
            return true;
        }
        self.want.push(tile);
        let covered = self.finer(tile, 2);
        if !covered {
            self.bare.push(tile);
        }
        covered
    }

    fn finer(&mut self, tile: Far, depth: u8) -> bool {
        let kept = self.was_finer(tile);
        if tile.0 == 0 || depth == 0 && !kept {
            return false;
        }
        let start = self.draw.len();
        for child in children(tile) {
            if !self.visible(child) {
                continue;
            }
            if self.loaded(child) {
                self.draw.push(child);
            } else if !self.finer(child, depth.saturating_sub(1)) && !kept {
                self.draw.truncate(start);
                return false;
            }
        }
        true
    }
}

pub struct Streamer {
    pool: Pool<World>,
    world: Option<Arc<World>>,
    chunks: FxHashMap<At, Arc<ChunkData>>,
    flowing: bool,
    turns: FxHashMap<At, u32>,
    meshes: FxHashMap<At, ChunkMesh>,
    far: FxHashMap<Far, FarTile>,
    far_drawn: FxHashSet<Far>,
    failed: FxHashSet<Job>,
    planned: Option<StreamView>,
    stamp: u64,
    drawn: Arc<Vec<RenderChunk>>,
    status: StreamStatus,
}

impl Streamer {
    pub fn new(threads: usize, wake_window: impl Fn() + Clone + Send + 'static) -> Self {
        Self {
            pool: Pool::new("world", threads, wake_window),
            world: None,
            chunks: FxHashMap::default(),
            flowing: false,
            turns: FxHashMap::default(),
            meshes: FxHashMap::default(),
            far: FxHashMap::default(),
            far_drawn: FxHashSet::default(),
            failed: FxHashSet::default(),
            planned: None,
            stamp: 0,
            drawn: Arc::default(),
            status: StreamStatus::default(),
        }
    }

    pub fn begin(&mut self, spec: WorldSpec) {
        self.reset(Some(Arc::new(World::new(spec))));
    }

    pub fn stop(&mut self) {
        self.reset(None);
    }

    pub fn rest(&mut self) {
        self.pool.assign(Vec::new());
        self.planned = None;
    }

    pub fn world(&self) -> Option<&Arc<World>> {
        self.world.as_ref()
    }

    fn reset(&mut self, world: Option<Arc<World>>) {
        self.world = world.clone();
        self.chunks.clear();
        self.flowing = false;
        self.turns.clear();
        self.meshes.clear();
        self.far.clear();
        self.far_drawn.clear();
        self.failed.clear();
        self.planned = None;
        self.drawn = Arc::default();
        self.status = StreamStatus {
            ..StreamStatus::default()
        };
        self.pool.begin(world);
    }

    pub fn update(&mut self, view: StreamView) -> &StreamStatus {
        let view = view.rough();
        let arrived = self.collect();
        if self.world.is_some() && (arrived || self.planned != Some(view)) {
            self.plan(view);
            self.planned = Some(view);
        }
        &self.status
    }

    fn tell(&self, news: impl IntoIterator<Item = News>) {
        let wanted = self.flowing && !self.failed.contains(&Job::Streams);
        if let Some(world) = self.world.as_ref().filter(|_| wanted) {
            lock(&world.news).extend(news);
        }
    }

    fn collect(&mut self) -> bool {
        let reports = self.pool.collect();
        if reports.is_empty() {
            return false;
        }
        for report in reports {
            let average = match report.job {
                Job::Chunks(..) => &mut self.status.chunk_ms,
                Job::Mesh(..) => &mut self.status.mesh_ms,
                Job::Far(..) => &mut self.status.far_ms,
                Job::Streams => &mut 0.0,
            };
            *average += (report.millis - *average) * if *average == 0.0 { 1.0 } else { 0.05 };
            match (report.job, report.done) {
                (_, Ok(Done::Chunks(chunks))) => {
                    for chunk in chunks.into_iter().map(Arc::new) {
                        let first = !self.flowing && !chunk.streams.is_empty();
                        self.chunks
                            .insert((chunk.position.x, chunk.position.z), chunk.clone());
                        if first {
                            self.flowing = true;
                            let all = self.chunks.values().cloned();
                            self.tell(all.map(News::Loaded));
                        } else {
                            self.tell([News::Loaded(chunk)]);
                        }
                    }
                }
                (_, Ok(Done::Flowed(flowed))) => {
                    for at in flowed.redraw {
                        *self.turns.entry((at.x, at.z)).or_default() += 1;
                    }
                    for chunk in flowed.chunks {
                        let at = (chunk.position.x, chunk.position.z);
                        self.chunks
                            .entry(at)
                            .and_modify(|old| *old = Arc::new(chunk));
                    }
                }
                (Job::Mesh(x, z), Ok(Done::Mesh(mesh, look, roofs))) => {
                    let mesh = Arc::new(mesh);
                    self.meshes.insert((x, z), ChunkMesh { mesh, look, roofs });
                }
                (Job::Far(tile), Ok(Done::Far(mesh, tops))) => {
                    let entry = FarTile {
                        mesh: Arc::new(mesh),
                        tops,
                        used: self.stamp,
                    };
                    self.far.insert(tile, entry);
                }
                (job, Err(error)) => {
                    self.failed.insert(job);
                    self.status.error = Some(error);
                }
                _ => {}
            }
        }
        true
    }

    fn plan(&mut self, view: StreamView) {
        self.stamp += 1;
        self.meshes
            .retain(|at, _| view.holds(*at, view.radius + KEEP_CHUNKS));
        self.turns
            .retain(|at, _| view.holds(*at, view.radius + KEEP_CHUNKS + 2));
        let mut dropped = Vec::new();
        self.chunks.retain(|at, _| {
            let kept = view.holds(*at, view.radius + KEEP_CHUNKS + 2);
            if !kept {
                dropped.push(News::Dropped(ChunkPos::new(at.0, at.1)));
            }
            kept
        });
        self.tell(dropped);
        let look = Look {
            max_y: view.max_y,
            smooth_lighting: view.smooth_lighting,
            turn: 0,
        };
        let mut tasks = Vec::new();
        let news = |world: &Arc<World>| !lock(&world.news).is_empty();
        if self.world.as_ref().is_some_and(news) && !self.failed.contains(&Job::Streams) {
            tasks.push(Task {
                job: Job::Streams,
                rank: 0.0,
                look,
                near: None,
            });
        }
        self.plan_near(&view, look, &mut tasks);
        self.plan_far(&view, look, &mut tasks);
        tasks.sort_unstable_by(|a, b| b.rank.total_cmp(&a.rank));

        self.status.queued = self.pool.assign(tasks);

        let near = self.meshes.iter().map(|(at, entry)| RenderChunk {
            id: mesh_id(0, at.0, at.1),
            mesh: entry.mesh.clone(),
            area: None,
        });
        let far = self.far_drawn.iter().filter_map(|tile| {
            let size = FAR_CELLS << tile.0;
            Some(RenderChunk {
                id: mesh_id(tile.0 + 1, tile.1, tile.2),
                mesh: self.far.get(tile)?.mesh.clone(),
                area: Some([tile.1 * size, tile.2 * size, size]),
            })
        });
        self.drawn = Arc::new(near.chain(far).collect());
    }

    fn ask(
        &self,
        at: At,
        view: &StreamView,
        look: Look,
        asked: &mut FxHashSet<At>,
        tasks: &mut Vec<Task>,
    ) -> bool {
        let tile = (at.0.div_euclid(2), at.1.div_euclid(2));
        let job = Job::Chunks(tile.0, tile.1);
        if self.failed.contains(&job) {
            return false;
        }
        if asked.insert(tile) {
            let corner = [tile.0 as f64 * 32.0, tile.1 as f64 * 32.0];
            tasks.push(Task {
                job,
                rank: view.rank(CHUNK_STEP, corner, 32.0),
                look,
                near: None,
            });
        }
        true
    }

    fn plan_near(&mut self, view: &StreamView, look: Look, tasks: &mut Vec<Task>) {
        let reach = i64::from(view.radius + READY_CHUNKS);
        let mut asked = FxHashSet::default();
        (self.status.near_loaded, self.status.near_total) = (0, 0);
        for at in (-reach..=reach)
            .flat_map(|z| (-reach..=reach).map(move |x| (x, z)))
            .map(|(x, z)| (view.center.x + x, view.center.z + z))
        {
            if !view.holds(at, view.radius) {
                if view.holds(at, view.radius + READY_CHUNKS) && !self.chunks.contains_key(&at) {
                    self.ask(at, view, look, &mut asked, tasks);
                }
                continue;
            }
            self.status.near_total += 1;
            let mesh = Job::Mesh(at.0, at.1);
            let lost = Job::Chunks(at.0.div_euclid(2), at.1.div_euclid(2));
            let look = Look {
                turn: self.turns.get(&at).copied().unwrap_or(0),
                ..look
            };
            let known = self.meshes.get(&at).map(|entry| entry.look);
            if known.is_some() || self.failed.contains(&mesh) || self.failed.contains(&lost) {
                self.status.near_loaded += 1;
            }
            if known == Some(look) || self.failed.contains(&mesh) || self.failed.contains(&lost) {
                continue;
            }
            let mut ready = true;
            let near = std::array::from_fn(|index| {
                let index = index as i64;
                let at = (at.0 + index % 3 - 1, at.1 + index / 3 - 1);
                let chunk = self.chunks.get(&at).cloned();
                if chunk.is_none() && self.ask(at, view, look, &mut asked, tasks) {
                    ready = false;
                }
                chunk
            });
            if ready {
                let corner = [at.0 as f64 * 16.0, at.1 as f64 * 16.0];
                tasks.push(Task {
                    job: mesh,
                    rank: view.rank(MESH_STEP, corner, 16.0),
                    look,
                    near: Some(Box::new(near)),
                });
            }
        }
    }

    fn plan_far(&mut self, view: &StreamView, look: Look, tasks: &mut Vec<Task>) {
        let before = &self.far_drawn;
        let mut plan = FarPlan::new(&mut self.far, before, &self.meshes, *view, self.stamp);
        let range = plan.range;
        if view.far_range.is_some() {
            let span = (FAR_CELLS << FAR_TOP) as f64;
            let edge = |value: f64| (value / span).floor() as i64;
            for x in edge(view.eye[0] - range)..=edge(view.eye[0] + range) {
                for z in edge(view.eye[2] - range)..=edge(view.eye[2] + range) {
                    plan.cover((FAR_TOP, x, z));
                }
            }
        }
        let (draw, want, bare) = (plan.draw, plan.want, plan.bare);
        (self.status.far_loaded, self.status.far_total) = (plan.loaded, plan.total);
        let bare: FxHashSet<Far> = bare.into_iter().collect();
        for tile in want {
            if self.failed.contains(&Job::Far(tile)) {
                self.status.far_loaded += 1;
                continue;
            }
            let (corner, size) = far_box(far_group(tile));
            let urgency = if bare.contains(&tile) { BARE_STEP } else { 1.0 };
            tasks.push(Task {
                job: Job::Far(tile),
                rank: view.rank(f64::from(1u32 << tile.0), corner, size) / urgency,
                look,
                near: None,
            });
        }
        self.far_drawn = draw.into_iter().collect();

        let mut idle: Vec<(u64, Far)> = self
            .far
            .iter()
            .filter(|(_, entry)| entry.used != self.stamp)
            .map(|(tile, entry)| (entry.used, *tile))
            .collect();
        if idle.len() > FAR_SPARE {
            idle.sort_unstable();
            for (_, tile) in &idle[..idle.len() - FAR_SPARE] {
                self.far.remove(tile);
            }
        }
    }

    pub fn render_chunks(&self) -> Arc<Vec<RenderChunk>> {
        self.drawn.clone()
    }

    pub fn inside(&self, x: i32, z: i32) -> Option<(&ChunkData, i32, i32)> {
        let at = (i64::from(x.div_euclid(16)), i64::from(z.div_euclid(16)));
        let chunk = self.chunks.get(&at)?;
        Some((chunk, x.rem_euclid(16), z.rem_euclid(16)))
    }

    pub fn cell(&self, x: i32, y: i32, z: i32) -> Option<Cell> {
        let (chunk, x, z) = self.inside(x, z)?;
        chunk.cell(x, y, z)
    }

    pub fn light(&self, at: [i32; 3]) -> [u8; 2] {
        let home = [at[0], at[2]].map(|side| i64::from(side.div_euclid(16)));
        let chunk = self.meshes.get(&home.into());
        chunk.map_or([15, 0], |chunk| chunk.mesh.light.at(at))
    }

    pub fn sprays(&self) -> Vec<([i32; 3], Spray, u8)> {
        let chunks = self.meshes.values().map(|chunk| &chunk.mesh);
        let mut found: Vec<_> = chunks
            .flat_map(|mesh| {
                let [home_x, _, home_z] = mesh.origin.map(|side| side as i32);
                mesh.sprays.iter().map(move |spot| {
                    let [x, y, z] = spot.at;
                    ([home_x + x, y, home_z + z], spot.kind, spot.way)
                })
            })
            .collect();
        found.sort_unstable_by_key(|(at, ..)| *at);
        found
    }

    pub fn rain_top(&self, x: i32, z: i32) -> Option<i32> {
        let home = [x, z].map(|side| i64::from(side.div_euclid(16)));
        let column = z.rem_euclid(16) * 16 + x.rem_euclid(16);
        let roofs = &self.meshes.get(&home.into())?.roofs;
        roofs.get(column as usize).copied()
    }

    pub fn is_water(&self, x: i32, y: i32, z: i32) -> bool {
        self.cell(x, y, z)
            .is_some_and(|cell| cell.fluid == VoxelFluid::Water)
    }

    pub fn biome_at(&self, x: i32, y: i32, z: i32) -> Option<&BiomeEntry> {
        let (chunk, x, z) = self.inside(x, z)?;
        chunk.biome_at(x, y, z)
    }

    pub fn raycast(
        &self,
        origin: [f64; 3],
        dir: [f64; 3],
        max_distance: f64,
        max_y: Option<i32>,
    ) -> Option<HoverHit> {
        let mut at = origin.map(|value| value.floor() as i32);
        let delta = dir.map(|value| 1.0 / value.abs());
        let mut next: [f64; 3] = std::array::from_fn(|axis| {
            let inside = origin[axis] - origin[axis].floor();
            delta[axis]
                * if dir[axis] < 0.0 {
                    inside
                } else {
                    1.0 - inside
                }
        });
        let dives = self.is_water(at[0], at[1], at[2]);
        let mut away = 0.0;
        while away <= max_distance {
            if max_y.is_none_or(|limit| at[1] <= limit)
                && let Some((chunk, x, z)) = self.inside(at[0], at[2])
                && let Some(block) = chunk.block_at(x, at[1], z)
                && !block.air
                && !(dives && block.fluid == FluidKind::Water)
            {
                let biome = chunk.biome_at(x, at[1], z);
                return Some(HoverHit {
                    point: std::array::from_fn(|axis| origin[axis] + dir[axis] * away),
                    x: i64::from(at[0]),
                    y: i64::from(at[1]),
                    z: i64::from(at[2]),
                    biome: biome.map(|biome| biome.name.clone()).unwrap_or_default(),
                    block: block.name.clone(),
                });
            }
            let axis = (0..3)
                .min_by(|a, b| next[*a].total_cmp(&next[*b]))
                .unwrap_or(0);
            away = next[axis];
            next[axis] += delta[axis];
            at[axis] += if dir[axis] < 0.0 { -1 } else { 1 };
        }
        None
    }

    fn far_top(&self, x: f64, z: f64) -> Option<(f64, f64)> {
        (0..=FAR_TOP).find_map(|level| {
            let step = f64::from(1u32 << level);
            let cell = [x, z].map(|value| (value / step).floor() as i64);
            let tile = (
                level,
                cell[0].div_euclid(FAR_CELLS),
                cell[1].div_euclid(FAR_CELLS),
            );
            let entry = self
                .far_drawn
                .contains(&tile)
                .then(|| self.far.get(&tile))??;
            let index = cell[1].rem_euclid(FAR_CELLS) * FAR_CELLS + cell[0].rem_euclid(FAR_CELLS);
            Some((step, f64::from(entry.tops[index as usize])))
        })
    }

    pub fn surface(&self, x: f64, z: f64) -> Option<f64> {
        match self.inside(x.floor() as i32, z.floor() as i32) {
            Some((chunk, x, z)) => chunk
                .surface_y(x, z)
                .filter(|y| *y > chunk.min_y)
                .map(|y| f64::from(y) + 1.0),
            None => self
                .far_top(x, z)
                .map(|(_, top)| top)
                .filter(|top| *top > f64::from(VOID)),
        }
    }

    pub fn raycast_far(&self, origin: [f64; 3], dir: [f64; 3], range: f64) -> Option<[f64; 3]> {
        let mut away = 1.0;
        while away < range {
            let at: [f64; 3] = std::array::from_fn(|axis| origin[axis] + dir[axis] * away);
            let mut stride = away * 0.01;
            if let Some((step, top)) = self.far_top(at[0], at[2]) {
                if at[1] <= top {
                    return Some([at[0], top, at[2]]);
                }
                stride = stride.min(step * 0.5);
            }
            away += stride.max(0.25);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcseedr_core::Edition;
    use std::time::{Duration, Instant};

    fn view(center: ChunkPos, radius: i32, far_range: Option<i32>) -> StreamView {
        let at = [
            center.x as f64 * 16.0 + 8.0,
            90.0,
            center.z as f64 * 16.0 + 8.0,
        ];
        StreamView {
            center,
            eye: at,
            ahead: [0.0, 0.0, 1.0],
            radius,
            far_range,
            far_detail: 64.0,
            max_y: None,
            smooth_lighting: true,
        }
    }

    fn plan(tiles: &mut FxHashMap<Far, FarTile>, view: StreamView) -> (Vec<Far>, Vec<Far>, usize) {
        plan_after(&FxHashSet::default(), tiles, view)
    }

    fn plan_after(
        before: &FxHashSet<Far>,
        tiles: &mut FxHashMap<Far, FarTile>,
        view: StreamView,
    ) -> (Vec<Far>, Vec<Far>, usize) {
        let meshes = FxHashMap::default();
        let mut plan = FarPlan::new(tiles, before, &meshes, view, 1);
        for index in 0..4 {
            plan.cover((FAR_TOP, index % 2 - 1, index / 2 - 1));
        }
        (plan.draw, plan.want, plan.total)
    }

    fn load(tiles: &mut FxHashMap<Far, FarTile>, wanted: &[Far]) {
        for tile in wanted {
            let entry = FarTile {
                mesh: Arc::default(),
                tops: Vec::new(),
                used: 0,
            };
            tiles.insert(*tile, entry);
        }
    }

    fn area(tiles: &[Far]) -> f64 {
        tiles.iter().map(|tile| far_box(*tile).1.powi(2)).sum()
    }

    #[test]
    fn rain_stops_at_roofs_leaves_and_water_but_not_at_a_torch() {
        let blocks = |x, y, z| match (x, y, z) {
            (_, 0, _) => "stone",
            (3, 9, _) => "oak_stairs",
            (4, 7, _) => "oak_leaves[persistent=true]",
            (5, 2, _) => "water",
            (6, 1, _) => "torch",
            _ => "air",
        };
        let version = McVersion::LATEST;
        let chunk = ChunkData::display(version, None, Dimension::Overworld, 16, blocks);
        let roofs = roofs(&chunk.expect("every block exists in the game"));
        assert_eq!(roofs[2..7], [1, 10, 8, 3, 1]);
    }

    #[test]
    fn the_void_of_a_far_tile_has_no_surface() {
        let mut streamer = Streamer::new(1, || {});
        let mut tops = vec![VOID; (FAR_CELLS * FAR_CELLS) as usize];
        tops[1] = 70;
        let entry = FarTile {
            mesh: Arc::default(),
            tops,
            used: 0,
        };
        streamer.far.insert((0, 0, 0), entry);
        streamer.far_drawn.insert((0, 0, 0));
        assert_eq!(streamer.surface(0.5, 0.5), None);
        assert_eq!(streamer.surface(1.5, 0.5), Some(70.0));
    }

    #[test]
    fn far_tiles_cover_every_place_once_and_never_leave_a_hole() {
        let mut tiles = FxHashMap::default();
        let here = view(ChunkPos::new(0, 0), 4, Some(4000));
        let (drawn, wanted, total) = plan(&mut tiles, here);
        assert!(drawn.is_empty() && wanted.len() > total);
        let (none, meshes) = (FxHashSet::default(), FxHashMap::default());
        let rules = FarPlan::new(&mut tiles, &none, &meshes, here, 1);
        assert!(wanted.iter().all(|tile| rules.stands_in(*tile)));
        assert!(!rules.stands_in((FAR_TOP, 0, 0)));
        let coarse: Vec<Far> = wanted.iter().copied().filter(|tile| tile.0 == 5).collect();
        load(&mut tiles, &coarse);
        let (drawn, wanted, _) = plan(&mut tiles, here);
        assert!(drawn.iter().all(|tile| coarse.contains(tile)) && !drawn.is_empty());

        load(&mut tiles, &wanted);
        let (drawn, wanted, total) = plan(&mut tiles, here);
        assert_eq!((drawn.len(), wanted.len()), (total, 0));
        let near = |tile: &&Far| tile.0 > NEAR_LEVEL && far_box(**tile).0 == [0.0, 0.0];
        assert!(!drawn.iter().any(|tile| near(&tile)));
        let covered = area(&drawn);
        assert!(
            covered > std::f64::consts::PI * 4000.0 * 4000.0,
            "{covered}"
        );
        for (index, a) in drawn.iter().enumerate() {
            for b in &drawn[index + 1..] {
                let (big, small) = if a.0 > b.0 { (a, b) } else { (b, a) };
                let shift = big.0 - small.0;
                assert!(
                    (small.1 >> shift, small.2 >> shift) != (big.1, big.2),
                    "{a:?} {b:?}"
                );
            }
        }

        let (moved, wanted, _) = plan(&mut tiles, view(ChunkPos::new(20, 0), 4, Some(4000)));
        assert!(!wanted.is_empty());
        let hole = area(&moved) / covered;
        assert!(hole > 0.97, "{hole}");
    }

    #[test]
    fn a_missing_tile_at_the_edge_does_not_coarsen_the_land_nearby() {
        let mut tiles = FxHashMap::default();
        let mut before = FxHashSet::default();
        for step in 0..60 {
            let view = view(ChunkPos::new(step * 2, 0), 6, Some(4000));
            loop {
                let (drawn, wanted, _) = plan_after(&before, &mut tiles, view);
                let (now, over) = (FxHashSet::from_iter(drawn), ancestors(&before));
                let meshes = FxHashMap::default();
                let rules = FarPlan::new(&mut tiles, &before, &meshes, view, 1);
                let coarser = |tile: &&Far| over.contains(*tile) && rules.splits(**tile);
                assert_eq!(now.iter().find(coarser), None, "{step}");
                let above = ancestors(&now);
                for tile in &before {
                    let up = |up: u8| (tile.0 + up, tile.1 >> up, tile.2 >> up);
                    let covered = (0..=FAR_TOP - tile.0).any(|by| now.contains(&up(by)));
                    let away = far_box(*tile).0[0] < view.eye[0] - 3000.0;
                    assert!(covered || above.contains(tile) || away, "{step} {tile:?}");
                }
                before = now;
                if step > 0 || wanted.is_empty() {
                    break;
                }
                load(&mut tiles, &wanted);
            }
        }
    }

    #[test]
    fn exact_land_stays_until_the_chunks_in_its_place_are_ready() {
        let tile = (NEAR_LEVEL, 0, 0);
        let exact: FxHashSet<Far> = children(tile).into_iter().flat_map(children).collect();
        let mut tiles = FxHashMap::default();
        load(&mut tiles, &[tile]);
        load(&mut tiles, &exact.iter().copied().collect::<Vec<_>>());
        let mut drawn = |before: &FxHashSet<Far>, meshes: &FxHashMap<At, ChunkMesh>| {
            let view = view(ChunkPos::new(0, 0), 16, Some(4000));
            let mut plan = FarPlan::new(&mut tiles, before, meshes, view, 1);
            assert!(plan.cover(tile));
            plan.draw.into_iter().collect::<FxHashSet<Far>>()
        };
        let mut meshes = FxHashMap::default();
        assert_eq!(
            drawn(&FxHashSet::default(), &meshes),
            [tile].into_iter().collect()
        );
        for at in (0..64).map(|at| (at % 8, at / 8)) {
            assert_eq!(drawn(&exact, &meshes), exact);
            let mesh = ChunkMesh {
                mesh: Arc::default(),
                look: Look {
                    max_y: None,
                    smooth_lighting: true,
                    turn: 0,
                },
                roofs: Vec::new(),
            };
            meshes.insert(at, mesh);
        }
        assert_eq!(drawn(&exact, &meshes), [tile].into_iter().collect());
    }

    #[test]
    fn a_real_world_loads_moves_and_can_be_queried() {
        let jar = mcseedr_core::default_cache_dir().join("26.3/server-26.3.jar");
        if !jar.is_file() {
            return;
        }
        let cache_dir =
            std::env::temp_dir().join(format!("mcseedr-stream-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        let mut streamer = Streamer::new(6, || {});
        streamer.begin(WorldSpec {
            seed: Seed::parse(Edition::Java, "12345").unwrap(),
            dimension: Dimension::Overworld,
            version_id: "26.3".to_string(),
            cache_dir: cache_dir.clone(),
            jar_path: jar,
            textures: None,
            save: None,
        });
        let settle = |streamer: &mut Streamer, view: StreamView| {
            let started = Instant::now();
            while !streamer.update(view).settled() {
                assert!(streamer.status.error.is_none(), "{:?}", streamer.status);
                assert!(
                    started.elapsed() < Duration::from_secs(100),
                    "{:?}",
                    streamer.status
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let first = view(ChunkPos::new(0, 0), 1, Some(600));
        settle(&mut streamer, first);
        assert_eq!(streamer.status.near_total, 9);
        assert!(streamer.status.far_total > 0);
        assert!(streamer.render_chunks().len() >= 9 + streamer.far_drawn.len());
        let hit = streamer
            .raycast([8.5, 300.0, 8.5], [0.0, -1.0, 0.0], 400.0, None)
            .unwrap();
        assert_eq!((hit.x, hit.z), (8, 8));
        assert!((40..200).contains(&hit.y) && !hit.block.is_empty() && !hit.biome.is_empty());
        let below = streamer
            .raycast([8.5, 300.0, 8.5], [0.0, -1.0, 0.0], 400.0, Some(20))
            .unwrap();
        assert!(below.y <= 20);
        let far = streamer
            .raycast_far([8.5, 200.0, 8.5], [0.8, -0.6, 0.0], 600.0)
            .unwrap();
        assert!(far[0] > 60.0 && (40.0..200.0).contains(&far[1]));

        let cut = StreamView {
            max_y: Some(40),
            far_range: None,
            ..first
        };
        settle(&mut streamer, cut);
        assert!(
            streamer
                .meshes
                .values()
                .all(|entry| entry.look.max_y == Some(40))
        );
        assert_eq!(streamer.status.far_total, 0);

        settle(&mut streamer, view(ChunkPos::new(40, 0), 1, None));
        assert!(streamer.cell(640, 64, 0).is_some());
        assert!(streamer.cell(0, 64, 0).is_none());
        streamer.stop();
        assert!(streamer.render_chunks().is_empty());
        drop(streamer);
        let _ = std::fs::remove_dir_all(&cache_dir);
    }
}
