use crate::camera::Camera;
use crate::mesh::Vertex;
use crate::voxel::{GpuChunkMesh, GpuMesh, sort_translucent_indices};
use bytemuck::{Pod, Zeroable};
use mcseedr_core::{AtlasAnimation, AtlasImage};
use std::collections::{HashMap, HashSet, VecDeque};
use std::num::NonZeroU64;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wgpu::util::DeviceExt;

const CHUNK_SLOT_BYTES: u64 = 256;
const INITIAL_CHUNK_SLOTS: usize = 512;
const MSAA_SAMPLES: u32 = 4;
const MAX_UPLOADS_PER_FRAME: usize = 4;
const RESORT_MOVE_DISTANCE: f64 = 0.25;
const RESORT_ROTATE_COS: f64 = 0.9986;
const RESORT_INTERVAL: Duration = Duration::from_millis(120);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    camera_rel: [f32; 4],
    fog_color: [f32; 4],
    params: [f32; 4],
    sky_top: [f32; 4],
    sky_bottom: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ChunkUniform {
    offset: [f32; 4],
}

const SCENE_SHADER: &str = r#"
struct Globals {
    view_proj: mat4x4<f32>,
    camera_rel: vec4<f32>,
    fog_color: vec4<f32>,
    params: vec4<f32>,
    sky_top: vec4<f32>,
    sky_bottom: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;

struct ChunkU {
    offset: vec4<f32>,
};

@group(1) @binding(0) var<uniform> chunk: ChunkU;

@group(2) @binding(0) var atlas_texture: texture_2d<f32>;
@group(2) @binding(1) var atlas_sampler: sampler;

struct VoxelOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) rel: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) anim: f32,
    @location(4) light: f32,
    @location(5) glow: f32,
    @location(6) settle: f32,
};

@vertex
fn vs_voxel(
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) anim: f32,
    @location(4) light: f32,
    @location(5) glow: f32,
) -> VoxelOut {
    var world = chunk.offset.xyz + position;
    let settle = clamp(chunk.offset.w, 0.0, 1.0);
    if (settle < 0.999) {
        let ease = 1.0 - pow(1.0 - settle, 3.0);
        world.y -= (1.0 - ease) * 2.4;
    }
    let animate = globals.params.w > 0.5;
    if (animate) {
        let t = globals.params.z;
        let top = fract(position.y);
        if (anim > 0.5 && anim < 1.5) {
            world.x += sin(t * 1.7 + world.x * 0.45 + world.z * 0.3) * 0.075 * top;
            world.z += cos(t * 1.3 + world.z * 0.5 + world.x * 0.25) * 0.055 * top;
        } else if (anim > 1.5 && anim < 3.5) {
            let crest = smoothstep(0.55, 0.8, top);
            world.y += sin(t * 1.4 + world.x * 0.7 + world.z * 0.55) * 0.035 * crest;
        } else if (anim > 3.5 && anim < 4.5) {
            world.y += sin(t * 1.6) * 0.012;
        } else if (anim > 4.5 && anim < 5.5) {
            world.y += sin(t * 2.1) * 0.022;
            world.z += sin(t * 1.3) * 0.012;
        } else if (anim > 5.5 && anim < 7.5) {
            let phase = select(0.0, 3.14159265, anim > 6.5);
            let swing = sin(t * 5.6 + phase);
            world.z += swing * 0.13;
            world.y += max(swing, 0.0) * 0.07;
        } else if (anim > 7.5 && anim < 8.5) {
            let squash = sin(t * 3.2);
            world.y += squash * 0.08 * top;
            world.x += cos(t * 3.2) * 0.035 * top;
            world.z += squash * 0.035 * top;
        } else if (anim > 8.5 && anim < 9.5) {
            world.x += sin(t * 2.4 + world.z * 0.8) * 0.06 * top;
            world.z += cos(t * 2.0 + world.x * 0.7) * 0.04 * top;
        } else if (anim > 9.5 && anim < 10.5) {
            world.y += sin(t * 4.2) * 0.09 * top;
        } else if (anim > 10.5 && anim < 11.5) {
            world.z += sin(t * 3.0) * 0.08 * top;
            world.y += cos(t * 3.0) * 0.03 * top;
        } else if (anim > 11.5 && anim < 12.5) {
            world.x += sin(t * 5.0) * 0.06 * top;
            world.z += cos(t * 5.0) * 0.06 * top;
        } else if (anim > 12.5 && anim < 13.5) {
            world.y += sin(t * 3.6) * 0.12 * top;
            world.x += cos(t * 3.6) * 0.04 * top;
        } else if (anim > 13.5 && anim < 14.5) {
            world.z += sin(t * 2.2) * 0.06 * top;
            world.y += cos(t * 2.2) * 0.04 * top;
        } else if (anim > 14.5 && anim < 15.5) {
            world.x += sin(t * 4.5 + world.z * 1.2) * 0.06 * top;
            world.z += cos(t * 4.5) * 0.02 * top;
        } else if (anim > 15.5 && anim < 16.5) {
            let swing = sin(t * 6.0 + world.x * 2.2 + world.z * 1.7);
            world.z += swing * 0.10 * top;
            world.y += max(swing, 0.0) * 0.04 * top;
        } else if (anim > 16.5 && anim < 17.5) {
            let swing = sin(t * 2.2 + world.y * 1.5);
            world.x += swing * 0.08 * top;
            world.z += cos(t * 1.8 + world.x * 0.6) * 0.05 * top;
        } else if (anim > 17.5 && anim < 18.5) {
            world.y += sin(t * 2.6) * 0.05 * top;
            world.x += sin(t * 2.6) * 0.03 * top;
        } else if (anim > 18.5 && anim < 19.5) {
            world.y += sin(t * 2.0) * 0.10 * top;
            world.x += cos(t * 2.0) * 0.03 * top;
        } else if (anim > 19.5 && anim < 20.5) {
            world.x += sin(t * 2.8) * 0.05 * top;
            world.z += cos(t * 2.8) * 0.04 * top;
        } else if (anim > 20.5 && anim < 21.5) {
            let swing = sin(t * 3.4 + world.x * 4.0);
            world.z += swing * 0.10 * top;
            world.y += max(swing, 0.0) * 0.04 * top;
        } else if (anim > 21.5 && anim < 22.5) {
            world.y += sin(t * 2.4) * 0.06 * top;
            world.x += cos(t * 2.4) * 0.03 * top;
            world.z += sin(t * 2.4) * 0.03 * top;
        } else if (anim > 22.5 && anim < 23.5) {
            let phase = select(0.0, 3.14159265, world.x > 0.0);
            let swing = sin(t * 4.8 + phase);
            world.z += swing * 0.10 * top;
            world.y += max(swing, 0.0) * 0.04 * top;
        }
    }
    var out: VoxelOut;
    out.clip = globals.view_proj * vec4<f32>(world, 1.0);
    out.color = vec4<f32>(color.rgb, color.a);
    out.rel = world;
    out.uv = uv;
    out.anim = anim;
    out.light = light;
    out.glow = glow;
    out.settle = settle;
    return out;
}

