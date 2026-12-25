use super::chunks::Chunks;
use super::frame::FrameGlobals;
use crate::actors::{ClipOf, normal_of};
use bytemuck::{Pod, Zeroable};
use mcseedr_core::{ActorClip, ActorFinish, ActorLayer, ActorMesh, Bone};
use rustc_hash::FxHashMap;
use std::ops::Range;
use std::sync::Arc;

const CULLED: u32 = 1;
const BRIGHT: u32 = 2;
const FLAT: u32 = 16;
const GLOWS: u32 = 4;
const WRAPS: u32 = 8;
const LEAST_PIXELS: f64 = 1.5;
const CLEAR_PIXELS: f64 = 4.0;
const FIRST_ROOM: u64 = 1 << 20;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct ActorVertex {
    position: [f32; 3],
    part: u32,
    uv: [f32; 2],
    face: [f32; 4],
    normal: [i8; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct ActorPlace {
    place: [f32; 4],
    turn: [f32; 4],
    pose: [u32; 4],
    sheet: [f32; 4],
    motion: [f32; 4],
}

const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Uint32, 2 => Float32x2, 3 => Float32x4, 4 => Snorm8x4
];
const PLACE_ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    5 => Float32x4, 6 => Float32x4, 7 => Uint32x4, 8 => Float32x4, 9 => Float32x4
];

pub(super) fn vertex_layouts() -> [Option<wgpu::VertexBufferLayout<'static>>; 2] {
    let layout = |stride: usize, step_mode, attributes| wgpu::VertexBufferLayout {
        array_stride: stride as u64,
        step_mode,
        attributes,
    };
    let (vertex, instance) = (wgpu::VertexStepMode::Vertex, wgpu::VertexStepMode::Instance);
    [
        Some(layout(size_of::<ActorVertex>(), vertex, &VERTEX_ATTRIBUTES)),
        Some(layout(size_of::<ActorPlace>(), instance, &PLACE_ATTRIBUTES)),
    ]
}

fn vertices_of(mesh: &ActorMesh) -> Vec<u8> {
    let vertices = mesh.faces.iter().flat_map(|face| {
        let normal = normal_of(face.corners).map(|value| (value * 127.0).round() as i8);
        let side = |axis: usize, pick: fn(f32, f32) -> f32| {
            let values = face.uv.iter().map(|uv| uv[axis]);
            values.reduce(pick).unwrap_or_default()
        };
        let sides = [
            side(0, f32::min),
            side(1, f32::min),
            side(0, f32::max),
            side(1, f32::max),
        ];
        [0, 1, 2, 3].map(|corner| ActorVertex {
            position: face.corners[corner],
            part: face.part.into(),
            uv: face.uv[corner],
            face: sides,
            normal: [normal[0], normal[1], normal[2], 0],
        })
    });
    bytemuck::cast_slice(&vertices.collect::<Vec<_>>()).to_vec()
}

fn bytes_of_bones(bones: &[Bone]) -> Vec<u8> {
    bytemuck::cast_slice(bones).to_vec()
}

struct Kept<T: ?Sized> {
    item: Arc<T>,
    start: Option<u64>,
    seen: u64,
}

struct Stock<T: ?Sized> {
    label: &'static str,
    usage: wgpu::BufferUsages,
    bytes_of: fn(&T) -> Vec<u8>,
    buffer: Option<wgpu::Buffer>,
    used: u64,
    kept: FxHashMap<usize, Kept<T>>,
    stamp: u64,
}

fn key_of<T: ?Sized>(item: &Arc<T>) -> usize {
    Arc::as_ptr(item).cast::<u8>() as usize
}

impl<T: ?Sized> Stock<T> {
    fn new(label: &'static str, usage: wgpu::BufferUsages, bytes_of: fn(&T) -> Vec<u8>) -> Self {
        Self {
            label,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            bytes_of,
            buffer: None,
            used: 0,
            kept: FxHashMap::default(),
            stamp: 0,
        }
    }

