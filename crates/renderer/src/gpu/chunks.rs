use super::arena::{Arena, Spot};
use super::frame::{Frame, FrameGlobals, Viewer};
use super::swap::{self, Area, Show};
use crate::pack::{BlockVertex, FACINGS, MOST_SECTIONS, PackedMesh};
use rustc_hash::{FxHashMap, FxHashSet};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wgpu::util::DeviceExt;

const UPLOAD_TIME: Duration = Duration::from_millis(4);
const UPLOADS_PER_FRAME: usize = 64;
const SORT_TIME: Duration = Duration::from_millis(1);
const RISE: f32 = 2.5;
const FADE: f64 = 0.7;
const LONGEST_FRAME: f64 = 0.1;
const PAUSE: f64 = 0.5;
const SHARES: f32 = 4095.0;

#[derive(Clone)]
pub struct RenderChunk {
    pub id: u64,
    pub mesh: Arc<PackedMesh>,
    pub area: Option<Area>,
}

struct GpuChunk {
    mesh: Arc<PackedMesh>,
    blocks: Option<Spot>,
    order: Option<wgpu::Buffer>,
    ordered: Vec<Range<u32>>,
    sorted_from: [f64; 3],
    hidden: u64,
    veiled: Vec<(usize, f32)>,
    bounds: ([f64; 3], [f64; 3]),
    show: Show,
    rises: bool,
}

pub(super) struct Placed {
    pub(super) id: u64,
    pub(super) slot: u32,
    pub(super) distance: f64,
    pub(super) visible: bool,
    pub(super) solid: bool,
    settled: bool,
    part: Option<usize>,
    hidden: u64,
    bounds: ([f64; 3], [f64; 3]),
}

#[derive(Default)]
pub(super) struct Activity {
    pub(super) uploaded: usize,
    pub(super) uploaded_bytes: u64,
    pub(super) queued: usize,
    pub(super) upload_ms: f32,
    pub(super) moving: usize,
    pub(super) sorted: usize,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Layer {
    Solid,
    Cutout,
    Water,
}

#[derive(Default)]
pub(super) struct Batch {
    runs: Vec<(usize, Range<u32>)>,
    pub(super) triangles: u64,
}

#[derive(Default)]
struct Commands {
    pages: Vec<(usize, Vec<[u32; 5]>)>,
    quads: u64,
}

impl Commands {
    fn add(&mut self, spot: Option<&Spot>, slot: u32, [start, count]: [u32; 2]) {
        let Some(spot) = spot.filter(|_| count > 0) else {
            return;
        };
        self.quads += u64::from(count);
        let at = self.pages.iter().position(|(page, _)| *page == spot.page);
        let at = at.unwrap_or_else(|| {
            self.pages.push((spot.page, Vec::new()));
            self.pages.len() - 1
        });
        let commands = &mut self.pages[at].1;
        match commands.last_mut() {
            Some([indices, _, first, _, last])
                if *last == slot && *first + *indices == start * 6 =>
            {
                *indices += count * 6;
            }
            _ => commands.push([count * 6, 1, start * 6, spot.quads.start * 4, slot]),
        }
    }
}

pub(super) struct Chunks {
    live: FxHashMap<u64, GpuChunk>,
    blocks: Arena,
    commands: Vec<[u32; 5]>,
    command_buffer: Option<wgpu::Buffer>,
    clock: f64,
    indices: wgpu::Buffer,
    index_quads: u32,
    instances: wgpu::Buffer,
    instance_room: usize,
    places: Vec<[f32; 4]>,
    pub(super) placed: Vec<Placed>,
    pub(super) generation: u64,
    pub(super) uploaded_total: usize,
    covered_at: Option<u64>,
}

fn quad_indices(device: &wgpu::Device, quads: u32) -> wgpu::Buffer {
    let data: Vec<u32> = (0..quads)
        .flat_map(|quad| [0, 1, 2, 0, 2, 3].map(|corner| quad * 4 + corner))
        .collect();
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("quad indices"),
        contents: bytemuck::cast_slice(&data),
        usage: wgpu::BufferUsages::INDEX,
    })
}