@fragment
fn fs_voxel(in: VoxelOut) -> @location(0) vec4<f32> {
    let tex = textureSampleLevel(atlas_texture, atlas_sampler, in.uv, 0.0);
    let alpha = tex.a * in.color.a;
    if (alpha < 0.5) {
        discard;
    }
    var base = tex.rgb * in.color.rgb;
    if (in.settle < 0.999) {
        let hi = (1.0 - in.settle) * (1.0 - in.settle);
        base = mix(base, base * 1.14 + vec3<f32>(0.02, 0.06, 0.05), hi * 0.85);
    }
    if (globals.params.w > 0.5) {
        let t = globals.params.z;
        if (in.anim > 2.5 && in.anim < 3.5) {
            let glow = 0.93 + 0.09 * sin(t * 3.1 + in.rel.x * 0.8 + in.rel.z * 0.6);
            base = base * glow + vec3<f32>(0.05, 0.018, 0.0);
        } else if (in.anim > 0.5 && in.anim < 1.5) {
            let breeze = 0.96 + 0.04 * sin(t * 1.9 + in.rel.x * 0.35 + in.rel.z * 0.4);
            base = base * breeze;
        }
    }
    let sky = clamp(in.light, 0.0, 1.0);
    let glow = clamp(in.glow, 0.0, 1.0);
    let ambient = mix(0.16, 1.0, sky);
    base = base * (ambient + glow * 0.6) + vec3<f32>(1.0, 0.72, 0.42) * (glow * glow * 0.16);
    base = min(base, vec3<f32>(1.35, 1.35, 1.35));
    let delta = in.rel - globals.camera_rel.xyz;
    let dist = length(delta);
    let span = max(globals.params.y - globals.params.x, 0.001);
    let t = clamp((dist - globals.params.x) / span, 0.0, 1.0);
    let underwater = globals.fog_color.a > 0.5;
    let fog = select(t * t, clamp(t * 1.8, 0.0, 1.0), underwater);
    let fog_rgb = select(globals.fog_color.rgb, vec3<f32>(0.08, 0.22, 0.42), underwater);
    let lit = mix(base, fog_rgb, fog);
    return vec4<f32>(lit, alpha);
}

@fragment
fn fs_voxel_translucent(in: VoxelOut) -> @location(0) vec4<f32> {
    let tex = textureSampleLevel(atlas_texture, atlas_sampler, in.uv, 0.0);
    let alpha = tex.a * in.color.a;
    if (alpha < 0.01) {
        discard;
    }
    var base = tex.rgb * in.color.rgb;
    if (in.settle < 0.999) {
        let hi = (1.0 - in.settle) * (1.0 - in.settle);
        base = mix(base, base * 1.14 + vec3<f32>(0.02, 0.06, 0.05), hi * 0.85);
    }
    if (globals.params.w > 0.5) {
        let t = globals.params.z;
        if (in.anim > 2.5 && in.anim < 3.5) {
            let glow = 0.93 + 0.09 * sin(t * 3.1 + in.rel.x * 0.8 + in.rel.z * 0.6);
            base = base * glow + vec3<f32>(0.05, 0.018, 0.0);
        } else if (in.anim > 0.5 && in.anim < 1.5) {
            let breeze = 0.96 + 0.04 * sin(t * 1.9 + in.rel.x * 0.35 + in.rel.z * 0.4);
            base = base * breeze;
        }
    }
    let sky = clamp(in.light, 0.0, 1.0);
    let glow = clamp(in.glow, 0.0, 1.0);
    let ambient = mix(0.16, 1.0, sky);
    base = base * (ambient + glow * 0.6) + vec3<f32>(1.0, 0.72, 0.42) * (glow * glow * 0.16);
    base = min(base, vec3<f32>(1.35, 1.35, 1.35));
    let delta = in.rel - globals.camera_rel.xyz;
    let dist = length(delta);
    let span = max(globals.params.y - globals.params.x, 0.001);
    let t = clamp((dist - globals.params.x) / span, 0.0, 1.0);
    let underwater = globals.fog_color.a > 0.5;
    let fog = select(t * t, clamp(t * 1.8, 0.0, 1.0), underwater);
    let fog_rgb = select(globals.fog_color.rgb, vec3<f32>(0.08, 0.22, 0.42), underwater);
    let lit = mix(base, fog_rgb, fog);
    return vec4<f32>(lit, alpha);
}

struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) h: f32,
    @location(1) x: f32,
};

@vertex
fn vs_sky(@builtin(vertex_index) vid: u32) -> SkyOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = pos[vid];
    var out: SkyOut;
    out.clip = vec4<f32>(p, 1.0, 1.0);
    out.h = clamp(p.y * 0.5 + 0.5, 0.0, 1.0);
    out.x = p.x;
    return out;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let bottom = globals.sky_bottom.rgb;
    let top = globals.sky_top.rgb;
    let t = smoothstep(0.0, 1.0, in.h);
    var color = mix(bottom, top, t);
    let drift = globals.params.z * globals.params.w * 0.012;
    let u = in.x * 2.2 + drift;
    let wave = sin(u * 3.1 + sin(in.h * 8.0 + drift * 0.7)) * 0.5 + 0.5;
    let band = smoothstep(0.18, 0.4, in.h) * (1.0 - smoothstep(0.62, 0.92, in.h));
    let cloud = smoothstep(0.58, 0.86, wave) * band;
    color = mix(color, vec3<f32>(0.88, 0.92, 0.98), cloud * 0.22);
    return vec4<f32>(color, 1.0);
}
"#;

const BLIT_SHADER: &str = r#"
@group(0) @binding(0) var scene_texture: texture_2d<f32>;
@group(0) @binding(1) var scene_sampler: sampler;

struct BlitOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_blit(@builtin(vertex_index) vid: u32) -> BlitOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = pos[vid];
    var out: BlitOut;
    out.clip = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

@fragment
fn fs_blit(in: BlitOut) -> @location(0) vec4<f32> {
    return textureSample(scene_texture, scene_sampler, in.uv);
}
"#;

const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Unorm8x4,
    2 => Float32x2,
    3 => Float32,
    4 => Float32,
    5 => Float32
];

#[derive(Clone, Debug)]
pub struct FrameGlobals {
    pub view_proj: [[f32; 4]; 4],
    pub anchor: [f64; 3],
    pub eye: [f64; 3],
    pub fog_color: [f32; 3],
    pub sky_top: [f32; 3],
    pub sky_bottom: [f32; 3],
    pub fog_start: f32,
    pub fog_end: f32,
    pub time: f32,
    pub animate: bool,
    pub underwater: bool,
}

#[derive(Clone)]
pub struct RenderChunk {
    pub id: u64,
    pub origin: [f64; 3],
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub mesh: Arc<GpuChunkMesh>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TranslucencyState {
    pub blend: &'static str,
    pub depth_write: bool,
    pub depth_compare: &'static str,
    pub cull: &'static str,
    pub chunk_order: &'static str,
    pub triangle_order: &'static str,
    pub alpha_cutoff: &'static str,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStats {
    pub visible_chunks: usize,
    pub gpu_chunks: usize,
    pub queued_uploads: usize,
    pub uploaded_this_frame: usize,
    pub triangles_drawn: u64,
    pub translucent_triangles_drawn: u64,
    pub translucency: TranslucencyState,
    pub translucent_resorts: u64,
}

struct GpuChunk {
    mesh_ptr: usize,
    origin: [f64; 3],
    bounds_min: [f32; 3],
    bounds_max: [f32; 3],
    opaque_vb: Option<wgpu::Buffer>,
    opaque_ib: Option<wgpu::Buffer>,
    opaque_indices: u32,
    translucent_vb: Option<wgpu::Buffer>,
    translucent_ib: Option<wgpu::Buffer>,
    translucent_indices: u32,
    translucent_order: Vec<u32>,
    triangles: u64,
    born: Instant,
}

struct ViewportTargets {
    size: [u32; 2],
    msaa_view: wgpu::TextureView,
    resolved_texture: wgpu::Texture,
    resolved_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    blit_bind_group: wgpu::BindGroup,
}

pub struct VoxelRenderer {
    target_format: wgpu::TextureFormat,
    globals_buffer: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    globals_layout: wgpu::BindGroupLayout,
    chunk_layout: wgpu::BindGroupLayout,
    chunk_buffer: wgpu::Buffer,
    chunk_bind_group: wgpu::BindGroup,
    chunk_slots: usize,
    atlas_layout: wgpu::BindGroupLayout,
    atlas_sampler: wgpu::Sampler,
    atlas_bind_group: wgpu::BindGroup,
    atlas_texture: wgpu::Texture,
    atlas_id: u64,
    atlas_width: u32,
    atlas_height: u32,
    animations: Vec<AtlasAnimation>,
    animation_keys: Vec<u64>,
    opaque_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    translucency: TranslucencyState,
    sky_pipeline: wgpu::RenderPipeline,
    blit_pipeline: wgpu::RenderPipeline,
    blit_layout: wgpu::BindGroupLayout,
    blit_sampler: wgpu::Sampler,
    viewport: Option<ViewportTargets>,
    gpu_chunks: HashMap<u64, GpuChunk>,
    upload_queue: VecDeque<RenderChunk>,
    empty_chunks: HashMap<u64, usize>,
    sort_camera: Option<Camera>,
    last_resort: Instant,
    resort_count: u64,
}

fn upload_index_buffer(
    device: &wgpu::Device,
    label: &str,
    indices: &[u32],
) -> Option<wgpu::Buffer> {
    if indices.is_empty() {
        return None;
    }
    Some(
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(indices),
            usage: wgpu::BufferUsages::INDEX,
        }),
    )
}

