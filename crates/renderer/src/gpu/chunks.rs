use super::arena::{Arena, Spot};
use super::frame::{Frame, FrameGlobals};
use crate::mesh::Vertex;
use crate::pack::{BlockVertex, PackedMesh};
use rustc_hash::FxHashMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wgpu::util::DeviceExt;

const UPLOAD_TIME: Duration = Duration::from_millis(4);
const UPLOADS_PER_FRAME: usize = 64;
const SORT_TIME: Duration = Duration::from_millis(1);
const RISE: f32 = 2.5;
const FADE_IN: f32 = 0.6;
const FADE_OUT: f32 = 0.22;

#[derive(Clone)]
pub struct RenderChunk {
    pub id: u64,
    pub mesh: Arc<PackedMesh>,
    pub fade_in: bool,
}

struct GpuChunk {
    mesh: Arc<PackedMesh>,
    blocks: Option<Spot>,
    actors: Option<Spot>,
    order: Option<wgpu::Buffer>,
    ordered: Vec<Range<u32>>,
    sorted_from: [f64; 3],
    hidden: u64,
    bounds: ([f64; 3], [f64; 3]),
    shown_at: Option<Instant>,
    left_at: Option<Instant>,
    seen: u64,
}

pub(super) struct Placed {
    pub(super) id: u64,
    pub(super) slot: u32,
    pub(super) distance: f64,
    pub(super) visible: bool,
    pub(super) settled: bool,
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
    Actors,
}