    fn settle<'a>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wanted: impl Iterator<Item = &'a Arc<T>>,
    ) -> bool
    where
        T: 'a,
    {
        self.stamp += 1;
        for item in wanted {
            let kept = self.kept.entry(key_of(item)).or_insert_with(|| Kept {
                item: item.clone(),
                start: None,
                seen: 0,
            });
            kept.seen = self.stamp;
        }
        let bytes_of = self.bytes_of;
        let load = |kept: &FxHashMap<usize, Kept<T>>| -> Vec<(usize, Vec<u8>)> {
            let fresh = kept.iter().filter(|(_, one)| one.start.is_none());
            fresh
                .map(|(key, one)| (*key, bytes_of(&one.item)))
                .collect()
        };
        let mut fresh = load(&self.kept);
        if fresh.is_empty() {
            return false;
        }
        let size = |fresh: &[(usize, Vec<u8>)]| {
            let bytes = fresh.iter().map(|(_, bytes)| bytes.len() as u64);
            bytes.sum::<u64>()
        };
        let room = self.buffer.as_ref().map_or(0, wgpu::Buffer::size);
        if self.used + size(&fresh) > room {
            self.kept.retain(|_, one| one.seen == self.stamp);
            self.kept.values_mut().for_each(|one| one.start = None);
            fresh = load(&self.kept);
            self.used = 0;
            let needed = (size(&fresh) * 2).next_power_of_two().max(FIRST_ROOM);
            if needed > room {
                self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(self.label),
                    size: needed,
                    usage: self.usage,
                    mapped_at_creation: false,
                }));
            }
        }
        for (key, bytes) in fresh {
            if let (Some(buffer), Some(one)) = (&self.buffer, self.kept.get_mut(&key)) {
                queue.write_buffer(buffer, self.used, &bytes);
                one.start = Some(self.used);
                self.used += bytes.len() as u64;
            }
        }
        true
    }

    fn start(&self, item: &Arc<T>, unit: usize) -> u32 {
        let kept = self.kept.get(&key_of(item));
        let start = kept.and_then(|one| one.start).unwrap_or_default();
        (start / unit as u64) as u32
    }
}