fn camera_order_changed(previous: &Camera, current: &Camera) -> bool {
    let dx = current.eye[0] - previous.eye[0];
    let dy = current.eye[1] - previous.eye[1];
    let dz = current.eye[2] - previous.eye[2];
    if dx * dx + dy * dy + dz * dz > RESORT_MOVE_DISTANCE * RESORT_MOVE_DISTANCE {
        return true;
    }
    match (previous.basis(), current.basis()) {
        (Some(left), Some(right)) => {
            let dot = left.forward[0] * right.forward[0]
                + left.forward[1] * right.forward[1]
                + left.forward[2] * right.forward[2];
            dot < RESORT_ROTATE_COS
        }
        _ => true,
    }
}

fn upload_mesh(
    device: &wgpu::Device,
    label: &str,
    mesh: &GpuMesh,
    indices: &[u32],
) -> Option<(wgpu::Buffer, wgpu::Buffer, u32)> {
    if mesh.is_empty() || indices.is_empty() {
        return None;
    }
    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(&mesh.vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    Some((vertex_buffer, index_buffer, indices.len() as u32))
}

fn make_atlas_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    texture: &wgpu::Texture,
) -> wgpu::BindGroup {
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("voxel-atlas-bind-group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn make_chunk_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("voxel-chunk-bind-group"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer,
                offset: 0,
                size: NonZeroU64::new(std::mem::size_of::<ChunkUniform>() as u64),
            }),
        }],
    })
}