fn instance_buffer(device: &wgpu::Device, room: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("chunk places"),
        size: (room * 16) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn world_box(mesh: &PackedMesh, low: [f32; 3], high: [f32; 3]) -> ([f64; 3], [f64; 3]) {
    let at = |corner: [f32; 3], margin: f64| {
        std::array::from_fn(|i| mesh.origin[i] + f64::from(corner[i]) + margin)
    };
    (at(low, -0.5), at(high, 0.5))
}

fn is_hidden(hidden: u64, section: usize) -> bool {
    hidden.checked_shr(section as u32).unwrap_or(0) & 1 != 0
}

fn runs(mut mask: u64) -> impl Iterator<Item = Range<usize>> {
    std::iter::from_fn(move || {
        let start = mask.trailing_zeros();
        let length = mask.checked_shr(start)?.trailing_ones();
        mask &= !(u64::MAX >> (64 - length) << start);
        Some(start as usize..(start + length) as usize)
    })
}

fn distance_to_box(point: [f64; 3], (min, max): ([f64; 3], [f64; 3])) -> f64 {
    (0..3)
        .map(|i| (min[i] - point[i]).max(point[i] - max[i]).max(0.0).powi(2))
        .sum::<f64>()
        .sqrt()
}

fn back_to_front(mesh: &PackedMesh, ranges: &[Range<u32>], eye: [f64; 3]) -> Vec<u32> {
    let corners = mesh.blocks.as_chunks::<4>().0;
    let eye: [f32; 3] = std::array::from_fn(|i| (eye[i] - mesh.origin[i]) as f32);
    let mut order: Vec<(f32, u32)> = ranges
        .iter()
        .flat_map(Range::clone)
        .map(|quad| {
            let [a, _, c, _] = &corners[quad as usize];
            let away: f32 = (0..3)
                .map(|i| ((a.position[i] + c.position[i]) * 0.5 - eye[i]).powi(2))
                .sum();
            (away, quad)
        })
        .collect();
    order.sort_by(|left, right| right.0.total_cmp(&left.0).then(left.1.cmp(&right.1)));
    order
        .into_iter()
        .flat_map(|(_, quad)| [0, 1, 2, 0, 2, 3].map(|corner| quad * 4 + corner))
        .collect()
}

fn packed([from, to]: [f32; 2]) -> f32 {
    (from * SHARES).round() * (SHARES + 1.0) + (to * SHARES).round()
}

impl Chunks {
    pub(super) fn new(device: &wgpu::Device, usage: wgpu::BufferUsages) -> Self {
        let (quads, room) = (32 * 1024, 1024);
        Self {
            live: FxHashMap::default(),
            blocks: Arena::new("chunk blocks", size_of::<BlockVertex>(), usage),
            commands: Vec::new(),
            command_buffer: None,
            clock: 0.0,
            indices: quad_indices(device, quads),
            index_quads: quads,
            instances: instance_buffer(device, room),
            instance_room: room,
            places: Vec::new(),
            placed: Vec::new(),
            generation: 0,
            uploaded_total: 0,
            covered_at: None,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.live.len()
    }

    pub(super) fn sync(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chunks: &[RenderChunk],
        view: &FrameGlobals,
    ) -> Activity {
        let started = Instant::now();
        let mut activity = Activity::default();
        let passed = view.time - self.clock;
        self.clock = view.time;
        for live in self.live.values_mut() {
            live.show.wanted = false;
        }
        let mut waiting = Vec::new();
        for chunk in chunks {
            let known = self.live.get_mut(&chunk.id).is_some_and(|live| {
                live.show.wanted = true;
                Arc::ptr_eq(&live.mesh, &chunk.mesh)
            });
            if !known {
                waiting.push(chunk);
            }
        }
        if passed > PAUSE && waiting.len() == chunks.len() {
            for (_, old) in self.live.drain() {
                self.blocks.release(old.blocks);
            }
        }
        let beneath: FxHashSet<u64> = if waiting.is_empty() {
            FxHashSet::default()
        } else {
            let shown = self.live.values();
            let shown = shown.filter(|live| live.show.share()[1] > 0.0);
            shown
                .flat_map(|live| live.mesh.sections.iter().map(|part| part.hidden_by))
                .collect()
        };
        let eye = view.camera.eye;
        waiting.sort_by_cached_key(|chunk| {
            let mesh = &chunk.mesh;
            distance_to_box(eye, world_box(mesh, mesh.bounds_min, mesh.bounds_max)) as u64
        });
        let mut absent = Vec::new();
        for (index, chunk) in waiting.iter().enumerate() {
            if index >= UPLOADS_PER_FRAME || index > 0 && started.elapsed() > UPLOAD_TIME {
                activity.queued = waiting.len() - index;
                let rest = waiting[index..].iter();
                let rest = rest.filter(|chunk| !self.live.contains_key(&chunk.id));
                absent = rest.filter_map(|chunk| chunk.area).collect();
                break;
            }
            let quads = (chunk.mesh.blocks.len() / 4) as u32;
            if quads > self.index_quads {
                self.index_quads = quads.next_power_of_two();
                self.indices = quad_indices(device, self.index_quads);
            }
            let (show, rises) = match self.live.remove(&chunk.id) {
                Some(old) => {
                    self.blocks.release(old.blocks);
                    (old.show, old.rises)
                }
                None => {
                    let rises = chunk.area.is_none() && !beneath.contains(&chunk.id);
                    (Show::new(chunk.area), rises)
                }
            };
            let mesh = chunk.mesh.clone();
            let fresh = GpuChunk {
                blocks: self
                    .blocks
                    .store(device, queue, bytemuck::cast_slice(&mesh.blocks)),
                order: None,
                ordered: Vec::new(),
                sorted_from: [f64::INFINITY; 3],
                hidden: 0,
                veiled: Vec::new(),
                bounds: world_box(&mesh, mesh.bounds_min, mesh.bounds_max),
                show,
                rises,
                mesh,
            };
            activity.uploaded += 1;
            activity.uploaded_bytes += chunk.mesh.byte_size() as u64;
            self.live.insert(chunk.id, fresh);
        }
        let passed = if view.chunk_animation {
            (passed.clamp(0.0, LONGEST_FRAME) / FADE) as f32
        } else {
            1.0
        };
        let shows = self.live.values_mut().map(|live| &mut live.show);
        let turned = swap::step(&mut shows.collect::<Vec<_>>(), &absent, passed);
        let gone = self.live.iter().filter(|(_, live)| live.show.gone());
        let gone: Vec<u64> = gone.map(|(id, _)| *id).collect();
        for old in gone.iter().filter_map(|id| self.live.remove(id)) {
            self.blocks.release(old.blocks);
        }
        if activity.uploaded > 0 || turned || !gone.is_empty() {
            self.generation += 1;
        }
        self.uploaded_total += activity.uploaded;
        activity.upload_ms = started.elapsed().as_secs_f32() * 1000.0;
        activity
    }

    pub(super) fn place(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: &FrameGlobals,
        frame: &Frame,
        activity: &mut Activity,
    ) {
        self.places.clear();
        self.placed.clear();
        self.commands.clear();
        if self.covered_at != Some(self.generation) {
            self.cover();
        }
        let eye = view.camera.eye;
        for (id, chunk) in &self.live {
            activity.moving += usize::from(!chunk.show.settled());
            let (mesh, [from, to]) = (&chunk.mesh, chunk.show.share());
            let sections =
                (0..mesh.sections.len().min(MOST_SECTIONS)).fold(0, |all, at| all | 1 << at);
            let rise = if chunk.rises {
                (1.0 - to).powi(3) * RISE
            } else {
                0.0
            };
            let offset = |axis: usize| (mesh.origin[axis] - frame.anchor[axis]) as f32;
            let mut put = |[from, to]: [f32; 2], part, hidden: u64, bounds| {
                if to <= from {
                    return;
                }
                let distance = distance_to_box(eye, bounds);
                let sight = distance <= view.far && frame.sees(bounds.0, bounds.1);
                self.placed.push(Placed {
                    id: *id,
                    slot: self.places.len() as u32,
                    distance,
                    visible: sight && (hidden == 0 || hidden != sections),
                    solid: swap::is_solid([from, to]),
                    settled: [from, to] == [0.0, 1.0],
                    part,
                    hidden,
                    bounds,
                });
                let place = [offset(0), offset(1) - rise, offset(2)];
                self.places
                    .push([place[0], place[1], place[2], packed([from, to])]);
            };
            let veiled = chunk
                .veiled
                .iter()
                .fold(0, |mask, (part, _)| mask | 1 << part);
            put([from, to], None, chunk.hidden | veiled, chunk.bounds);
            for (part, above) in &chunk.veiled {
                let share = [from, to].map(|at| above + (1.0 - above) * at);
                let section = &mesh.sections[*part];
                let bounds = world_box(mesh, section.low, section.high);
                put(share, Some(*part), sections & !(1 << part), bounds);
            }
        }
        if activity.moving > 0 {
            self.covered_at = None;
        }
        self.placed
            .sort_by(|left, right| left.distance.total_cmp(&right.distance));
        if self.places.len() > self.instance_room {
            self.instance_room = self.places.len().next_power_of_two();
            self.instances = instance_buffer(device, self.instance_room);
        }
        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&self.places));
    }

    pub(super) fn herds(&self) -> impl Iterator<Item = (&PackedMesh, [f32; 4])> {
        self.placed.iter().filter_map(|placed| {
            let chunk = &self.live[&placed.id];
            let [x, y, z, _] = self.places[placed.slot as usize];
            let [from, to] = chunk.show.share();
            (!chunk.mesh.mobs.is_empty()).then_some((&*chunk.mesh, [x, y, z, to - from]))
        })
    }

    fn cover(&mut self) {
        let above = |id: u64| {
            let near = self.live.get(&id).filter(|_| id != 0);
            near.map_or(0.0, |near| near.show.share()[1])
        };
        let mut covered = Vec::new();
        for (id, chunk) in &self.live {
            let (mut hidden, mut veiled) = (0, Vec::new());
            for (index, part) in chunk.mesh.sections.iter().take(MOST_SECTIONS).enumerate() {
                match above(part.hidden_by) {
                    0.0 => {}
                    1.0 => hidden |= 1 << index,
                    share => veiled.push((index, share)),
                }
            }
            if hidden != chunk.hidden || veiled != chunk.veiled {
                covered.push((*id, hidden, veiled));
            }
        }
        for (id, hidden, veiled) in covered {
            if let Some(chunk) = self.live.get_mut(&id) {
                self.generation += u64::from(chunk.hidden != hidden);
                (chunk.hidden, chunk.veiled) = (hidden, veiled);
            }
        }
        self.covered_at = Some(self.generation);
    }

    pub(super) fn water_level(&self, eye: [f64; 3]) -> Option<f64> {
        let mut levels: Vec<(f64, f64)> = Vec::new();
        let whole = |placed: &&Placed| placed.visible && placed.part.is_none();
        for placed in self.placed.iter().filter(whole) {
            let mesh = &self.live[&placed.id].mesh;
            let level = mesh.origin[1] + f64::from(mesh.water_level[0]);
            if mesh.water_level[1] == 0.0 || level > eye[1] - 0.05 {
                continue;
            }
            let weight = f64::from(mesh.water_level[1]) / (24.0 + placed.distance).powi(2);
            match levels.iter_mut().find(|(at, _)| (at - level).abs() < 0.01) {
                Some((_, sum)) => *sum += weight,
                None => levels.push((level, weight)),
            }
        }
        let widest = levels
            .into_iter()
            .max_by(|left, right| left.1.total_cmp(&right.1));
        widest.map(|(level, _)| level)
    }

    pub(super) fn sort_see_through(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: &FrameGlobals,
    ) -> usize {
        let started = Instant::now();
        let eye = view.camera.eye;
        let mut sorted = 0;
        let whole = |placed: &&Placed| placed.visible && placed.part.is_none();
        for placed in self.placed.iter().filter(whole) {
            let Some(chunk) = self.live.get_mut(&placed.id) else {
                continue;
            };
            let mesh = &chunk.mesh;
            let water = mesh.sections.iter().enumerate();
            let water = water
                .filter(|(index, _)| !view.effects.enabled && !is_hidden(placed.hidden, *index))
                .map(|(_, section)| section.water);
            let ranges: Vec<Range<u32>> = water
                .chain([mesh.blend])
                .filter(|[_, count]| *count > 0)
                .map(|[start, count]| start..start + count)
                .collect();
            let moved: f64 = (0..3)
                .map(|i| (eye[i] - chunk.sorted_from[i]).powi(2))
                .sum::<f64>()
                .sqrt();
            let stale = chunk.ordered != ranges;
            if ranges.is_empty() {
                chunk.ordered = ranges;
                continue;
            }
            if !stale && moved < 0.3 + placed.distance * 0.08 {
                continue;
            }
            if !stale && started.elapsed() > SORT_TIME {
                break;
            }
            let data = back_to_front(mesh, &ranges, eye);
            match &chunk.order {
                Some(buffer) if !stale => {
                    queue.write_buffer(buffer, 0, bytemuck::cast_slice(&data));
                }
                _ => {
                    chunk.order = Some(device.create_buffer_init(
                        &wgpu::util::BufferInitDescriptor {
                            label: Some("chunk order"),
                            contents: bytemuck::cast_slice(&data),
                            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                        },
                    ));
                }
            }
            chunk.ordered = ranges;
            chunk.sorted_from = eye;
            sorted += 1;
        }
        sorted
    }

    pub(super) fn bind(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(1, self.instances.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
    }

    pub(super) fn lists<const N: usize>(
        &mut self,
        wanted: [(Layer, Option<bool>); N],
        drawn: impl Fn(&Placed) -> bool,
        viewer: Viewer,
        accept: impl Fn([f64; 3], [f64; 3]) -> bool,
    ) -> [Batch; N] {
        let mut lists = wanted.map(|_| Commands::default());
        for placed in &self.placed {
            if !drawn(placed) || !accept(placed.bounds.0, placed.bounds.1) {
                continue;
            }
            let chunk = &self.live[&placed.id];
            let mesh = &chunk.mesh;
            let active: [bool; N] = std::array::from_fn(|at| {
                let settled = wanted[at].1;
                settled.is_none_or(|settled| settled == placed.settled)
            });
            if !active.contains(&true) {
                continue;
            }
            let (mut shown, mut turned) = (0u64, [0u64; FACINGS.len()]);
            for (index, section) in mesh.sections.iter().take(MOST_SECTIONS).enumerate() {
                let (low, high) = world_box(mesh, section.low, section.high);
                if is_hidden(placed.hidden, index) || !accept(low, high) {
                    continue;
                }
                shown |= 1 << index;
                let facings = viewer.facings(low, high);
                for (facing, mask) in turned.iter_mut().enumerate() {
                    *mask |= u64::from(facings >> facing & 1) << index;
                }
            }
            for at in (0..N).filter(|at| active[*at]) {
                let mut add = |range| lists[at].add(chunk.blocks.as_ref(), placed.slot, range);
                let table = match wanted[at].0 {
                    Layer::Solid => &mesh.solid,
                    Layer::Cutout => &mesh.cutout,
                    Layer::Water => {
                        let sections = runs(shown).flatten().map(|index| &mesh.sections[index]);
                        sections.for_each(|section| add(section.water));
                        continue;
                    }
                };
                for (facing, mask) in turned.iter().enumerate() {
                    for run in runs(*mask) {
                        let row = facing * mesh.sections.len();
                        let [start, end] = [run.start, run.end].map(|at| table[row + at]);
                        add([start, end - start]);
                    }
                }
            }
        }
        lists.map(|list| {
            let mut batch = Batch {
                triangles: list.quads * 2,
                ..Batch::default()
            };
            for (page, commands) in list.pages {
                let start = self.commands.len() as u32;
                self.commands.extend(commands);
                batch.runs.push((page, start..self.commands.len() as u32));
            }
            batch
        })
    }

    pub(super) fn upload_commands(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let needed = size_of_val(self.commands.as_slice()) as u64;
        let features = device.features();
        if needed == 0 || !features.contains(wgpu::Features::INDIRECT_FIRST_INSTANCE) {
            return;
        }
        let current = self.command_buffer.take();
        let buffer = current.filter(|buffer| buffer.size() >= needed);
        let buffer = buffer.unwrap_or_else(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("draw commands"),
                size: needed.next_power_of_two(),
                usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&self.commands));
        self.command_buffer = Some(buffer);
    }

    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, batch: &Batch) -> u64 {
        for (page, range) in &batch.runs {
            pass.set_vertex_buffer(0, self.blocks.buffer(*page).slice(..));
            if let Some(buffer) = &self.command_buffer {
                let offset = u64::from(range.start) * size_of::<[u32; 5]>() as u64;
                pass.multi_draw_indexed_indirect(buffer, offset, range.end - range.start);
                continue;
            }
            for [count, _, first, base, slot] in
                &self.commands[range.start as usize..range.end as usize]
            {
                pass.draw_indexed(*first..first + count, *base as i32, *slot..slot + 1);
            }
        }
        batch.triangles
    }

    pub(super) fn draw_see_through(&self, pass: &mut wgpu::RenderPass<'_>, water: bool) -> u64 {
        let mut drawn = 0;
        for placed in self.placed.iter().rev().filter(|placed| placed.visible) {
            let chunk = &self.live[&placed.id];
            if let Some(part) = placed.part {
                let [start, count] = chunk.mesh.sections[part].water;
                if let Some(spot) = chunk.blocks.as_ref().filter(|_| water && count > 0) {
                    let base = (spot.quads.start * 4) as i32;
                    let quads = start * 6..(start + count) * 6;
                    pass.set_vertex_buffer(0, self.blocks.buffer(spot.page).slice(..));
                    pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(quads, base, placed.slot..placed.slot + 1);
                    drawn += u64::from(count) * 2;
                }
                continue;
            }
            let count: u32 = chunk
                .ordered
                .iter()
                .map(|range| range.end - range.start)
                .sum();
            if let (Some(spot), Some(order), 1..) = (&chunk.blocks, &chunk.order, count) {
                let base = (spot.quads.start * 4) as i32;
                pass.set_vertex_buffer(0, self.blocks.buffer(spot.page).slice(..));
                pass.set_index_buffer(order.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..count * 6, base, placed.slot..placed.slot + 1);
                drawn += u64::from(count) * 2;
            }
        }
        drawn
    }
}