#[derive(Default)]
pub(super) struct Batch {
    runs: Vec<(usize, Range<u32>)>,
    actors: bool,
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
    actors: Arena,
    commands: Vec<[u32; 5]>,
    command_buffer: Option<wgpu::Buffer>,
    stamp: u64,
    indices: wgpu::Buffer,
    index_quads: u32,
    instances: wgpu::Buffer,
    instance_room: usize,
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

impl GpuChunk {
    fn fade(&self, now: Instant, animated: bool) -> f32 {
        if !animated {
            return if self.left_at.is_some() { 0.0 } else { 1.0 };
        }
        let since = |at: Instant| now.duration_since(at).as_secs_f32();
        let shown = self.shown_at.map_or(1.0, |at| since(at) / FADE_IN);
        let gone = self
            .left_at
            .map_or(0.0, |at| (since(at) - FADE_IN) / FADE_OUT);
        shown.min(1.0) * (1.0 - gone.clamp(0.0, 1.0))
    }
}

impl Chunks {
    pub(super) fn new(device: &wgpu::Device, usage: wgpu::BufferUsages) -> Self {
        let (quads, room) = (32 * 1024, 1024);
        Self {
            live: FxHashMap::default(),
            blocks: Arena::new("chunk blocks", size_of::<BlockVertex>(), usage),
            actors: Arena::new("chunk actors", size_of::<Vertex>(), usage),
            commands: Vec::new(),
            command_buffer: None,
            stamp: 0,
            indices: quad_indices(device, quads),
            index_quads: quads,
            instances: instance_buffer(device, room),
            instance_room: room,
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
        let now = Instant::now();
        let mut activity = Activity::default();
        self.stamp += 1;
        let mut waiting = Vec::new();
        for chunk in chunks {
            match self.live.get_mut(&chunk.id) {
                Some(live) => {
                    live.seen = self.stamp;
                    live.left_at = None;
                    if !Arc::ptr_eq(&live.mesh, &chunk.mesh) {
                        waiting.push(chunk);
                    }
                }
                None => waiting.push(chunk),
            }
        }
        let eye = view.camera.eye;
        waiting.sort_by_cached_key(|chunk| {
            let mesh = &chunk.mesh;
            distance_to_box(eye, world_box(mesh, mesh.bounds_min, mesh.bounds_max)) as u64
        });
        for (index, chunk) in waiting.iter().enumerate() {
            if index >= UPLOADS_PER_FRAME || index > 0 && now.elapsed() > UPLOAD_TIME {
                activity.queued = waiting.len() - index;
                break;
            }
            let quads = (chunk.mesh.blocks.len().max(chunk.mesh.actors.len()) / 4) as u32;
            if quads > self.index_quads {
                self.index_quads = quads.next_power_of_two();
                self.indices = quad_indices(device, self.index_quads);
            }
            let shown_at = match self.live.remove(&chunk.id) {
                Some(old) => {
                    self.blocks.release(old.blocks);
                    self.actors.release(old.actors);
                    old.shown_at
                }
                None => chunk.fade_in.then_some(now),
            };
            let mesh = chunk.mesh.clone();
            let fresh = GpuChunk {
                blocks: self
                    .blocks
                    .store(device, queue, bytemuck::cast_slice(&mesh.blocks)),
                actors: self
                    .actors
                    .store(device, queue, bytemuck::cast_slice(&mesh.actors)),
                order: None,
                ordered: Vec::new(),
                sorted_from: [f64::INFINITY; 3],
                hidden: 0,
                bounds: world_box(&mesh, mesh.bounds_min, mesh.bounds_max),
                shown_at,
                left_at: None,
                seen: self.stamp,
                mesh,
            };
            activity.uploaded += 1;
            activity.uploaded_bytes += chunk.mesh.byte_size() as u64;
            self.live.insert(chunk.id, fresh);
        }
        let mut gone = Vec::new();
        for (id, live) in &mut self.live {
            if live.seen == self.stamp || live.left_at.is_none() && activity.queued > 0 {
                continue;
            }
            live.left_at.get_or_insert(now);
            if live.fade(now, view.chunk_animation) <= 0.0 {
                gone.push(*id);
            }
        }
        for old in gone.iter().filter_map(|id| self.live.remove(id)) {
            self.blocks.release(old.blocks);
            self.actors.release(old.actors);
        }
        if activity.uploaded > 0 || !gone.is_empty() {
            self.generation += 1;
        }
        self.uploaded_total += activity.uploaded;
        activity.upload_ms = now.elapsed().as_secs_f32() * 1000.0;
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
        let now = Instant::now();
        let mut places: Vec<[f32; 4]> = Vec::with_capacity(self.live.len());
        self.placed.clear();
        self.commands.clear();
        if self.covered_at != Some(self.generation) {
            self.cover(now, view.chunk_animation);
        }
        for (id, chunk) in &self.live {
            let mesh = &chunk.mesh;
            let fade = chunk.fade(now, view.chunk_animation);
            let bounds = chunk.bounds;
            let shown =
                chunk.hidden == 0 || chunk.hidden.count_ones() as usize != mesh.sections.len();
            let remaining = 1.0 - fade;
            let rise = if chunk.left_at.is_some() {
                0.0
            } else {
                remaining * remaining * remaining * RISE
            };
            let offset = |i: usize| (mesh.origin[i] - frame.anchor[i]) as f32;
            let distance = distance_to_box(view.camera.eye, bounds);
            let within = distance <= view.far;
            self.placed.push(Placed {
                id: *id,
                slot: places.len() as u32,
                distance,
                visible: fade > 0.0 && shown && within && frame.sees(bounds.0, bounds.1),
                settled: fade >= 1.0,
                hidden: chunk.hidden,
                bounds,
            });
            activity.moving += usize::from(fade < 1.0 || chunk.left_at.is_some());
            places.push([offset(0), offset(1) - rise, offset(2), fade]);
        }
        if activity.moving > 0 {
            self.covered_at = None;
        }
        self.placed
            .sort_by(|left, right| left.distance.total_cmp(&right.distance));
        if places.len() > self.instance_room {
            self.instance_room = places.len().next_power_of_two();
            self.instances = instance_buffer(device, self.instance_room);
        }
        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&places));
    }

    fn cover(&mut self, now: Instant, animated: bool) {
        let settled = |id: u64| {
            let chunk = self.live.get(&id);
            chunk.is_some_and(|chunk| chunk.left_at.is_none() && chunk.fade(now, animated) >= 1.0)
        };
        let covered: Vec<(u64, u64)> = self
            .live
            .iter()
            .filter_map(|(id, chunk)| {
                let parts = chunk.mesh.sections.iter().take(64).enumerate();
                let hidden = parts
                    .filter(|(_, part)| part.hidden_by != 0 && settled(part.hidden_by))
                    .fold(0, |mask, (index, _)| mask | 1 << index);
                (hidden != chunk.hidden).then_some((*id, hidden))
            })
            .collect();
        self.generation += u64::from(!covered.is_empty());
        self.covered_at = Some(self.generation);
        for (id, hidden) in covered {
            if let Some(chunk) = self.live.get_mut(&id) {
                chunk.hidden = hidden;
            }
        }
    }