impl VoxelRenderer {
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let scene_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mcseedr-scene-shader"),
            source: wgpu::ShaderSource::Wgsl(SCENE_SHADER.into()),
        });
        let blit_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mcseedr-blit-shader"),
            source: wgpu::ShaderSource::Wgsl(BLIT_SHADER.into()),
        });

        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel-globals-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(std::mem::size_of::<Globals>() as u64),
                },
                count: None,
            }],
        });
        let chunk_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel-chunk-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(std::mem::size_of::<ChunkUniform>() as u64),
                },
                count: None,
            }],
        });

        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel-globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel-globals-bind-group"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });

        let chunk_slots = INITIAL_CHUNK_SLOTS;
        let chunk_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel-chunk-uniforms"),
            size: chunk_slots as u64 * CHUNK_SLOT_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let chunk_bind_group = make_chunk_bind_group(device, &chunk_layout, &chunk_buffer);

        let atlas_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel-atlas-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let atlas_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("voxel-atlas-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let atlas_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxel-atlas-white"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let atlas_bind_group =
            make_atlas_bind_group(device, &atlas_layout, &atlas_sampler, &atlas_texture);

        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel-pipeline-layout"),
            bind_group_layouts: &[
                Some(&globals_layout),
                Some(&chunk_layout),
                Some(&atlas_layout),
            ],
            immediate_size: 0,
        });
        let sky_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel-sky-pipeline-layout"),
            bind_group_layouts: &[Some(&globals_layout)],
            immediate_size: 0,
        });

        let vertex_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX_ATTRIBUTES,
        })];

        let depth_state = |write: bool, compare: wgpu::CompareFunction| wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(write),
            depth_compare: Some(compare),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        };

        let create_scene_pipeline =
            |label: &str,
             layout: &wgpu::PipelineLayout,
             vs: &str,
             fs: &str,
             cull: Option<wgpu::Face>,
             depth: wgpu::DepthStencilState,
             blend: Option<wgpu::BlendState>| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(layout),
                    vertex: wgpu::VertexState {
                        module: &scene_module,
                        entry_point: Some(vs),
                        buffers: if vs == "vs_sky" { &[] } else { &vertex_buffers },
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        strip_index_format: None,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: cull,
                        unclipped_depth: false,
                        polygon_mode: wgpu::PolygonMode::Fill,
                        conservative: false,
                    },
                    depth_stencil: Some(depth),
                    multisample: wgpu::MultisampleState {
                        count: MSAA_SAMPLES,
                        mask: !0,
                        alpha_to_coverage_enabled: false,
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &scene_module,
                        entry_point: Some(fs),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: target_format,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };

        let sky_pipeline = create_scene_pipeline(
            "voxel-sky-pipeline",
            &sky_layout,
            "vs_sky",
            "fs_sky",
            None,
            depth_state(false, wgpu::CompareFunction::Always),
            None,
        );
        let opaque_pipeline = create_scene_pipeline(
            "voxel-opaque-pipeline",
            &scene_layout,
            "vs_voxel",
            "fs_voxel",
            Some(wgpu::Face::Back),
            depth_state(true, wgpu::CompareFunction::LessEqual),
            None,
        );
        let translucent_pipeline = create_scene_pipeline(
            "voxel-translucent-pipeline",
            &scene_layout,
            "vs_voxel",
            "fs_voxel_translucent",
            Some(wgpu::Face::Back),
            depth_state(false, wgpu::CompareFunction::LessEqual),
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );

        let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel-blit-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let blit_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("voxel-blit-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let blit_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel-blit-pipeline-layout"),
            bind_group_layouts: &[Some(&blit_layout)],
            immediate_size: 0,
        });
        let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel-blit-pipeline"),
            layout: Some(&blit_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &blit_module,
                entry_point: Some("vs_blit"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &blit_module,
                entry_point: Some("fs_blit"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        Self {
            target_format,
            globals_buffer,
            globals_bind_group,
            globals_layout,
            chunk_layout,
            chunk_buffer,
            chunk_bind_group,
            chunk_slots,
            atlas_layout,
            atlas_sampler,
            atlas_bind_group,
            atlas_texture,
            atlas_id: u64::MAX,
            atlas_width: 1,
            atlas_height: 1,
            animations: Vec::new(),
            animation_keys: Vec::new(),
            opaque_pipeline,
            translucent_pipeline,
            translucency: TranslucencyState {
                blend: "alpha",
                depth_write: false,
                depth_compare: "less_equal",
                cull: "back",
                chunk_order: "back_to_front_by_chunk_center",
                triangle_order: "back_to_front_within_mesh_by_camera_depth",
                alpha_cutoff: "discard_below_0.5",
            },
            sky_pipeline,
            blit_pipeline,
            blit_layout,
            blit_sampler,
            viewport: None,
            gpu_chunks: HashMap::new(),
            upload_queue: VecDeque::new(),
            empty_chunks: HashMap::new(),
            sort_camera: None,
            last_resort: Instant::now(),
            resort_count: 0,
        }
    }

    pub fn target_format(&self) -> wgpu::TextureFormat {
        self.target_format
    }

    pub fn globals_layout(&self) -> &wgpu::BindGroupLayout {
        &self.globals_layout
    }

    fn ensure_viewport(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        let width = size[0].clamp(64, 4096);
        let height = size[1].clamp(64, 4096);
        let size = [width, height];
        if self
            .viewport
            .as_ref()
            .is_some_and(|viewport| viewport.size == size)
        {
            return;
        }
        let make_texture = |label: &str, format: wgpu::TextureFormat, samples: u32, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let resolved = make_texture(
            "voxel-resolved",
            self.target_format,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let msaa = make_texture(
            "voxel-msaa",
            self.target_format,
            MSAA_SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let depth = make_texture(
            "voxel-depth",
            wgpu::TextureFormat::Depth32Float,
            MSAA_SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let msaa_view = msaa.create_view(&wgpu::TextureViewDescriptor::default());
        let resolved_view = resolved.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        let blit_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel-blit-bind-group"),
            layout: &self.blit_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&resolved_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.blit_sampler),
                },
            ],
        });
        self.viewport = Some(ViewportTargets {
            size,
            msaa_view,
            resolved_texture: resolved.clone(),
            resolved_view,
            depth_view,
            blit_bind_group,
        });
    }

    fn sync_chunks(
        &mut self,
        device: &wgpu::Device,
        chunks: &[RenderChunk],
        camera: &Camera,
    ) -> usize {
        let wanted: HashSet<u64> = chunks.iter().map(|chunk| chunk.id).collect();
        self.gpu_chunks.retain(|id, _| wanted.contains(id));
        self.empty_chunks.retain(|id, _| wanted.contains(id));
        self.upload_queue.retain(|chunk| wanted.contains(&chunk.id));
        let queued: HashMap<u64, usize> = self
            .upload_queue
            .iter()
            .map(|chunk| (chunk.id, Arc::as_ptr(&chunk.mesh) as usize))
            .collect();
        for chunk in chunks {
            let mesh_ptr = Arc::as_ptr(&chunk.mesh) as usize;
            if self
                .gpu_chunks
                .get(&chunk.id)
                .is_some_and(|gpu| gpu.mesh_ptr == mesh_ptr)
            {
                continue;
            }
            if self.empty_chunks.get(&chunk.id) == Some(&mesh_ptr) {
                continue;
            }
            if queued.get(&chunk.id) == Some(&mesh_ptr) {
                continue;
            }
            self.upload_queue
                .retain(|queued_chunk| queued_chunk.id != chunk.id);
            self.upload_queue.push_back(chunk.clone());
        }
        let mut uploaded = 0;
        while uploaded < MAX_UPLOADS_PER_FRAME {
            let Some(chunk) = self.upload_queue.pop_front() else {
                break;
            };
            let mesh_ptr = Arc::as_ptr(&chunk.mesh) as usize;
            if self
                .gpu_chunks
                .get(&chunk.id)
                .is_some_and(|gpu| gpu.mesh_ptr == mesh_ptr)
            {
                continue;
            }
            if chunk.mesh.is_empty() {
                self.gpu_chunks.remove(&chunk.id);
                self.empty_chunks.insert(chunk.id, mesh_ptr);
                continue;
            }
            let opaque = upload_mesh(
                device,
                "chunk-opaque",
                &chunk.mesh.opaque,
                &chunk.mesh.opaque.indices,
            );
            let translucent_indices =
                sort_translucent_indices(&chunk.mesh.translucent, chunk.origin, camera);
            let translucent_order = if chunk.mesh.has_entities {
                translucent_indices.clone()
            } else {
                Vec::new()
            };
            let translucent = upload_mesh(
                device,
                "chunk-water",
                &chunk.mesh.translucent,
                &translucent_indices,
            );
            let (opaque_vb, opaque_ib, opaque_indices) = match opaque {
                Some((vb, ib, count)) => (Some(vb), Some(ib), count),
                None => (None, None, 0),
            };
            let (translucent_vb, translucent_ib, translucent_indices) = match translucent {
                Some((vb, ib, count)) => (Some(vb), Some(ib), count),
                None => (None, None, 0),
            };
            let triangles = (opaque_indices as u64 + translucent_indices as u64) / 3;
            self.empty_chunks.remove(&chunk.id);
            self.gpu_chunks.insert(
                chunk.id,
                GpuChunk {
                    mesh_ptr,
                    origin: chunk.origin,
                    bounds_min: chunk.bounds_min,
                    bounds_max: chunk.bounds_max,
                    opaque_vb,
                    opaque_ib,
                    opaque_indices,
                    translucent_vb,
                    translucent_ib,
                    translucent_indices,
                    translucent_order,
                    triangles,
                    born: Instant::now(),
                },
            );
            uploaded += 1;
        }
        uploaded
    }

    fn resort_entity_chunks(
        &mut self,
        device: &wgpu::Device,
        chunks: &[RenderChunk],
        camera: &Camera,
    ) -> u64 {
        let mut updates: Vec<(u64, Vec<u32>)> = Vec::new();
        for chunk in chunks {
            if !chunk.mesh.has_entities || chunk.mesh.translucent.indices.len() < 6 {
                continue;
            }
            let Some(gpu_chunk) = self.gpu_chunks.get(&chunk.id) else {
                continue;
            };
            if gpu_chunk.mesh_ptr != Arc::as_ptr(&chunk.mesh) as usize {
                continue;
            }
            let order = sort_translucent_indices(&chunk.mesh.translucent, chunk.origin, camera);
            if order == gpu_chunk.translucent_order {
                continue;
            }
            updates.push((chunk.id, order));
        }
        let mut resorted = 0u64;
        for (id, order) in updates {
            let Some(index_buffer) = upload_index_buffer(device, "chunk-water-resort", &order)
            else {
                continue;
            };
            let Some(gpu_chunk) = self.gpu_chunks.get_mut(&id) else {
                continue;
            };
            gpu_chunk.translucent_ib = Some(index_buffer);
            gpu_chunk.translucent_indices = order.len() as u32;
            gpu_chunk.translucent_order = order;
            resorted += 1;
        }
        resorted
    }

    fn ensure_chunk_slots(&mut self, device: &wgpu::Device, needed: usize) {
        if needed <= self.chunk_slots {
            return;
        }
        let mut slots = self.chunk_slots.max(INITIAL_CHUNK_SLOTS);
        while slots < needed {
            slots *= 2;
        }
        self.chunk_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel-chunk-uniforms"),
            size: slots as u64 * CHUNK_SLOT_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.chunk_bind_group =
            make_chunk_bind_group(device, &self.chunk_layout, &self.chunk_buffer);
        self.chunk_slots = slots;
    }

    fn ensure_atlas(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas_id: u64,
        atlas: Option<&AtlasImage>,
    ) {
        if atlas_id == self.atlas_id {
            return;
        }
        self.atlas_id = atlas_id;
        self.animations = atlas
            .map(|atlas| atlas.animations.clone())
            .unwrap_or_default();
        self.animation_keys = vec![u64::MAX; self.animations.len()];
        self.atlas_width = atlas.map(|atlas| atlas.width).unwrap_or(1);
        self.atlas_height = atlas.map(|atlas| atlas.height).unwrap_or(1);
        let Some(atlas) = atlas else {
            let white = [255u8, 255, 255, 255];
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("voxel-atlas-white"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &white,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            self.atlas_bind_group =
                make_atlas_bind_group(device, &self.atlas_layout, &self.atlas_sampler, &texture);
            self.atlas_texture = texture;
            return;
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxel-atlas"),
            size: wgpu::Extent3d {
                width: atlas.width,
                height: atlas.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        if let Some(data) = atlas.mip_levels.first() {
            let width = atlas.width.max(1);
            let height = atlas.height.max(1);
            let expected = (width as usize) * (height as usize) * 4;
            if data.len() >= expected {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    data,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width * 4),
                        rows_per_image: Some(height),
                    },
                    wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        self.atlas_bind_group =
            make_atlas_bind_group(device, &self.atlas_layout, &self.atlas_sampler, &texture);
        self.atlas_texture = texture;
    }

    fn update_atlas_animations(&mut self, queue: &wgpu::Queue, globals: &FrameGlobals) {
        if self.animations.is_empty() {
            return;
        }
        let time_ms = (globals.time.max(0.0) as f64 * 1000.0) as u64;
        let cols = (self.atlas_width / 24).max(1);
        for index in 0..self.animations.len() {
            let animation = &self.animations[index];
            if animation.frames.is_empty()
                || animation.frame_ms.len() != animation.frames.len()
                || animation.total_ms == 0
            {
                continue;
            }
            let mut frame_index = 0usize;
            let mut blend = 0u32;
            if globals.animate {
                let mut time = (time_ms % animation.total_ms as u64) as u32;
                for (frame, duration) in animation.frame_ms.iter().enumerate() {
                    if time < *duration {
                        frame_index = frame;
                        if animation.interpolate {
                            blend = ((time as u64 * 16) / (*duration).max(1) as u64) as u32;
                        }
                        break;
                    }
                    time -= *duration;
                }
            }
            let key = ((frame_index as u64) << 32) | blend as u64;
            if self.animation_keys[index] == key {
                continue;
            }
            self.animation_keys[index] = key;
            let frame = &animation.frames[frame_index];
            let blended;
            let data = if blend == 0 {
                frame.as_slice()
            } else {
                let next = &animation.frames[(frame_index + 1) % animation.frames.len()];
                let len = frame.len().min(next.len());
                blended = (0..len)
                    .map(|i| {
                        ((frame[i] as u32 * (16 - blend) + next[i] as u32 * blend + 8) / 16) as u8
                    })
                    .collect::<Vec<u8>>();
                blended.as_slice()
            };
            let tile = animation.tile as u32;
            let x = (tile % cols) * 24 + 4;
            let y = (tile / cols) * 24 + 4;
            if x + 16 > self.atlas_width || y + 16 > self.atlas_height {
                continue;
            }
            if data.len() < 16 * 16 * 4 {
                continue;
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &data[..16 * 16 * 4],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(16 * 4),
                    rows_per_image: Some(16),
                },
                wgpu::Extent3d {
                    width: 16,
                    height: 16,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        viewport_size: [u32; 2],
        globals: &FrameGlobals,
        chunks: &[RenderChunk],
        atlas_id: u64,
        atlas: Option<&AtlasImage>,
        camera: &Camera,
    ) -> FrameStats {
        self.ensure_viewport(device, viewport_size);
        self.ensure_atlas(device, queue, atlas_id, atlas);
        self.update_atlas_animations(queue, globals);
        let uploaded = self.sync_chunks(device, chunks, camera);
        if self.sort_camera.is_none() {
            self.sort_camera = Some(*camera);
            self.last_resort = Instant::now();
        } else if self
            .sort_camera
            .as_ref()
            .is_some_and(|previous| camera_order_changed(previous, camera))
            && self.last_resort.elapsed() >= RESORT_INTERVAL
        {
            self.resort_count += self.resort_entity_chunks(device, chunks, camera);
            self.sort_camera = Some(*camera);
            self.last_resort = Instant::now();
        }
        let anchor = globals.anchor;
        let animate_chunks = std::env::var_os("MCSEEDR_AUTOPLAY").is_none();
        let mut offsets: Vec<[f32; 4]> = Vec::new();
        let mut draw_list: Vec<(u64, u32, bool, bool)> = Vec::new();
        let mut triangles_drawn = 0u64;
        let mut translucent_triangles_drawn = 0u64;
        for chunk in chunks {
            let Some(gpu_chunk) = self.gpu_chunks.get(&chunk.id) else {
                continue;
            };
            let min = [
                (gpu_chunk.origin[0] - anchor[0]) as f32 + gpu_chunk.bounds_min[0],
                (gpu_chunk.origin[1] - anchor[1]) as f32 + gpu_chunk.bounds_min[1],
                (gpu_chunk.origin[2] - anchor[2]) as f32 + gpu_chunk.bounds_min[2],
            ];
            let max = [
                (gpu_chunk.origin[0] - anchor[0]) as f32 + gpu_chunk.bounds_max[0],
                (gpu_chunk.origin[1] - anchor[1]) as f32 + gpu_chunk.bounds_max[1],
                (gpu_chunk.origin[2] - anchor[2]) as f32 + gpu_chunk.bounds_max[2],
            ];
            if !aabb_in_frustum(&globals.view_proj, min, max) {
                continue;
            }
            let slot = offsets.len() as u32;
            let settle = if animate_chunks {
                let t = (gpu_chunk.born.elapsed().as_secs_f32() / 0.45).clamp(0.0, 1.0);
                1.0 - (1.0 - t).powi(3)
            } else {
                1.0
            };
            offsets.push([
                (gpu_chunk.origin[0] - anchor[0]) as f32,
                (gpu_chunk.origin[1] - anchor[1]) as f32,
                (gpu_chunk.origin[2] - anchor[2]) as f32,
                settle,
            ]);
            let has_opaque = gpu_chunk.opaque_indices > 0;
            let has_translucent = gpu_chunk.translucent_indices > 0;
            if has_opaque || has_translucent {
                triangles_drawn += gpu_chunk.triangles;
                draw_list.push((chunk.id, slot, has_opaque, has_translucent));
            }
        }
        self.ensure_chunk_slots(device, offsets.len());
        if !offsets.is_empty() {
            let stride = (CHUNK_SLOT_BYTES as usize) / std::mem::size_of::<ChunkUniform>();
            let mut packed = vec![ChunkUniform { offset: [0.0; 4] }; offsets.len() * stride];
            for (index, offset) in offsets.iter().enumerate() {
                packed[index * stride].offset = *offset;
            }
            queue.write_buffer(&self.chunk_buffer, 0, bytemuck::cast_slice(&packed));
        }
        let uniform = Globals {
            view_proj: globals.view_proj,
            camera_rel: [
                (globals.eye[0] - anchor[0]) as f32,
                (globals.eye[1] - anchor[1]) as f32,
                (globals.eye[2] - anchor[2]) as f32,
                1.0,
            ],
            fog_color: [
                globals.fog_color[0],
                globals.fog_color[1],
                globals.fog_color[2],
                if globals.underwater { 1.0 } else { 0.0 },
            ],
            params: [
                globals.fog_start,
                globals.fog_end,
                globals.time,
                if globals.animate { 1.0 } else { 0.0 },
            ],
            sky_top: [
                globals.sky_top[0],
                globals.sky_top[1],
                globals.sky_top[2],
                1.0,
            ],
            sky_bottom: [
                globals.sky_bottom[0],
                globals.sky_bottom[1],
                globals.sky_bottom[2],
                1.0,
            ],
        };
        queue.write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&uniform));

        if let Some(targets) = &self.viewport {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel-scene-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.msaa_view,
                    depth_slice: None,
                    resolve_target: Some(&targets.resolved_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_pipeline(&self.sky_pipeline);
            pass.draw(0..3, 0..1);
            pass.set_bind_group(2, &self.atlas_bind_group, &[]);
            pass.set_pipeline(&self.opaque_pipeline);
            for (id, slot, has_opaque, _) in &draw_list {
                if !*has_opaque {
                    continue;
                }
                let Some(gpu_chunk) = self.gpu_chunks.get(id) else {
                    continue;
                };
                let (Some(vb), Some(ib)) = (&gpu_chunk.opaque_vb, &gpu_chunk.opaque_ib) else {
                    continue;
                };
                pass.set_bind_group(1, &self.chunk_bind_group, &[slot * CHUNK_SLOT_BYTES as u32]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..gpu_chunk.opaque_indices, 0, 0..1);
            }
            pass.set_pipeline(&self.translucent_pipeline);
            let eye_rel = [
                (globals.eye[0] - anchor[0]) as f32,
                (globals.eye[1] - anchor[1]) as f32,
                (globals.eye[2] - anchor[2]) as f32,
            ];
            let mut water_order: Vec<(f32, u64, u32)> = draw_list
                .iter()
                .filter(|(_, _, _, has_translucent)| *has_translucent)
                .filter_map(|(id, slot, _, _)| {
                    let gpu_chunk = self.gpu_chunks.get(id)?;
                    let center = [
                        (gpu_chunk.origin[0] - anchor[0]) as f32
                            + (gpu_chunk.bounds_min[0] + gpu_chunk.bounds_max[0]) * 0.5,
                        (gpu_chunk.origin[1] - anchor[1]) as f32
                            + (gpu_chunk.bounds_min[1] + gpu_chunk.bounds_max[1]) * 0.5,
                        (gpu_chunk.origin[2] - anchor[2]) as f32
                            + (gpu_chunk.bounds_min[2] + gpu_chunk.bounds_max[2]) * 0.5,
                    ];
                    let dx = center[0] - eye_rel[0];
                    let dy = center[1] - eye_rel[1];
                    let dz = center[2] - eye_rel[2];
                    Some((dx * dx + dy * dy + dz * dz, *id, *slot))
                })
                .collect();
            water_order.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            for (_, id, slot) in &water_order {
                let Some(gpu_chunk) = self.gpu_chunks.get(id) else {
                    continue;
                };
                let (Some(vb), Some(ib)) = (&gpu_chunk.translucent_vb, &gpu_chunk.translucent_ib)
                else {
                    continue;
                };
                pass.set_bind_group(1, &self.chunk_bind_group, &[slot * CHUNK_SLOT_BYTES as u32]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..gpu_chunk.translucent_indices, 0, 0..1);
                translucent_triangles_drawn += (gpu_chunk.translucent_indices / 3) as u64;
            }
        }

        FrameStats {
            visible_chunks: chunks.len(),
            gpu_chunks: self.gpu_chunks.len(),
            queued_uploads: self.upload_queue.len(),
            uploaded_this_frame: uploaded,
            triangles_drawn,
            translucent_triangles_drawn,
            translucency: self.translucency,
            translucent_resorts: self.resort_count,
        }
    }

    pub fn copy_viewport_to_buffer(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Option<(wgpu::Buffer, [u32; 2], u32, bool, bool)> {
        let viewport = self.viewport.as_ref()?;
        let [width, height] = viewport.size;
        let bytes_per_row = (width * 4 + 255) & !255;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel-readback"),
            size: bytes_per_row as u64 * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &viewport.resolved_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let bgra = matches!(
            self.target_format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        let srgb = matches!(
            self.target_format,
            wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        Some((buffer, viewport.size, bytes_per_row, bgra, srgb))
    }

    pub fn paint(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(targets) = &self.viewport else {
            return;
        };
        pass.set_pipeline(&self.blit_pipeline);
        pass.set_bind_group(0, &targets.blit_bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    pub fn clear(&mut self) {
        self.gpu_chunks.clear();
        self.upload_queue.clear();
        self.empty_chunks.clear();
    }

    pub fn gpu_chunk_count(&self) -> usize {
        self.gpu_chunks.len()
    }

    pub fn queued_upload_count(&self) -> usize {
        self.upload_queue.len()
    }
}

fn aabb_in_frustum(view_proj: &[[f32; 4]; 4], min: [f32; 3], max: [f32; 3]) -> bool {
    let row = |index: usize| {
        [
            view_proj[0][index],
            view_proj[1][index],
            view_proj[2][index],
            view_proj[3][index],
        ]
    };
    let r0 = row(0);
    let r1 = row(1);
    let r2 = row(2);
    let r3 = row(3);
    let planes = [
        [r3[0] + r0[0], r3[1] + r0[1], r3[2] + r0[2], r3[3] + r0[3]],
        [r3[0] - r0[0], r3[1] - r0[1], r3[2] - r0[2], r3[3] - r0[3]],
        [r3[0] + r1[0], r3[1] + r1[1], r3[2] + r1[2], r3[3] + r1[3]],
        [r3[0] - r1[0], r3[1] - r1[1], r3[2] - r1[2], r3[3] - r1[3]],
        [r2[0], r2[1], r2[2], r2[3]],
        [r3[0] - r2[0], r3[1] - r2[1], r3[2] - r2[2], r3[3] - r2[3]],
    ];
    for plane in &planes {
        let x = if plane[0] >= 0.0 { max[0] } else { min[0] };
        let y = if plane[1] >= 0.0 { max[1] } else { min[1] };
        let z = if plane[2] >= 0.0 { max[2] } else { min[2] };
        if plane[0] * x + plane[1] * y + plane[2] * z + plane[3] < 0.0 {
            return false;
        }
    }
    true
}

pub fn gpu_mesh_stats(mesh: &GpuChunkMesh) -> (usize, usize) {
    (
        mesh.opaque.triangle_count(),
        mesh.translucent.triangle_count(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_order_change_tracks_move_and_rotation() {
        let base = Camera::look_at([0.0, 2.0, 0.0], [0.0, 2.0, 4.0], 60.0);
        let small = Camera::look_at([0.1, 2.0, 0.0], [0.1, 2.0, 4.0], 60.0);
        let moved = Camera::look_at([0.6, 2.0, 0.0], [0.6, 2.0, 4.0], 60.0);
        let turned = Camera::look_at([0.0, 2.0, 0.0], [1.0, 2.0, 4.0], 60.0);
        assert!(!camera_order_changed(&base, &small));
        assert!(camera_order_changed(&base, &moved));
        assert!(camera_order_changed(&base, &turned));
    }
}