pub(super) const BLOCK_ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Unorm16x2, 2 => Unorm8x4, 3 => Unorm8x4, 4 => Unorm8x4
];
const PLACE_ATTRIBUTES: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![5 => Float32x4];

pub(super) fn vertex_layouts() -> [Option<wgpu::VertexBufferLayout<'static>>; 2] {
    let vertices = wgpu::VertexBufferLayout {
        array_stride: size_of::<BlockVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &BLOCK_ATTRIBUTES,
    };
    let places = wgpu::VertexBufferLayout {
        array_stride: 16,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &PLACE_ATTRIBUTES,
    };
    [Some(vertices), Some(places)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn see_through_quads_are_ordered_from_far_to_near() {
        let square = |z: f32| {
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|[x, y]| BlockVertex {
                position: [x, y, z],
                ..BlockVertex::default()
            })
        };
        let mesh = PackedMesh {
            origin: [100.0, 0.0, 0.0],
            blocks: [square(9.0), square(1.0), square(5.0), square(3.0)].concat(),
            ..PackedMesh::default()
        };
        let order = back_to_front(&mesh, &[1..2, 2..4], [100.0, 0.0, 0.0]);
        let quads: Vec<u32> = order.chunks(6).map(|quad| quad[0] / 4).collect();
        assert_eq!(quads, [2, 3, 1]);
        assert_eq!(
            distance_to_box([0.0; 3], ([3.0, -1.0, 4.0], [5.0, 1.0, 6.0])),
            5.0
        );
    }

    #[test]
    fn vertex_attributes_match_the_packed_structs() {
        let last = BLOCK_ATTRIBUTES.last().unwrap();
        let end = last.offset + last.format.size();
        assert_eq!(end, size_of::<BlockVertex>() as u64);
    }
}