    pub(super) fn water_level(&self, eye: [f64; 3]) -> Option<f64> {
        let mut levels: Vec<(f64, f64)> = Vec::new();
        for placed in self.placed.iter().filter(|placed| placed.visible) {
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
        for placed in self.placed.iter().filter(|placed| placed.visible) {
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
        in_view: bool,
        accept: impl Fn([f64; 3], [f64; 3]) -> bool,
    ) -> [Batch; N] {
        let mut lists = wanted.map(|_| Commands::default());
        for placed in &self.placed {
            if in_view && !placed.visible || !accept(placed.bounds.0, placed.bounds.1) {
                continue;
            }
            let chunk = &self.live[&placed.id];
            let mesh = &chunk.mesh;
            let mut active: [bool; N] = std::array::from_fn(|at| {
                let settled = wanted[at].1;
                settled.is_none_or(|settled| settled == placed.settled)
            });
            for at in 0..N {
                if active[at] && wanted[at].0 == Layer::Actors {
                    active[at] = false;
                    let quads = mesh.actors.len() as u32 / 4;
                    lists[at].add(chunk.actors.as_ref(), placed.slot, [0, quads]);
                }
            }
            if !active.contains(&true) {
                continue;
            }
            for (index, section) in mesh.sections.iter().enumerate() {
                if is_hidden(placed.hidden, index) {
                    continue;
                }
                let ranges: [[u32; 2]; N] = std::array::from_fn(|at| match wanted[at].0 {
                    _ if !active[at] => [0; 2],
                    Layer::Solid => section.solid,
                    Layer::Cutout => section.cutout,
                    _ => section.water,
                });
                let (low, high) = world_box(mesh, section.low, section.high);
                if ranges.iter().all(|[_, count]| *count == 0) || !accept(low, high) {
                    continue;
                }
                for (list, range) in lists.iter_mut().zip(ranges) {
                    list.add(chunk.blocks.as_ref(), placed.slot, range);
                }
            }
        }
        let mut at = 0;
        lists.map(|list| {
            at += 1;
            let mut batch = Batch {
                actors: wanted[at - 1].0 == Layer::Actors,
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
        let arena = if batch.actors {
            &self.actors
        } else {
            &self.blocks
        };
        for (page, range) in &batch.runs {
            pass.set_vertex_buffer(0, arena.buffer(*page).slice(..));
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

    pub(super) fn draw_see_through(&self, pass: &mut wgpu::RenderPass<'_>) -> u64 {
        let mut drawn = 0;
        for placed in self.placed.iter().rev().filter(|placed| placed.visible) {
            let chunk = &self.live[&placed.id];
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
pub(super) const ACTOR_ATTRIBUTES: [wgpu::VertexAttribute; 9] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Unorm8x4, 2 => Float32x2, 3 => Float32x3, 4 => Float32x3,
    6 => Float32x3, 7 => Float32x4, 8 => Float32x4, 9 => Unorm8x4
];
const PLACE_ATTRIBUTES: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![5 => Float32x4];

pub(super) fn vertex_layouts(actors: bool) -> [Option<wgpu::VertexBufferLayout<'static>>; 2] {
    let vertices = if actors {
        wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &ACTOR_ATTRIBUTES,
        }
    } else {
        wgpu::VertexBufferLayout {
            array_stride: size_of::<BlockVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &BLOCK_ATTRIBUTES,
        }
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
        let end = |attributes: &[wgpu::VertexAttribute]| {
            let last = attributes.last().unwrap();
            last.offset + last.format.size()
        };
        assert_eq!(end(&BLOCK_ATTRIBUTES), size_of::<BlockVertex>() as u64);
        assert_eq!(end(&ACTOR_ATTRIBUTES), size_of::<Vertex>() as u64);
    }
}