struct Sight {
    clip: Arc<ActorClip>,
    place: [f32; 4],
    turn: [f32; 4],
    phase: f64,
    away: f64,
    low: [f64; 3],
    high: [f64; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Finish {
    Solid,
    Blend,
    Glow,
}

struct Entry {
    key: (Finish, u32, u32),
    quads: u32,
    sight: usize,
    place: ActorPlace,
}

struct Run {
    finish: Finish,
    base: u32,
    quads: u32,
    places: Range<u32>,
}

#[derive(Default)]
pub(super) struct Herd {
    runs: Vec<Run>,
    pub(super) mobs: usize,
}

pub(super) struct Actors {
    meshes: Stock<ActorMesh>,
    bones: Stock<[Bone]>,
    group: Option<wgpu::BindGroup>,
    sights: Vec<Sight>,
    entries: Vec<Entry>,
    places: Vec<ActorPlace>,
    place_buffer: Option<wgpu::Buffer>,
}

fn phase_of([x, y, z]: [f64; 3]) -> f64 {
    ((x * 12.9898 + y * 4.1414 + z * 78.233).sin() * 43_758.545_3).rem_euclid(1.0)
}

fn entry(layer: &ActorLayer, rank: usize, clip: &ActorClip, time: f64) -> ActorPlace {
    let seconds = f64::from(clip.seconds).max(1e-3);
    let (first, second, part) = clip.frame_at(time.rem_euclid(seconds) as f32);
    let parts = layer.mesh.parts;
    let pose = |frame: usize| {
        if layer.bones.len() > parts {
            (frame * parts) as u32
        } else {
            0
        }
    };
    let tint = layer.tints[first.min(layer.tints.len() - 1)];
    let flags = match layer.finish {
        ActorFinish::Culled => CULLED,
        ActorFinish::Glow => GLOWS,
        ActorFinish::Swirl => GLOWS | WRAPS,
        ActorFinish::Cutout | ActorFinish::Blend => 0,
    };
    let [u, v] = layer
        .scroll
        .map(|speed| (f64::from(speed) * time).fract() as f32);
    ActorPlace {
        pose: [
            pose(first),
            pose(second),
            u32::from_le_bytes(tint),
            flags | if layer.bright { BRIGHT } else { 0 } | if layer.flat { FLAT } else { 0 },
        ],
        sheet: layer.sheet.map(|side| side as f32),
        motion: [part, u, v, rank as f32],
        ..ActorPlace::default()
    }
}

impl Actors {
    pub(super) fn new() -> Self {
        let (vertex, storage) = (wgpu::BufferUsages::VERTEX, wgpu::BufferUsages::STORAGE);
        Self {
            meshes: Stock::new("mob meshes", vertex, vertices_of),
            bones: Stock::new("mob bones", storage, bytes_of_bones),
            group: None,
            sights: Vec::new(),
            entries: Vec::new(),
            places: Vec::new(),
            place_buffer: None,
        }
    }

    pub(super) fn gather(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        view: &FrameGlobals,
        chunks: &Chunks,
        clip_of: ClipOf<'_>,
    ) -> bool {
        self.sights.clear();
        self.entries.clear();
        self.places.clear();
        self.sight(view, chunks, clip_of);
        let layers = || self.sights.iter().flat_map(|sight| &sight.clip.layers);
        let met = self
            .meshes
            .settle(device, queue, layers().map(|layer| &layer.mesh));
        let posed = self
            .bones
            .settle(device, queue, layers().map(|layer| &layer.bones));
        if posed && let Some(bones) = &self.bones.buffer {
            self.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mob bones"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: bones.as_entire_binding(),
                }],
            }));
        }
        for (index, sight) in self.sights.iter().enumerate() {
            let clip = &sight.clip;
            let time = if view.animate {
                view.time + sight.phase * f64::from(clip.seconds)
            } else {
                0.0
            };
            for (rank, layer) in clip.layers.iter().enumerate() {
                let finish = match layer.finish {
                    ActorFinish::Cutout | ActorFinish::Culled => Finish::Solid,
                    ActorFinish::Blend => Finish::Blend,
                    ActorFinish::Glow | ActorFinish::Swirl => Finish::Glow,
                };
                let order = if finish == Finish::Blend {
                    rank as u32
                } else {
                    0
                };
                let base = self.meshes.start(&layer.mesh, size_of::<ActorVertex>());
                let mut place = entry(layer, rank, clip, time);
                let bones = self.bones.start(&layer.bones, size_of::<Bone>());
                place.pose[0] += bones;
                place.pose[1] += bones;
                (place.place, place.turn) = (sight.place, sight.turn);
                self.entries.push(Entry {
                    key: (finish, order, base),
                    quads: layer.mesh.faces.len() as u32,
                    sight: index,
                    place,
                });
            }
        }
        self.entries.sort_by_key(|entry| entry.key);
        met || posed
    }

    fn sight(&mut self, view: &FrameGlobals, chunks: &Chunks, clip_of: ClipOf<'_>) {
        let tall = f64::from(view.size[1].max(1)) * 0.5;
        let half = view
            .ortho_half_height
            .unwrap_or_else(|| (view.camera.fov_y_deg.to_radians() * 0.5).tan());
        let eye = view.camera.eye;
        for (mesh, place) in chunks.herds() {
            for mob in &mesh.mobs {
                let at: [f64; 3] =
                    std::array::from_fn(|axis| mesh.origin[axis] + f64::from(mob.at[axis]));
                let away = (0..3)
                    .map(|axis| (at[axis] - eye[axis]).powi(2))
                    .sum::<f64>()
                    .sqrt();
                if away > view.far {
                    continue;
                }
                let Some(clip) = clip_of(&mob.look).filter(|clip| !clip.layers.is_empty()) else {
                    continue;
                };
                let reach = [0, 2].map(|axis| clip.high[axis].max(-clip.low[axis]));
                let reach = f64::from(reach[0].hypot(reach[1]));
                let (low, high) = (f64::from(clip.low[1]), f64::from(clip.high[1]));
                let distance = if view.ortho_half_height.is_some() {
                    1.0
                } else {
                    away.max(1e-3)
                };
                let pixels = (reach * 2.0).max(high - low) / distance / half * tall;
                let clear = (pixels - LEAST_PIXELS) / (CLEAR_PIXELS - LEAST_PIXELS);
                if clear <= 0.0 {
                    continue;
                }
                let (sin, cos) = (-mob.yaw.to_radians()).sin_cos();
                let [x, y, z] = std::array::from_fn(|axis| place[axis] + mob.at[axis]);
                self.sights.push(Sight {
                    place: [x, y, z, place[3] * clear.min(1.0) as f32],
                    turn: [cos, sin, mob.light[0], mob.light[1]],
                    phase: phase_of(at),
                    away,
                    low: [at[0] - reach, at[1] + low, at[2] - reach],
                    high: [at[0] + reach, at[1] + high, at[2] + reach],
                    clip,
                });
            }
        }
        self.sights
            .sort_by(|left, right| right.away.total_cmp(&left.away));
    }

    pub(super) fn list(&mut self, accept: impl Fn([f64; 3], [f64; 3]) -> bool) -> Herd {
        let sights = self.sights.iter();
        let seen: Vec<bool> = sights.map(|sight| accept(sight.low, sight.high)).collect();
        let mut herd = Herd {
            mobs: seen.iter().filter(|seen| **seen).count(),
            ..Herd::default()
        };
        for entry in self.entries.iter().filter(|entry| seen[entry.sight]) {
            let (finish, _, base) = entry.key;
            let at = self.places.len() as u32;
            self.places.push(entry.place);
            match herd.runs.last_mut() {
                Some(run) if (run.finish, run.base) == (finish, base) => run.places.end = at + 1,
                _ => herd.runs.push(Run {
                    finish,
                    base,
                    quads: entry.quads,
                    places: at..at + 1,
                }),
            }
        }
        herd
    }

    pub(super) fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let needed = size_of_val(self.places.as_slice()) as u64;
        if needed == 0 {
            return;
        }
        let current = self.place_buffer.take();
        let buffer = current.filter(|buffer| buffer.size() >= needed);
        let buffer = buffer.unwrap_or_else(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("mob places"),
                size: needed.next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&self.places));
        self.place_buffer = Some(buffer);
    }

    pub(super) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        herd: &Herd,
        finishes: &[Finish],
    ) -> u64 {
        let mut runs = herd
            .runs
            .iter()
            .filter(|run| finishes.contains(&run.finish))
            .peekable();
        let (Some(meshes), Some(places), Some(_)) =
            (&self.meshes.buffer, &self.place_buffer, runs.peek())
        else {
            return 0;
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(3, &self.group, &[]);
        pass.set_vertex_buffer(0, meshes.slice(..));
        pass.set_vertex_buffer(1, places.slice(..));
        let mut triangles = 0;
        for run in runs {
            pass.draw_indexed(0..run.quads * 6, run.base as i32, run.places.clone());
            triangles += u64::from(run.quads) * 2 * run.places.len() as u64;
        }
        triangles
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_match_the_packed_structs() {
        let end = |attributes: &[wgpu::VertexAttribute]| {
            let last = attributes.last().unwrap();
            last.offset + last.format.size()
        };
        assert_eq!(end(&VERTEX_ATTRIBUTES), size_of::<ActorVertex>() as u64);
        assert_eq!(end(&PLACE_ATTRIBUTES), size_of::<ActorPlace>() as u64);
    }

    #[test]
    fn frames_and_scrolls_follow_the_clock() {
        let layer = ActorLayer {
            mesh: Arc::new(ActorMesh {
                parts: 2,
                faces: Vec::new(),
            }),
            bones: vec![Bone::default(); 8].into(),
            sheet: [16, 1280, 64, 32],
            finish: ActorFinish::Swirl,
            tints: vec![[1, 2, 3, 4]],
            bright: true,
            flat: true,
            scroll: [0.2, 0.0],
        };
        let clip = ActorClip::new(vec![layer], 4, 0.4);
        let place = entry(&clip.layers[0], 3, &clip, 0.75);
        assert_eq!(
            place.pose,
            [6, 0, 0x0403_0201, GLOWS | WRAPS | BRIGHT | FLAT]
        );
        assert!((place.motion[0] - 0.5).abs() < 1e-4, "{:?}", place.motion);
        assert!((place.motion[1] - 0.15).abs() < 1e-6 && place.motion[3] == 3.0);
        let phases = [phase_of([1.5, 64.0, 2.5]), phase_of([1.5, 64.0, 3.5])];
        assert!(phases.iter().all(|phase| (0.0..=1.0).contains(phase)));
        assert_ne!(phases[0], phases[1]);
    }
}
