use crate::{
    CubiomesGenerator, GenFlags, is_structure_supported, mc_id_for_version, structure_config,
    structure_pos,
};
use crossbeam_channel::{Receiver, SendTimeoutError, Sender, bounded};
use mcseedr_core::{Aspect, CANDIDATE, Dimension, Seed, StructureKind, VersionEntry};
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct SeedSearchRequest {
    pub version: &'static VersionEntry,
    pub kind: StructureKind,
    pub first_seed: i64,
    pub count: u64,
    pub center: [f64; 2],
    pub radius: f64,
    pub min_distance: f64,
    pub limit_per_seed: usize,
    pub ordered: bool,
    pub threads: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeedSearchRow {
    pub seed: i64,
    pub kind: StructureKind,
    pub dimension: Dimension,
    pub x: i64,
    pub z: i64,
    pub distance: f64,
    pub status: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SeedSearchEvent {
    Progress { completed: u64, total: u64 },
    Match(SeedSearchRow),
    Failed(String),
    Finished(SeedSearchSummary),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SeedSearchSummary {
    pub searched: u64,
    pub cancelled: bool,
    pub matches: usize,
    pub elapsed_ms: f64,
}

pub struct SeedSearchHandle {
    receiver: Receiver<SeedSearchEvent>,
    cancel: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl SeedSearchHandle {
    pub fn receiver(&self) -> &Receiver<SeedSearchEvent> {
        &self.receiver
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn finish(self) {
        self.cancel.store(true, Ordering::Relaxed);
        let SeedSearchHandle { receiver, join, .. } = self;
        drop(receiver);
        if let Some(join) = join {
            let _ = join.join();
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Filters {
    center_x: f64,
    center_z: f64,
    radius: f64,
    min_distance: f64,
    limit: usize,
}

#[derive(Debug, Clone, Copy)]
enum Grid {
    Region {
        min_rx: i64,
        max_rx: i64,
        min_rz: i64,
        max_rz: i64,
    },
}

#[derive(Debug, Clone, Copy)]
struct SearchPlan {
    grid: Grid,
    dimension: Dimension,
    filters: Filters,
}

enum WorkItem {
    Seed {
        index: u64,
        rows: Vec<SeedSearchRow>,
    },
    Error(String),
}

#[derive(Clone, Copy)]
struct WorkerContext {
    plan: SearchPlan,
    version: &'static VersionEntry,
    kind: StructureKind,
    first_seed: i64,
    total: u64,
}

fn build_plan(request: &SeedSearchRequest) -> Result<SearchPlan, String> {
    if request.threads == 0 {
        return Err("search threads must be at least 1".to_owned());
    }
    if request.count == 0 {
        return Err("seed count must be at least 1".to_owned());
    }
    if request.limit_per_seed == 0 {
        return Err("limit per seed must be at least 1".to_owned());
    }
    let [center_x, center_z] = request.center;
    if !center_x.is_finite()
        || !center_z.is_finite()
        || !request.radius.is_finite()
        || !request.min_distance.is_finite()
    {
        return Err("center and radius must be finite numbers".to_owned());
    }
    if center_x.abs() > 30_000_000.0
        || center_z.abs() > 30_000_000.0
        || request.radius > 30_000_000.0
    {
        return Err(
            "center and radius must stay within the Minecraft world border (+/- 30,000,000 blocks)"
                .to_owned(),
        );
    }
    if request.radius < 0.0 || request.min_distance < 0.0 {
        return Err("radius and minimum distance must not be negative".to_owned());
    }
    let last_offset = i64::try_from(request.count - 1)
        .map_err(|_| "seed range overflows the signed 64-bit range".to_owned())?;
    if request.first_seed.checked_add(last_offset).is_none() {
        return Err("seed range overflows the signed 64-bit range".to_owned());
    }
    if !request
        .version
        .capability(Aspect::Structures)
        .is_supported()
    {
        return Err(format!(
            "Structures are {} for Java {} in this build.",
            request.version.capability(Aspect::Structures).label(),
            request.version.id
        ));
    }
    if request.kind.is_non_structure() || request.kind.is_world_spawn() {
        return Err(format!(
            "{} is not a searchable structure",
            request.kind.label()
        ));
    }
    if !is_structure_supported(request.version, request.kind)
        || mc_id_for_version(request.version).is_none()
    {
        return Err(format!(
            "{} is not available for Java {} in the Cubiomes finder.",
            request.kind.label(),
            request.version.id
        ));
    }
    let filters = Filters {
        center_x,
        center_z,
        radius: request.radius,
        min_distance: request.min_distance,
        limit: request.limit_per_seed,
    };
    if request.kind == StructureKind::Stronghold {
        return Err(
            "Stronghold is not supported in seed range search; use structures for a single seed"
                .to_owned(),
        );
    }
    let Some(config) =
        structure_config(request.version, request.kind).map_err(|err| err.to_string())?
    else {
        return Err(format!(
            "{} has no placement grid in the Cubiomes finder.",
            request.kind.label()
        ));
    };
    let region_size = i64::from(config.region_size.max(1));
    let center_chunk_x = (center_x / 16.0).floor() as i64;
    let center_chunk_z = (center_z / 16.0).floor() as i64;
    let radius_chunks = (request.radius / 16.0).ceil().max(0.0) as i64;
    let range_error = || {
        format!(
            "Search area for {} is outside the supported range. Reduce the radius.",
            request.kind.label()
        )
    };
    let min_rx = center_chunk_x
        .checked_sub(radius_chunks)
        .ok_or_else(range_error)?
        .div_euclid(region_size);
    let max_rx = center_chunk_x
        .checked_add(radius_chunks)
        .ok_or_else(range_error)?
        .div_euclid(region_size);
    let min_rz = center_chunk_z
        .checked_sub(radius_chunks)
        .ok_or_else(range_error)?
        .div_euclid(region_size);
    let max_rz = center_chunk_z
        .checked_add(radius_chunks)
        .ok_or_else(range_error)?
        .div_euclid(region_size);
    let count_x = max_rx - min_rx + 1;
    let count_z = max_rz - min_rz + 1;
    let region_count = count_x
        .checked_mul(count_z)
        .ok_or_else(|| "search area is too large".to_owned())?;
    if region_count > 2_500_000 {
        return Err(format!(
            "Search area covers {region_count} regions. Reduce the radius."
        ));
    }
    Ok(SearchPlan {
        grid: Grid::Region {
            min_rx,
            max_rx,
            min_rz,
            max_rz,
        },
        dimension: config.dimension,
        filters,
    })
}

fn distance_to(filters: &Filters, x: i64, z: i64) -> f64 {
    ((x as f64 - filters.center_x).powi(2) + (z as f64 - filters.center_z).powi(2)).sqrt()
}

fn sort_rows(rows: &mut [SeedSearchRow]) {
    rows.sort_unstable_by(|left, right| {
        left.distance
            .total_cmp(&right.distance)
            .then(left.x.cmp(&right.x))
            .then(left.z.cmp(&right.z))
    });
}

struct SeedWorker {
    version: &'static VersionEntry,
    kind: StructureKind,
    plan: SearchPlan,
    generator: CubiomesGenerator,
}

impl SeedWorker {
    fn new(
        version: &'static VersionEntry,
        kind: StructureKind,
        plan: SearchPlan,
        first_seed: i64,
    ) -> Result<Self, String> {
        let generator = CubiomesGenerator::new(
            version,
            plan.dimension,
            Seed::from_signed(first_seed),
            GenFlags::NONE,
        )
        .map_err(|err| err.to_string())?;
        Ok(Self {
            version,
            kind,
            plan,
            generator,
        })
    }

    fn search(&mut self, seed: i64) -> Result<Vec<SeedSearchRow>, String> {
        let parsed = Seed::from_signed(seed);
        self.generator
            .apply_seed(parsed)
            .map_err(|err| err.to_string())?;
        let filters = self.plan.filters;
        let dimension = self.plan.dimension;
        let mut rows = Vec::new();
        let Grid::Region {
            min_rx,
            max_rx,
            min_rz,
            max_rz,
        } = self.plan.grid;
        for rz in min_rz..=max_rz {
            let rz32 = i32::try_from(rz)
                .map_err(|_| "region z is outside the supported range".to_owned())?;
            for rx in min_rx..=max_rx {
                let rx32 = i32::try_from(rx)
                    .map_err(|_| "region x is outside the supported range".to_owned())?;
                let Some(position) = structure_pos(self.version, self.kind, parsed, rx32, rz32)
                    .map_err(|err| err.to_string())?
                else {
                    continue;
                };
                let distance = distance_to(&filters, position.x, position.z);
                if (filters.radius > 0.0 && distance > filters.radius)
                    || distance < filters.min_distance
                {
                    continue;
                }
                let x = i32::try_from(position.x)
                    .map_err(|_| "structure x is outside the supported range".to_owned())?;
                let z = i32::try_from(position.z)
                    .map_err(|_| "structure z is outside the supported range".to_owned())?;
                let viable = if self.kind == StructureKind::Mineshaft {
                    true
                } else {
                    self.generator
                        .structure_viable(self.kind, x, z)
                        .map_err(|err| err.to_string())?
                };
                if viable {
                    rows.push(SeedSearchRow {
                        seed,
                        kind: self.kind,
                        dimension,
                        x: position.x,
                        z: position.z,
                        distance,
                        status: CANDIDATE,
                    });
                }
            }
        }
        sort_rows(&mut rows);
        rows.truncate(filters.limit);
        Ok(rows)
    }
}

fn worker_loop(
    ctx: &WorkerContext,
    next: &AtomicU64,
    work_tx: &Sender<WorkItem>,
    cancel: &AtomicBool,
) {
    let mut worker: Option<SeedWorker> = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let index = next.fetch_add(1, Ordering::Relaxed);
        if index >= ctx.total {
            break;
        }
        if worker.is_none() {
            match SeedWorker::new(ctx.version, ctx.kind, ctx.plan, ctx.first_seed) {
                Ok(created) => worker = Some(created),
                Err(message) => {
                    let _ = work_tx.send(WorkItem::Error(message));
                    cancel.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }
        let seed = ctx.first_seed.wrapping_add(index as i64);
        let result = match worker.as_mut() {
            Some(worker) => worker.search(seed),
            None => break,
        };
        match result {
            Ok(rows) => {
                if work_tx.send(WorkItem::Seed { index, rows }).is_err() {
                    break;
                }
            }
            Err(message) => {
                let _ = work_tx.send(WorkItem::Error(message));
                cancel.store(true, Ordering::Relaxed);
                break;
            }
        }
    }
}

fn send_event(tx: &Sender<SeedSearchEvent>, cancel: &AtomicBool, event: SeedSearchEvent) -> bool {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        match tx.send_timeout(event.clone(), Duration::from_millis(20)) {
            Ok(()) => return true,
            Err(SendTimeoutError::Timeout(_)) => {}
            Err(SendTimeoutError::Disconnected(_)) => return false,
        }
    }
}

fn send_final(tx: &Sender<SeedSearchEvent>, event: SeedSearchEvent) {
    loop {
        match tx.send_timeout(event.clone(), Duration::from_millis(50)) {
            Ok(()) => return,
            Err(SendTimeoutError::Timeout(_)) => {}
            Err(SendTimeoutError::Disconnected(_)) => return,
        }
    }
}

fn dispatch(
    work_rx: Receiver<WorkItem>,
    output_tx: Sender<SeedSearchEvent>,
    cancel: Arc<AtomicBool>,
    ordered: bool,
    total: u64,
    started: Instant,
) {
    let mut next_index = 0u64;
    let mut buffered: BTreeMap<u64, Vec<SeedSearchRow>> = BTreeMap::new();
    let mut completed = 0u64;
    let mut matches = 0usize;
    let mut failed = false;
    let mut last_progress = Instant::now();
    loop {
        match work_rx.recv() {
            Ok(WorkItem::Seed { index, rows }) => {
                completed += 1;
                if ordered {
                    buffered.insert(index, rows);
                    while let Some(ready) = buffered.remove(&next_index) {
                        if !cancel.load(Ordering::Relaxed) {
                            for row in ready {
                                matches += 1;
                                if !send_event(&output_tx, &cancel, SeedSearchEvent::Match(row)) {
                                    cancel.store(true, Ordering::Relaxed);
                                    break;
                                }
                            }
                        }
                        next_index += 1;
                    }
                } else if !cancel.load(Ordering::Relaxed) {
                    for row in rows {
                        matches += 1;
                        if !send_event(&output_tx, &cancel, SeedSearchEvent::Match(row)) {
                            cancel.store(true, Ordering::Relaxed);
                            break;
                        }
                    }
                }
                if last_progress.elapsed() >= Duration::from_millis(50) || completed == total {
                    let sent = send_event(
                        &output_tx,
                        &cancel,
                        SeedSearchEvent::Progress { completed, total },
                    );
                    if !sent {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    last_progress = Instant::now();
                }
            }
            Ok(WorkItem::Error(message)) => {
                if !failed {
                    failed = true;
                    if !send_event(&output_tx, &cancel, SeedSearchEvent::Failed(message)) {
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
                cancel.store(true, Ordering::Relaxed);
            }
            Err(_) => break,
        }
    }
    send_final(&output_tx, SeedSearchEvent::Progress { completed, total });
    send_final(
        &output_tx,
        SeedSearchEvent::Finished(SeedSearchSummary {
            searched: completed,
            cancelled: cancel.load(Ordering::Relaxed),
            matches,
            elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        }),
    );
}

pub fn start_seed_search(request: SeedSearchRequest) -> Result<SeedSearchHandle, String> {
    let plan = build_plan(&request)?;
    let threads = request.threads.min(256);
    let total = request.count;
    let first_seed = request.first_seed;
    let kind = request.kind;
    let version = request.version;
    let ordered = request.ordered;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .map_err(|err| format!("could not start search threads: {err}"))?;
    let (output_tx, output_rx) = bounded(256);
    let (work_tx, work_rx) = bounded(threads.saturating_mul(2).saturating_add(16));
    let cancel = Arc::new(AtomicBool::new(false));
    let started = Instant::now();
    let dispatch_cancel = cancel.clone();
    let dispatcher = thread::Builder::new()
        .name("mcseedr-search-order".to_owned())
        .spawn(move || {
            dispatch(work_rx, output_tx, dispatch_cancel, ordered, total, started);
        })
        .map_err(|err| format!("could not start search dispatcher: {err}"))?;
    let worker_cancel = cancel.clone();
    let worker_ctx = WorkerContext {
        plan,
        version,
        kind,
        first_seed,
        total,
    };
    let controller = thread::Builder::new()
        .name("mcseedr-search-pool".to_owned())
        .spawn(move || {
            let next = AtomicU64::new(0);
            pool.install(|| {
                (0..threads).into_par_iter().for_each(|_| {
                    worker_loop(&worker_ctx, &next, &work_tx, &worker_cancel);
                });
            });
            drop(work_tx);
            let _ = dispatcher.join();
        })
        .map_err(|err| format!("could not start search controller: {err}"))?;
    Ok(SeedSearchHandle {
        receiver: output_rx,
        cancel,
        join: Some(controller),
    })
}

pub fn run_seed_search(
    request: SeedSearchRequest,
) -> Result<(Vec<SeedSearchRow>, SeedSearchSummary), String> {
    let handle = start_seed_search(request)?;
    let mut rows = Vec::new();
    let mut summary = None;
    let mut error = None;
    loop {
        match handle.receiver().recv() {
            Ok(SeedSearchEvent::Match(row)) => rows.push(row),
            Ok(SeedSearchEvent::Progress { .. }) => {}
            Ok(SeedSearchEvent::Failed(message)) => error = Some(message),
            Ok(SeedSearchEvent::Finished(done)) => {
                summary = Some(done);
                break;
            }
            Err(_) => break,
        }
    }
    handle.finish();
    if let Some(message) = error {
        return Err(message);
    }
    let summary = summary.ok_or_else(|| "search worker stopped before finishing".to_owned())?;
    Ok((rows, summary))
}

#[cfg(test)]
mod tests {
    use super::{
        SeedSearchEvent, SeedSearchRequest, SeedSearchRow, run_seed_search, start_seed_search,
    };
    use crate::{CubiomesGenerator, GenFlags};
    use mcseedr_core::{Dimension, Edition, Seed, StructureKind, find};

    fn request(
        version: &'static mcseedr_core::VersionEntry,
        kind: StructureKind,
        count: u64,
        threads: usize,
        ordered: bool,
    ) -> SeedSearchRequest {
        SeedSearchRequest {
            version,
            kind,
            first_seed: 1_442_317_192,
            count,
            center: [0.0, 0.0],
            radius: 1024.0,
            min_distance: 0.0,
            limit_per_seed: 1,
            ordered,
            threads,
        }
    }

    fn sorted(rows: &mut [SeedSearchRow]) {
        rows.sort_by(|left, right| {
            left.seed
                .cmp(&right.seed)
                .then(left.x.cmp(&right.x))
                .then(left.z.cmp(&right.z))
                .then(left.distance.total_cmp(&right.distance))
        });
    }

    #[test]
    fn ordered_parallel_results_match_single_thread() {
        let version = find(Edition::Java, "1.19.2").unwrap();
        let base = request(version, StructureKind::Village, 32, 1, true);
        let (single, single_summary) = run_seed_search(base).unwrap();
        assert!(!single.is_empty());
        assert_eq!(single_summary.searched, 32);
        assert!(!single_summary.cancelled);
        let (parallel, parallel_summary) =
            run_seed_search(SeedSearchRequest { threads: 8, ..base }).unwrap();
        assert_eq!(parallel, single);
        assert_eq!(parallel_summary.searched, 32);
        assert_eq!(parallel_summary.matches, single.len());
    }

    #[test]
    fn unordered_parallel_results_hold_the_same_rows() {
        let version = find(Edition::Java, "1.19.2").unwrap();
        let base = request(version, StructureKind::Village, 32, 1, false);
        let (mut single, _) = run_seed_search(base).unwrap();
        let (mut parallel, _) = run_seed_search(SeedSearchRequest { threads: 8, ..base }).unwrap();
        sorted(&mut single);
        sorted(&mut parallel);
        assert!(!single.is_empty());
        assert_eq!(parallel, single);
    }

    #[test]
    fn repeated_parallel_runs_are_stable() {
        let version = find(Edition::Java, "1.19.2").unwrap();
        let base = request(version, StructureKind::Village, 32, 1, true);
        let (expected, _) = run_seed_search(base).unwrap();
        for _ in 0..8 {
            let (rows, summary) =
                run_seed_search(SeedSearchRequest { threads: 8, ..base }).unwrap();
            assert_eq!(rows, expected);
            assert_eq!(summary.searched, 32);
            assert!(!summary.cancelled);
        }
    }

    #[test]
    fn stronghold_is_rejected() {
        let version = find(Edition::Java, "1.19.2").unwrap();
        let base = request(version, StructureKind::Stronghold, 4, 1, true);
        assert!(run_seed_search(base).is_err());
    }

    #[test]
    fn cancelled_search_stops_and_reports() {
        let version = find(Edition::Java, "1.19.2").unwrap();
        let base = request(version, StructureKind::Village, 1_000_000, 4, true);
        let handle = start_seed_search(base).unwrap();
        handle.cancel();
        let mut summary = None;
        loop {
            match handle.receiver().recv() {
                Ok(SeedSearchEvent::Finished(done)) => {
                    summary = Some(done);
                    break;
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        handle.finish();
        let summary = summary.unwrap();
        assert!(summary.cancelled);
        assert!(summary.searched < 1_000_000);
    }

    #[test]
    fn invalid_ranges_are_rejected() {
        let version = find(Edition::Java, "1.19.2").unwrap();
        let base = request(version, StructureKind::Village, 4, 2, true);
        assert!(run_seed_search(SeedSearchRequest { count: 0, ..base }).is_err());
        assert!(run_seed_search(SeedSearchRequest { threads: 0, ..base }).is_err());
        assert!(
            run_seed_search(SeedSearchRequest {
                first_seed: i64::MAX,
                count: 2,
                ..base
            })
            .is_err()
        );
        assert!(
            run_seed_search(SeedSearchRequest {
                kind: StructureKind::WorldSpawn,
                ..base
            })
            .is_err()
        );
        assert!(
            run_seed_search(SeedSearchRequest {
                radius: f64::NAN,
                ..base
            })
            .is_err()
        );
    }

    #[test]
    fn reused_generator_matches_fresh_generator_across_seeds() {
        let version = find(Edition::Java, "1.19.2").unwrap();
        let mut reused = CubiomesGenerator::new(
            version,
            Dimension::Overworld,
            Seed::from_signed(1),
            GenFlags::NONE,
        )
        .unwrap();
        for seed in [1i64, -5, 1_442_317_192, 987_654_321] {
            reused.apply_seed(Seed::from_signed(seed)).unwrap();
            let mut fresh = CubiomesGenerator::new(
                version,
                Dimension::Overworld,
                Seed::from_signed(seed),
                GenFlags::NONE,
            )
            .unwrap();
            assert_eq!(
                reused.biome_at(4, 0, 63, 0).unwrap(),
                fresh.biome_at(4, 0, 63, 0).unwrap()
            );
            for (x, z) in [(0, 0), (500, -700), (-2048, 4096)] {
                assert_eq!(
                    reused
                        .structure_viable(StructureKind::Village, x, z)
                        .unwrap(),
                    fresh
                        .structure_viable(StructureKind::Village, x, z)
                        .unwrap()
                );
            }
        }
    }
}
