use crate::camera::Camera;
use crate::mesh::Vertex;
use crate::raymarch::RaymarchWorld;
use crate::voxel::{GpuChunkMesh, GpuMesh, sort_translucent_indices};
use bytemuck::{Pod, Zeroable};
use mcseedr_core::{AtlasAnimation, AtlasImage};
use std::collections::{HashMap, HashSet, VecDeque};
use std::num::NonZeroU64;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wgpu::util::DeviceExt;

const CHUNK_SLOT_BYTES: u64 = 256;
const CHUNK_RISE_SECONDS: f32 = 0.6;
const CHUNK_LEAVE_SECONDS: f32 = 0.22;
const LOD_FADE_SECONDS: f32 = 0.35;
const INITIAL_CHUNK_SLOTS: usize = 512;
const MSAA_SAMPLES: u32 = 4;
const SHADOW_SIZE: u32 = 2048;
const SHADOW_TILE: u32 = 1024;
const SHADOW_CASCADES: usize = 3;
const SHADOW_SLOT_BYTES: u64 = 256;
const MAX_SCENE_PIXELS: u64 = 2560 * 1440;
const RAYMARCH_SCALE: f32 = 0.75;
const WATER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const MAX_UPLOADS_PER_FRAME: usize = 64;
const UPLOAD_FRAME_BUDGET: Duration = Duration::from_millis(4);
const RESORT_MOVE_DISTANCE: f64 = 0.25;
const RESORT_ROTATE_COS: f64 = 0.9986;
const RESORT_INTERVAL: Duration = Duration::from_millis(120);
pub const CLOUD_CELL_SIZE: f32 = 12.0;
pub const CLOUD_THICKNESS: f32 = 4.0;
pub const CLOUD_TICKS_PER_CELL: f32 = 400.0;
pub const CLOUD_BLOCKS_PER_SECOND: f32 = CLOUD_CELL_SIZE * 20.0 / CLOUD_TICKS_PER_CELL;
pub const CLOUD_Z_OFFSET: f32 = 3.96;
pub const CLOUD_FOG_END: f32 = 2048.0;
pub const CLOUD_ALPHA_THRESHOLD: f32 = 10.0 / 255.0;
pub const CLOUD_RANGE_CHUNKS: f32 = 128.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    camera_rel: [f32; 4],
    fog_color: [f32; 4],
    params: [f32; 4],
    sky_top: [f32; 4],
    sky_bottom: [f32; 4],
    sky_cam: [f32; 4],
    sky_right: [f32; 4],
    sky_up: [f32; 4],
    env: [f32; 4],
    env2: [f32; 4],
    env3: [f32; 4],
    sun_data: [f32; 4],
    sun_data2: [f32; 4],
    layer_data: [f32; 4],
    flash_data: [f32; 4],
    sunrise_data: [f32; 4],
    cloud_data: [f32; 4],
    cloud_params: [f32; 4],
    cloud_offset: [f32; 4],
    star_data: [f32; 4],
    sky_extra: [f32; 4],
    eye_pos: [f32; 4],
    atlas_layout: [f32; 4],
    effects: [f32; 4],
    shadow_mats: [[[f32; 4]; 4]; 3],
    shadow_params: [f32; 4],
    light_data: [f32; 4],
    particle_data: [f32; 4],
    water_a: [f32; 4],
    water_b: [f32; 4],
    water_c: [f32; 4],
    water_tint: [f32; 4],
    water_fog: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CloudVertex {
    data: [f32; 4],
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CloudMeshKey {
    base_x: i32,
    base_z: i32,
    slab: u8,
    mask_generation: u64,
}

struct CloudMesh {
    buffer: wgpu::Buffer,
    vertices: u32,
}

fn cloud_mask_from_detail(detail: Option<&mcseedr_core::DetailTexture>) -> (Vec<bool>, [u32; 2]) {
    let Some(detail) = detail else {
        return (Vec::new(), [0, 0]);
    };
    let width = detail.width;
    let height = detail.height;
    if width == 0 || height == 0 || detail.rgba.len() < (width as usize) * (height as usize) * 4 {
        return (Vec::new(), [0, 0]);
    }
    let min_alpha = (CLOUD_ALPHA_THRESHOLD * 255.0).round() as u8;
    let count = (width as usize) * (height as usize);
    let mask = detail.rgba[..count * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[3] >= min_alpha)
        .collect();
    (mask, [width, height])
}

fn build_cloud_vertices(
    mask: &[bool],
    dims: [u32; 2],
    base_x: i32,
    base_z: i32,
    slab: u8,
    radius: i32,
) -> Vec<CloudVertex> {
    if dims[0] == 0 || dims[1] == 0 {
        return Vec::new();
    }
    let width = dims[0] as i32;
    let height = dims[1] as i32;
    if mask.len() < dims[0] as usize * dims[1] as usize {
        return Vec::new();
    }
    let occupied = |x: i32, z: i32| -> bool {
        let ix = x.rem_euclid(width) as usize;
        let iz = z.rem_euclid(height) as usize;
        mask[ix + iz * width as usize]
    };
    const CORNERS: [[[f32; 3]; 4]; 6] = [
        [
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
        ],
        [
            [0.0, 1.0, 0.0],
            [0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
            [1.0, 1.0, 0.0],
        ],
        [
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
        ],
        [
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 0.0, 1.0],
        ],
        [
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
        ],
        [
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 1.0, 1.0],
            [1.0, 0.0, 1.0],
        ],
    ];
    const SHADES: [f32; 6] = [0.7, 1.0, 0.8, 0.8, 0.9, 0.9];
    const ORDER: [usize; 6] = [0, 1, 2, 0, 2, 3];
    let mut vertices = Vec::new();
    let radius_sq = radius * radius;
    for offset_x in -radius..=radius {
        for offset_z in -radius..=radius {
            if offset_x * offset_x + offset_z * offset_z > radius_sq {
                continue;
            }
            let cell_x = base_x + offset_x;
            let cell_z = base_z + offset_z;
            if !occupied(cell_x, cell_z) {
                continue;
            }
            let north_empty = !occupied(cell_x, cell_z - 1);
            let south_empty = !occupied(cell_x, cell_z + 1);
            let west_empty = !occupied(cell_x - 1, cell_z);
            let east_empty = !occupied(cell_x + 1, cell_z);
            let mut emit = [false; 6];
            if slab != 0 {
                emit[1] = true;
            }
            if slab != 1 {
                emit[0] = true;
            }
            if north_empty && offset_z > 0 {
                emit[2] = true;
            }
            if south_empty && offset_z < 0 {
                emit[3] = true;
            }
            if west_empty && offset_x > 0 {
                emit[4] = true;
            }
            if east_empty && offset_x < 0 {
                emit[5] = true;
            }
            if offset_x.abs() <= 1 && offset_z.abs() <= 1 {
                emit = [true; 6];
            }
            for (face, corners) in CORNERS.iter().enumerate() {
                if !emit[face] {
                    continue;
                }
                for index in ORDER {
                    let corner = corners[index];
                    vertices.push(CloudVertex {
                        data: [
                            (offset_x as f32 + corner[0]) * CLOUD_CELL_SIZE,
                            corner[1] * CLOUD_THICKNESS,
                            (offset_z as f32 + corner[2]) * CLOUD_CELL_SIZE,
                            SHADES[face],
                        ],
                    });
                }
            }
        }
    }
    vertices
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostUniform {
    params: [f32; 4],
    flags: [f32; 4],
    texel: [f32; 4],
    inv_view_proj: [[f32; 4]; 4],
    extra: [f32; 4],
    view_proj: [[f32; 4]; 4],
    camera: [f32; 4],
    sky: [f32; 4],
    water_a: [f32; 4],
    water_b: [f32; 4],
    water_c: [f32; 4],
    water_fog: [f32; 4],
    sky_low: [f32; 4],
    sun: [f32; 4],
    moon: [f32; 4],
    water_tint: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShadowUniform {
    view_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RaymarchUniform {
    inv_view_proj: [[f32; 4]; 4],
    prev_view_proj: [[f32; 4]; 4],
    grid_origin: [f32; 4],
    grid_size: [u32; 4],
    brick_dims: [u32; 4],
    prev_anchor_delta: [f32; 4],
    params: [f32; 4],
    params2: [f32; 4],
    far_levels: [[i32; 4]; crate::raymarch::FAR_LEVELS],
    far_bases: [[u32; 4]; crate::raymarch::FAR_LEVELS],
    far_tile_base: [u32; 4],
    far_params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ChunkUniform {
    offset: [f32; 4],
    anim: [f32; 4],
}

const SCENE_SHADER: &str = r#"
struct Globals {
    view_proj: mat4x4<f32>,
    camera_rel: vec4<f32>,
    fog_color: vec4<f32>,
    params: vec4<f32>,
    sky_top: vec4<f32>,
    sky_bottom: vec4<f32>,
    sky_cam: vec4<f32>,
    sky_right: vec4<f32>,
    sky_up: vec4<f32>,
    env: vec4<f32>,
    env2: vec4<f32>,
    env3: vec4<f32>,
    sun_data: vec4<f32>,
    sun_data2: vec4<f32>,
    layer_data: vec4<f32>,
    flash_data: vec4<f32>,
    sunrise_data: vec4<f32>,
    cloud_data: vec4<f32>,
    cloud_params: vec4<f32>,
    cloud_offset: vec4<f32>,
    star_data: vec4<f32>,
    sky_extra: vec4<f32>,
    eye_pos: vec4<f32>,
    atlas_layout: vec4<f32>,
    effects: vec4<f32>,
    shadow_mats: array<mat4x4<f32>, 3>,
    shadow_params: vec4<f32>,
    light_data: vec4<f32>,
    particle_data: vec4<f32>,
    water_a: vec4<f32>,
    water_b: vec4<f32>,
    water_c: vec4<f32>,
    water_tint: vec4<f32>,
    water_fog: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;

struct ChunkU {
    offset: vec4<f32>,
    anim: vec4<f32>,
};

@group(1) @binding(0) var<uniform> chunk: ChunkU;

@group(2) @binding(0) var atlas_texture: texture_2d<f32>;
@group(2) @binding(1) var atlas_sampler: sampler;
@group(2) @binding(2) var end_sky_texture: texture_2d<f32>;
@group(2) @binding(3) var end_sky_sampler: sampler;
@group(2) @binding(4) var fx_texture: texture_2d<f32>;
@group(2) @binding(6) var cloud_texture: texture_2d<f32>;
@group(2) @binding(7) var cloud_sampler: sampler;
@group(2) @binding(8) var celestial_texture: texture_2d<f32>;
@group(2) @binding(5) var fx_sampler: sampler;
@group(2) @binding(9) var shadow_texture: texture_depth_2d;
@group(2) @binding(10) var shadow_sampler: sampler_comparison;
@group(2) @binding(11) var star_texture: texture_2d<f32>;

struct VoxelOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) rel: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) anim: f32,
    @location(4) light: f32,
    @location(5) glow: f32,
    @location(6) settle: f32,
    @location(7) fade: f32,
    @location(8) near: f32,
    @location(9) attrs: vec4<f32>,
    @location(10) flow: vec4<f32>,
};

fn rotate_x_pivot(p: vec3<f32>, pivot: vec3<f32>, a: f32) -> vec3<f32> {
    let d = p - pivot;
    let s = sin(a);
    let c = cos(a);
    return pivot + vec3<f32>(d.x, d.y * c - d.z * s, d.y * s + d.z * c);
}

fn rotate_y_pivot(p: vec3<f32>, pivot: vec3<f32>, a: f32) -> vec3<f32> {
    let d = p - pivot;
    let s = sin(a);
    let c = cos(a);
    return vec3<f32>(d.x * c + d.z * s, d.y, -d.x * s + d.z * c) + pivot;
}

fn rotate_z_pivot(p: vec3<f32>, pivot: vec3<f32>, a: f32) -> vec3<f32> {
    let d = p - pivot;
    let s = sin(a);
    let c = cos(a);
    return pivot + vec3<f32>(d.x * c - d.y * s, d.x * s + d.y * c, d.z);
}

fn rotate_axis_pivot(p: vec3<f32>, pivot: vec3<f32>, axis: vec3<f32>, a: f32) -> vec3<f32> {
    let d = p - pivot;
    let s = sin(a);
    let c = cos(a);
    let k = normalize(axis);
    return pivot + d * c + cross(k, d) * s + k * dot(k, d) * (1.0 - c);
}

fn voxel_vertex(
    position: vec3<f32>,
    color: vec4<f32>,
    uv: vec2<f32>,
    anim: f32,
    light: f32,
    glow: f32,
    anim_pivot: vec3<f32>,
    anim_parent: vec3<f32>,
    anim_entity: vec4<f32>,
    anim_params: vec4<f32>,
    entity: bool,
) -> VoxelOut {
    var world = chunk.offset.xyz + position;
    let settle = clamp(chunk.anim.x, 0.0, 1.0);
    let leave = clamp(chunk.anim.y, 0.0, 1.0);
    let center = vec3<f32>(chunk.offset.x + 8.0, globals.camera_rel.y, chunk.offset.z + 8.0);
    let dist = length(center - globals.camera_rel.xyz);
    let near = 1.0 - smoothstep(20.0, 120.0, dist);
    if (settle < 0.999) {
        let ease = settle * settle * settle * (settle * (settle * 6.0 - 15.0) + 10.0);
        let rise = mix(0.5, 3.6, near);
        world.y -= (1.0 - ease) * rise;
    }
    let animate = globals.params.w > 0.5;
    if (animate) {
        let t = globals.params.z;
        let age = t * 20.0;
        let pivot = anim_pivot + chunk.offset.xyz;
        let parent = anim_parent + chunk.offset.xyz;
        if (entity && anim_entity.x > 0.5) {
            let role = anim_entity.x;
            let phase = anim_entity.y;
            let walk_amp = anim_params.x;
            let walk_freq = anim_params.y;
            let idle_amp = anim_params.z;
            let idle_freq = anim_params.w;
            let pulse = cos(t * walk_freq + phase);
            let s = sin(t * idle_freq + phase);
            let c = cos(t * idle_freq + phase);
            var r = vec3<f32>(0.0);
            if (role < 1.5) {
                r.x = idle_amp * 0.22 * sin(t * idle_freq * 1.7 + phase * 0.7) + walk_amp * cos(t * walk_freq * 2.0 + phase);
                r.y = idle_amp * s;
            } else if (role < 2.5) {
                r.x = walk_amp * cos(t * walk_freq * 2.0 + phase);
                r.z = idle_amp * s;
            } else if (role < 3.5) {
                r.x = walk_amp * pulse;
            } else if (role < 4.5) {
                r.x = walk_amp * pulse;
                r.z = idle_amp * s;
            } else if (role < 5.5) {
                r.y = 0.08 * idle_amp * c;
                r.z = idle_amp * c;
            } else if (role < 6.5) {
                r.z = idle_amp * c;
            } else if (role < 7.5) {
                r.x = idle_amp * 0.35 * c;
                r.y = idle_amp * s;
            } else if (role < 8.5) {
                r.x = idle_amp * s;
                r.z = idle_amp * 0.55 * cos(t * idle_freq * 0.85 + phase * 1.3);
            } else if (role < 9.5) {
                r.z = idle_amp * s;
            } else if (role < 10.5) {
                r.x = idle_amp * 0.4 * s + walk_amp * pulse;
                r.y = idle_amp * 0.35 * s;
            } else if (role < 11.5) {
                r.x = idle_amp * s;
                r.y = idle_amp * 0.5 * c;
                r.z = idle_amp * c;
            } else if (role < 12.5) {
                r.x = idle_amp * 0.65 * s;
                r.y = idle_amp * c;
            }
            if (r.x != 0.0) {
                world = rotate_x_pivot(world, pivot, r.x);
            }
            if (r.y != 0.0) {
                world = rotate_y_pivot(world, pivot, r.y);
            }
            if (r.z != 0.0) {
                world = rotate_z_pivot(world, pivot, r.z);
            }
        } else if (anim > 26.9 && anim < 35.5) {
            let idx = anim - 27.0;
            let a = -(0.2 * sin(age * 0.3 + idx) + 0.4);
            world = rotate_x_pivot(world, pivot, a);
        } else if (anim > 35.5 && anim < 44.5) {
            let idx = anim - 36.0;
            let phase = idx * 0.785398163;
            let axis = vec3<f32>(-sin(phase), 0.0, cos(phase));
            let a = abs(sin(age * 0.2)) * 0.785398163;
            world = rotate_axis_pivot(world, pivot, axis, a);
        } else if (anim > 25.5 && anim < 26.35) {
            let f = age * 7.448451 * 0.017453292;
            let a = select(-1.0, 1.0, anim >= 26.2) * cos(f) * 16.0 * 0.017453292;
            let is_tip = abs(anim - 26.1) < 0.05 || abs(anim - 26.3) < 0.05;
            if (is_tip) {
                world = rotate_z_pivot(world, parent, a);
            }
            world = rotate_z_pivot(world, pivot, a);
        } else if (anim > 26.35 && anim < 26.6) {
            let f = age * 7.448451 * 0.017453292;
            let a = (5.0 + cos(f * 2.0) * 5.0) * 0.017453292;
            if (anim > 26.45) {
                world = rotate_x_pivot(world, parent, a);
            }
            world = rotate_x_pivot(world, pivot, a);
        }
        let top = fract(position.y);
        if (anim > 0.5 && anim < 1.5) {
            world.x += sin(t * 1.7 + world.x * 0.45 + world.z * 0.3) * 0.075 * top;
            world.z += cos(t * 1.3 + world.z * 0.5 + world.x * 0.25) * 0.055 * top;
        } else if (anim > 1.5 && anim < 2.5) {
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
            let peek = 0.5 + 0.5 * sin(t * 2.0);
            let f = (0.5 + peek) * 3.14159265;
            let lid = (1.0 - sin(f)) * 0.5;
            world.y += lid;
            if (peek > 0.3) {
                let a = sin(f) * sin(f) * sin(f) * sin(f) * 3.14159265 * 0.125;
                world = rotate_y_pivot(world, pivot + vec3<f32>(0.0, lid, 0.0), a);
            }
        } else if (anim > 22.5 && anim < 23.5) {
            let phase = select(0.0, 3.14159265, world.x > 0.0);
            let swing = sin(t * 4.8 + phase);
            world.z += swing * 0.10 * top;
            world.y += max(swing, 0.0) * 0.04 * top;
        } else if (anim > 23.5 && anim < 24.5) {
            world.y -= 0.06;
            world.z += sin(t * 1.5 + world.x * 0.8) * 0.015;
        }
    }
    var out: VoxelOut;
    out.clip = globals.view_proj * vec4<f32>(world, 1.0);
    out.color = vec4<f32>(color.rgb, color.a);
    out.rel = world;
    out.uv = uv;
    out.anim = anim;
    let sky_level = clamp(light * globals.light_data.x, 0.0, 1.0);
    let block_level = clamp(glow, 0.0, 1.0);
    out.light = sky_level / (4.0 - 3.0 * sky_level);
    out.glow = block_level / (4.0 - 3.0 * block_level);
    out.settle = settle;
    out.fade = mix(1.0, clamp(settle / 0.7, 0.0, 1.0), 1.0 - near) * leave * clamp(chunk.anim.z, 0.0, 1.0);
    out.near = near;
    out.attrs = vec4<f32>(0.0);
    out.flow = vec4<f32>(0.0);
    return out;
}

@vertex
fn vs_voxel(
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) anim: f32,
    @location(4) light: f32,
    @location(5) glow: f32,
    @location(6) anim_pivot: vec3<f32>,
    @location(7) anim_parent: vec3<f32>,
) -> VoxelOut {
    var world = chunk.offset.xyz + position;
    let settle = clamp(chunk.anim.x, 0.0, 1.0);
    let leave = clamp(chunk.anim.y, 0.0, 1.0);
    let center = vec3<f32>(chunk.offset.x + 8.0, globals.camera_rel.y, chunk.offset.z + 8.0);
    let dist = length(center - globals.camera_rel.xyz);
    let near = 1.0 - smoothstep(20.0, 120.0, dist);
    if (settle < 0.999) {
        let ease = settle * settle * settle * (settle * (settle * 6.0 - 15.0) + 10.0);
        let rise = mix(0.5, 3.6, near);
        world.y -= (1.0 - ease) * rise;
    }
    let animate = globals.params.w > 0.5;
    if (animate) {
        let t = globals.params.z;
        let age = t * 20.0;
        let pivot = anim_pivot + chunk.offset.xyz;
        let parent = anim_parent + chunk.offset.xyz;
        if (anim > 26.9 && anim < 35.5) {
            let idx = anim - 27.0;
            let a = -(0.2 * sin(age * 0.3 + idx) + 0.4);
            world = rotate_x_pivot(world, pivot, a);
        } else if (anim > 35.5 && anim < 44.5) {
            let idx = anim - 36.0;
            let phase = idx * 0.785398163;
            let axis = vec3<f32>(-sin(phase), 0.0, cos(phase));
            let a = abs(sin(age * 0.2)) * 0.785398163;
            world = rotate_axis_pivot(world, pivot, axis, a);
        } else if (anim > 25.5 && anim < 26.35) {
            let f = age * 7.448451 * 0.017453292;
            let a = select(-1.0, 1.0, anim >= 26.2) * cos(f) * 16.0 * 0.017453292;
            let is_tip = abs(anim - 26.1) < 0.05 || abs(anim - 26.3) < 0.05;
            if (is_tip) {
                world = rotate_z_pivot(world, parent, a);
            }
            world = rotate_z_pivot(world, pivot, a);
        } else if (anim > 26.35 && anim < 26.6) {
            let f = age * 7.448451 * 0.017453292;
            let a = (5.0 + cos(f * 2.0) * 5.0) * 0.017453292;
            if (anim > 26.45) {
                world = rotate_x_pivot(world, parent, a);
            }
            world = rotate_x_pivot(world, pivot, a);
        }
        let top = fract(position.y);
        if (anim > 0.5 && anim < 1.5) {
            world.x += sin(t * 1.7 + world.x * 0.45 + world.z * 0.3) * 0.075 * top;
            world.z += cos(t * 1.3 + world.z * 0.5 + world.x * 0.25) * 0.055 * top;
        } else if (anim > 1.5 && anim < 2.5) {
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
            let peek = 0.5 + 0.5 * sin(t * 2.0);
            let f = (0.5 + peek) * 3.14159265;
            let lid = (1.0 - sin(f)) * 0.5;
            world.y += lid;
            if (peek > 0.3) {
                let a = sin(f) * sin(f) * sin(f) * sin(f) * 3.14159265 * 0.125;
                world = rotate_y_pivot(world, pivot + vec3<f32>(0.0, lid, 0.0), a);
            }
        } else if (anim > 22.5 && anim < 23.5) {
            let phase = select(0.0, 3.14159265, world.x > 0.0);
            let swing = sin(t * 4.8 + phase);
            world.z += swing * 0.10 * top;
            world.y += max(swing, 0.0) * 0.04 * top;
        } else if (anim > 23.5 && anim < 24.5) {
            world.y -= 0.06;
            world.z += sin(t * 1.5 + world.x * 0.8) * 0.015;
        }
    }
    var out: VoxelOut;
    out.clip = globals.view_proj * vec4<f32>(world, 1.0);
    out.color = vec4<f32>(color.rgb, color.a);
    out.rel = world;
    out.uv = uv;
    out.anim = anim;
    let sky_level = clamp(light * globals.light_data.x, 0.0, 1.0);
    let block_level = clamp(glow, 0.0, 1.0);
    out.light = sky_level / (4.0 - 3.0 * sky_level);
    out.glow = block_level / (4.0 - 3.0 * block_level);
    out.settle = settle;
    out.fade = mix(1.0, clamp(settle / 0.7, 0.0, 1.0), 1.0 - near) * leave * clamp(chunk.anim.z, 0.0, 1.0);
    out.near = near;
    out.attrs = vec4<f32>(0.0);
    out.flow = vec4<f32>(0.0);
    return out;
}

@vertex
fn vs_voxel_entity(
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) anim: f32,
    @location(4) light: f32,
    @location(5) glow: f32,
    @location(6) anim_pivot: vec3<f32>,
    @location(7) anim_parent: vec3<f32>,
    @location(8) anim_entity: vec4<f32>,
    @location(9) anim_params: vec4<f32>,
) -> VoxelOut {
    return voxel_vertex(position, color, uv, anim, light, glow, anim_pivot, anim_parent, anim_entity, anim_params, true);
}

fn bayer4(pos: vec2<f32>) -> f32 {
    let x = i32(floor(pos.x)) & 3;
    let y = i32(floor(pos.y)) & 3;
    var thresholds = array<f32, 16>(
        0.0, 8.0, 2.0, 10.0,
        12.0, 4.0, 14.0, 6.0,
        3.0, 11.0, 1.0, 9.0,
        15.0, 7.0, 13.0, 5.0,
    );
    return (thresholds[y * 4 + x] + 0.5) / 16.0;
}

fn shadow_cascade(cascade: i32, rel: vec3<f32>, radius: f32) -> f32 {
    let p = globals.shadow_mats[cascade] * vec4<f32>(rel, 1.0);
    if (p.x < -1.0 || p.x > 1.0 || p.y < -1.0 || p.y > 1.0 || p.z <= 0.0 || p.z >= 1.0) {
        return 1.0;
    }
    let uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    let tile = vec2<f32>(f32(cascade - (cascade / 2) * 2), f32(cascade / 2)) * 0.5;
    let edge = 2.0 / 1024.0;
    let base = tile + clamp(uv, vec2<f32>(edge), vec2<f32>(1.0 - edge)) * 0.5;
    let ref_depth = p.z - globals.shadow_params.w;
    var sum = 0.0;
    for (var dy = -2; dy <= 2; dy = dy + 1) {
        for (var dx = -2; dx <= 2; dx = dx + 1) {
            let coord = base + vec2<f32>(f32(dx), f32(dy)) * (0.5 / 1024.0) * radius;
            sum = sum + textureSampleCompareLevel(shadow_texture, shadow_sampler, coord, ref_depth);
        }
    }
    return sum / 25.0;
}

fn shadow_visibility(rel: vec3<f32>, view_dist: f32) -> f32 {
    if (globals.shadow_params.x < 0.5) {
        return 1.0;
    }
    let split1 = globals.shadow_params.y;
    let split2 = globals.shadow_params.z;
    let band1 = max(0.75, split1 * 0.04);
    let band2 = max(0.75, split2 * 0.04);
    let radius = mix(0.8, 1.55, clamp(view_dist / 180.0, 0.0, 1.0));
    if (view_dist <= split1 - band1) {
        return shadow_cascade(0, rel, radius);
    }
    if (view_dist >= split1 + band1 && view_dist <= split2 - band2) {
        return shadow_cascade(1, rel, radius);
    }
    if (view_dist >= split2 + band2) {
        return shadow_cascade(2, rel, radius);
    }
    if (view_dist < split2) {
        let t = smoothstep(split1 - band1, split1 + band1, view_dist);
        return mix(shadow_cascade(0, rel, radius), shadow_cascade(1, rel, radius), t);
    }
    let t = smoothstep(split2 - band2, split2 + band2, view_dist);
    return mix(shadow_cascade(1, rel, radius), shadow_cascade(2, rel, radius), t);
}

fn face_normal(ddx: vec3<f32>, ddy: vec3<f32>, view: vec3<f32>) -> vec3<f32> {
    var n = cross(ddx, ddy);
    let len = length(n);
    if (len < 1e-8) {
        return vec3<f32>(0.0, 1.0, 0.0);
    }
    n = n / len;
    if (dot(n, view) < 0.0) {
        n = -n;
    }
    return n;
}

@fragment
fn fs_voxel(in: VoxelOut) -> @location(0) vec4<f32> {
    let tex = textureSampleLevel(atlas_texture, atlas_sampler, in.uv, 0.0);
    let alpha = tex.a * in.color.a;
    if (alpha < 0.5) {
        discard;
    }
    if (in.fade < 0.999 && bayer4(in.clip.xy) >= in.fade) {
        discard;
    }
    var base = tex.rgb * in.color.rgb;
    if (in.settle < 0.999) {
        let hi = (1.0 - in.settle) * (1.0 - in.settle);
        let amount = hi * mix(0.25, 0.95, in.near);
        base = mix(base, base * 1.16 + vec3<f32>(0.02, 0.07, 0.06), amount);
    }
    if (globals.params.w > 0.5) {
        let t = globals.params.z;
        if (in.anim > 2.5 && in.anim < 3.5) {
            let flow = 0.5 + 0.5 * sin(t * 2.4 + in.rel.x * 0.9 + in.rel.z * 0.7 + in.rel.y * 0.6);
            let ripple = 0.92 + 0.10 * sin(t * 3.1 + in.rel.x * 0.8 + in.rel.z * 0.6);
            base = base * ripple * (0.78 + 0.34 * flow) + vec3<f32>(0.07 + 0.09 * flow, 0.022 + 0.03 * flow, 0.0);
        } else if (in.anim > 0.5 && in.anim < 1.5) {
            let breeze = 0.96 + 0.04 * sin(t * 1.9 + in.rel.x * 0.35 + in.rel.z * 0.4);
            base = base * breeze;
        }
    }
    let sky_tint = clamp(globals.light_data.yzw, vec3<f32>(0.0), vec3<f32>(1.0));
    let light_gamma = mix(0.4, 1.0, smoothstep(0.98, 1.0, globals.light_data.x));
    let sky_base = clamp((vec3<f32>(0.039, 0.039, 0.039) + vec3<f32>(in.light)) * sky_tint, vec3<f32>(0.0), vec3<f32>(1.0));
    let raw_glow = clamp(in.glow, 0.0, 1.0);
    let glow_curve = raw_glow / (4.0 - 3.0 * raw_glow);
    let block_light = clamp(vec3<f32>(1.0, 0.92, 0.78) * glow_curve, vec3<f32>(0.0), vec3<f32>(1.0));
    if (globals.env.z > 0.5 && globals.env.z < 1.5) {
        base = base * clamp(max(sky_base + block_light, vec3<f32>(0.34, 0.15, 0.11)), vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (globals.effects.x > 0.5) {
        let view = normalize(globals.camera_rel.xyz - in.rel);
        let n = face_normal(dpdx(in.rel), dpdy(in.rel), view);
        let day = clamp(globals.sun_data.w, 0.0, 1.0);
        let sun_dir = normalize(globals.sun_data.xyz + vec3<f32>(1e-5, 0.0, 0.0));
        let moon_dir = normalize(globals.sun_data2.xyz + vec3<f32>(1e-5, 0.0, 0.0));
        let sun = max(dot(n, sun_dir), 0.0) * day;
        let moon = max(dot(n, moon_dir), 0.0) * (1.0 - day);
        let hemi = n.y * 0.5 + 0.5;
        var directional = 0.84 + 0.16 * sun + 0.10 * moon + 0.08 * hemi;
        var vis = 1.0;
        if (globals.shadow_params.x > 0.5) {
            let view_dist = length(globals.camera_rel.xyz - in.rel);
            vis = shadow_visibility(in.rel, view_dist);
            let sky_light_level = clamp(globals.light_data.x, 0.0, 1.0);
            let shade_floor = mix(0.60, 0.72, sky_light_level);
            directional = directional * mix(shade_floor, 1.0, vis);
        }
        let warm = vec3<f32>(1.03, 1.0, 0.95);
        let cool = vec3<f32>(0.82, 0.89, 1.06);
        var tint = mix(cool, warm, clamp(sun * 1.15 + 0.1 * day + 0.1, 0.0, 1.0));
        if (globals.shadow_params.x > 0.5) {
            let sky_light_tint = clamp(globals.light_data.yzw, vec3<f32>(0.0), vec3<f32>(1.0));
            let shaded_tint = cool * mix(vec3<f32>(1.0), sky_light_tint, 0.65);
            tint = mix(shaded_tint, tint, vis);
        }
        let sky_light = clamp(sky_base * directional * tint, vec3<f32>(0.0), vec3<f32>(1.0));
        base = base * pow(clamp(sky_light + block_light * 1.05, vec3<f32>(0.0), vec3<f32>(1.25)), vec3<f32>(light_gamma));
        if (in.anim > 1.5 && in.anim < 2.5) {
            let light_dir = normalize(sun_dir + view);
            let ndv = clamp(dot(n, view), 0.0, 1.0);
            let spec = pow(max(dot(n, light_dir), 0.0), 128.0) * day * 0.9;
            let fresnel = pow(1.0 - ndv, 4.0);
            base = mix(base, globals.sky_top.rgb, fresnel * 0.35);
            base = base * mix(vec3<f32>(0.72, 0.86, 0.98), vec3<f32>(1.0), ndv);
            base = base + vec3<f32>(1.0, 0.95, 0.82) * spec;
        }
    } else {
        base = base * pow(clamp(sky_base + block_light, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(light_gamma));
    }
    let delta = in.rel - globals.camera_rel.xyz;
    let dist = select(length(delta), dot(delta, globals.sky_cam.xyz), globals.sky_extra.w > 0.5);
    let span = max(globals.params.y - globals.params.x, 0.001);
    let t = clamp((dist - globals.params.x) / span, 0.0, 1.0);
    let underwater = globals.fog_color.a > 0.5;
    let fog = select(t * t, clamp(t * 1.8, 0.0, 1.0), underwater);
    let fog_rgb = globals.fog_color.rgb;
    var lit = mix(base, fog_rgb, fog);
    if (globals.effects.x > 0.5 && !underwater) {
        let dir = normalize(delta + vec3<f32>(1e-5, 0.0, 0.0));
        let sun_dir = normalize(globals.sun_data.xyz + vec3<f32>(1e-5, 0.0, 0.0));
        let day = clamp(globals.sun_data.w, 0.0, 1.0);
        let scatter = max(dot(dir, sun_dir), 0.0) * day;
        let haze = vec3<f32>(1.0, 0.86, 0.68) * (scatter * 0.05 * fog) + globals.sunrise_data.rgb * (globals.sunrise_data.a * 0.06 * fog);
        lit = lit + haze;
    }
    let ndc = vec2<f32>(
        in.clip.x / max(globals.eye_pos.w, 1.0) * 2.0 - 1.0,
        1.0 - in.clip.y / max(globals.sky_up.w, 1.0) * 2.0,
    );
    lit += ambient_particle_colour(ndc, dist) * (1.0 - fog * 0.8);
    lit += weather_colour(ndc, dist, globals.sky_right.w);
    return vec4<f32>(min(lit, vec3<f32>(1.0)), alpha);
}

const PORTAL_COLORS = array<vec3<f32>, 16>(
    vec3<f32>(0.022087, 0.098399, 0.110818),
    vec3<f32>(0.011892, 0.095924, 0.089485),
    vec3<f32>(0.027636, 0.101689, 0.100326),
    vec3<f32>(0.046564, 0.109883, 0.114838),
    vec3<f32>(0.064901, 0.117696, 0.097189),
    vec3<f32>(0.063761, 0.086895, 0.123646),
    vec3<f32>(0.084817, 0.111994, 0.166380),
    vec3<f32>(0.097489, 0.154120, 0.091064),
    vec3<f32>(0.106152, 0.131144, 0.195191),
    vec3<f32>(0.097721, 0.110188, 0.187229),
    vec3<f32>(0.133516, 0.138278, 0.148582),
    vec3<f32>(0.070006, 0.243332, 0.235792),
    vec3<f32>(0.196766, 0.142899, 0.214696),
    vec3<f32>(0.047281, 0.315338, 0.321970),
    vec3<f32>(0.204675, 0.390010, 0.302066),
    vec3<f32>(0.080955, 0.314821, 0.661491),
);

fn portal_projection(clip: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(
        clip.x * 0.5 + clip.w * 0.5,
        clip.y * 0.5 + clip.w * 0.5,
        clip.z,
        clip.w,
    );
}

fn portal_layer_uv(projected: vec4<f32>, layer: f32, game_time: f32) -> vec2<f32> {
    let s = projected.x * 0.5 + projected.w * 0.25;
    let t = projected.y * 0.5 + projected.w * 0.25;
    let w = projected.w;
    let tx = s + (17.0 / layer) * w;
    let ty = t + ((2.0 + layer / 1.5) * (game_time * 1.5)) * w;
    let angle = radians((layer * layer * 4321.0 + layer * 9.0) * 2.0);
    let scale = (4.5 - layer / 4.0) * 2.0;
    let c = cos(angle);
    let s0 = sin(angle);
    let uv = vec2<f32>(
        scale * (tx * c - ty * s0) / max(w, 1e-6),
        scale * (tx * s0 + ty * c) / max(w, 1e-6),
    );
    return fract(uv);
}

@fragment
fn fs_voxel_translucent(in: VoxelOut) -> @location(0) vec4<f32> {
    if (in.fade < 0.999 && bayer4(in.clip.xy) >= in.fade) {
        discard;
    }
    if (in.anim > 49.5) {
        let t = globals.params.z;
        let clock = globals.env3.z;
        let local = fract(in.uv);
        var layer_color = vec4<f32>(0.0);
        if (in.anim < 50.5) {
            let clip = globals.view_proj * vec4<f32>(in.rel, 1.0);
            let projected = portal_projection(clip);
            let sky_uv = projected.xy / vec2<f32>(max(projected.w, 1e-6));
            let sky = textureSampleLevel(end_sky_texture, end_sky_sampler, fract(sky_uv), 0.0);
            var color = sky.rgb * PORTAL_COLORS[0];
            let game_time = clock;
            for (var i = 0u; i < 16u; i = i + 1u) {
                let layer = f32(i + 1u);
                let uv = portal_layer_uv(projected, layer, game_time);
                let tex = textureSampleLevel(fx_texture, fx_sampler, uv, 0.0);
                color = color + tex.rgb * PORTAL_COLORS[i];
            }
            layer_color = vec4<f32>(color, 1.0);
        } else if (in.anim < 51.5) {
            let uv = fract(local * vec2<f32>(2.0, 4.0) + vec2<f32>(0.0, clock * 0.15));
            let tex = textureSampleLevel(atlas_texture, atlas_sampler, atlas_tile_uv(globals.layer_data.x, uv), 0.0);
            layer_color = vec4<f32>(tex.rgb * vec3<f32>(0.55, 0.3, 0.95) * 1.2, 0.72);
        } else if (in.anim < 52.5) {
            let uv = fract(local * vec2<f32>(1.0, 8.0) + vec2<f32>(0.0, clock * 0.3));
            let tex = textureSampleLevel(atlas_texture, atlas_sampler, atlas_tile_uv(globals.layer_data.y, uv), 0.0);
            layer_color = vec4<f32>(tex.rgb * vec3<f32>(0.85, 0.93, 1.0) * 1.4, 0.55);
        } else if (in.anim < 53.5) {
            let smoke_uv = fract(local * 1.5 + vec2<f32>(sin(t * 0.8 + local.y * 6.0) * 0.03, -clock * 0.12));
            let tex = textureSampleLevel(atlas_texture, atlas_sampler, atlas_tile_uv(globals.layer_data.w, smoke_uv), 0.0);
            let fade = sin(local.y * 3.14159) * 0.8;
            layer_color = vec4<f32>(tex.rgb * 0.55, clamp(tex.a * fade, 0.0, 1.0));
        } else {
            let rotated = vec2<f32>(local.x * cos(t * 0.6) - local.y * sin(t * 0.6), local.x * sin(t * 0.6) + local.y * cos(t * 0.6));
            let tex = textureSampleLevel(atlas_texture, atlas_sampler, atlas_tile_uv(globals.layer_data.z, fract(rotated + vec2<f32>(t * 0.05))), 0.0);
            layer_color = vec4<f32>(tex.rgb * vec3<f32>(0.55, 0.9, 1.0) * 1.3, tex.a * 0.7);
        }
        let delta = in.rel - globals.camera_rel.xyz;
        let dist = select(length(delta), dot(delta, globals.sky_cam.xyz), globals.sky_extra.w > 0.5);
        let span = max(globals.params.y - globals.params.x, 0.001);
        let fog_t = clamp((dist - globals.params.x) / span, 0.0, 1.0);
        let underwater = globals.fog_color.a > 0.5;
        let fog_mix = select(fog_t * fog_t, clamp(fog_t * 1.8, 0.0, 1.0), underwater);
        let fog_rgb = globals.fog_color.rgb;
        return vec4<f32>(mix(layer_color.rgb, fog_rgb, fog_mix), layer_color.a);
    }
    let tex = textureSampleLevel(atlas_texture, atlas_sampler, in.uv, 0.0);
    let alpha = tex.a * in.color.a;
    if (alpha < 0.01) {
        discard;
    }
    var base = tex.rgb * in.color.rgb;
    if (in.settle < 0.999) {
        let hi = (1.0 - in.settle) * (1.0 - in.settle);
        let amount = hi * mix(0.25, 0.95, in.near);
        base = mix(base, base * 1.16 + vec3<f32>(0.02, 0.07, 0.06), amount);
    }
    if (globals.params.w > 0.5) {
        let t = globals.params.z;
        if (in.anim > 2.5 && in.anim < 3.5) {
            let flow = 0.5 + 0.5 * sin(t * 2.4 + in.rel.x * 0.9 + in.rel.z * 0.7 + in.rel.y * 0.6);
            let ripple = 0.92 + 0.10 * sin(t * 3.1 + in.rel.x * 0.8 + in.rel.z * 0.6);
            base = base * ripple * (0.78 + 0.34 * flow) + vec3<f32>(0.07 + 0.09 * flow, 0.022 + 0.03 * flow, 0.0);
        } else if (in.anim > 0.5 && in.anim < 1.5) {
            let breeze = 0.96 + 0.04 * sin(t * 1.9 + in.rel.x * 0.35 + in.rel.z * 0.4);
            base = base * breeze;
        }
    }
    let sky_tint = clamp(globals.light_data.yzw, vec3<f32>(0.0), vec3<f32>(1.0));
    let light_gamma = mix(0.4, 1.0, smoothstep(0.98, 1.0, globals.light_data.x));
    let sky_base = clamp((vec3<f32>(0.039, 0.039, 0.039) + vec3<f32>(in.light)) * sky_tint, vec3<f32>(0.0), vec3<f32>(1.0));
    let raw_glow = clamp(in.glow, 0.0, 1.0);
    let glow_curve = raw_glow / (4.0 - 3.0 * raw_glow);
    let block_light = clamp(vec3<f32>(1.0, 0.92, 0.78) * glow_curve, vec3<f32>(0.0), vec3<f32>(1.0));
    if (globals.env.z > 0.5 && globals.env.z < 1.5) {
        base = base * clamp(max(sky_base + block_light, vec3<f32>(0.34, 0.15, 0.11)), vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (globals.effects.x > 0.5) {
        let view = normalize(globals.camera_rel.xyz - in.rel);
        let n = face_normal(dpdx(in.rel), dpdy(in.rel), view);
        let day = clamp(globals.sun_data.w, 0.0, 1.0);
        let sun_dir = normalize(globals.sun_data.xyz + vec3<f32>(1e-5, 0.0, 0.0));
        let moon_dir = normalize(globals.sun_data2.xyz + vec3<f32>(1e-5, 0.0, 0.0));
        let sun = max(dot(n, sun_dir), 0.0) * day;
        let moon = max(dot(n, moon_dir), 0.0) * (1.0 - day);
        let hemi = n.y * 0.5 + 0.5;
        var directional = 0.84 + 0.16 * sun + 0.10 * moon + 0.08 * hemi;
        var vis = 1.0;
        if (globals.shadow_params.x > 0.5) {
            let view_dist = length(globals.camera_rel.xyz - in.rel);
            vis = shadow_visibility(in.rel, view_dist);
            let sky_light_level = clamp(globals.light_data.x, 0.0, 1.0);
            let shade_floor = mix(0.60, 0.72, sky_light_level);
            directional = directional * mix(shade_floor, 1.0, vis);
        }
        let warm = vec3<f32>(1.03, 1.0, 0.95);
        let cool = vec3<f32>(0.82, 0.89, 1.06);
        var tint = mix(cool, warm, clamp(sun * 1.15 + 0.1 * day + 0.1, 0.0, 1.0));
        if (globals.shadow_params.x > 0.5) {
            let sky_light_tint = clamp(globals.light_data.yzw, vec3<f32>(0.0), vec3<f32>(1.0));
            let shaded_tint = cool * mix(vec3<f32>(1.0), sky_light_tint, 0.65);
            tint = mix(shaded_tint, tint, vis);
        }
        let sky_light = clamp(sky_base * directional * tint, vec3<f32>(0.0), vec3<f32>(1.0));
        base = base * pow(clamp(sky_light + block_light * 1.05, vec3<f32>(0.0), vec3<f32>(1.25)), vec3<f32>(light_gamma));
        if (in.anim > 1.5 && in.anim < 2.5) {
            let light_dir = normalize(sun_dir + view);
            let ndv = clamp(dot(n, view), 0.0, 1.0);
            let spec = pow(max(dot(n, light_dir), 0.0), 128.0) * day * 0.9;
            let fresnel = pow(1.0 - ndv, 4.0);
            base = mix(base, globals.sky_top.rgb, fresnel * 0.35);
            base = base * mix(vec3<f32>(0.72, 0.86, 0.98), vec3<f32>(1.0), ndv);
            base = base + vec3<f32>(1.0, 0.95, 0.82) * spec;
        }
    } else {
        base = base * pow(clamp(sky_base + block_light, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(light_gamma));
    }
    let delta = in.rel - globals.camera_rel.xyz;
    let dist = select(length(delta), dot(delta, globals.sky_cam.xyz), globals.sky_extra.w > 0.5);
    let span = max(globals.params.y - globals.params.x, 0.001);
    let t = clamp((dist - globals.params.x) / span, 0.0, 1.0);
    let underwater = globals.fog_color.a > 0.5;
    let fog = select(t * t, clamp(t * 1.8, 0.0, 1.0), underwater);
    let fog_rgb = globals.fog_color.rgb;
    var lit = mix(base, fog_rgb, fog);
    if (globals.effects.x > 0.5 && !underwater) {
        let dir = normalize(delta + vec3<f32>(1e-5, 0.0, 0.0));
        let sun_dir = normalize(globals.sun_data.xyz + vec3<f32>(1e-5, 0.0, 0.0));
        let day = clamp(globals.sun_data.w, 0.0, 1.0);
        let scatter = max(dot(dir, sun_dir), 0.0) * day;
        let haze = vec3<f32>(1.0, 0.86, 0.68) * (scatter * 0.05 * fog) + globals.sunrise_data.rgb * (globals.sunrise_data.a * 0.06 * fog);
        lit = lit + haze;
    }
    let ndc = vec2<f32>(
        in.clip.x / max(globals.eye_pos.w, 1.0) * 2.0 - 1.0,
        1.0 - in.clip.y / max(globals.sky_up.w, 1.0) * 2.0,
    );
    lit += ambient_particle_colour(ndc, dist) * (1.0 - fog * 0.8);
    lit += weather_colour(ndc, dist, globals.sky_right.w);
    return vec4<f32>(min(lit, vec3<f32>(1.0)), alpha);
}

@vertex
fn vs_water(
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) anim: f32,
    @location(4) light: f32,
    @location(5) glow: f32,
    @location(6) anim_pivot: vec3<f32>,
    @location(7) anim_parent: vec3<f32>,
) -> VoxelOut {
    var world = chunk.offset.xyz + position;
    let attrs = vec4<f32>(anim_pivot.xyz, anim_parent.x);
    if (chunk.anim.w > 0.5) {
        world = water_displace(world, attrs, globals.water_a, globals.water_b, globals.env.y);
    }
    let settle = clamp(chunk.anim.x, 0.0, 1.0);
    let leave = clamp(chunk.anim.y, 0.0, 1.0);
    let center = vec3<f32>(chunk.offset.x + 8.0, globals.camera_rel.y, chunk.offset.z + 8.0);
    let dist = length(center - globals.camera_rel.xyz);
    let near = 1.0 - smoothstep(20.0, 120.0, dist);
    if (settle < 0.999) {
        let ease = settle * settle * settle * (settle * (settle * 6.0 - 15.0) + 10.0);
        world.y -= (1.0 - ease) * mix(0.5, 3.6, near);
    }
    var out: VoxelOut;
    out.clip = globals.view_proj * vec4<f32>(world, 1.0);
    out.color = color;
    out.rel = world;
    out.uv = uv;
    out.anim = anim;
    let sky_level = clamp(light * globals.light_data.x, 0.0, 1.0);
    let block_level = clamp(glow, 0.0, 1.0);
    out.light = sky_level / (4.0 - 3.0 * sky_level);
    out.glow = block_level / (4.0 - 3.0 * block_level);
    out.settle = settle;
    out.fade = mix(1.0, clamp(settle / 0.7, 0.0, 1.0), 1.0 - near) * leave * clamp(chunk.anim.z, 0.0, 1.0);
    out.near = near;
    out.attrs = attrs;
    out.flow = vec4<f32>(anim_parent.x, 0.0, 0.0, 0.0);
    return out;
}

struct WaterOut {
    @location(0) base: vec4<f32>,
    @location(1) geom: vec4<f32>,
};

@fragment
fn fs_water_surface(in: VoxelOut) -> WaterOut {
    if (in.fade < 0.999 && bayer4(in.clip.xy) >= in.fade) {
        discard;
    }
    if (in.anim <= 1.5 || in.anim >= 2.5) {
        discard;
    }
    let tex = textureSampleLevel(atlas_texture, atlas_sampler, in.uv, 0.0);
    let alpha = tex.a * in.color.a;
    if (alpha < 0.01) {
        discard;
    }
    var base = tex.rgb * in.color.rgb;
    let sky_tint = clamp(globals.light_data.yzw, vec3<f32>(0.0), vec3<f32>(1.0));
    let light_gamma = mix(0.4, 1.0, smoothstep(0.98, 1.0, globals.light_data.x));
    let sky_base = clamp((vec3<f32>(0.039, 0.039, 0.039) + vec3<f32>(in.light)) * sky_tint, vec3<f32>(0.0), vec3<f32>(1.0));
    let raw_glow = clamp(in.glow, 0.0, 1.0);
    let glow_curve = raw_glow / (4.0 - 3.0 * raw_glow);
    let block_light = clamp(vec3<f32>(1.0, 0.92, 0.78) * glow_curve, vec3<f32>(0.0), vec3<f32>(1.0));
    base = base * pow(clamp(sky_base + block_light, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(light_gamma));
    let view = normalize(globals.camera_rel.xyz - in.rel);
    let geom = face_normal(dpdx(in.rel), dpdy(in.rel), view);
    let n = water_normal(in.rel.xz, geom, in.attrs, globals.water_a, globals.water_b, globals.env.y);
    let depth_scale = water_depth_scale(in.attrs.x, in.attrs.y);
    let world_wave = water_wave_surface(in.rel.xz, depth_scale, globals.water_a, globals.water_b, globals.env.y);
    let foam = water_foam(in.rel.xz, in.attrs.x, in.attrs.y, world_wave.w, globals.water_b.z, globals.water_a.x, globals.env.y);
    let ndc_z = clamp(in.clip.z / max(in.clip.w, 1e-5), 0.0, 1.0);
    var out: WaterOut;
    out.base = vec4<f32>(base, 0.05 + foam * 0.9);
    out.geom = vec4<f32>(n, ndc_z);
    return out;
}

struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) h: f32,
    @location(1) x: f32,
    @location(2) ndc: vec2<f32>,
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
    out.ndc = p;
    return out;
}

struct CloudOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) shade: f32,
    @location(1) dist: f32,
};

@vertex
fn vs_cloud(@location(0) data: vec4<f32>) -> CloudOut {
    var out: CloudOut;
    let pos = data.xyz + globals.cloud_offset.xyz;
    out.clip = globals.view_proj * vec4<f32>(pos, 1.0);
    out.shade = data.w;
    out.dist = length(pos);
    return out;
}

@fragment
fn fs_cloud(in: CloudOut) -> @location(0) vec4<f32> {
    let fade = 1.0 - clamp(in.dist / globals.cloud_params.y, 0.0, 1.0);
    return vec4<f32>(globals.cloud_data.rgb * in.shade, globals.sky_extra.y * fade);
}

struct StarOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) dir: vec3<f32>,
};

@vertex
fn vs_star(@location(0) position: vec3<f32>) -> StarOut {
    var out: StarOut;
    let sa = radians(globals.star_data.x);
    let x1 = position.x;
    let y1 = position.y * cos(sa) - position.z * sin(sa);
    let z1 = position.y * sin(sa) + position.z * cos(sa);
    let dir = normalize(vec3<f32>(-z1, y1, x1));
    out.dir = dir;
    let forward = dot(dir, globals.sky_cam.xyz);
    if (forward <= 0.001 || (globals.env3.w > 0.5 && dir.y < -0.007812)) {
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }
    let x = dot(dir, globals.sky_right.xyz) / (globals.sky_right.w * globals.sky_cam.w);
    let y = dot(dir, globals.sky_up.xyz) / globals.sky_cam.w;
    out.clip = vec4<f32>(x * forward, y * forward, 0.0, forward);
    return out;
}

@fragment
fn fs_star(in: StarOut) -> @location(0) vec4<f32> {
    let dir = normalize(in.dir);
    let b = globals.star_data.y;
    return vec4<f32>(b * b, b * b, b * b, 1.0);
}

fn atlas_tile_uv(tile: f32, local: vec2<f32>) -> vec2<f32> {
    let size = max(globals.atlas_layout.x, 1.0);
    let cell = max(globals.atlas_layout.y, 1.0);
    let pad = globals.atlas_layout.z;
    let cols = max(globals.atlas_layout.w, 1.0);
    let col = tile - floor(tile / cols) * cols;
    let row = floor(tile / cols);
    let origin = vec2<f32>(col * cell + pad, row * cell + pad);
    let pixel = clamp(local, vec2<f32>(0.001), vec2<f32>(0.999)) * 16.0;
    return (origin + pixel) / size;
}

fn hash21(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

fn particle_hash(value: f32) -> f32 {
    return fract(sin(value * 12.9898 + 4.1414) * 43758.5453);
}

fn ambient_particle_colour(ndc: vec2<f32>, limit: f32) -> vec3<f32> {
    if globals.particle_data.x < 0.5 {
        return vec3<f32>(0.0);
    }
    let aspect = globals.sky_right.w;
    let cam = globals.camera_rel.xyz;
    let kind = globals.particle_data.z;
    let colour = select(
        select(vec3<f32>(0.42, 0.42, 0.42), vec3<f32>(0.22, 0.68, 0.58), kind > 1.5),
        select(vec3<f32>(0.90, 0.32, 0.40), vec3<f32>(0.88, 0.86, 0.82), kind < 0.5),
        kind < 1.5,
    );
    let span = 12.0;
    let time = globals.env3.z;
    var alpha = 0.0;
    for (var i = 0; i < 160; i = i + 1) {
        let fi = f32(i);
        let r1 = particle_hash(fi + 1.3);
        let r2 = particle_hash(fi * 1.7 + 2.1);
        let r3 = particle_hash(fi * 2.3 + 3.7);
        let fall = select(time * 0.05, time * 0.35, kind > 0.5);
        var rel = vec3<f32>((r1 - 0.5) * span, (r2 - 0.5) * span, (r3 - 0.5) * span);
        rel.y = fract((rel.y - fall * 0.08 + 0.5) / 1.0) * span - span * 0.5;
        rel.x = fract((rel.x + time * 0.12 + 0.5) / 1.0) * span - span * 0.5;
        let clip = globals.view_proj * vec4<f32>(cam + rel, 1.0);
        if clip.w > 0.1 {
            let pndc = clip.xyz / clip.w;
            if abs(pndc.x) < 1.0 && abs(pndc.y) < 1.0 {
                let dist = length(rel);
                if dist >= limit {
                    continue;
                }
                let radius = clamp(0.028 / max(dist, 1.0), 0.002, 0.036) * 2.0;
                let dv = (ndc - pndc.xy) * vec2<f32>(aspect, 1.0);
                let sprite = 1.0 - smoothstep(radius * 0.25, radius, length(dv));
                alpha = max(alpha, sprite * clamp(globals.particle_data.y * 20.0, 0.3, 0.9));
            }
        }
    }
    return colour * alpha;
}

fn weather_colour(ndc: vec2<f32>, limit: f32, aspect: f32) -> vec3<f32> {
    if (globals.env.y < 0.5) {
        return vec3<f32>(0.0);
    }
    let snow = globals.env3.y > 0.5;
    let cam = globals.camera_rel.xyz;
    let time = globals.env3.z;
    let span = 14.0;
    let fall = select(time * 11.0, time * 1.1, snow);
    let tint = select(vec3<f32>(0.70, 0.82, 1.0), vec3<f32>(0.96, 0.98, 1.0), snow);
    var alpha = 0.0;
    for (var i = 0; i < 220; i = i + 1) {
        let fi = f32(i);
        let r1 = particle_hash(fi * 1.7 + 3.1);
        let r2 = particle_hash(fi * 2.3 + 7.7);
        let r3 = particle_hash(fi * 3.1 + 11.3);
        let r4 = particle_hash(fi * 4.7 + 17.9);
        let base = vec3<f32>((r1 - 0.5) * span, (r2 - 0.5) * span, (r3 - 0.5) * span);
        let drift = select(0.0, sin(time * 0.8 + r4 * 6.2831853) * 1.6, snow);
        let worldp = vec3<f32>(base.x + drift, base.y - fall, base.z);
        let wrapped = fract((worldp - cam) / span + 0.5) - 0.5;
        let rel = wrapped * span;
        let dist = length(rel);
        if dist >= limit {
            continue;
        }
        let clip = globals.view_proj * vec4<f32>(cam + rel, 1.0);
        if clip.w <= 0.1 {
            continue;
        }
        let p0 = clip.xy / clip.w;
        if snow {
            if abs(p0.x) > 1.15 || abs(p0.y) > 1.15 {
                continue;
            }
            let radius = clamp(0.06 / max(dist, 0.8), 0.004, 0.04);
            let dv = (ndc - p0) * vec2<f32>(aspect, 1.0);
            alpha = max(alpha, (1.0 - smoothstep(radius * 0.35, radius, length(dv))) * 0.8);
        } else {
            let tail = rel + vec3<f32>(0.08, 1.5, 0.0);
            let clip2 = globals.view_proj * vec4<f32>(cam + tail, 1.0);
            if clip2.w <= 0.1 {
                continue;
            }
            let p1 = clip2.xy / clip2.w;
            let seg = p1 - p0;
            let len2 = max(dot(seg, seg), 1e-6);
            let t = clamp(dot(ndc - p0, seg) / len2, 0.0, 1.0);
            let closest = p0 + seg * t;
            if abs(closest.x) > 1.15 || abs(closest.y) > 1.15 {
                continue;
            }
            let thickness = clamp(0.03 / max(dist, 0.6), 0.0025, 0.05);
            let dv = (ndc - closest) * vec2<f32>(aspect, 1.0);
            alpha = max(alpha, (1.0 - smoothstep(thickness * 0.25, thickness, length(dv))) * 0.85);
        }
    }
    return tint * alpha;
}

fn sunrise_weight(ray: vec3<f32>, sun_dir: vec3<f32>) -> f32 {
    let sign = select(-1.0, 1.0, sun_dir.x > 0.0);
    let apex = vec3<f32>(sign * 100.0, 0.0, 0.0);
    var best_t = 1e30;
    var weight = 0.0;
    for (var i = 0; i < 16; i = i + 1) {
        let a0 = f32(i) * 0.39269908169872414;
        let a1 = f32(i + 1) * 0.39269908169872414;
        let p0 = vec3<f32>(sign * cos(a0) * 120.0, cos(a0) * 40.0, -sign * sin(a0) * 120.0);
        let p1 = vec3<f32>(sign * cos(a1) * 120.0, cos(a1) * 40.0, -sign * sin(a1) * 120.0);
        let e1 = p0 - apex;
        let e2 = p1 - apex;
        let h = cross(ray, e2);
        let det = dot(e1, h);
        if (abs(det) > 1e-6) {
            let inv = 1.0 / det;
            let s = -apex;
            let u = dot(s, h) * inv;
            if (u >= 0.0 && u <= 1.0) {
                let q = cross(s, e1);
                let v = dot(ray, q) * inv;
                if (v >= 0.0 && u + v <= 1.0) {
                    let t = dot(e2, q) * inv;
                    if (t > 0.0 && t < best_t) {
                        best_t = t;
                        weight = 1.0 - u - v;
                    }
                }
            }
        }
    }
    return weight;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let dimension = globals.env.z;
    if (dimension > 0.5 && dimension < 1.5) {
        let nether = globals.sky_bottom.rgb;
        let base = mix(nether, globals.fog_color.rgb, 0.35);
        return vec4<f32>(base + ambient_particle_colour(in.ndc, 1e9), 1.0);
    }
    let tan_half = globals.sky_cam.w;
    let aspect = globals.sky_right.w;
    let ray = normalize(
        globals.sky_cam.xyz
            + globals.sky_right.xyz * (in.ndc.x * aspect * tan_half)
            + globals.sky_up.xyz * (in.ndc.y * tan_half),
    );
    if (dimension > 1.5) {
        let ax = abs(ray.x);
        let ay = abs(ray.y);
        let az = abs(ray.z);
        var uv = vec2<f32>(0.0);
        if (ay >= ax && ay >= az) {
            uv = vec2<f32>(ray.x / max(ay, 1e-4), ray.z / max(ay, 1e-4)) * 0.5 + 0.5;
        } else if (ax >= az) {
            uv = vec2<f32>(ray.z / max(ax, 1e-4), ray.y / max(ax, 1e-4)) * 0.5 + 0.5;
        } else {
            uv = vec2<f32>(ray.x / max(az, 1e-4), ray.y / max(az, 1e-4)) * 0.5 + 0.5;
        }
        let tex = textureSampleLevel(end_sky_texture, end_sky_sampler, fract(uv * 16.0), 0.0);
        var color = tex.rgb * (40.0 / 255.0);
        let intensity = globals.flash_data.y;
        if (intensity > 1.0e-5 && globals.flash_data.x > 0.5) {
            let xr = radians(-90.0 - globals.flash_data.z);
            let yr = radians(180.0 - globals.flash_data.w);
            let sx = sin(xr);
            let cx = cos(xr);
            let sy = sin(yr);
            let cy = cos(yr);
            let dir = normalize(vec3<f32>(sx * sy, cx, sx * cy));
            let tx = vec3<f32>(cy, 0.0, -sy);
            let tz = normalize(vec3<f32>(sy * cx, -sx, cy * cx));
            let d = dot(ray, dir);
            if (d > 0.05) {
                let p = ray * (100.0 / d);
                let lx = dot(p, tx) / 60.0;
                let lz = dot(p, tz) / 60.0;
                if (abs(lx) <= 1.0 && abs(lz) <= 1.0) {
                    let f = textureSampleLevel(
                        atlas_texture,
                        atlas_sampler,
                        atlas_tile_uv(globals.flash_data.x, vec2<f32>(lx * 0.5 + 0.5, lz * 0.5 + 0.5)),
                        0.0,
                    );
                    color += f.rgb * f.a * intensity;
                }
            }
        }
        return vec4<f32>(color, 1.0);
    }
    let sun_dir = normalize(globals.sun_data.xyz);
    let day = globals.sun_data.w;
    let moon_dir = normalize(globals.sun_data2.xyz);
    let sky_fog_end = max(globals.sky_bottom.w, 1.0);
    var color = globals.fog_color.rgb;
    if (ray.y > 0.0) {
        let hit = ray * (16.0 / ray.y);
        let r = length(hit.xz);
        if (r <= 512.0) {
            let spherical = 16.0 + r * (sqrt(512.0 * 512.0 + 16.0 * 16.0) - 16.0) / 512.0;
            color = mix(globals.sky_top.rgb, globals.fog_color.rgb, clamp(spherical / sky_fog_end, 0.0, 1.0));
        }
    }
    let sunrise = globals.sunrise_data;
    if (sunrise.a > 0.001) {
        let weight = sunrise_weight(ray, sun_dir);
        if (weight > 0.0) {
            color = mix(color, sunrise.rgb, sunrise.a * weight);
        }
    }
    let sun_dot = dot(ray, sun_dir);
    if (sun_dot > 0.01) {
        let rel = ray * (100.0 / sun_dot) - sun_dir * 100.0;
        let axis_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(sun_dir.y) > 0.99);
        let right = normalize(cross(sun_dir, axis_ref));
        let up = cross(right, sun_dir);
        let local = vec2<f32>(dot(rel, right), dot(rel, up)) / 30.0 + 0.5;
        if (local.x >= 0.0 && local.x <= 1.0 && local.y >= 0.0 && local.y <= 1.0) {
            let tex = textureSampleLevel(celestial_texture, cloud_sampler, vec2<f32>(local.x, local.y / 9.0), 0.0);
            color += max(tex.rgb - vec3<f32>(0.11), vec3<f32>(0.0)) * vec3<f32>(1.3, 1.2, 1.0) * smoothstep(-0.05, 0.08, sun_dir.y);
        }
    }
    let moon_dot = dot(ray, moon_dir);
    if (moon_dot > 0.01) {
        let rel = ray * (100.0 / moon_dot) - moon_dir * 100.0;
        let axis_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(moon_dir.y) > 0.99);
        let right = normalize(cross(moon_dir, axis_ref));
        let up = cross(right, moon_dir);
        let local = vec2<f32>(dot(rel, right), dot(rel, up)) / 20.0 + 0.5;
        if (local.x >= 0.0 && local.x <= 1.0 && local.y >= 0.0 && local.y <= 1.0) {
            let phase = globals.sky_extra.z;
            let tex = textureSampleLevel(celestial_texture, cloud_sampler, vec2<f32>(local.x, (1.0 + phase + local.y) / 9.0), 0.0);
            color += max(tex.rgb - vec3<f32>(0.13), vec3<f32>(0.0)) * vec3<f32>(2.2, 2.3, 2.5) * (1.0 - day);
        }
    }
    color += weather_colour(in.ndc, 1e9, aspect);
    if (globals.env3.w > 0.5 && ray.y < 0.0) {
        let r_dark = length(ray.xz) * (-4.0 / ray.y);
        if (r_dark <= 512.0) {
            let spherical = 4.0 + r_dark * (sqrt(512.0 * 512.0 + 4.0 * 4.0) - 4.0) / 512.0;
            color = mix(vec3<f32>(0.0), globals.fog_color.rgb, clamp(spherical / sky_fog_end, 0.0, 1.0));
        }
    }
    color += ambient_particle_colour(in.ndc, 1e9);
    return vec4<f32>(color, 1.0);
}
"#;

const BLOOM_SHADER: &str = r#"
@group(0) @binding(0) var scene_texture: texture_2d<f32>;
@group(0) @binding(1) var scene_sampler: sampler;

struct BlitOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_bloom(@builtin(vertex_index) vid: u32) -> BlitOut {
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

fn bright_part(color: vec3<f32>) -> vec3<f32> {
    let luma = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    let weight = smoothstep(0.72, 0.98, luma);
    return color * weight;
}

@fragment
fn fs_bloom(in: BlitOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(scene_texture));
    let off = 1.0 / dims;
    let a = textureSampleLevel(scene_texture, scene_sampler, in.uv + off * vec2<f32>(-1.0, -1.0), 0.0).rgb;
    let b = textureSampleLevel(scene_texture, scene_sampler, in.uv + off * vec2<f32>(1.0, -1.0), 0.0).rgb;
    let c = textureSampleLevel(scene_texture, scene_sampler, in.uv + off * vec2<f32>(-1.0, 1.0), 0.0).rgb;
    let d = textureSampleLevel(scene_texture, scene_sampler, in.uv + off * vec2<f32>(1.0, 1.0), 0.0).rgb;
    let color = (bright_part(a) + bright_part(b) + bright_part(c) + bright_part(d)) * 0.25;
    return vec4<f32>(color, 1.0);
}
"#;

const RAY_BLOOM_SHADER: &str = r#"
struct BlitOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@group(0) @binding(0) var scene_texture: texture_2d<f32>;
@group(0) @binding(1) var scene_sampler: sampler;

@vertex
fn vs_bloom(@builtin(vertex_index) vid: u32) -> BlitOut {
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

fn emissive_part(sample: vec4<f32>) -> vec3<f32> {
    return sample.rgb * clamp(sample.a, 0.0, 1.0) * 0.6;
}

@fragment
fn fs_bloom(in: BlitOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(scene_texture));
    let off = 1.0 / dims;
    let a = textureSampleLevel(scene_texture, scene_sampler, in.uv + off * vec2<f32>(-1.0, -1.0), 0.0);
    let b = textureSampleLevel(scene_texture, scene_sampler, in.uv + off * vec2<f32>(1.0, -1.0), 0.0);
    let c = textureSampleLevel(scene_texture, scene_sampler, in.uv + off * vec2<f32>(-1.0, 1.0), 0.0);
    let d = textureSampleLevel(scene_texture, scene_sampler, in.uv + off * vec2<f32>(1.0, 1.0), 0.0);
    let color = (emissive_part(a) + emissive_part(b) + emissive_part(c) + emissive_part(d)) * 0.25;
    return vec4<f32>(color, 1.0);
}
"#;

const POST_SHADER: &str = r#"
struct PostU {
    params: vec4<f32>,
    flags: vec4<f32>,
    texel: vec4<f32>,
    inv_view_proj: mat4x4<f32>,
    extra: vec4<f32>,
    view_proj: mat4x4<f32>,
    camera: vec4<f32>,
    sky: vec4<f32>,
    water_a: vec4<f32>,
    water_b: vec4<f32>,
    water_c: vec4<f32>,
    water_fog: vec4<f32>,
    sky_low: vec4<f32>,
    sun: vec4<f32>,
    moon: vec4<f32>,
    water_tint: vec4<f32>,
};

@group(0) @binding(0) var scene_texture: texture_2d<f32>;
@group(0) @binding(1) var scene_sampler: sampler;
@group(0) @binding(2) var bloom_texture: texture_2d<f32>;
@group(0) @binding(3) var bloom_sampler: sampler;
@group(0) @binding(4) var<uniform> post: PostU;
@group(0) @binding(5) var depth_texture: texture_depth_multisampled_2d;
@group(0) @binding(6) var water_texture: texture_2d<f32>;
@group(0) @binding(7) var water_geom_texture: texture_2d<f32>;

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

fn khronos_neutral(color: vec3<f32>) -> vec3<f32> {
    let start_compression = 0.8 - 0.04;
    let desaturation = 0.15;
    let x = min(color.r, min(color.g, color.b));
    let offset = select(0.04, x - 6.25 * x * x, x < 0.08);
    var c = max(color - vec3<f32>(offset), vec3<f32>(0.0));
    let peak = max(c.r, max(c.g, c.b));
    if (peak < start_compression) {
        return c;
    }
    let d = 1.0 - start_compression;
    let new_peak = 1.0 - d * d / (peak + d - start_compression);
    c = c * (new_peak / peak);
    let g = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0);
    return mix(c, vec3<f32>(new_peak), g);
}

fn hash12(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(443.897, 441.423));
    let r = q + dot(q, q.yx + 19.19);
    return fract((r.x + r.y) * r.x);
}

fn ssao(uv: vec2<f32>) -> f32 {
    let dims = vec2<f32>(textureDimensions(depth_texture));
    let max_px = vec2<i32>(dims) - vec2<i32>(1);
    let cpx = clamp(vec2<i32>(uv * dims), vec2<i32>(0), max_px);
    let depth = textureLoad(depth_texture, cpx, 0);
    if (depth >= 0.99999) {
        return 1.0;
    }
    let inv = post.inv_view_proj;
    let texel = vec2<f32>(1.0) / dims;
    let cuv = (vec2<f32>(f32(cpx.x), f32(cpx.y)) + vec2<f32>(0.5)) * texel;
    let hc = inv * vec4<f32>(cuv.x * 2.0 - 1.0, 1.0 - cuv.y * 2.0, depth, 1.0);
    let center = hc.xyz / hc.w;
    let dist = length(center);
    let view_dir = center / max(dist, 0.0001);
    let fade = 1.0 - smoothstep(post.extra.x * 0.55, post.extra.x * 0.95, dist);
    if (fade <= 0.001) {
        return 1.0;
    }
    let right_uv = clamp(cuv + vec2<f32>(texel.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0));
    let up_uv = clamp(cuv + vec2<f32>(0.0, texel.y), vec2<f32>(0.0), vec2<f32>(1.0));
    let right_px = clamp(vec2<i32>(right_uv * dims), vec2<i32>(0), max_px);
    let up_px = clamp(vec2<i32>(up_uv * dims), vec2<i32>(0), max_px);
    let right_depth = textureLoad(depth_texture, right_px, 0);
    let up_depth = textureLoad(depth_texture, up_px, 0);
    var normal = -view_dir;
    if (right_depth < 0.99999 && up_depth < 0.99999) {
        let right = world_from_uv(right_uv, right_depth);
        let up = world_from_uv(up_uv, up_depth);
        var geometric = cross(right - center, up - center);
        let nlen = length(geometric);
        if (nlen > 1e-6) {
            geometric = geometric / nlen;
            if (dot(geometric, view_dir) > 0.0) {
                geometric = -geometric;
            }
            normal = geometric;
        }
    }
    let radius = 1.5;
    let radius_px = clamp(240.0 / max(dist, 1.0), 3.5, 18.0);
    let rot = hash12(uv * dims) * 6.2831853;
    var occ = 0.0;
    for (var i = 0; i < 8; i = i + 1) {
        let angle = rot + f32(i) * 0.78539816;
        let suv = cuv + vec2<f32>(cos(angle), sin(angle)) * radius_px * texel;
        if (suv.x < 0.0 || suv.x > 1.0 || suv.y < 0.0 || suv.y > 1.0) {
            continue;
        }
        let sp = clamp(vec2<i32>(suv * dims), vec2<i32>(0), max_px);
        let sd = textureLoad(depth_texture, sp, 0);
        if (sd >= 0.99999) {
            continue;
        }
        let suv_c = (vec2<f32>(f32(sp.x), f32(sp.y)) + vec2<f32>(0.5)) * texel;
        let neighbor = world_from_uv(suv_c, sd);
        let diff = neighbor - center;
        let dlen = length(diff);
        if (dlen > 0.03 && dlen < radius) {
            let facing = max(dot(diff / dlen, normal), 0.0);
            let range = 1.0 - dlen / radius;
            occ = occ + facing * range * range;
        }
    }
    let occlusion = occ / 8.0;
    return 1.0 - clamp(occlusion * post.extra.z, 0.0, 0.35) * fade;
}

fn world_from_uv(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let h = post.inv_view_proj * vec4<f32>(ndc, depth, 1.0);
    return h.xyz / h.w;
}

fn water_depth_at(uv: vec2<f32>) -> f32 {
    let dims = vec2<f32>(textureDimensions(depth_texture));
    let max_px = vec2<i32>(dims) - vec2<i32>(1);
    let px = clamp(vec2<i32>(uv * dims), vec2<i32>(0), max_px);
    return textureLoad(depth_texture, px, 0);
}

fn water_scene_at(uv: vec2<f32>, blur: f32) -> vec3<f32> {
    let dims = vec2<f32>(textureDimensions(scene_texture));
    let c = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0));
    if (blur <= 0.0001) {
        return textureSampleLevel(scene_texture, scene_sampler, c, 0.0).rgb;
    }
    let r = vec2<f32>(blur) / dims;
    var sum = textureSampleLevel(scene_texture, scene_sampler, c, 0.0).rgb * 0.4;
    sum += textureSampleLevel(scene_texture, scene_sampler, clamp(c + vec2<f32>(r.x, r.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb * 0.15;
    sum += textureSampleLevel(scene_texture, scene_sampler, clamp(c + vec2<f32>(-r.x, r.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb * 0.15;
    sum += textureSampleLevel(scene_texture, scene_sampler, clamp(c + vec2<f32>(r.x, -r.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb * 0.15;
    sum += textureSampleLevel(scene_texture, scene_sampler, clamp(c + vec2<f32>(-r.x, -r.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb * 0.15;
    return sum;
}

fn water_ssr(origin: vec3<f32>, dir: vec3<f32>, roughness: f32, jitter: vec2<f32>) -> vec4<f32> {
    let dims = vec2<f32>(textureDimensions(scene_texture));
    let max_px = vec2<i32>(dims) - vec2<i32>(1);
    let steps = i32(clamp(post.water_c.y, 6.0, 96.0));
    let roughness_blur = roughness * roughness * 42.0 + 1.0;
    var acc = vec3<f32>(0.0);
    var weight = 0.0;
    var t = 0.26;
    for (var i = 0; i < steps; i = i + 1) {
        let pos = origin + dir * t + vec3<f32>(jitter.x, 0.0, jitter.y) * t * 0.01;
        let clip = post.view_proj * vec4<f32>(pos, 1.0);
        if (clip.w <= 0.0001) {
            break;
        }
        let ndc = clip.xyz / clip.w;
        let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
        if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
            break;
        }
        let px = clamp(vec2<i32>(uv * dims), vec2<i32>(0), max_px);
        let sd = textureLoad(depth_texture, px, 0);
        if (sd < 0.99999 && ndc.z > sd && ndc.z - sd < 0.02 + t * 0.0006) {
            let scene_pos = world_from_uv(uv, sd);
            let gap = length(scene_pos - pos);
            let tol = 0.30 + t * 0.055;
            if (gap < tol) {
                let edge = smoothstep(0.0, 0.08, min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y)));
                let c = water_scene_at(uv, roughness_blur * (0.45 + t * 0.012));
                acc += c * edge;
                weight += edge;
                if (weight >= 0.99) {
                    break;
                }
            }
        }
        t = t + 0.22 + t * 0.105;
        if (t > 72.0 * post.water_a.w) {
            break;
        }
    }
    return vec4<f32>(acc, weight);
}

fn water_reflection(uv: vec2<f32>, origin: vec3<f32>, n: vec3<f32>, view: vec3<f32>, roughness: f32) -> vec3<f32> {
    let rays = i32(clamp(post.water_c.z, 1.0, 3.0));
    let tangent = normalize(cross(n, vec3<f32>(0.31, 0.0, 0.95)));
    let bitangent = cross(n, tangent);
    let seed = fract(sin(dot(uv * vec2<f32>(1283.1, 735.7), vec2<f32>(12.9898, 78.233))) * 43758.5453);
    let sun_light = normalize(post.sun.xyz + vec3<f32>(1.0e-5, 0.0, 0.0));
    let moon_light = normalize(post.moon.xyz + vec3<f32>(1.0e-5, 0.0, 0.0));
    var reflected = vec3<f32>(0.0);
    var total = 0.0;
    for (var i = 0; i < 3; i = i + 1) {
        if (i >= rays) {
            break;
        }
        let a = seed * 6.2831853 + f32(i) * 2.39996;
        let spread = roughness * (0.35 + f32(i) * 0.25);
        let dn = normalize(n + tangent * cos(a) * spread + bitangent * sin(a) * spread);
        let r = reflect(view, dn);
        if (r.y <= 0.02) {
            let fallback = mix(post.sky_low.rgb, water_scatter(post.water_tint.rgb, post.water_fog.rgb), 0.5) * 0.3;
            reflected += fallback;
            total += 1.0;
            continue;
        }
        var sample = vec3<f32>(0.0);
        var weight = 0.0;
        if (post.flags.w > 0.5) {
            let hit = water_ssr(origin + n * 0.035, r, roughness, vec2<f32>(cos(a), sin(a)));
            sample = hit.rgb;
            weight = hit.a;
        }
        let sky = water_sky(r, post.sky.rgb, post.sky_low.rgb, post.sun.xyz, post.sun.w, post.moon.xyz, post.moon.w);
        let col = mix(sky, sample / max(weight, 0.001), clamp(weight, 0.0, 1.0) * 0.92);
        reflected += col;
        total += 1.0;
    }
    let spec_sun = water_glint(n, view, sun_light, 0.05 + roughness * 0.25, 7.0 * post.sun.w);
    let spec_moon = water_glint(n, view, moon_light, 0.05 + roughness * 0.25, 3.2 * post.moon.w);
    return reflected / max(total, 1.0) + vec3<f32>(1.0, 0.92, 0.78) * spec_sun + vec3<f32>(0.8, 0.88, 1.0) * spec_moon;
}

fn water_composite(uv: vec2<f32>, base: vec3<f32>) -> vec3<f32> {
    let dims = vec2<f32>(textureDimensions(scene_texture));
    let max_px = vec2<i32>(dims) - vec2<i32>(1);
    let px = clamp(vec2<i32>(uv * dims), vec2<i32>(0), max_px);
    let w = textureLoad(water_texture, px, 0);
    if (w.a < 0.01) {
        return base;
    }
    let jar = max(w.rgb, vec3<f32>(0.0));
    let g = textureLoad(water_geom_texture, px, 0);
    let foam_attr = clamp((w.a - 0.05) / 0.9, 0.0, 1.0);
    let water_z = clamp(g.w, 0.0, 0.9999);
    let water_pos = world_from_uv(uv, water_z);
    let cam = post.camera.xyz;
    let to_water = water_pos - cam;
    let wdist = max(length(to_water), 0.001);
    let view = to_water / wdist;
    let t = post.water_a.x;
    let weather = post.water_tint.a;
    let tint = post.water_tint.rgb;
    let fog = post.water_fog.rgb;
    let from_below = post.water_fog.a > 0.5;
    let geom_n = normalize(g.xyz);
    let micro = water_micro_slope(water_pos.xz, post.water_a, post.water_b, weather);
    let n_up = normalize(vec3<f32>(geom_n.x - micro.x * 0.85, max(geom_n.y, 0.2), geom_n.z - micro.y * 0.85));
    let roughness = clamp(post.water_c.x + foam_attr * 0.12, 0.02, 0.4);
    let light_scale = 0.28 + 0.82 * clamp(post.sun.w + 0.12, 0.0, 1.15);
    let body = water_scatter(tint, fog) * (0.62 + light_scale * 0.5) * (0.75 + post.water_b.w * 0.25) + jar * 0.1;
    if (from_below) {
        let cos_i = clamp(dot(view, n_up), 0.0, 1.0);
        let sin_t2 = (1.0 - cos_i * cos_i) / (1.333 * 1.333);
        if (sin_t2 >= 1.0) {
            let r_dir = reflect(view, n_up);
            var sample = body * 0.7;
            if (post.flags.w > 0.5) {
                let hit = water_ssr(water_pos + n_up * 0.03, r_dir, roughness, vec2<f32>(0.0));
                if (hit.a > 0.01) {
                    sample = mix(sample, hit.rgb / max(hit.a, 0.001), clamp(hit.a, 0.0, 1.0) * 0.65);
                }
            }
            return clamp(sample, vec3<f32>(0.0), vec3<f32>(4.0));
        }
        let cos_t = sqrt(max(1.0 - sin_t2, 0.0));
        let eta = 1.333;
        let refr_dir = normalize(eta * view + (cos_t - eta * cos_i) * n_up);
        let sun_light = normalize(post.sun.xyz + vec3<f32>(1.0e-5, 0.0, 0.0));
        let moon_light = normalize(post.moon.xyz + vec3<f32>(1.0e-5, 0.0, 0.0));
        let sky = water_sky(refr_dir, post.sky.rgb, post.sky_low.rgb, sun_light, post.sun.w, moon_light, post.moon.w);
        let fres = clamp(water_fresnel(cos_i, 0.02), 0.0, 1.0);
        let sky_t = sky * (0.42 + 0.36 * tint) + tint * light_scale * 0.24;
        let body_t = body * 1.1 + tint * light_scale * 0.16;
        let ceiling = mix(sky_t, body_t, fres);
        return clamp(ceiling, vec3<f32>(0.0), vec3<f32>(4.0));
    }
    let n = n_up;
    let ndv = clamp(dot(n, -view), 0.0, 1.0);
    let scene_z = water_depth_at(uv);
    let scene_pos = world_from_uv(uv, min(scene_z, 0.9999));
    let scene_dist = length(scene_pos - cam);
    let behind = max(scene_dist - wdist, 0.0);
    var refr = base;
    var occl = 0.0;
    if (behind > 0.002) {
        let distort = clamp(0.075 / (wdist * 0.12 + 1.0), 0.004, 0.06) * (1.0 - exp(-behind * 1.8)) * exp(-behind * 0.045);
        let base_off = vec2<f32>(n.x, n.z) * distort;
        let taps = i32(clamp(post.water_c.w, 1.0, 4.0));
        var acc = vec3<f32>(0.0);
        var count = 0.0;
        for (var i = 0; i < 4; i = i + 1) {
            if (i >= taps) {
                break;
            }
            let ang = f32(i) * 1.5707963;
            let off = base_off * (1.0 + f32(i) * 0.32) + vec2<f32>(cos(ang), sin(ang)) * distort * 0.22;
            let ruv = clamp(uv + off, vec2<f32>(0.0), vec2<f32>(1.0));
            let rz = water_depth_at(ruv);
            if (rz < water_z - 0.0002) {
                continue;
            }
            acc += textureSampleLevel(scene_texture, scene_sampler, ruv, 0.0).rgb;
            count += 1.0;
        }
        occl = clamp(1.0 - count / f32(taps), 0.0, 1.0);
        if (count > 0.0) {
            refr = acc / count;
            let trans = water_absorb(behind, tint);
            refr = refr * trans + body * (vec3<f32>(1.0) - trans);
        } else {
            let trans = water_absorb(behind, tint);
            refr = base * trans + body * (vec3<f32>(1.0) - trans);
        }
    } else {
        let trans = water_absorb(0.4, tint);
        refr = base * trans + body * (vec3<f32>(1.0) - trans);
    }
    let fresnel = clamp(water_fresnel(ndv, 0.02), 0.0, 1.0);
    let reflected = water_reflection(uv, water_pos, n, view, roughness);
    var result = mix(refr, reflected, fresnel);
    let bed_depth = behind * max(abs(view.y), 0.12);
    let foam_shore = water_foam(water_pos.xz, bed_depth, 1.0, foam_attr, post.water_b.z, t, weather);
    let foam_edge = occl * post.water_b.z * (0.35 + 0.45 * water_noise(water_pos.xz * 2.3 + vec2<f32>(t * 0.3, -t * 0.2)));
    let foam = clamp(max(foam_shore, foam_edge), 0.0, 1.0);
    let foam_colour = vec3<f32>(0.88, 0.93, 0.96) * (0.5 + 0.5 * clamp(light_scale, 0.0, 1.0));
    result = mix(result, foam_colour, foam * 0.88);
    return clamp(result, vec3<f32>(0.0), vec3<f32>(4.0));
}

fn underwater_view(uv: vec2<f32>, base: vec3<f32>) -> vec3<f32> {
    let t = post.water_a.x;
    let wobble = vec2<f32>(sin(uv.y * 34.0 + t * 1.7), cos(uv.x * 41.0 - t * 1.3)) * 0.0018;
    let distorted = textureSampleLevel(scene_texture, scene_sampler, clamp(uv + wobble, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
    let d = water_depth_at(uv);
    let wp = world_from_uv(uv, min(d, 0.9999));
    let sun = max(post.sun.w, 0.08);
    let caustic = water_caustic(wp.xz + wp.y * vec2<f32>(0.31, 0.17), t, post.water_b.w) * sun;
    let lit = distorted * (1.0 + caustic * 0.6);
    let dist = length(wp - post.camera.xyz);
    let span = max(post.extra.y - post.extra.x, 1.0);
    let t_fog = clamp((dist - post.extra.x) / span, 0.0, 1.0);
    let fog_amt = clamp(pow(t_fog, 0.65) * 1.05 + 0.2, 0.0, 0.94);
    let fog_colour = post.water_fog.rgb * 1.25 + post.water_tint.rgb * 0.08 + vec3<f32>(0.0, 0.006, 0.012);
    let sun_dir = normalize(post.sun.xyz + vec3<f32>(1.0e-5, 0.0, 0.0));
    let ray = normalize(wp - post.camera.xyz);
    let shaft_noise = water_fbm(wp.xz * 0.33 + wp.y * vec2<f32>(0.21, -0.17) + vec2<f32>(t * 0.07, -t * 0.05), 2);
    let shaft = pow(max(dot(ray, sun_dir), 0.0), 4.0) * (0.35 + 0.65 * shaft_noise) * sun * 0.45;
    let result = lit * (1.0 - fog_amt) + fog_colour * fog_amt + fog_colour * shaft + lit * caustic * 0.2 * (1.0 - fog_amt);
    return clamp(result, vec3<f32>(0.0), vec3<f32>(4.0));
}

@fragment
fn fs_blit(in: BlitOut) -> @location(0) vec4<f32> {
    var base = textureSampleLevel(scene_texture, scene_sampler, in.uv, 0.0).rgb;
    if (post.water_fog.a > 0.5) {
        base = underwater_view(in.uv, base);
    }
    if (post.water_c.w > 0.0) {
        base = water_composite(in.uv, base);
    }
    var color = base;
    let bloom_strength = post.flags.y;
    if (bloom_strength > 0.001) {
        let o = post.texel.xy * 1.5;
        var glow = textureSampleLevel(bloom_texture, bloom_sampler, in.uv, 0.0).rgb * 0.36;
        glow += textureSampleLevel(bloom_texture, bloom_sampler, in.uv + vec2<f32>(o.x, 0.0), 0.0).rgb * 0.16;
        glow += textureSampleLevel(bloom_texture, bloom_sampler, in.uv - vec2<f32>(o.x, 0.0), 0.0).rgb * 0.16;
        glow += textureSampleLevel(bloom_texture, bloom_sampler, in.uv + vec2<f32>(0.0, o.y), 0.0).rgb * 0.16;
        glow += textureSampleLevel(bloom_texture, bloom_sampler, in.uv - vec2<f32>(0.0, o.y), 0.0).rgb * 0.16;
        color += glow * bloom_strength;
    }
    if (post.flags.x > 0.5) {
        color = khronos_neutral(color * post.params.x);
    } else {
        color = color * post.params.x;
    }
    let luma = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    color = mix(vec3<f32>(luma), color, post.params.y);
    color = (color - vec3<f32>(0.5)) * post.params.z + vec3<f32>(0.5);
    if (post.flags.z > 0.5) {
        color = color * ssao(in.uv);
    }
    let centered = in.uv * 2.0 - 1.0;
    let vignette = 1.0 - post.params.w * smoothstep(0.25, 1.25, length(centered * vec2<f32>(1.0, 0.86)));
    color *= vignette;
    return vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

const RAYMARCH_COMMON: &str = r#"
struct Globals {
    view_proj: mat4x4<f32>,
    camera_rel: vec4<f32>,
    fog_color: vec4<f32>,
    params: vec4<f32>,
    sky_top: vec4<f32>,
    sky_bottom: vec4<f32>,
    sky_cam: vec4<f32>,
    sky_right: vec4<f32>,
    sky_up: vec4<f32>,
    env: vec4<f32>,
    env2: vec4<f32>,
    env3: vec4<f32>,
    sun_data: vec4<f32>,
    sun_data2: vec4<f32>,
    layer_data: vec4<f32>,
    flash_data: vec4<f32>,
    sunrise_data: vec4<f32>,
    cloud_data: vec4<f32>,
    cloud_params: vec4<f32>,
    cloud_offset: vec4<f32>,
    star_data: vec4<f32>,
    sky_extra: vec4<f32>,
    eye_pos: vec4<f32>,
    atlas_layout: vec4<f32>,
    effects: vec4<f32>,
    shadow_mats: array<mat4x4<f32>, 3>,
    shadow_params: vec4<f32>,
    light_data: vec4<f32>,
    particle_data: vec4<f32>,
    water_a: vec4<f32>,
    water_b: vec4<f32>,
    water_c: vec4<f32>,
    water_tint: vec4<f32>,
    water_fog: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;

struct RaymarchU {
    inv_view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    grid_origin: vec4<f32>,
    grid_size: vec4<u32>,
    brick_dims: vec4<u32>,
    prev_anchor_delta: vec4<f32>,
    params: vec4<f32>,
    params2: vec4<f32>,
    far_levels: array<vec4<i32>, 10>,
    far_bases: array<vec4<u32>, 10>,
    far_tile_base: vec4<u32>,
    far_params: vec4<f32>,
};

struct RayMaterial {
    base_color: u32,
    tint: u32,
    top_tint: u32,
    tiles0: u32,
    tiles1: u32,
    tiles2: u32,
    plant_tile: u32,
    fluid_tile: u32,
    flags: u32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
    geom_offset: u32,
    geom_count: u32,
};

struct RayQuad {
    c0: vec4<f32>,
    c1: vec4<f32>,
    c2: vec4<f32>,
    c3: vec4<f32>,
    uv0: vec4<f32>,
    uv1: vec4<f32>,
    tile: u32,
    tint: u32,
    shade: f32,
    qflags: u32,
};

struct Hit {
    hit: bool,
    t: f32,
    mat: u32,
    normal: vec3<f32>,
    data: u32,
    box_index: u32,
    quad_index: u32,
    cell: vec3<f32>,
};

struct BoxHit {
    hit: bool,
    t: f32,
    normal: vec3<f32>,
    box_index: u32,
};

@group(1) @binding(0) var<uniform> ray: RaymarchU;
@group(1) @binding(1) var<storage, read> brick_index: array<u32>;
@group(1) @binding(2) var<storage, read> brick_voxels: array<u32>;
@group(1) @binding(3) var<storage, read> materials: array<RayMaterial>;
@group(1) @binding(4) var output_color: texture_storage_2d<rgba16float, write>;
@group(1) @binding(5) var history_color: texture_2d<f32>;
@group(1) @binding(6) var gi_output: texture_storage_2d<rgba16float, write>;
@group(1) @binding(7) var gi_history: texture_2d<f32>;
@group(1) @binding(12) var emissive_output: texture_storage_2d<rgba16float, write>;
@group(1) @binding(13) var emissive_history: texture_2d<f32>;
@group(1) @binding(14) var<storage, read> ray_quads: array<RayQuad>;

@group(0) @binding(0) var<uniform> denoise_ray: RaymarchU;
@group(0) @binding(1) var denoise_input: texture_2d<f32>;
@group(0) @binding(2) var denoise_direct: texture_2d<f32>;
@group(0) @binding(3) var denoise_output: texture_storage_2d<rgba16float, write>;
@group(0) @binding(4) var denoise_emissive: texture_2d<f32>;

@group(2) @binding(0) var atlas_texture: texture_2d<f32>;
@group(2) @binding(1) var atlas_sampler: sampler;
@group(2) @binding(2) var end_sky_texture: texture_2d<f32>;
@group(2) @binding(3) var end_sky_sampler: sampler;
@group(2) @binding(6) var cloud_texture: texture_2d<f32>;
@group(2) @binding(7) var cloud_sampler: sampler;
@group(2) @binding(8) var celestial_texture: texture_2d<f32>;
@group(2) @binding(4) var fx_texture: texture_2d<f32>;
@group(2) @binding(5) var fx_sampler: sampler;
@group(2) @binding(11) var star_texture: texture_2d<f32>;

const RAY_PORTAL_COLORS = array<vec3<f32>, 16>(
    vec3<f32>(0.022087, 0.098399, 0.110818),
    vec3<f32>(0.011892, 0.095924, 0.089485),
    vec3<f32>(0.027636, 0.101689, 0.100326),
    vec3<f32>(0.046564, 0.109883, 0.114838),
    vec3<f32>(0.064901, 0.117696, 0.097189),
    vec3<f32>(0.063761, 0.086895, 0.123646),
    vec3<f32>(0.084817, 0.111994, 0.166380),
    vec3<f32>(0.097489, 0.154120, 0.091064),
    vec3<f32>(0.106152, 0.131144, 0.195191),
    vec3<f32>(0.097721, 0.110188, 0.187229),
    vec3<f32>(0.133516, 0.138278, 0.148582),
    vec3<f32>(0.070006, 0.243332, 0.235792),
    vec3<f32>(0.196766, 0.142899, 0.214696),
    vec3<f32>(0.047281, 0.315338, 0.321970),
    vec3<f32>(0.204675, 0.390010, 0.302066),
    vec3<f32>(0.080955, 0.314821, 0.661491),
);

fn ray_portal_projection(clip: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(
        clip.x * 0.5 + clip.w * 0.5,
        clip.y * 0.5 + clip.w * 0.5,
        clip.z,
        clip.w,
    );
}

fn ray_portal_uv(projected: vec4<f32>, layer: f32, game_time: f32) -> vec2<f32> {
    let s = projected.x * 0.5 + projected.w * 0.25;
    let t = projected.y * 0.5 + projected.w * 0.25;
    let w = projected.w;
    let tx = s + (17.0 / layer) * w;
    let ty = t + ((2.0 + layer / 1.5) * (game_time * 1.5)) * w;
    let angle = radians((layer * layer * 4321.0 + layer * 9.0) * 2.0);
    let scale = (4.5 - layer / 4.0) * 2.0;
    let c = cos(angle);
    let s0 = sin(angle);
    let uv = vec2<f32>(
        scale * (tx * c - ty * s0) / max(w, 1e-6),
        scale * (tx * s0 + ty * c) / max(w, 1e-6),
    );
    return fract(uv);
}

fn ray_layer_color(mat: RayMaterial, world_rel: vec3<f32>, local: vec3<f32>) -> vec3<f32> {
    let layer = mat.pad0;
    let clock = globals.env3.z;
    if (layer == 1u) {
        let clip = globals.view_proj * vec4<f32>(world_rel, 1.0);
        let projected = ray_portal_projection(clip);
        let sky_uv = projected.xy / vec2<f32>(max(projected.w, 1e-6));
        let sky = textureSampleLevel(end_sky_texture, end_sky_sampler, fract(sky_uv), 0.0);
        var color = sky.rgb * RAY_PORTAL_COLORS[0];
        for (var i = 0u; i < 16u; i = i + 1u) {
            let l = f32(i + 1u);
            let uv = ray_portal_uv(projected, l, clock);
            let tex = textureSampleLevel(fx_texture, fx_sampler, uv, 0.0);
            color = color + tex.rgb * RAY_PORTAL_COLORS[i];
        }
        return color * 1.5;
    }
    if (layer == 2u) {
        let uv = fract(local.xy * 2.0 + vec2<f32>(clock * 0.03, clock * 0.11));
        let tex = textureSampleLevel(fx_texture, fx_sampler, uv, 0.0);
        return vec3<f32>(0.05, 0.16, 0.14) + tex.rgb * vec3<f32>(0.25, 0.85, 0.65);
    }
    if (layer == 3u) {
        let uv = fract(local.xz * vec2<f32>(2.0, 4.0) + vec2<f32>(0.0, clock * 0.15));
        let tex = textureSampleLevel(atlas_texture, atlas_sampler, atlas_tile_uv(globals.layer_data.y, uv), 0.0);
        return tex.rgb * vec3<f32>(0.55, 0.3, 0.95) * 1.2;
    }
    if (layer == 4u) {
        let uv = fract(local.xz * vec2<f32>(1.0, 8.0) + vec2<f32>(0.0, clock * 0.3));
        let tex = textureSampleLevel(atlas_texture, atlas_sampler, atlas_tile_uv(globals.layer_data.z, uv), 0.0);
        return tex.rgb * vec3<f32>(0.85, 0.93, 1.0) * 1.4;
    }
    if (layer == 5u) {
        let uv = fract(local.xz * 1.5 + vec2<f32>(0.0, -clock * 0.12));
        let tex = textureSampleLevel(atlas_texture, atlas_sampler, atlas_tile_uv(globals.layer_data.w, uv), 0.0);
        return tex.rgb * 0.6;
    }
    return unpack_rgb(mat.base_color);
}

fn atlas_tile_uv(tile: f32, local: vec2<f32>) -> vec2<f32> {
    let size = max(globals.atlas_layout.x, 1.0);
    let cell = max(globals.atlas_layout.y, 1.0);
    let pad = globals.atlas_layout.z;
    let cols = max(globals.atlas_layout.w, 1.0);
    let col = tile - floor(tile / cols) * cols;
    let row = floor(tile / cols);
    let origin = vec2<f32>(col * cell + pad, row * cell + pad);
    let pixel = clamp(local, vec2<f32>(0.001), vec2<f32>(0.999)) * 16.0;
    return (origin + pixel) / size;
}

fn hash21(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

fn weather_hash(value: f32) -> f32 {
    return fract(sin(value * 12.9898 + 4.1414) * 43758.5453);
}

fn weather_colour_ray(ndc: vec2<f32>, limit: f32, aspect: f32) -> vec3<f32> {
    if (globals.env.y < 0.5) {
        return vec3<f32>(0.0);
    }
    let snow = globals.env3.y > 0.5;
    let cam = globals.camera_rel.xyz;
    let time = globals.env3.z;
    let span = 14.0;
    let fall = select(time * 11.0, time * 1.1, snow);
    let tint = select(vec3<f32>(0.70, 0.82, 1.0), vec3<f32>(0.96, 0.98, 1.0), snow);
    var alpha = 0.0;
    for (var i = 0; i < 220; i = i + 1) {
        let fi = f32(i);
        let r1 = weather_hash(fi * 1.7 + 3.1);
        let r2 = weather_hash(fi * 2.3 + 7.7);
        let r3 = weather_hash(fi * 3.1 + 11.3);
        let r4 = weather_hash(fi * 4.7 + 17.9);
        let base = vec3<f32>((r1 - 0.5) * span, (r2 - 0.5) * span, (r3 - 0.5) * span);
        let drift = select(0.0, sin(time * 0.8 + r4 * 6.2831853) * 1.6, snow);
        let worldp = vec3<f32>(base.x + drift, base.y - fall, base.z);
        let wrapped = fract((worldp - cam) / span + 0.5) - 0.5;
        let rel = wrapped * span;
        let dist = length(rel);
        if dist >= limit {
            continue;
        }
        let clip = globals.view_proj * vec4<f32>(cam + rel, 1.0);
        if clip.w <= 0.1 {
            continue;
        }
        let p0 = clip.xy / clip.w;
        if snow {
            if abs(p0.x) > 1.15 || abs(p0.y) > 1.15 {
                continue;
            }
            let radius = clamp(0.06 / max(dist, 0.8), 0.004, 0.04);
            let dv = (ndc - p0) * vec2<f32>(aspect, 1.0);
            alpha = max(alpha, (1.0 - smoothstep(radius * 0.35, radius, length(dv))) * 0.8);
        } else {
            let tail = rel + vec3<f32>(0.08, 1.5, 0.0);
            let clip2 = globals.view_proj * vec4<f32>(cam + tail, 1.0);
            if clip2.w <= 0.1 {
                continue;
            }
            let p1 = clip2.xy / clip2.w;
            let seg = p1 - p0;
            let len2 = max(dot(seg, seg), 1e-6);
            let t = clamp(dot(ndc - p0, seg) / len2, 0.0, 1.0);
            let closest = p0 + seg * t;
            if abs(closest.x) > 1.15 || abs(closest.y) > 1.15 {
                continue;
            }
            let thickness = clamp(0.03 / max(dist, 0.6), 0.0025, 0.05);
            let dv = (ndc - closest) * vec2<f32>(aspect, 1.0);
            alpha = max(alpha, (1.0 - smoothstep(thickness * 0.25, thickness, length(dv))) * 0.85);
        }
    }
    return tint * alpha;
}

struct CloudHit {
    color: vec3<f32>,
    alpha: f32,
    dist: f32,
};

fn cloud_texel(cell: vec2<i32>) -> bool {
    let dims = textureDimensions(cloud_texture);
    let dims_i = vec2<i32>(i32(dims.x), i32(dims.y));
    let wrapped = ((cell % dims_i) + dims_i) % dims_i;
    let texel = textureLoad(cloud_texture, wrapped, 0);
    return texel.a >= globals.cloud_params.z;
}

fn cloud_trace(ray_dir: vec3<f32>, origin: vec3<f32>, clock: f32) -> CloudHit {
    var out = CloudHit(vec3<f32>(0.0), 0.0, 0.0);
    if (globals.env3.x < 0.5 || globals.env.z > 0.5) {
        return out;
    }
    let rd = normalize(ray_dir);
    let cell_size = max(globals.star_data.z, 1.0);
    let thickness = max(globals.star_data.w, 0.001);
    let bottom = globals.env.w;
    let top = bottom + thickness;
    var slab_enter = -1.0e30;
    var slab_exit = 1.0e30;
    if (abs(rd.y) < 1.0e-7) {
        if (origin.y < bottom || origin.y > top) {
            return out;
        }
    } else {
        let ta = (bottom - origin.y) / rd.y;
        let tb = (top - origin.y) / rd.y;
        slab_enter = min(ta, tb);
        slab_exit = max(ta, tb);
    }
    let fog_end = max(globals.cloud_params.y, 1.0);
    let start = max(slab_enter, 0.0);
    let limit = min(slab_exit, fog_end);
    if (start >= limit) {
        return out;
    }
    let drift = clock * globals.cloud_data.w;
    let q0 = vec2<f32>((origin.x + drift) / cell_size, (origin.z + globals.cloud_params.x) / cell_size);
    let rq = vec2<f32>(rd.x / cell_size, rd.z / cell_size);
    let start_point = q0 + rq * start;
    var cell = vec2<i32>(floor(start_point));
    var step_dir = vec2<i32>(0, 0);
    if (rq.x > 1.0e-7) {
        step_dir.x = 1;
    } else if (rq.x < -1.0e-7) {
        step_dir.x = -1;
    }
    if (rq.y > 1.0e-7) {
        step_dir.y = 1;
    } else if (rq.y < -1.0e-7) {
        step_dir.y = -1;
    }
    var t_max = vec2<f32>(1.0e30, 1.0e30);
    var t_delta = vec2<f32>(1.0e30, 1.0e30);
    if (step_dir.x != 0) {
        let edge = f32(cell.x + select(0, 1, rq.x > 0.0));
        t_max.x = (edge - start_point.x) / rq.x + start;
        t_delta.x = 1.0 / abs(rq.x);
    }
    if (step_dir.y != 0) {
        let edge = f32(cell.y + select(0, 1, rq.y > 0.0));
        t_max.y = (edge - start_point.y) / rq.y + start;
        t_delta.y = 1.0 / abs(rq.y);
    }
    let shades = array<f32, 6>(0.7, 1.0, 0.8, 0.8, 0.9, 0.9);
    let inside_slab = origin.y >= bottom && origin.y <= top;
    if (inside_slab && cloud_texel(cell)) {
        var exit_t = slab_exit;
        var face = 6;
        if (slab_exit < t_max.x && slab_exit < t_max.y) {
            face = select(0, 1, rd.y > 0.0);
            exit_t = slab_exit;
        } else if (t_max.x < t_max.y) {
            face = select(4, 5, rd.x > 0.0);
            exit_t = t_max.x;
        } else {
            face = select(2, 3, rd.z > 0.0);
            exit_t = t_max.y;
        }
        let dist = max(exit_t, 0.0);
        let shade = select(1.0, shades[clamp(face, 0, 5)], face < 6);
        out.color = globals.cloud_data.rgb * shade;
        out.alpha = globals.sky_extra.y * (1.0 - clamp(dist / fog_end, 0.0, 1.0));
        out.dist = dist;
        return out;
    }
    var t_enter = start;
    var face = 6;
    if (origin.y < bottom) {
        face = 0;
    } else if (origin.y > top) {
        face = 1;
    }
    for (var i = 0; i < 512; i = i + 1) {
        if (t_enter >= limit) {
            break;
        }
        if (cloud_texel(cell)) {
            let dist = t_enter;
            let shade = select(0.8, shades[clamp(face, 0, 5)], face < 6);
            out.color = globals.cloud_data.rgb * shade;
            out.alpha = globals.sky_extra.y * (1.0 - clamp(dist / fog_end, 0.0, 1.0));
            out.dist = dist;
            return out;
        }
        if (t_max.x < t_max.y) {
            t_enter = t_max.x;
            t_max.x = t_max.x + t_delta.x;
            cell.x = cell.x + step_dir.x;
            face = select(4, 5, rd.x > 0.0);
        } else {
            t_enter = t_max.y;
            t_max.y = t_max.y + t_delta.y;
            cell.y = cell.y + step_dir.y;
            face = select(2, 3, rd.z > 0.0);
        }
    }
    return out;
}

fn sunrise_weight(ray: vec3<f32>, sun_dir: vec3<f32>) -> f32 {
    let sign = select(-1.0, 1.0, sun_dir.x > 0.0);
    let apex = vec3<f32>(sign * 100.0, 0.0, 0.0);
    var best_t = 1e30;
    var weight = 0.0;
    for (var i = 0; i < 16; i = i + 1) {
        let a0 = f32(i) * 0.39269908169872414;
        let a1 = f32(i + 1) * 0.39269908169872414;
        let p0 = vec3<f32>(sign * cos(a0) * 120.0, cos(a0) * 40.0, -sign * sin(a0) * 120.0);
        let p1 = vec3<f32>(sign * cos(a1) * 120.0, cos(a1) * 40.0, -sign * sin(a1) * 120.0);
        let e1 = p0 - apex;
        let e2 = p1 - apex;
        let h = cross(ray, e2);
        let det = dot(e1, h);
        if (abs(det) > 1e-6) {
            let inv = 1.0 / det;
            let s = -apex;
            let u = dot(s, h) * inv;
            if (u >= 0.0 && u <= 1.0) {
                let q = cross(s, e1);
                let v = dot(ray, q) * inv;
                if (v >= 0.0 && u + v <= 1.0) {
                    let t = dot(e2, q) * inv;
                    if (t > 0.0 && t < best_t) {
                        best_t = t;
                        weight = 1.0 - u - v;
                    }
                }
            }
        }
    }
    return weight;
}

fn sky_color(ray_dir: vec3<f32>, ndc: vec2<f32>) -> vec3<f32> {
    let dimension = globals.env.z;
    if (dimension > 0.5 && dimension < 1.5) {
        let nether = globals.sky_bottom.rgb;
        return mix(nether, globals.fog_color.rgb, 0.35);
    }
    if (dimension > 1.5) {
        let ax = abs(ray_dir.x);
        let ay = abs(ray_dir.y);
        let az = abs(ray_dir.z);
        var uv = vec2<f32>(0.0);
        if (ay >= ax && ay >= az) {
            uv = vec2<f32>(ray_dir.x / max(ay, 1e-4), ray_dir.z / max(ay, 1e-4)) * 0.5 + 0.5;
        } else if (ax >= az) {
            uv = vec2<f32>(ray_dir.z / max(ax, 1e-4), ray_dir.y / max(ax, 1e-4)) * 0.5 + 0.5;
        } else {
            uv = vec2<f32>(ray_dir.x / max(az, 1e-4), ray_dir.y / max(az, 1e-4)) * 0.5 + 0.5;
        }
        let tex = textureSampleLevel(end_sky_texture, end_sky_sampler, fract(uv * 16.0), 0.0);
        var color = tex.rgb * (40.0 / 255.0);
        let intensity = globals.flash_data.y;
        if (intensity > 1.0e-5 && globals.flash_data.x > 0.5) {
            let xr = radians(-90.0 - globals.flash_data.z);
            let yr = radians(180.0 - globals.flash_data.w);
            let sx = sin(xr);
            let cx = cos(xr);
            let sy = sin(yr);
            let cy = cos(yr);
            let dir = normalize(vec3<f32>(sx * sy, cx, sx * cy));
            let tx = vec3<f32>(cy, 0.0, -sy);
            let tz = normalize(vec3<f32>(sy * cx, -sx, cy * cx));
            let d = dot(ray_dir, dir);
            if (d > 0.05) {
                let p = ray_dir * (100.0 / d);
                let lx = dot(p, tx) / 60.0;
                let lz = dot(p, tz) / 60.0;
                if (abs(lx) <= 1.0 && abs(lz) <= 1.0) {
                    let f = textureSampleLevel(
                        atlas_texture,
                        atlas_sampler,
                        atlas_tile_uv(globals.flash_data.x, vec2<f32>(lx * 0.5 + 0.5, lz * 0.5 + 0.5)),
                        0.0,
                    );
                    color += f.rgb * f.a * intensity;
                }
            }
        }
        return color;
    }
    let sun_dir = normalize(globals.sun_data.xyz);
    let day = globals.sun_data.w;
    let moon_dir = normalize(globals.sun_data2.xyz);
    let sky_fog_end = max(globals.sky_bottom.w, 1.0);
    var color = globals.fog_color.rgb;
    if (ray_dir.y > 0.0) {
        let hit = ray_dir * (16.0 / ray_dir.y);
        let r = length(hit.xz);
        if (r <= 512.0) {
            let spherical = 16.0 + r * (sqrt(512.0 * 512.0 + 16.0 * 16.0) - 16.0) / 512.0;
            color = mix(globals.sky_top.rgb, globals.fog_color.rgb, clamp(spherical / sky_fog_end, 0.0, 1.0));
        }
    }
    let sunrise = globals.sunrise_data;
    if (sunrise.a > 0.001) {
        let weight = sunrise_weight(ray_dir, sun_dir);
        if (weight > 0.0) {
            color = mix(color, sunrise.rgb, sunrise.a * weight);
        }
    }
    let sun_dot = dot(ray_dir, sun_dir);
    if (sun_dot > 0.01) {
        let rel = ray_dir * (100.0 / sun_dot) - sun_dir * 100.0;
        let axis_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(sun_dir.y) > 0.99);
        let right = normalize(cross(sun_dir, axis_ref));
        let up = cross(right, sun_dir);
        let local = vec2<f32>(dot(rel, right), dot(rel, up)) / 30.0 + 0.5;
        if (local.x >= 0.0 && local.x <= 1.0 && local.y >= 0.0 && local.y <= 1.0) {
            let tex = textureSampleLevel(celestial_texture, cloud_sampler, vec2<f32>(local.x, local.y / 9.0), 0.0);
            color += max(tex.rgb - vec3<f32>(0.11), vec3<f32>(0.0)) * vec3<f32>(1.3, 1.2, 1.0) * smoothstep(-0.05, 0.08, sun_dir.y);
        }
    }
    let moon_dot = dot(ray_dir, moon_dir);
    if (moon_dot > 0.01) {
        let rel = ray_dir * (100.0 / moon_dot) - moon_dir * 100.0;
        let axis_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(moon_dir.y) > 0.99);
        let right = normalize(cross(moon_dir, axis_ref));
        let up = cross(right, moon_dir);
        let local = vec2<f32>(dot(rel, right), dot(rel, up)) / 20.0 + 0.5;
        if (local.x >= 0.0 && local.x <= 1.0 && local.y >= 0.0 && local.y <= 1.0) {
            let phase = globals.sky_extra.z;
            let tex = textureSampleLevel(celestial_texture, cloud_sampler, vec2<f32>(local.x, (1.0 + phase + local.y) / 9.0), 0.0);
            color += max(tex.rgb - vec3<f32>(0.13), vec3<f32>(0.0)) * vec3<f32>(2.2, 2.3, 2.5) * (1.0 - day);
        }
    }
    let star_brightness = globals.star_data.y;
    if (star_brightness > 0.0001) {
        let star_angle = radians(globals.star_data.x);
        let rotated = vec3<f32>(
            ray_dir.x,
            ray_dir.y * cos(star_angle) - ray_dir.z * sin(star_angle),
            ray_dir.y * sin(star_angle) + ray_dir.z * cos(star_angle),
        );
        let dir = vec3<f32>(-rotated.z, rotated.y, rotated.x);
        let ax = abs(dir.x);
        let ay = abs(dir.y);
        let az = abs(dir.z);
        var face = 0.0;
        var s = 0.0;
        var t = 0.0;
        if (ax >= ay && ax >= az) {
            if (dir.x >= 0.0) {
                face = 0.0;
                s = -dir.z / ax;
                t = -dir.y / ax;
            } else {
                face = 1.0;
                s = dir.z / ax;
                t = -dir.y / ax;
            }
        } else if (ay >= az) {
            if (dir.y >= 0.0) {
                face = 2.0;
                s = dir.x / ay;
                t = dir.z / ay;
            } else {
                face = 3.0;
                s = dir.x / ay;
                t = -dir.z / ay;
            }
        } else if (dir.z >= 0.0) {
            face = 4.0;
            s = dir.x / az;
            t = -dir.y / az;
        } else {
            face = 5.0;
            s = -dir.x / az;
            t = -dir.y / az;
        }
        let u = (s + 1.0) * 0.5;
        let v = (1.0 - t) * 0.5;
        let col = face - floor(face / 3.0) * 3.0;
        let row = floor(face / 3.0);
        let uv = clamp(vec2<f32>(col + u, row + v) / vec2<f32>(3.0, 2.0), vec2<f32>(0.0), vec2<f32>(1.0));
        let star = textureSampleLevel(star_texture, cloud_sampler, uv, 0.0).r;
        color += vec3<f32>(star * star_brightness * star_brightness);
    }
    color += weather_colour_ray(ndc, 1e9, globals.sky_right.w);
    if (globals.env3.w > 0.5 && ray_dir.y < 0.0) {
        let r_dark = length(ray_dir.xz) * (-4.0 / ray_dir.y);
        if (r_dark <= 512.0) {
            let spherical = 4.0 + r_dark * (sqrt(512.0 * 512.0 + 4.0 * 4.0) - 4.0) / 512.0;
            color = mix(vec3<f32>(0.0), globals.fog_color.rgb, clamp(spherical / sky_fog_end, 0.0, 1.0));
        }
    }
    return color;
}

fn ray_box_byte(pad0: u32, pad1: u32, pad2: u32, index: u32) -> f32 {
    var value = 0u;
    if (index < 4u) {
        value = (pad0 >> (index * 8u)) & 255u;
    } else if (index < 8u) {
        value = (pad1 >> ((index - 4u) * 8u)) & 255u;
    } else {
        value = (pad2 >> ((index - 8u) * 8u)) & 255u;
    }
    return f32(value) / 255.0;
}

fn ray_box_min(pad0: u32, pad1: u32, pad2: u32, index: u32) -> vec3<f32> {
    let base = index * 6u;
    return vec3<f32>(
        ray_box_byte(pad0, pad1, pad2, base),
        ray_box_byte(pad0, pad1, pad2, base + 1u),
        ray_box_byte(pad0, pad1, pad2, base + 2u),
    );
}

fn ray_box_max(pad0: u32, pad1: u32, pad2: u32, index: u32) -> vec3<f32> {
    let base = index * 6u;
    return vec3<f32>(
        ray_box_byte(pad0, pad1, pad2, base + 3u),
        ray_box_byte(pad0, pad1, pad2, base + 4u),
        ray_box_byte(pad0, pad1, pad2, base + 5u),
    );
}

fn ray_box_local(mat: RayMaterial, local: vec3<f32>, box_index: u32) -> vec3<f32> {
    if ((mat.flags & 64u) == 0u) {
        return local;
    }
    let index = select(0u, 1u, box_index != 0u && (mat.flags & 128u) != 0u);
    let lo = ray_box_min(mat.pad0, mat.pad1, mat.pad2, index);
    let hi = ray_box_max(mat.pad0, mat.pad1, mat.pad2, index);
    return clamp(
        (local - lo) / max(hi - lo, vec3<f32>(0.0001)),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
}

fn ray_box_cast(
    cell_min: vec3<f32>,
    origin: vec3<f32>,
    dir: vec3<f32>,
    inv: vec3<f32>,
    lo: vec3<f32>,
    hi: vec3<f32>,
    min_t: f32,
    max_t: f32,
    index: u32,
) -> BoxHit {
    var out: BoxHit;
    out.hit = false;
    out.t = 0.0;
    out.normal = vec3<f32>(0.0, 1.0, 0.0);
    out.box_index = index;
    let t0 = (cell_min + lo - origin) * inv;
    let t1 = (cell_min + hi - origin) * inv;
    let near = min(t0, t1);
    let far = max(t0, t1);
    let t_enter = max(max(near.x, near.y), near.z);
    let t_exit = min(min(far.x, far.y), far.z);
    if (t_exit < t_enter || t_exit < 0.0 || t_enter > max_t || t_enter < min_t) {
        return out;
    }
    var normal = vec3<f32>(0.0, 0.0, 0.0);
    if (near.x >= near.y && near.x >= near.z) {
        normal.x = select(1.0, -1.0, dir.x > 0.0);
    } else if (near.y >= near.z) {
        normal.y = select(1.0, -1.0, dir.y > 0.0);
    } else {
        normal.z = select(1.0, -1.0, dir.z > 0.0);
    }
    out.hit = true;
    out.t = t_enter;
    out.normal = normal;
    return out;
}

fn ray_quad_rgb(value: u32) -> vec3<f32> {
    return vec3<f32>(
        f32((value >> 16u) & 255u) / 255.0,
        f32((value >> 8u) & 255u) / 255.0,
        f32(value & 255u) / 255.0,
    );
}

fn ray_entity_uv(slot: f32, uv: vec2<f32>) -> vec2<f32> {
    let size = max(globals.atlas_layout.x, 1.0);
    let high = slot >= 128.0;
    let base_y = select(size * 0.375, size * 0.5, high);
    let local = select(slot, slot - 128.0, high);
    let col = local - floor(local / 32.0) * 32.0;
    let row = floor(local / 32.0);
    let pixel = clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999)) * 64.0;
    return vec2<f32>((col * 64.0 + pixel.x) / size, (base_y + row * 64.0 + pixel.y) / size);
}

fn ray_equipment_uv(slot: f32, uv: vec2<f32>) -> vec2<f32> {
    let size = max(globals.atlas_layout.x, 1.0);
    let base_y = size * 0.3125;
    let col = slot - floor(slot / 32.0) * 32.0;
    let row = floor(slot / 32.0);
    let pixel = clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999)) * 64.0;
    return vec2<f32>((col * 64.0 + pixel.x) / size, (base_y + row * 64.0 + pixel.y) / size);
}

fn ray_quad_uv(q: RayQuad, local: vec3<f32>) -> vec2<f32> {
    let e1 = q.c1.xyz - q.c0.xyz;
    let e2 = q.c3.xyz - q.c0.xyz;
    let p = local - q.c0.xyz;
    let u = clamp(dot(p, e1) / max(dot(e1, e1), 1e-8), 0.0, 1.0);
    let v = clamp(dot(p, e2) / max(dot(e2, e2), 1e-8), 0.0, 1.0);
    return mix(mix(q.uv0.xy, q.uv0.zw, u), mix(q.uv1.xy, q.uv1.zw, u), v);
}

fn ray_quad_normal(q: RayQuad) -> vec3<f32> {
    let e1 = q.c1.xyz - q.c0.xyz;
    let e2 = q.c3.xyz - q.c0.xyz;
    return normalize(cross(e1, e2));
}

fn ray_quad_sample(q: RayQuad, local: vec3<f32>) -> vec4<f32> {
    let base_uv = ray_quad_uv(q, local);
    if ((q.qflags & 2u) != 0u) {
        let clock = globals.env3.z;
        let uv = fract(base_uv + vec2<f32>(sin(clock * 0.8 + base_uv.y * 6.0) * 0.03, -clock * 0.12));
        let tex = textureSampleLevel(
            atlas_texture,
            atlas_sampler,
            atlas_tile_uv(globals.layer_data.w, uv),
            0.0,
        );
        let fade = max(sin(clamp(base_uv.y, 0.0, 1.0) * 3.14159265), 0.0);
        return vec4<f32>(tex.rgb * 0.55, tex.a * fade * 0.8);
    }
    let tint = ray_quad_rgb(q.tint);
    if ((q.qflags & 4u) != 0u) {
        let uv = select(
            ray_entity_uv(f32(q.tile), base_uv),
            ray_equipment_uv(f32(q.tile), base_uv),
            (q.qflags & 8u) != 0u,
        );
        let tex = textureSampleLevel(atlas_texture, atlas_sampler, uv, 0.0);
        return vec4<f32>(tex.rgb * tint, tex.a);
    }
    if (q.tile == 0u) {
        return vec4<f32>(tint, 1.0);
    }
    let tex = textureSampleLevel(
        atlas_texture,
        atlas_sampler,
        atlas_tile_uv(f32(q.tile), base_uv),
        0.0,
    );
    return vec4<f32>(tex.rgb * tint, tex.a);
}

fn ray_quad_alpha_ok(alpha: f32, q: RayQuad) -> bool {
    let threshold = select(0.5, 0.3, (q.qflags & 2u) != 0u);
    return alpha >= threshold;
}

fn ray_grid_voxel_cell(cell: vec3<i32>) -> u32 {
    let grid = vec3<i32>(ray.grid_size.xyz);
    if (cell.x < 0 || cell.y < 0 || cell.z < 0 || cell.x >= grid.x || cell.y >= grid.y || cell.z >= grid.z) {
        return 0u;
    }
    let uc = vec3<u32>(cell);
    let bb = uc / vec3<u32>(16u);
    let slot = (bb.z * ray.brick_dims.y + bb.y) * ray.brick_dims.x + bb.x;
    let brick_id = brick_index[slot];
    if (brick_id == 0xffffffffu) {
        return 0u;
    }
    let local_voxel = vec3<u32>(uc.x & 15u, uc.y & 15u, uc.z & 15u);
    return brick_voxels[brick_id * 4096u + (local_voxel.y * 16u + local_voxel.z) * 16u + local_voxel.x];
}

struct QuadHit {
    hit: bool,
    t: f32,
    normal: vec3<f32>,
};

fn ray_quad_cast(
    cell_id: vec3<i32>,
    origin: vec3<f32>,
    dir: vec3<f32>,
    quad_index: u32,
    min_t: f32,
    max_t: f32,
    world_space: bool,
) -> QuadHit {
    var out: QuadHit;
    out.hit = false;
    out.t = 0.0;
    out.normal = vec3<f32>(0.0, 1.0, 0.0);
    let q = ray_quads[quad_index];
    var n = ray_quad_normal(q);
    if (abs(dot(dir, n)) < 0.0001) {
        return out;
    }
    if (dot(dir, n) > 0.0) {
        n = -n;
    }
    let denom = dot(dir, n);
    let cell_min = select(vec3<f32>(cell_id), vec3<f32>(0.0), world_space);
    let c0 = cell_min + q.c0.xyz;
    let t = dot(c0 - origin, n) / denom;
    if (t < min_t || t > max_t) {
        return out;
    }
    let local = origin + dir * t - cell_min;
    let p = local - q.c0.xyz;
    let e1 = q.c1.xyz - q.c0.xyz;
    let e2 = q.c3.xyz - q.c0.xyz;
    let u = dot(p, e1) / max(dot(e1, e1), 1e-8);
    let v = dot(p, e2) / max(dot(e2, e2), 1e-8);
    if (u < -0.0005 || u > 1.0005 || v < -0.0005 || v > 1.0005) {
        return out;
    }
    let sample = ray_quad_sample(q, local);
    if (!ray_quad_alpha_ok(sample.a, q)) {
        return out;
    }
    out.hit = true;
    out.t = t;
    out.normal = n;
    return out;
}

fn ray_model_cast(
    cell_id: vec3<i32>,
    mat: RayMaterial,
    mat_id: u32,
    data: u32,
    origin: vec3<f32>,
    dir: vec3<f32>,
    min_t: f32,
    max_t: f32,
    world_space: bool,
) -> Hit {
    var out: Hit;
    out.hit = false;
    out.t = 0.0;
    out.mat = 0u;
    out.normal = vec3<f32>(0.0, 1.0, 0.0);
    out.data = 0u;
    out.box_index = 0u;
    out.quad_index = 0u;
    out.cell = select(vec3<f32>(cell_id), vec3<f32>(0.0), world_space);
    var best_t = max_t;
    var found = false;
    for (var qi = 0u; qi < mat.geom_count; qi = qi + 1u) {
        let quad_index = mat.geom_offset + qi;
        let qh = ray_quad_cast(cell_id, origin, dir, quad_index, min_t, best_t, world_space);
        if (qh.hit) {
            found = true;
            best_t = qh.t;
            out.t = qh.t;
            out.normal = qh.normal;
            out.quad_index = quad_index;
        }
    }
    if (found) {
        out.hit = true;
        out.mat = mat_id;
        out.data = data;
    }
    return out;
}

"#;

const RAYMARCH_DDA_TRACE: &str = r#"
fn inv_dir(dir: vec3<f32>) -> vec3<f32> {
    var d = dir;
    if (abs(d.x) < 1e-6) { d.x = 1e-6; }
    if (abs(d.y) < 1e-6) { d.y = 1e-6; }
    if (abs(d.z) < 1e-6) { d.z = 1e-6; }
    return 1.0 / d;
}

fn trace_world(origin: vec3<f32>, dir: vec3<f32>, max_t: f32, want_water: bool, skip_solid_start: bool) -> Hit {
    var result: Hit;
    result.hit = false;
    result.t = 0.0;
    result.mat = 0u;
    result.normal = vec3<f32>(0.0, 1.0, 0.0);
    result.data = 0u;
    result.box_index = 0u;
    result.quad_index = 0u;
    result.cell = vec3<f32>(0.0);
    let inv = inv_dir(dir);
    let hi = vec3<f32>(ray.grid_size.xyz);
    let enter_v = (vec3<f32>(0.0) - origin) * inv;
    let exit_v = (hi - origin) * inv;
    let tmin = min(enter_v, exit_v);
    let tmax = max(enter_v, exit_v);
    let t_enter = max(max(tmin.x, tmin.y), tmin.z);
    let t_exit = min(min(tmax.x, tmax.y), tmax.z);
    if (t_exit <= max(t_enter, 0.0) || t_enter >= max_t) {
        return result;
    }
    let bdims = vec3<i32>(ray.brick_dims.xyz);
    let start_t = max(t_enter, 0.0) + 0.0001;
    if (start_t > t_exit) {
        return result;
    }
    let start = origin + dir * start_t;
    var brick = clamp(vec3<i32>(floor(start / 16.0)), vec3<i32>(0), bdims - vec3<i32>(1));
    var bstep = vec3<i32>(0);
    if (dir.x > 0.0) { bstep.x = 1; } else if (dir.x < 0.0) { bstep.x = -1; }
    if (dir.y > 0.0) { bstep.y = 1; } else if (dir.y < 0.0) { bstep.y = -1; }
    if (dir.z > 0.0) { bstep.z = 1; } else if (dir.z < 0.0) { bstep.z = -1; }
    var btmax = vec3<f32>(1e30);
    var btdelta = vec3<f32>(1e30);
    if (bstep.x > 0) {
        btmax.x = (f32(brick.x + 1) * 16.0 - origin.x) * inv.x;
        btdelta.x = 16.0 * inv.x;
    } else if (bstep.x < 0) {
        btmax.x = (f32(brick.x) * 16.0 - origin.x) * inv.x;
        btdelta.x = -16.0 * inv.x;
    }
    if (bstep.y > 0) {
        btmax.y = (f32(brick.y + 1) * 16.0 - origin.y) * inv.y;
        btdelta.y = 16.0 * inv.y;
    } else if (bstep.y < 0) {
        btmax.y = (f32(brick.y) * 16.0 - origin.y) * inv.y;
        btdelta.y = -16.0 * inv.y;
    }
    if (bstep.z > 0) {
        btmax.z = (f32(brick.z + 1) * 16.0 - origin.z) * inv.z;
        btdelta.z = 16.0 * inv.z;
    } else if (bstep.z < 0) {
        btmax.z = (f32(brick.z) * 16.0 - origin.z) * inv.z;
        btdelta.z = -16.0 * inv.z;
    }
    var t_brick = start_t;
    var skipping = skip_solid_start;
    var entering_normal = vec3<f32>(0.0, 1.0, 0.0);
    for (var bi_iter = 0; bi_iter < 256; bi_iter = bi_iter + 1) {
        if (brick.x < 0 || brick.y < 0 || brick.z < 0 || brick.x >= bdims.x || brick.y >= bdims.y || brick.z >= bdims.z) {
            break;
        }
        let bslot = (u32(brick.z) * ray.brick_dims.y + u32(brick.y)) * ray.brick_dims.x + u32(brick.x);
        let brick_id = brick_index[bslot];
        let next_brick_t = min(min(btmax.x, btmax.y), btmax.z);
        if (brick_id != 0xffffffffu) {
            let brick_lo = brick * 16;
            let pos_b = origin + dir * t_brick;
            var cell = clamp(vec3<i32>(floor(pos_b)), brick_lo, brick_lo + vec3<i32>(15));
            var vtmax = vec3<f32>(1e30);
            var vtdelta = vec3<f32>(1e30);
            if (bstep.x > 0) {
                vtmax.x = (f32(cell.x + 1) - origin.x) * inv.x;
                vtdelta.x = inv.x;
            } else if (bstep.x < 0) {
                vtmax.x = (f32(cell.x) - origin.x) * inv.x;
                vtdelta.x = -inv.x;
            }
            if (bstep.y > 0) {
                vtmax.y = (f32(cell.y + 1) - origin.y) * inv.y;
                vtdelta.y = inv.y;
            } else if (bstep.y < 0) {
                vtmax.y = (f32(cell.y) - origin.y) * inv.y;
                vtdelta.y = -inv.y;
            }
            if (bstep.z > 0) {
                vtmax.z = (f32(cell.z + 1) - origin.z) * inv.z;
                vtdelta.z = inv.z;
            } else if (bstep.z < 0) {
                vtmax.z = (f32(cell.z) - origin.z) * inv.z;
                vtdelta.z = -inv.z;
            }
            var t_voxel = t_brick;
            var vox_normal = entering_normal;
            for (var vi_iter = 0; vi_iter < 64; vi_iter = vi_iter + 1) {
                if (cell.x < brick_lo.x || cell.x > brick_lo.x + 15 || cell.y < brick_lo.y || cell.y > brick_lo.y + 15 || cell.z < brick_lo.z || cell.z > brick_lo.z + 15) {
                    break;
                }
                let lx = u32(cell.x - brick_lo.x);
                let ly = u32(cell.y - brick_lo.y);
                let lz = u32(cell.z - brick_lo.z);
                let data = brick_voxels[brick_id * 4096u + (ly * 16u + lz) * 16u + lx];
                if (skipping) {
                    if (data == 0u) {
                        skipping = false;
                    } else {
                        let mat_id = data & 0xffffu;
                        if (mat_id == 0u || (materials[mat_id].flags & 1u) != 0u) {
                            skipping = false;
                        }
                    }
                }
                let next_t = min(min(vtmax.x, vtmax.y), vtmax.z);
                if (!skipping && data != 0u) {
                    let mat_id = data & 0xffffu;
                    if (mat_id != 0u) {
                        let mat = materials[mat_id];
                        let flags = mat.flags;
                        let is_water = (flags & 1u) != 0u;
                        if (want_water == is_water) {
                            if ((flags & 65536u) != 0u) {
                                let mh = ray_model_cast(
                                    cell,
                                    mat,
                                    mat_id,
                                    data,
                                    origin,
                                    dir,
                                    t_voxel - 0.001,
                                    min(next_t, max_t),
                                    (flags & 262144u) != 0u,
                                );
                                if (mh.hit) {
                                    return mh;
                                }
                            } else if ((flags & 64u) != 0u) {
                                var best: BoxHit;
                                best.hit = false;
                                best.t = 0.0;
                                best.normal = vec3<f32>(0.0, 1.0, 0.0);
                                best.box_index = 0u;
                                let count = select(1u, 2u, (flags & 128u) != 0u);
                                let limit = min(next_t, max_t);
                                for (var bi = 0u; bi < count; bi = bi + 1u) {
                                    let lo = ray_box_min(mat.pad0, mat.pad1, mat.pad2, bi);
                                    let hi = ray_box_max(mat.pad0, mat.pad1, mat.pad2, bi);
                                    let bh = ray_box_cast(vec3<f32>(cell), origin, dir, inv, lo, hi, t_voxel - 0.001, limit, bi);
                                    if (bh.hit && (!best.hit || bh.t < best.t)) {
                                        best = bh;
                                    }
                                }
                                if (best.hit) {
                                    result.hit = true;
                                    result.t = best.t;
                                    result.mat = mat_id;
                                    result.normal = best.normal;
                                    result.data = data;
                                    result.box_index = best.box_index;
                                    result.quad_index = 0u;
                                    result.cell = vec3<f32>(cell);
                                    return result;
                                }
                            } else {
                                result.hit = true;
                                result.t = t_voxel;
                                result.mat = mat_id;
                                result.normal = vox_normal;
                                result.data = data;
                                result.quad_index = 0u;
                                result.cell = vec3<f32>(cell);
                                return result;
                            }
                        }
                    }
                }
                if (data == 0u) {
                    let limit = min(next_t, max_t);
                    for (var dy = 1u; dy <= 2u; dy = dy + 1u) {
                        let below = vec3<i32>(cell.x, cell.y - i32(dy), cell.z);
                        let bdata = ray_grid_voxel_cell(below);
                        let bmat_id = bdata & 0xffffu;
                        if (bdata != 0u && bmat_id != 0u) {
                            let bmat = materials[bmat_id];
                            if ((bmat.flags & 65536u) != 0u) {
                                let mh = ray_model_cast(
                                    below,
                                    bmat,
                                    bmat_id,
                                    bdata,
                                    origin,
                                    dir,
                                    t_voxel,
                                    limit,
                                    (bmat.flags & 262144u) != 0u,
                                );
                                if (mh.hit) {
                                    return mh;
                                }
                            }
                        }
                    }
                    for (var ay = 1u; ay <= 2u; ay = ay + 1u) {
                        let above = vec3<i32>(cell.x, cell.y + i32(ay), cell.z);
                        let adata = ray_grid_voxel_cell(above);
                        let amat_id = adata & 0xffffu;
                        if (adata != 0u && amat_id != 0u) {
                            let amat = materials[amat_id];
                            if ((amat.flags & 65536u) != 0u) {
                                let mh = ray_model_cast(
                                    above,
                                    amat,
                                    amat_id,
                                    adata,
                                    origin,
                                    dir,
                                    t_voxel,
                                    limit,
                                    (amat.flags & 262144u) != 0u,
                                );
                                if (mh.hit) {
                                    return mh;
                                }
                            }
                        }
                    }
                }
                if (next_t > next_brick_t || next_t > max_t) {
                    break;
                }
                if (vtmax.x <= vtmax.y && vtmax.x <= vtmax.z) {
                    cell.x += bstep.x;
                    t_voxel = vtmax.x;
                    vtmax.x += vtdelta.x;
                    if (bstep.x > 0) {
                        vox_normal = vec3<f32>(-1.0, 0.0, 0.0);
                    } else {
                        vox_normal = vec3<f32>(1.0, 0.0, 0.0);
                    }
                } else if (vtmax.y <= vtmax.z) {
                    cell.y += bstep.y;
                    t_voxel = vtmax.y;
                    vtmax.y += vtdelta.y;
                    if (bstep.y > 0) {
                        vox_normal = vec3<f32>(0.0, -1.0, 0.0);
                    } else {
                        vox_normal = vec3<f32>(0.0, 1.0, 0.0);
                    }
                } else {
                    cell.z += bstep.z;
                    t_voxel = vtmax.z;
                    vtmax.z += vtdelta.z;
                    if (bstep.z > 0) {
                        vox_normal = vec3<f32>(0.0, 0.0, -1.0);
                    } else {
                        vox_normal = vec3<f32>(0.0, 0.0, 1.0);
                    }
                }
            }
        }
        if (next_brick_t > t_exit || next_brick_t > max_t) {
            break;
        }
        if (btmax.x <= btmax.y && btmax.x <= btmax.z) {
            brick.x += bstep.x;
            btmax.x += btdelta.x;
            entering_normal = vec3<f32>(select(1.0, -1.0, bstep.x > 0), 0.0, 0.0);
        } else if (btmax.y <= btmax.z) {
            brick.y += bstep.y;
            btmax.y += btdelta.y;
            entering_normal = vec3<f32>(0.0, select(1.0, -1.0, bstep.y > 0), 0.0);
        } else {
            brick.z += bstep.z;
            btmax.z += btdelta.z;
            entering_normal = vec3<f32>(0.0, 0.0, select(1.0, -1.0, bstep.z > 0));
        }
        t_brick = next_brick_t + 0.0001;
        if (t_brick > t_exit || t_brick > max_t) {
            break;
        }
    }
    return result;
}

fn trace_ray(origin: vec3<f32>, dir: vec3<f32>, max_t: f32, want_water: bool, skip_solid_start: bool) -> Hit {
    return trace_world(origin, dir, max_t, want_water, skip_solid_start);
}

"#;

const RAYMARCH_QUERY_DECLS: &str = r#"
@group(1) @binding(8) var ray_solid_accel: acceleration_structure;
@group(1) @binding(9) var ray_water_accel: acceleration_structure;
@group(1) @binding(10) var<storage, read> ray_solid_prims: array<u32>;
@group(1) @binding(11) var<storage, read> ray_water_prims: array<u32>;
@group(1) @binding(15) var<storage, read> ray_solid_models: array<vec4<u32>>;
@group(1) @binding(16) var ray_entity_accel: acceleration_structure;
@group(1) @binding(17) var<storage, read> ray_entity_prims: array<u32>;
"#;

const RAYMARCH_QUERY_TRACE: &str = r#"
fn ray_inv_dir(dir: vec3<f32>) -> vec3<f32> {
    var d = dir;
    if (abs(d.x) < 1e-6) { d.x = 1e-6; }
    if (abs(d.y) < 1e-6) { d.y = 1e-6; }
    if (abs(d.z) < 1e-6) { d.z = 1e-6; }
    return 1.0 / d;
}

fn ray_normal_from_face(face: u32) -> vec3<f32> {
    switch (face) {
        case 0u: { return vec3<f32>(1.0, 0.0, 0.0); }
        case 1u: { return vec3<f32>(-1.0, 0.0, 0.0); }
        case 2u: { return vec3<f32>(0.0, 1.0, 0.0); }
        case 3u: { return vec3<f32>(0.0, -1.0, 0.0); }
        case 4u: { return vec3<f32>(0.0, 0.0, 1.0); }
        default: { return vec3<f32>(0.0, 0.0, -1.0); }
    }
}

fn ray_cell_voxel(pos: vec3<f32>) -> u32 {
    let cell = vec3<i32>(floor(pos));
    let grid = vec3<i32>(ray.grid_size.xyz);
    if (cell.x < 0 || cell.y < 0 || cell.z < 0 || cell.x >= grid.x || cell.y >= grid.y || cell.z >= grid.z) {
        return 0xffffffffu;
    }
    let uc = vec3<u32>(cell);
    let bb = uc / vec3<u32>(16u);
    let slot = (bb.z * ray.brick_dims.y + bb.y) * ray.brick_dims.x + bb.x;
    let brick_id = brick_index[slot];
    if (brick_id == 0xffffffffu) {
        return 0u;
    }
    let local_voxel = vec3<u32>(uc.x & 15u, uc.y & 15u, uc.z & 15u);
    return brick_voxels[brick_id * 4096u + (local_voxel.y * 16u + local_voxel.z) * 16u + local_voxel.x];
}

fn ray_skip_solid_tmin(origin: vec3<f32>, dir: vec3<f32>, max_t: f32) -> f32 {
    let probe = origin + dir * 0.0005;
    let first = ray_cell_voxel(probe);
    if (first == 0xffffffffu) {
        return max_t;
    }
    let first_mat = first & 0xffffu;
    if (first == 0u || first_mat == 0u || (materials[first_mat].flags & 1u) != 0u) {
        return 0.0001;
    }
    let inv = ray_inv_dir(dir);
    var cell = vec3<i32>(floor(probe));
    var vtmax = vec3<f32>(1e30);
    var vtdelta = vec3<f32>(1e30);
    if (dir.x > 0.0) {
        vtmax.x = (f32(cell.x + 1) - origin.x) * inv.x;
        vtdelta.x = inv.x;
    } else if (dir.x < 0.0) {
        vtmax.x = (f32(cell.x) - origin.x) * inv.x;
        vtdelta.x = -inv.x;
    }
    if (dir.y > 0.0) {
        vtmax.y = (f32(cell.y + 1) - origin.y) * inv.y;
        vtdelta.y = inv.y;
    } else if (dir.y < 0.0) {
        vtmax.y = (f32(cell.y) - origin.y) * inv.y;
        vtdelta.y = -inv.y;
    }
    if (dir.z > 0.0) {
        vtmax.z = (f32(cell.z + 1) - origin.z) * inv.z;
        vtdelta.z = inv.z;
    } else if (dir.z < 0.0) {
        vtmax.z = (f32(cell.z) - origin.z) * inv.z;
        vtdelta.z = -inv.z;
    }
    let grid = vec3<i32>(ray.grid_size.xyz);
    for (var step = 0u; step < 256u; step = step + 1u) {
        let next = min(vtmax.x, min(vtmax.y, vtmax.z));
        if (next > max_t) {
            break;
        }
        if (vtmax.x <= vtmax.y && vtmax.x <= vtmax.z) {
            cell.x += select(-1, 1, dir.x > 0.0);
            vtmax.x += vtdelta.x;
        } else if (vtmax.y <= vtmax.z) {
            cell.y += select(-1, 1, dir.y > 0.0);
            vtmax.y += vtdelta.y;
        } else {
            cell.z += select(-1, 1, dir.z > 0.0);
            vtmax.z += vtdelta.z;
        }
        let t = next + 0.0005;
        if (cell.x < 0 || cell.y < 0 || cell.z < 0 || cell.x >= grid.x || cell.y >= grid.y || cell.z >= grid.z) {
            return max_t;
        }
        let data = ray_cell_voxel(origin + dir * t);
        let mat_id = data & 0xffffu;
        if (data == 0u || mat_id == 0u || (materials[mat_id].flags & 1u) != 0u) {
            return t;
        }
    }
    return max_t;
}

struct RayQueryHit {
    kind: u32,
    t: f32,
    primitive: u32,
    entity: bool,
};

fn ray_query_solid_closest(origin: vec3<f32>, dir: vec3<f32>, tmin: f32, max_t: f32) -> RayQueryHit {
    var best = RayQueryHit(0u, max_t, 0u, false);
    var rq: ray_query;
    rayQueryInitialize(&rq, ray_solid_accel, RayDesc(0u, 0xffu, tmin, max_t, origin, dir));
    while (rayQueryProceed(&rq)) {}
    let solid_hit = rayQueryGetCommittedIntersection(&rq);
    if (solid_hit.kind == RAY_QUERY_INTERSECTION_TRIANGLE) {
        best = RayQueryHit(solid_hit.kind, solid_hit.t, solid_hit.primitive_index, false);
    }
    var rqe: ray_query;
    rayQueryInitialize(&rqe, ray_entity_accel, RayDesc(0u, 0xffu, tmin, max_t, origin, dir));
    while (rayQueryProceed(&rqe)) {}
    let entity_hit = rayQueryGetCommittedIntersection(&rqe);
    if (entity_hit.kind == RAY_QUERY_INTERSECTION_TRIANGLE && (best.kind != RAY_QUERY_INTERSECTION_TRIANGLE || entity_hit.t < best.t)) {
        best = RayQueryHit(entity_hit.kind, entity_hit.t, entity_hit.primitive_index, true);
    }
    return best;
}

fn ray_query_solid(origin: vec3<f32>, dir: vec3<f32>, max_t: f32, skip_solid_start: bool) -> Hit {
    var result: Hit;
    result.hit = false;
    result.t = 0.0;
    result.mat = 0u;
    result.normal = vec3<f32>(0.0, 1.0, 0.0);
    result.data = 0u;
    result.box_index = 0u;
    result.quad_index = 0u;
    result.cell = vec3<f32>(0.0);
    var tmin = select(0.0001, ray_skip_solid_tmin(origin, dir, max_t), skip_solid_start);
    for (var attempt = 0u; attempt < 256u; attempt = attempt + 1u) {
        let intersection = ray_query_solid_closest(origin, dir, tmin, max_t);
        if (intersection.kind != RAY_QUERY_INTERSECTION_TRIANGLE) {
            return result;
        }
        let packed = select(ray_solid_prims[intersection.primitive >> 1u], ray_entity_prims[intersection.primitive >> 1u], intersection.entity);
        let opcode = packed >> 29u;
        let hit_t = intersection.t;
        if (opcode == 7u) {
            let model_index = packed & 0x1fffffffu;
            let mp = ray_solid_models[model_index];
            let quad_index = mp.x;
            let q = ray_quads[quad_index];
            let cell = vec3<f32>(f32(mp.z & 0xffffu), f32(mp.z >> 16u), f32(mp.w));
            let local = (origin + dir * hit_t) - cell;
            var normal = ray_quad_normal(q);
            if (dot(dir, normal) > 0.0) {
                normal = -normal;
            }
            let sample = ray_quad_sample(q, local);
            if (!ray_quad_alpha_ok(sample.a, q)) {
                tmin = hit_t + 0.001;
                if (tmin >= max_t) {
                    return result;
                }
                continue;
            }
            let data = mp.y;
            let mat_id = data & 0xffffu;
            if (data == 0u || mat_id == 0u || (materials[mat_id].flags & 1u) != 0u) {
                tmin = hit_t + 0.001;
                if (tmin >= max_t) {
                    return result;
                }
                continue;
            }
            result.hit = true;
            result.t = hit_t;
            result.mat = mat_id;
            result.normal = normal;
            result.data = data;
            result.box_index = 0u;
            result.quad_index = quad_index;
            result.cell = cell;
            return result;
        }
        let face = opcode;
        let normal = ray_normal_from_face(face);
        let brick_id = packed & 0xffffu;
        let local = (packed >> 16u) & 0xfffu;
        let box_index = (packed >> 28u) & 1u;
        let data = brick_voxels[brick_id * 4096u + local];
        let mat_id = data & 0xffffu;
        if (data == 0u || mat_id == 0u || (materials[mat_id].flags & 1u) != 0u) {
            tmin = hit_t + 0.001;
            if (tmin >= max_t) {
                return result;
            }
            continue;
        }
        result.hit = true;
        result.t = hit_t;
        result.mat = mat_id;
        result.normal = normal;
        result.data = data;
        result.box_index = box_index;
        result.quad_index = 0u;
        result.cell = vec3<f32>(0.0);
        return result;
    }
    return result;
}

fn ray_query_water(origin: vec3<f32>, dir: vec3<f32>, max_t: f32) -> Hit {
    var result: Hit;
    result.hit = false;
    result.t = 0.0;
    result.mat = 0u;
    result.normal = vec3<f32>(0.0, 1.0, 0.0);
    result.data = 0u;
    result.box_index = 0u;
    result.quad_index = 0u;
    result.cell = vec3<f32>(0.0);
    let probe = origin + dir * 0.0001;
    let data = ray_cell_voxel(probe);
    let mat_id = data & 0xffffu;
    if (data != 0u && data != 0xffffffffu && mat_id != 0u && (materials[mat_id].flags & 1u) != 0u) {
        result.hit = true;
        result.t = 0.0001;
        result.mat = mat_id;
        result.normal = vec3<f32>(0.0, 1.0, 0.0);
        result.data = data;
        return result;
    }
    var rq: ray_query;
    rayQueryInitialize(&rq, ray_water_accel, RayDesc(0u, 0xffu, 0.0001, max_t, origin, dir));
    while (rayQueryProceed(&rq)) {}
    let intersection = rayQueryGetCommittedIntersection(&rq);
    if (intersection.kind != RAY_QUERY_INTERSECTION_TRIANGLE) {
        return result;
    }
    let packed = ray_water_prims[intersection.primitive_index >> 1u];
    let face = packed >> 29u;
    let brick_id = packed & 0xffffu;
    let local = (packed >> 16u) & 0xfffu;
    let hit_data = brick_voxels[brick_id * 4096u + local];
    let hit_mat = hit_data & 0xffffu;
    if (hit_data == 0u || hit_mat == 0u) {
        return result;
    }
    result.hit = true;
    result.t = intersection.t;
    result.mat = hit_mat;
    result.normal = ray_normal_from_face(face);
    result.data = hit_data;
    return result;
}

fn trace_ray(origin: vec3<f32>, dir: vec3<f32>, max_t: f32, want_water: bool, skip_solid_start: bool) -> Hit {
    if (want_water) {
        return ray_query_water(origin, dir, max_t);
    }
    return ray_query_solid(origin, dir, max_t, skip_solid_start);
}
"#;

const RAYMARCH_TAIL: &str = r#"
fn unpack_rgb(value: u32) -> vec3<f32> {
    return vec3<f32>(
        f32((value >> 16u) & 255u) / 255.0,
        f32((value >> 8u) & 255u) / 255.0,
        f32(value & 255u) / 255.0,
    );
}

fn face_from_normal(n: vec3<f32>) -> u32 {
    if (n.x > 0.5) { return 0u; }
    if (n.x < -0.5) { return 1u; }
    if (n.y > 0.5) { return 2u; }
    if (n.y < -0.5) { return 3u; }
    if (n.z > 0.5) { return 4u; }
    return 5u;
}

fn face_shade(face: u32) -> f32 {
    switch (face) {
        case 0u: { return 0.91; }
        case 1u: { return 0.77; }
        case 2u: { return 1.0; }
        case 3u: { return 0.54; }
        case 4u: { return 0.87; }
        default: { return 0.71; }
    }
}

fn face_tile(mat: RayMaterial, face: u32, is_water: bool) -> u32 {
    if (mat.fluid_tile != 0u && (is_water || (mat.flags & 2u) != 0u)) {
        return mat.fluid_tile;
    }
    switch (face) {
        case 0u: { return mat.tiles0 & 0xffffu; }
        case 1u: { return (mat.tiles0 >> 16u) & 0xffffu; }
        case 2u: { return mat.tiles1 & 0xffffu; }
        case 3u: { return (mat.tiles1 >> 16u) & 0xffffu; }
        case 4u: { return mat.tiles2 & 0xffffu; }
        default: { return (mat.tiles2 >> 16u) & 0xffffu; }
    }
}

fn face_uv(face: u32, local: vec3<f32>) -> vec2<f32> {
    if (face <= 1u) {
        return vec2<f32>(local.z, 1.0 - local.y);
    }
    if (face <= 3u) {
        return vec2<f32>(local.x, local.z);
    }
    return vec2<f32>(local.x, 1.0 - local.y);
}

fn ray_box_uv(mat: RayMaterial, face: u32, local: vec3<f32>) -> vec2<f32> {
    let uv = face_uv(face, local);
    if ((mat.flags & 64u) == 0u) {
        return uv;
    }
    var packed = select(mat.plant_tile, mat.fluid_tile, face == 2u || face == 3u);
    if (packed == 0u) {
        packed = mat.plant_tile;
    }
    if (packed == 0u) {
        return uv;
    }
    let lo = vec2<f32>(f32(packed & 255u), f32((packed >> 8u) & 255u)) / 255.0;
    let hi = vec2<f32>(f32((packed >> 16u) & 255u), f32((packed >> 24u) & 255u)) / 255.0;
    return mix(lo, hi, uv);
}

fn material_color(mat: RayMaterial, face: u32, local: vec3<f32>, is_water: bool) -> vec3<f32> {
    let tile = face_tile(mat, face, is_water);
    if (tile == 0u) {
        return unpack_rgb(mat.base_color);
    }
    let tint = select(unpack_rgb(mat.tint), unpack_rgb(mat.top_tint), face == 2u);
    let uv = ray_box_uv(mat, face, local);
    let tex = textureSampleLevel(atlas_texture, atlas_sampler, atlas_tile_uv(f32(tile), uv), 0.0);
    return tex.rgb * tint;
}

fn apply_fog(lit: vec3<f32>, rel: vec3<f32>) -> vec3<f32> {
    let delta = rel - globals.camera_rel.xyz;
    let dist = select(length(delta), dot(delta, globals.sky_cam.xyz), globals.sky_extra.w > 0.5);
    let span = max(globals.params.y - globals.params.x, 0.001);
    let t = clamp((dist - globals.params.x) / span, 0.0, 1.0);
    let underwater = globals.fog_color.a > 0.5;
    let fog = select(t * t, clamp(pow(t, 0.65) * 1.05 + 0.15, 0.0, 0.94), underwater);
    let fog_rgb = globals.fog_color.rgb;
    let uw_fog = globals.water_fog.rgb * 1.25 + globals.water_tint.rgb * 0.08 + vec3<f32>(0.0, 0.006, 0.012);
    var caustic_lit = lit;
    if (underwater) {
        let clock = globals.water_a.x;
        let c = water_caustic(rel.xz + rel.y * vec2<f32>(0.31, 0.17), clock, globals.water_b.w) * clamp(globals.sun_data.w, 0.08, 1.0);
        caustic_lit = lit * (1.0 + c * 0.6);
    }
    var out = mix(caustic_lit, select(fog_rgb, uw_fog, underwater), fog);
    if (globals.effects.x > 0.5 && !underwater) {
        let dir = normalize(delta + vec3<f32>(1e-5, 0.0, 0.0));
        let sun_dir = normalize(globals.sun_data.xyz + vec3<f32>(1e-5, 0.0, 0.0));
        let day = clamp(globals.sun_data.w, 0.0, 1.0);
        let scatter = max(dot(dir, sun_dir), 0.0) * day;
        let haze = vec3<f32>(1.0, 0.86, 0.68) * (scatter * 0.05 * fog) + globals.sunrise_data.rgb * (globals.sunrise_data.a * 0.06 * fog);
        out = out + haze;
    }
    return out;
}

fn hit_quad_sample(hit: Hit, world_rel: vec3<f32>) -> vec4<f32> {
    let q = ray_quads[hit.quad_index];
    let grid_pos = world_rel - ray.grid_origin.xyz;
    let local = grid_pos - hit.cell;
    return ray_quad_sample(q, local);
}

struct FarTile {
    ox: f32,
    oz: f32,
    cell: f32,
    side: f32,
    cells: u32,
    maxh: f32,
    valid: bool,
};

struct FarSample {
    height: f32,
    mat: u32,
    tint: vec3<f32>,
    uv: f32,
    ok: bool,
};

fn far_word(index: u32) -> u32 {
    return brick_voxels[ray.far_tile_base.x + index];
}

fn far_f32(index: u32) -> f32 {
    return bitcast<f32>(far_word(index));
}

struct FarLookupResult {
    id: u32,
    level: i32,
};

fn far_level_lookup(p: vec2<f32>, li: i32) -> u32 {
    let info = ray.far_levels[li];
    if (info.z <= 0) {
        return 0xffffffffu;
    }
    let side = 16.0 * f32(1u << u32(li));
    let tx = i32(floor(p.x / side));
    let tz = i32(floor(p.y / side));
    let lx = tx - info.x;
    let lz = tz - info.y;
    if (lx < 0 || lz < 0 || lx >= info.z || lz >= info.w) {
        return 0xffffffffu;
    }
    return far_word(ray.far_bases[li].x + u32(lz) * u32(info.z) + u32(lx));
}

fn far_lookup(p: vec2<f32>, hint: i32) -> FarLookupResult {
    var result: FarLookupResult;
    result.id = 0xffffffffu;
    result.level = hint;
    let start = clamp(hint, 0, 9);
    var li = start;
    loop {
        let id = far_level_lookup(p, li);
        if (id != 0xffffffffu) {
            result.id = id;
            result.level = li;
            return result;
        }
        if (li == 9) {
            break;
        }
        li = li + 1;
    }
    li = start - 1;
    loop {
        if (li < 0) {
            break;
        }
        let id = far_level_lookup(p, li);
        if (id != 0xffffffffu) {
            result.id = id;
            result.level = li;
            return result;
        }
        li = li - 1;
    }
    return result;
}

fn far_start_t(origin: vec3<f32>, dir: vec3<f32>) -> f32 {
    let lo = vec2<f32>(0.0, 0.0);
    let hi = vec2<f32>(f32(ray.grid_size.x), f32(ray.grid_size.z));
    let o = origin.xz;
    let d = dir.xz;
    var t_enter = 0.0;
    var t_exit = 1.0e30;
    if (abs(d.x) < 1.0e-6) {
        if (o.x < lo.x || o.x > hi.x) {
            return 0.0;
        }
    } else {
        let t1 = (lo.x - o.x) / d.x;
        let t2 = (hi.x - o.x) / d.x;
        t_enter = max(t_enter, min(t1, t2));
        t_exit = min(t_exit, max(t1, t2));
    }
    if (abs(d.y) < 1.0e-6) {
        if (o.y < lo.y || o.y > hi.y) {
            return 0.0;
        }
    } else {
        let t1 = (lo.y - o.y) / d.y;
        let t2 = (hi.y - o.y) / d.y;
        t_enter = max(t_enter, min(t1, t2));
        t_exit = min(t_exit, max(t1, t2));
    }
    if (t_exit < t_enter || t_exit <= 0.0) {
        return 0.0;
    }
    return t_exit;
}

fn far_tile_info(id: u32) -> FarTile {
    let base = ray.far_tile_base.y + id * 8u;
    var t: FarTile;
    t.ox = far_f32(base);
    t.oz = far_f32(base + 1u);
    t.cell = far_f32(base + 2u);
    let second = base + 4u;
    t.cells = far_word(second);
    t.maxh = far_f32(second + 1u);
    t.side = far_f32(second + 2u);
    t.valid = t.cell > 0.0 && t.side > 0.0;
    return t;
}

fn far_cell_sample(t: FarTile, p: vec2<f32>) -> FarSample {
    var s: FarSample;
    s.height = -1.0e30;
    s.mat = 0u;
    s.tint = vec3<f32>(1.0);
    s.uv = 1.0;
    s.ok = false;
    let lx = p.x - t.ox;
    let lz = p.y - t.oz;
    let u = lx / t.cell;
    let v = lz / t.cell;
    let ix = clamp(i32(floor(u)), 0, 15);
    let iz = clamp(i32(floor(v)), 0, 15);
    let fx = clamp(u - f32(ix), 0.0, 1.0);
    let fz = clamp(v - f32(iz), 0.0, 1.0);
    let idx = t.cells + (u32(iz) * 16u + u32(ix)) * 10u;
    let h0 = far_f32(idx);
    let h1 = far_f32(idx + 1u);
    let h2 = far_f32(idx + 2u);
    let h3 = far_f32(idx + 3u);
    if (h0 < -1.0e20 && h1 < -1.0e20 && h2 < -1.0e20 && h3 < -1.0e20) {
        return s;
    }
    let hz0 = mix(h3, h2, fx);
    let hz1 = mix(h0, h1, fx);
    s.height = mix(hz0, hz1, fz);
    let c0 = unpack_rgb(far_word(idx + 4u));
    let c1 = unpack_rgb(far_word(idx + 5u));
    let c2 = unpack_rgb(far_word(idx + 6u));
    let c3 = unpack_rgb(far_word(idx + 7u));
    let cz0 = mix(c3, c2, fx);
    let cz1 = mix(c0, c1, fx);
    s.tint = mix(cz0, cz1, fz);
    s.mat = far_word(idx + 8u);
    s.uv = far_f32(idx + 9u);
    s.ok = s.mat != 0u;
    return s;
}

fn far_exit_t(origin: vec3<f32>, dir: vec3<f32>, t: FarTile) -> f32 {
    let lo = vec2<f32>(t.ox, t.oz);
    let hi = lo + vec2<f32>(t.side, t.side);
    var tx = 1.0e30;
    if (dir.x > 1.0e-6) {
        tx = (hi.x - origin.x) / dir.x;
    } else if (dir.x < -1.0e-6) {
        tx = (lo.x - origin.x) / dir.x;
    }
    var tz = 1.0e30;
    if (dir.z > 1.0e-6) {
        tz = (hi.y - origin.z) / dir.z;
    } else if (dir.z < -1.0e-6) {
        tz = (lo.y - origin.z) / dir.z;
    }
    return min(tx, tz);
}

fn trace_far(origin: vec3<f32>, dir: vec3<f32>, max_t: f32) -> Hit {
    var result: Hit;
    result.hit = false;
    result.t = 0.0;
    result.mat = 0u;
    result.normal = vec3<f32>(0.0, 1.0, 0.0);
    result.data = 0u;
    result.box_index = 0u;
    result.quad_index = 0u;
    result.cell = vec3<f32>(0.0);
    let range = min(max_t, ray.far_params.x);
    if (range <= 0.0) {
        return result;
    }
    var t = far_start_t(origin, dir);
    t = min(t + 0.02, range);
    var prev = t;
    var id = 0xffffffffu;
    var hint = 9;
    var info: FarTile;
    info.ox = 0.0;
    info.oz = 0.0;
    info.cell = 1.0;
    info.side = 1.0;
    info.cells = 0u;
    info.maxh = 0.0;
    info.valid = false;
    for (var iter = 0u; iter < 280u; iter = iter + 1u) {
        if (t >= range) {
            return result;
        }
        let p = origin.xz + dir.xz * t;
        let y = origin.y + dir.y * t;
        if (dir.y >= 0.0 && y > ray.far_params.y) {
            return result;
        }
        if (id == 0xffffffffu
            || p.x < info.ox
            || p.x >= info.ox + info.side
            || p.y < info.oz
            || p.y >= info.oz + info.side)
        {
            let found = far_lookup(p, hint);
            if (found.id == 0xffffffffu) {
                id = 0xffffffffu;
                hint = 0;
                prev = t;
                t = min(t + 16.0, range);
                continue;
            }
            id = found.id;
            hint = found.level;
            info = far_tile_info(id);
            if (!info.valid) {
                id = 0xffffffffu;
                prev = t;
                t = min(t + 8.0, range);
                continue;
            }
        }
        let sample = far_cell_sample(info, p);
        if (!sample.ok) {
            prev = t;
            t = min(t + max(info.cell * 0.75, 0.5), range);
            continue;
        }
        let is_water = (materials[sample.mat].flags & 1u) != 0u;
        if (y <= sample.height) {
            var lo = prev;
            var hi = t;
            for (var b = 0u; b < 5u; b = b + 1u) {
                let mid = (lo + hi) * 0.5;
                let mp = origin.xz + dir.xz * mid;
                let my = origin.y + dir.y * mid;
                let ms = far_cell_sample(info, mp);
                if (ms.ok && my <= ms.height) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            let ht = hi;
            let hp = origin.xz + dir.xz * ht;
            let hs = far_cell_sample(info, hp);
            if (!hs.ok) {
                prev = t;
                t = min(t + max(info.cell * 0.5, 0.25), range);
                continue;
            }
            let lx = hp.x - info.ox;
            let lz = hp.y - info.oz;
            let ix = clamp(i32(floor(lx / info.cell)), 0, 15);
            let iz = clamp(i32(floor(lz / info.cell)), 0, 15);
            let idx = info.cells + (u32(iz) * 16u + u32(ix)) * 10u;
            let h0 = far_f32(idx);
            let h1 = far_f32(idx + 1u);
            let h2 = far_f32(idx + 2u);
            let h3 = far_f32(idx + 3u);
            let dhdx = ((h2 + h1) - (h3 + h0)) * 0.5 / info.cell;
            let dhdz = ((h0 + h1) - (h3 + h2)) * 0.5 / info.cell;
            var n = normalize(vec3<f32>(-dhdx, 1.0, -dhdz));
            if (is_water) {
                n = vec3<f32>(0.0, 1.0, 0.0);
            }
            result.hit = true;
            result.t = ht;
            result.mat = hs.mat;
            result.normal = n;
            result.data = 0x0fff0000u;
            result.box_index = bitcast<u32>(hs.uv);
            result.cell = hs.tint;
            result.quad_index = 0u;
            return result;
        }
        let gap = y - sample.height;
        let texit = far_exit_t(origin, dir, info);
        var dt = 0.0;
        if (dir.y < -1.0e-4 && y > info.maxh + 0.05) {
            let th = (info.maxh + 0.05 - origin.y) / dir.y;
            dt = max(th - t, info.cell * 0.25);
        } else if (dir.y > 1.0e-4 && y > info.maxh + 0.05) {
            dt = max(texit - t + 0.002, info.cell);
        } else {
            let gapd = max(gap, 0.0);
            dt = max(info.cell * 1.0, gapd * 0.45 / max(abs(dir.y), 0.02));
            dt = min(dt, info.cell * 8.0);
        }
        dt = min(dt, max(texit - t + 0.003, info.cell * 0.5));
        dt = min(dt, range - t);
        if (dt <= 0.0001) {
            dt = max(info.cell * 0.5, 0.1);
        }
        prev = t;
        t = t + dt;
    }
    return result;
}

fn far_surface_color(mat: RayMaterial, face: u32, p: vec3<f32>, uv_scale: f32, tint: vec3<f32>) -> vec3<f32> {
    let tile = face_tile(mat, face, (mat.flags & 1u) != 0u);
    if (tile == 0u) {
        return unpack_rgb(mat.base_color) * tint;
    }
    let uv = fract(p.xz * uv_scale);
    let tex = textureSampleLevel(atlas_texture, atlas_sampler, atlas_tile_uv(f32(tile), uv), 0.0);
    return tex.rgb * tint;
}

fn shade_hit(mat: RayMaterial, hit: Hit, world_rel: vec3<f32>, view_dir: vec3<f32>, is_water: bool) -> vec3<f32> {
    let water = (mat.flags & 1u) != 0u;
    let lava = (mat.flags & 2u) != 0u;
    let emission = f32((mat.flags >> 8u) & 0xffu) / 15.0;
    let stored_level = f32((hit.data >> 24u) & 0x0fu) / 15.0;
    let raw_level = max(stored_level, emission);
    let glow = raw_level / (4.0 - 3.0 * raw_level);
    let sky_level = f32((hit.data >> 16u) & 0xffu) / 255.0;
    let sky_factor = clamp(globals.light_data.x, 0.0, 1.0);
    let sky_level_eff = clamp(sky_level * sky_factor, 0.0, 1.0);
    let sky_curve = sky_level_eff / (4.0 - 3.0 * sky_level_eff);
    let sky_tint = clamp(globals.light_data.yzw, vec3<f32>(0.0), vec3<f32>(1.0));
    let light_gamma = mix(0.4, 1.0, smoothstep(0.98, 1.0, globals.light_data.x));
    let sky_base = clamp((vec3<f32>(0.039, 0.039, 0.039) + vec3<f32>(sky_curve)) * sky_tint, vec3<f32>(0.0), vec3<f32>(1.0));
    let block_light = clamp(vec3<f32>(1.0, 0.92, 0.78) * glow, vec3<f32>(0.0), vec3<f32>(1.0));
    let far = (mat.flags & 1048576u) != 0u;
    let face = select(face_from_normal(hit.normal), 2u, far);
    let local = ray_box_local(mat, fract(world_rel), hit.box_index);
    if (mat.flags & 32u) != 0u {
        return ray_layer_color(mat, world_rel, local);
    }
    var base: vec3<f32>;
    if (far) {
        base = far_surface_color(
            mat,
            face,
            world_rel - ray.grid_origin.xyz,
            bitcast<f32>(hit.box_index),
            hit.cell,
        ) * face_shade(face);
    } else if (mat.flags & 65536u) != 0u {
        let q = ray_quads[hit.quad_index];
        let sample = hit_quad_sample(hit, world_rel);
        if ((q.qflags & 2u) != 0u) {
            return sample.rgb;
        }
        base = sample.rgb * q.shade;
    } else {
        base = material_color(mat, face, local, is_water) * face_shade(face);
    }
    if (globals.env.z > 0.5 && globals.env.z < 1.5) {
        base = base * clamp(max(sky_base + block_light, vec3<f32>(0.34, 0.15, 0.11)), vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (globals.effects.x > 0.5) {
        var n = hit.normal;
        if (length(n) < 0.5) {
            n = -view_dir;
        }
        let day = clamp(globals.sun_data.w, 0.0, 1.0);
        let sun_dir = normalize(globals.sun_data.xyz + vec3<f32>(1e-5, 0.0, 0.0));
        let moon_dir = normalize(globals.sun_data2.xyz + vec3<f32>(1e-5, 0.0, 0.0));
        let sun = max(dot(n, sun_dir), 0.0) * day;
        let moon = max(dot(n, moon_dir), 0.0) * (1.0 - day);
        let hemi = n.y * 0.5 + 0.5;
        var directional = 0.84 + 0.16 * sun + 0.10 * moon + 0.08 * hemi;
        if (globals.shadow_params.x > 0.5) {
            let light_dir = select(moon_dir, sun_dir, day >= 0.5);
            let shadow_origin = (world_rel + n * 0.002 - ray.grid_origin.xyz) + light_dir * 0.002;
            let blocked = trace_ray(shadow_origin, light_dir, 256.0, false, false);
            let vis = select(1.0, 0.0, blocked.hit);
            directional = 0.74 + (0.26 * sun + 0.16 * moon) * vis + 0.10 * hemi;
        }
        let warm = vec3<f32>(1.03, 1.0, 0.95);
        let cool = vec3<f32>(0.82, 0.89, 1.06);
        let tint = mix(cool, warm, clamp(sun * 1.15 + 0.1 * day + 0.1, 0.0, 1.0));
        let sky_light = clamp(sky_base * directional * tint, vec3<f32>(0.0), vec3<f32>(1.0));
        base = base * pow(clamp(sky_light + block_light * 1.05, vec3<f32>(0.0), vec3<f32>(1.25)), vec3<f32>(light_gamma));
        if (water) {
            let light_dir = normalize(sun_dir + view_dir);
            let ndv = clamp(dot(n, view_dir), 0.0, 1.0);
            let spec = pow(max(dot(n, light_dir), 0.0), 128.0) * day * 0.9;
            let fresnel = pow(1.0 - ndv, 4.0);
            base = mix(base, globals.sky_top.rgb, fresnel * 0.35);
            base = base * mix(vec3<f32>(0.72, 0.86, 0.98), vec3<f32>(1.0), ndv);
            base = base + vec3<f32>(1.0, 0.95, 0.82) * spec;
        }
    } else {
        base = base * pow(clamp(sky_base + block_light, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(light_gamma));
    }
    return base;
}

fn noise_seed(gid: vec2<u32>, frame: f32) -> vec2<f32> {
    let base = vec2<f32>(f32(gid.x), f32(gid.y)) + vec2<f32>(frame * 37.0, frame * 91.0);
    return vec2<f32>(
        hash21(base + vec2<f32>(11.3, 5.7)),
        hash21(base + vec2<f32>(3.1, 17.9)),
    );
}

fn cosine_hemisphere(normal: vec3<f32>, rnd: vec2<f32>) -> vec3<f32> {
    let n = normalize(normal);
    let phi = rnd.y * 6.2831853;
    let cos_theta = sqrt(max(1.0 - rnd.x, 0.0));
    let sin_theta = sqrt(max(rnd.x, 0.0));
    let axis = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.y) > 0.99);
    let tangent = normalize(cross(n, axis));
    let bitangent = cross(n, tangent);
    return normalize(
        tangent * (cos(phi) * sin_theta) + bitangent * (sin(phi) * sin_theta) + n * cos_theta
    );
}

fn bounce_light(
    rel: vec3<f32>,
    hit: Hit,
    mat: RayMaterial,
    ndc: vec2<f32>,
    gid: vec2<u32>,
    frame: f32,
) -> vec3<f32> {
    if (mat.flags & 1048576u) != 0u {
        return vec3<f32>(0.0);
    }
    let n = normalize(hit.normal);
    var albedo = material_color(mat, face_from_normal(n), ray_box_local(mat, fract(rel), hit.box_index), false);
    if (mat.flags & 65536u) != 0u {
        let q = ray_quads[hit.quad_index];
        if ((q.qflags & 2u) != 0u) {
            albedo = vec3<f32>(0.0);
        } else {
            albedo = hit_quad_sample(hit, rel).rgb * q.shade;
        }
    }
    let dir = cosine_hemisphere(n, noise_seed(gid, frame));
    let origin = rel + n * 0.015;
    let bounce = trace_ray(origin - ray.grid_origin.xyz, dir, 28.0, false, false);
    var light = vec3<f32>(0.0);
    if (bounce.hit) {
        let brel = origin + dir * bounce.t;
        let bmat = materials[bounce.mat];
        let bshade = shade_hit(bmat, bounce, brel, -dir, false);
        let falloff = 1.0 / (1.0 + 0.006 * bounce.t * bounce.t);
        light = bshade * falloff;
    } else {
        let sky = sky_color(dir, ndc);
        light = min(sky, vec3<f32>(0.85)) * 0.7;
    }
    return albedo * light * ray.params.w;
}

fn reproject_pixel(
    world_rel: vec3<f32>,
    is_sky: bool,
    origin: vec3<f32>,
    dir: vec3<f32>,
) -> vec2<i32> {
    let point_rel = select(
        world_rel + ray.prev_anchor_delta.xyz,
        origin + dir * 300.0 + ray.prev_anchor_delta.xyz,
        is_sky,
    );
    let prev_clip = ray.prev_view_proj * vec4<f32>(point_rel, 1.0);
    if (prev_clip.w <= 0.0001) {
        return vec2<i32>(-1, -1);
    }
    let ndc = prev_clip.xyz / prev_clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        return vec2<i32>(-1, -1);
    }
    let hdims = vec2<i32>(textureDimensions(history_color));
    return clamp(
        vec2<i32>(floor(uv * vec2<f32>(hdims))),
        vec2<i32>(0),
        hdims - vec2<i32>(1),
    );
}

@compute @workgroup_size(8, 8, 1)
fn cs_raytrace(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<u32>(textureDimensions(output_color));
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let frame = ray.params.x;
    let history_valid = ray.params.y > 0.5;
    let still = ray.params.z > 0.5;
    let pixel = vec2<i32>(gid.xy);
    let workgroup = gid.xy / vec2<u32>(8u);
    if (history_valid
        && still
        && ((workgroup.x + workgroup.y * 2u + u32(frame)) & 3u) != 0u)
    {
        textureStore(output_color, pixel, textureLoad(history_color, pixel, 0));
        textureStore(gi_output, pixel, textureLoad(gi_history, pixel, 0));
        textureStore(emissive_output, pixel, textureLoad(emissive_history, pixel, 0));
        return;
    }
    let uv = (vec2<f32>(gid.xy) + vec2<f32>(0.5)) / vec2<f32>(dims);
    let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let near_clip = vec4<f32>(ndc, 0.0, 1.0);
    let far_clip = vec4<f32>(ndc, 1.0, 1.0);
    let near_h = ray.inv_view_proj * near_clip;
    let far_h = ray.inv_view_proj * far_clip;
    let near_p = near_h.xyz / near_h.w;
    let far_p = far_h.xyz / far_h.w;
    var origin = globals.camera_rel.xyz;
    var dir = normalize(far_p - origin);
    if (globals.sky_extra.w > 0.5) {
        origin = near_p;
        dir = normalize(far_p - near_p);
    }
    let grid_origin = ray.grid_origin.xyz;
    let origin_grid = origin - grid_origin;
    let near_solid = trace_ray(origin_grid, dir, 2048.0, false, true);
    let near_water = trace_ray(origin_grid, dir, 2048.0, true, true);
    let far_hit = trace_far(origin_grid, dir, 1.0e30);
    var hit_solid = near_solid;
    var hit_water = near_water;
    if (far_hit.hit) {
        if ((materials[far_hit.mat].flags & 1u) != 0u) {
            if (!hit_water.hit || far_hit.t < hit_water.t) {
                hit_water = far_hit;
            }
        } else if (!hit_solid.hit || far_hit.t < hit_solid.t) {
            hit_solid = far_hit;
        }
    }
    var color = sky_color(dir, ndc);
    var depth = 1.0;
    var far_limit = max(2048.0, ray.far_params.x);
    var nearest_t = far_limit;
    var has_hit = false;
    var hit_rel = origin + dir * far_limit;
    var gi_sample = vec3<f32>(0.0);
    var emissive = 0.0;
    if (hit_solid.hit) {
        let rel = origin + dir * hit_solid.t;
        let mat = materials[hit_solid.mat];
        let emission = f32((mat.flags >> 8u) & 0xffu) / 15.0;
        let emitter_alpha = select(
            0.0,
            min(1.0, 0.45 + 0.55 * sqrt(clamp(emission, 0.0, 1.0))),
            emission > 0.0,
        );
        emissive = select(emitter_alpha, 1.0, (mat.flags & 2u) != 0u);
        if ((mat.flags & 65536u) != 0u && (ray_quads[hit_solid.quad_index].qflags & 2u) != 0u) {
            emissive = 0.0;
        }
        let lit = shade_hit(mat, hit_solid, rel, -dir, false);
        color = apply_fog(lit, rel);
        gi_sample = bounce_light(rel, hit_solid, mat, ndc, gid.xy, frame);
        depth = clamp(hit_solid.t / 512.0, 0.0, 0.999);
        nearest_t = hit_solid.t;
        has_hit = true;
        hit_rel = rel;
    }
    if (hit_water.hit && hit_water.t < nearest_t) {
        let rel = origin + dir * hit_water.t;
        let mat = materials[hit_water.mat];
        var tex: vec3<f32>;
        if ((mat.flags & 1048576u) != 0u) {
            tex = far_surface_color(
                mat,
                2u,
                rel - ray.grid_origin.xyz,
                bitcast<f32>(hit_water.box_index),
                hit_water.cell,
            );
        } else {
            tex = material_color(mat, face_from_normal(vec3<f32>(0.0, 1.0, 0.0)), fract(rel), true);
        }
        let lit_base = tex * 0.82;
        let tint = globals.water_tint.rgb;
        let fog = globals.water_fog.rgb;
        let clock = globals.water_a.x;
        let weather = select(0.0, 1.0, globals.env.y > 0.5);
        let n_up = water_normal(rel.xz, vec3<f32>(0.0, 1.0, 0.0), vec4<f32>(4.0, 0.0, 1.0, 0.0), globals.water_a, globals.water_b, weather);
        let view = dir;
        let ndv = clamp(dot(n_up, -view), 0.0, 1.0);
        let roughness = clamp(globals.water_c.x + 0.02, 0.02, 0.4);
        let sun_strength = clamp(globals.sun_data.w, 0.0, 1.0);
        let night = clamp(1.0 - sun_strength, 0.0, 1.0);
        let sun_light = normalize(globals.sun_data.xyz + vec3<f32>(1.0e-5, 0.0, 0.0));
        let moon_light = normalize(globals.sun_data2.xyz + vec3<f32>(1.0e-5, 0.0, 0.0));
        let light_scale = 0.28 + 0.82 * clamp(sun_strength + 0.12, 0.0, 1.15);
        let body = water_scatter(tint, fog) * (0.62 + light_scale * 0.5) * (0.75 + globals.water_b.w * 0.25) + tex * 0.1;
        let from_below = globals.fog_color.a > 0.5;
        var result = vec3<f32>(0.0);
        if (from_below) {
            let cos_i = clamp(dot(view, n_up), 0.0, 1.0);
            let sin_t2 = (1.0 - cos_i * cos_i) / (1.333 * 1.333);
            if (sin_t2 >= 1.0) {
                let r_dir = reflect(view, n_up);
                let r_hit = trace_ray(rel - ray.grid_origin.xyz + n_up * 0.03, r_dir, 96.0, false, false);
                if (r_hit.hit) {
                    let brel = rel + n_up * 0.03 + r_dir * r_hit.t;
                    result = apply_fog(shade_hit(materials[r_hit.mat], r_hit, brel, -r_dir, false), brel) * 0.65 + body * 0.35;
                } else {
                    result = body;
                }
            } else {
                let cos_t = sqrt(max(1.0 - sin_t2, 0.0));
                let eta = 1.333;
                let r_dir = normalize(eta * view + (cos_t - eta * cos_i) * n_up);
                let sky = water_sky(r_dir, globals.sky_top.rgb, globals.fog_color.rgb, sun_light, sun_strength, moon_light, night);
                let fres = clamp(water_fresnel(cos_i, 0.02), 0.0, 1.0);
                let sky_t = sky * (0.42 + 0.36 * tint) + tint * light_scale * 0.24;
                let body_t = body * 1.1 + tint * light_scale * 0.16;
                result = mix(sky_t, body_t, fres);
            }
        } else {
            let r_dir = reflect(view, n_up);
            var reflected = water_sky(r_dir, globals.sky_top.rgb, globals.fog_color.rgb, sun_light, sun_strength, moon_light, night);
            let refl_origin = rel + n_up * 0.035 - ray.grid_origin.xyz;
            let jitter = vec2<f32>(hash21(vec2<f32>(f32(gid.x), f32(gid.y)) + vec2<f32>(frame * 7.0, frame * 13.0)), hash21(vec2<f32>(f32(gid.y), f32(gid.x)) + vec2<f32>(frame * 3.0, frame * 5.0))) - vec2<f32>(0.5);
            let r_jit = normalize(r_dir + vec3<f32>(jitter.x, 0.0, jitter.y) * roughness * 0.35);
            let refl_hit = trace_ray(refl_origin, r_jit, 220.0, false, false);
            if (refl_hit.hit) {
                let brel = rel + n_up * 0.035 + r_jit * refl_hit.t;
                let bmat = materials[refl_hit.mat];
                reflected = apply_fog(shade_hit(bmat, refl_hit, brel, -r_jit, false), brel);
            }
            reflected += vec3<f32>(1.0, 0.92, 0.78) * water_glint(n_up, view, sun_light, 0.05 + roughness * 0.25, 7.0 * sun_strength);
            reflected += vec3<f32>(0.8, 0.88, 1.0) * water_glint(n_up, view, moon_light, 0.05 + roughness * 0.25, 3.2 * night);
            let eta = 1.0 / 1.333;
            let cos_i = clamp(dot(n_up, -view), 0.0, 1.0);
            let sin_t2 = (1.0 - cos_i * cos_i) * eta * eta;
            let cos_t = sqrt(max(1.0 - sin_t2, 0.0));
            let t_dir = normalize(eta * view + (eta * cos_i - cos_t) * n_up);
            let refr_origin = rel + n_up * 0.02 - ray.grid_origin.xyz;
            let refr_hit = trace_ray(refr_origin, t_dir, 2048.0, false, true);
            var behind = max(hit_solid.t - hit_water.t, 0.0);
            var refr_color = body;
            if (refr_hit.hit) {
                let brel = rel + n_up * 0.02 + t_dir * refr_hit.t;
                let bed = apply_fog(shade_hit(materials[refr_hit.mat], refr_hit, brel, -t_dir, false), brel);
                behind = refr_hit.t;
                let trans = water_absorb(behind, tint);
                refr_color = bed * trans + body * (vec3<f32>(1.0) - trans);
            }
            let wave = water_wave_surface(rel.xz, water_depth_scale(4.0, 0.0), globals.water_a, globals.water_b, weather);
            let foam = water_foam(rel.xz, behind, 1.0, wave.w, globals.water_b.z, clock, weather);
            let fres = clamp(water_fresnel(ndv, 0.02), 0.0, 1.0);
            result = mix(refr_color, reflected, fres);
            let foam_colour = vec3<f32>(0.88, 0.93, 0.96) * (0.5 + 0.5 * clamp(light_scale, 0.0, 1.0));
            result = mix(result, foam_colour, clamp(foam, 0.0, 1.0) * 0.88);
        }
        color = mix(lit_base, result, 0.94);
        gi_sample = gi_sample * select(0.0, 0.31, hit_solid.hit);
        depth = clamp(hit_water.t / 512.0, 0.0, 0.999);
        has_hit = true;
        hit_rel = rel;
        emissive = 0.0;
    }
    let cloud = cloud_trace(dir, globals.eye_pos.xyz, globals.env3.z);
    if (cloud.alpha > 0.0 && cloud.dist < nearest_t) {
        let cloud_alpha = clamp(cloud.alpha, 0.0, 1.0);
        color = mix(color, cloud.color, cloud_alpha);
        emissive = emissive * (1.0 - cloud_alpha);
        depth = clamp(cloud.dist / 512.0, 0.0, 0.999);
        nearest_t = cloud.dist;
        has_hit = true;
        hit_rel = origin + dir * cloud.dist;
    }
    let direct = vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), depth);
    let gi = vec4<f32>(clamp(gi_sample, vec3<f32>(0.0), vec3<f32>(1.0)), depth);
    var out_direct = direct;
    var out_gi = gi;
    if (history_valid) {
        var prev_direct = vec4<f32>(0.0);
        var prev_gi = vec4<f32>(0.0);
        var valid = false;
        if (still) {
            prev_direct = textureLoad(history_color, pixel, 0);
            prev_gi = textureLoad(gi_history, pixel, 0);
            valid = true;
        } else {
            let hp = reproject_pixel(hit_rel, !has_hit, origin, dir);
            if (hp.x >= 0) {
                prev_direct = textureLoad(history_color, hp, 0);
                prev_gi = textureLoad(gi_history, hp, 0);
                if (has_hit) {
                    let tol = max(0.2, nearest_t * 0.05);
                    valid =
                        prev_direct.a < 0.999
                        && abs(prev_direct.a * 512.0 - nearest_t) <= tol;
                } else {
                    valid = prev_direct.a >= 0.999;
                }
            }
        }
        if (valid) {
            let max_frames = select(4.0, 24.0, still);
            let alpha = 1.0 / min(frame + 1.0, max_frames);
            let sky_clamp = !has_hit;
            let delta = vec3<f32>(select(0.35, 0.14, sky_clamp));
            let clamped_direct = clamp(prev_direct.rgb, direct.rgb - delta, direct.rgb + delta);
            let gi_delta = vec3<f32>(0.25);
            let clamped_gi = clamp(prev_gi.rgb, gi.rgb - gi_delta, gi.rgb + gi_delta);
            out_direct = vec4<f32>(mix(clamped_direct, direct.rgb, alpha), depth);
            out_gi = vec4<f32>(mix(clamped_gi, gi.rgb, alpha), depth);
        }
    }
    textureStore(output_color, pixel, out_direct);
    textureStore(gi_output, pixel, out_gi);
    textureStore(emissive_output, pixel, vec4<f32>(emissive, 0.0, 0.0, 1.0));
}

fn denoise_step(gid: vec3<u32>, step: i32, combine: bool) {
    let dims = vec2<i32>(textureDimensions(denoise_input));
    if (gid.x >= u32(dims.x) || gid.y >= u32(dims.y)) {
        return;
    }
    let center_p = vec2<i32>(gid.xy);
    let center = textureLoad(denoise_input, center_p, 0);
    let direct_center = textureLoad(denoise_direct, center_p, 0);
    let center_linear = center.a * 512.0;
    var gi_sum = center.rgb * 0.25;
    var weight_sum = 0.25;
    let offsets = array<vec2<i32>, 8>(
        vec2<i32>(-1, -1),
        vec2<i32>(0, -1),
        vec2<i32>(1, -1),
        vec2<i32>(-1, 0),
        vec2<i32>(1, 0),
        vec2<i32>(-1, 1),
        vec2<i32>(0, 1),
        vec2<i32>(1, 1),
    );
    for (var i = 0; i < 8; i = i + 1) {
        let offset = offsets[i];
        let np = clamp(
            center_p + offset * step,
            vec2<i32>(0),
            dims - vec2<i32>(1),
        );
        let n = textureLoad(denoise_input, np, 0);
        let spatial = select(0.0625, 0.125, offset.x == 0 || offset.y == 0);
        var wd = 1.0;
        if ((center.a >= 0.999) != (n.a >= 0.999)) {
            wd = 0.0;
        } else if (center.a < 0.999) {
            let dz = abs(n.a * 512.0 - center_linear);
            let depth_scale = max(0.35, center_linear * 0.025) + denoise_ray.params2.x;
            wd = exp(-dz / depth_scale);
        }
        let w = spatial * wd;
        gi_sum = gi_sum + n.rgb * w;
        weight_sum = weight_sum + w;
    }
    let gi = clamp(gi_sum / max(weight_sum, 0.0001), vec3<f32>(0.0), vec3<f32>(1.0));
    var result = gi;
    var alpha = center.a;
    if (combine) {
        result = clamp(direct_center.rgb + gi, vec3<f32>(0.0), vec3<f32>(1.0));
        alpha = clamp(textureLoad(denoise_emissive, center_p, 0).r, 0.0, 1.0);
    }
    textureStore(denoise_output, center_p, vec4<f32>(result, alpha));
}

@compute @workgroup_size(8, 8, 1)
fn cs_denoise1(@builtin(global_invocation_id) gid: vec3<u32>) {
    denoise_step(gid, 1, false);
}

@compute @workgroup_size(8, 8, 1)
fn cs_denoise2(@builtin(global_invocation_id) gid: vec3<u32>) {
    denoise_step(gid, 2, true);
}

"#;

fn scene_shader_source() -> String {
    format!("{}\n{}", crate::water::WATER_COMMON, SCENE_SHADER)
}

fn post_shader_source() -> String {
    format!("{}\n{}", crate::water::WATER_COMMON, POST_SHADER)
}

fn raymarch_dda_source() -> String {
    format!(
        "{}\n{}\n{}\n{}",
        crate::water::WATER_COMMON,
        RAYMARCH_COMMON,
        RAYMARCH_DDA_TRACE,
        RAYMARCH_TAIL
    )
}

fn raymarch_query_source() -> String {
    format!(
        "enable wgpu_ray_query;\n{}\n{}\n{}\n{}\n{}",
        crate::water::WATER_COMMON,
        RAYMARCH_QUERY_DECLS,
        RAYMARCH_COMMON,
        RAYMARCH_QUERY_TRACE,
        RAYMARCH_TAIL
    )
}

pub fn ray_query_requested_with(preference: bool) -> bool {
    match std::env::var("MCSEEDR_RAY_QUERY") {
        Ok(value) => !matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no" | "dda"
        ),
        Err(_) => preference,
    }
}

pub fn ray_query_requested() -> bool {
    ray_query_requested_with(true)
}

const SHADOW_SHADER: &str = r#"
struct ShadowU {
    view_proj: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> shadow: ShadowU;

struct ChunkU {
    offset: vec4<f32>,
    anim: vec4<f32>,
};

@group(1) @binding(0) var<uniform> chunk: ChunkU;

@vertex
fn vs_shadow(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    let world = chunk.offset.xyz + position;
    return shadow.view_proj * vec4<f32>(world, 1.0);
}
"#;

const VERTEX_ATTRIBUTES_BASE: [wgpu::VertexAttribute; 8] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Unorm8x4,
    2 => Float32x2,
    3 => Float32,
    4 => Float32,
    5 => Float32,
    6 => Float32x3,
    7 => Float32x3
];

const VERTEX_ATTRIBUTES_EXTRA: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![
    8 => Float32x4,
    9 => Float32x4
];

const VERTEX_BASE_BYTES: usize = 60;
const VERTEX_EXTRA_BYTES: usize = 32;

fn pack_vertex_range(vertices: &[Vertex]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vertices.len() * VERTEX_BASE_BYTES);
    for vertex in vertices {
        let bytes = bytemuck::bytes_of(vertex);
        out.extend_from_slice(&bytes[..VERTEX_BASE_BYTES]);
    }
    out
}

fn pack_extra_range(vertices: &[Vertex]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vertices.len() * VERTEX_EXTRA_BYTES);
    for vertex in vertices {
        let bytes = bytemuck::bytes_of(vertex);
        out.extend_from_slice(&bytes[VERTEX_BASE_BYTES..VERTEX_BASE_BYTES + VERTEX_EXTRA_BYTES]);
    }
    out
}

#[derive(Clone, Debug)]
pub struct FrameGlobals {
    pub view_proj: [[f32; 4]; 4],
    pub anchor: [f64; 3],
    pub eye: [f64; 3],
    pub fog_color: [f32; 3],
    pub ambient_particle: [f32; 4],
    pub sky_top: [f32; 3],
    pub sky_bottom: [f32; 3],
    pub sky_fog_end: f32,
    pub fog_start: f32,
    pub fog_end: f32,
    pub time: f32,
    pub animate: bool,
    pub chunk_animation: bool,
    pub underwater: bool,
    pub camera_forward: [f32; 3],
    pub camera_right: [f32; 3],
    pub camera_up: [f32; 3],
    pub tan_half_fov: f32,
    pub aspect: f32,
    pub time_of_day: f32,
    pub weather: bool,
    pub weather_snow: bool,
    pub dimension_id: f32,
    pub cloud_height: f32,
    pub sun_tile: f32,
    pub moon_tile: f32,
    pub end_sky_tile: f32,
    pub weather_tile: f32,
    pub cloud_tile: f32,
    pub layer_tiles: [f32; 4],
    pub dark_disc: bool,
    pub end_flash_tile: f32,
    pub end_flash_intensity: f32,
    pub end_flash_x: f32,
    pub end_flash_y: f32,
    pub sunrise_color: [f32; 4],
    pub cloud_color: [f32; 3],
    pub cloud_alpha: f32,
    pub star_angle: f32,
    pub star_brightness: f32,
    pub sky_light_factor: f32,
    pub sky_light_level: f32,
    pub sky_light_color: [f32; 3],
    pub moon_phase: f32,
    pub sun_angle: f32,
    pub moon_angle: f32,
    pub cloud_speed: f32,
    pub cloud_cell: f32,
    pub cloud_thickness: f32,
    pub ortho: bool,
    pub visual_effects: bool,
    pub bloom: bool,
    pub shadows: bool,
    pub ssao: bool,
    pub reflections: bool,
    pub water: crate::water::WaterParams,
    pub water_tint: [f32; 3],
    pub water_fog_color: [f32; 3],
    pub water_clock: f32,
    pub raymarch: bool,
}

#[derive(Clone)]
pub struct RenderChunk {
    pub id: u64,
    pub origin: [f64; 3],
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub mesh: Arc<GpuChunkMesh>,
    pub fade_in: bool,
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
    pub uploaded_bytes_this_frame: u64,
    pub triangles_drawn: u64,
    pub translucent_triangles_drawn: u64,
    pub translucency: TranslucencyState,
    pub translucent_resorts: u64,
    pub animating_chunks: usize,
    pub leaving_chunks: usize,
    pub min_settle: f32,
    pub upload_ms: f32,
    pub uploaded_total: usize,
    pub ray_query_supported: bool,
    pub ray_query_active: bool,
    pub ray_query_preferred: bool,
    pub ray_query_feature_enabled: bool,
}

struct GpuChunk {
    mesh_ptr: usize,
    has_entities: bool,
    origin: [f64; 3],
    bounds_min: [f32; 3],
    bounds_max: [f32; 3],
    opaque_vb: Option<wgpu::Buffer>,
    opaque_extra_vb: Option<wgpu::Buffer>,
    opaque_ib: Option<wgpu::Buffer>,
    opaque_indices: u32,
    translucent_vb: Option<wgpu::Buffer>,
    translucent_extra_vb: Option<wgpu::Buffer>,
    translucent_ib: Option<wgpu::Buffer>,
    translucent_indices: u32,
    translucent_order: Vec<u32>,
    water_ib: Option<wgpu::Buffer>,
    water_indices: u32,
    water_order: Vec<u32>,
    triangles: u64,
    uploaded_at: Instant,
    fade_in: bool,
}

struct LeavingChunk {
    gpu: GpuChunk,
    removed_at: Instant,
}

struct PartialUpload {
    chunk: RenderChunk,
    mesh_ptr: usize,
    has_entities: bool,
    opaque_vb: Option<wgpu::Buffer>,
    opaque_extra_vb: Option<wgpu::Buffer>,
    opaque_ib: Option<wgpu::Buffer>,
    translucent_vb: Option<wgpu::Buffer>,
    translucent_extra_vb: Option<wgpu::Buffer>,
    translucent_ib: Option<wgpu::Buffer>,
    translucent_order: Vec<u32>,
    water_ib: Option<wgpu::Buffer>,
    water_order: Vec<u32>,
    opaque_indices: u32,
    translucent_indices: u32,
    water_indices: u32,
    triangles: u64,
    opaque_v: usize,
    opaque_i: usize,
    translucent_v: usize,
    translucent_i: usize,
    water_i: usize,
}

struct ViewportTargets {
    size: [u32; 2],
    scene_size: [u32; 2],
    ray_size: [u32; 2],
    msaa_view: wgpu::TextureView,
    resolved_view: wgpu::TextureView,
    water_msaa_view: wgpu::TextureView,
    water_resolved_view: wgpu::TextureView,
    water_geom_msaa_view: wgpu::TextureView,
    water_geom_resolved_view: wgpu::TextureView,
    #[allow(dead_code)]
    raymarch_texture: wgpu::Texture,
    raymarch_view: wgpu::TextureView,
    #[allow(dead_code)]
    raymarch_accum_textures: [wgpu::Texture; 2],
    raymarch_accum_views: [wgpu::TextureView; 2],
    #[allow(dead_code)]
    raymarch_gi_textures: [wgpu::Texture; 2],
    raymarch_gi_views: [wgpu::TextureView; 2],
    #[allow(dead_code)]
    raymarch_denoise_texture: wgpu::Texture,
    raymarch_denoise_view: wgpu::TextureView,
    #[allow(dead_code)]
    raymarch_emissive_textures: [wgpu::Texture; 2],
    raymarch_emissive_views: [wgpu::TextureView; 2],
    raymarch_bloom_bind_group: wgpu::BindGroup,
    raymarch_post_bind_group: wgpu::BindGroup,
    depth_view: wgpu::TextureView,
    bloom_view: wgpu::TextureView,
    bloom_size: [u32; 2],
    bloom_bind_group: wgpu::BindGroup,
    post_bind_group: wgpu::BindGroup,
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
    end_sky_texture: wgpu::Texture,
    fx_texture: wgpu::Texture,
    cloud_texture: wgpu::Texture,
    cloud_pipeline: wgpu::RenderPipeline,
    cloud_mask: Vec<bool>,
    cloud_mask_size: [u32; 2],
    cloud_mask_generation: u64,
    cloud_mesh: Option<CloudMesh>,
    cloud_mesh_key: Option<CloudMeshKey>,
    celestial_texture: wgpu::Texture,
    star_texture: wgpu::Texture,
    star_buffer: wgpu::Buffer,
    atlas_id: u64,
    atlas_width: u32,
    atlas_height: u32,
    atlas_cell_size: u32,
    atlas_tile_cols: u32,
    atlas_pad: u32,
    animations: Vec<AtlasAnimation>,
    animation_keys: Vec<u64>,
    animation_generation: u64,
    raymarch_animation_generation: u64,
    opaque_pipeline: wgpu::RenderPipeline,
    opaque_entity_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    translucent_entity_pipeline: wgpu::RenderPipeline,
    water_pipeline: wgpu::RenderPipeline,
    water_entity_pipeline: wgpu::RenderPipeline,
    translucency: TranslucencyState,
    sky_pipeline: wgpu::RenderPipeline,
    star_pipeline: wgpu::RenderPipeline,
    blit_pipeline: wgpu::RenderPipeline,
    blit_layout: wgpu::BindGroupLayout,
    blit_sampler: wgpu::Sampler,
    bloom_pipeline: wgpu::RenderPipeline,
    bloom_ray_pipeline: wgpu::RenderPipeline,
    bloom_layout: wgpu::BindGroupLayout,
    post_buffer: wgpu::Buffer,
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_bind_group: wgpu::BindGroup,
    shadow_buffer: wgpu::Buffer,
    shadow_view: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
    raymarch_pipeline: wgpu::ComputePipeline,
    raymarch_denoise_layout: wgpu::BindGroupLayout,
    raymarch_denoise_pipelines: [wgpu::ComputePipeline; 2],
    raymarch_layout: wgpu::BindGroupLayout,
    raymarch_uniform_buffer: wgpu::Buffer,
    raymarch_world_id: u64,
    raymarch_buffers: Option<(wgpu::Buffer, wgpu::Buffer, wgpu::Buffer, wgpu::Buffer)>,
    raymarch_active: bool,
    ray_query_preferred: bool,
    raymarch_query_pipeline: Option<wgpu::ComputePipeline>,
    raymarch_query_layout: Option<wgpu::BindGroupLayout>,
    ray_query_feature_enabled: bool,
    raymarch_query_state: Option<RayQueryState>,
    raymarch_query_world: u64,
    raymarch_query_pose: u64,
    raymarch_pose_generation: u64,
    raymarch_quads_bytes: u64,
    raymarch_query_last_used: Option<bool>,
    raymarch_accum_parity: bool,
    raymarch_history_valid: bool,
    raymarch_history_frames: u32,
    raymarch_last_view_proj: [[f32; 4]; 4],
    raymarch_last_anchor: [f64; 3],
    raymarch_last_camera: Option<Camera>,
    raymarch_last_world_id: u64,
    raymarch_last_time: f32,
    raymarch_last_dimension: f32,
    raymarch_last_effects: bool,
    raymarch_last_shadows: bool,
    profile_raymarch_last: bool,
    profile_scene_last: bool,
    profile_queries: Option<wgpu::QuerySet>,
    profile_resolve: wgpu::Buffer,
    profile_readback: wgpu::Buffer,
    profile_has_copy: bool,
    profile_samples: u64,
    profile_sums: [f64; 5],
    profile_period: f32,
    viewport: Option<ViewportTargets>,
    gpu_chunks: HashMap<u64, GpuChunk>,
    leaving_chunks: HashMap<u64, LeavingChunk>,
    upload_queue: VecDeque<RenderChunk>,
    partial_upload: Option<PartialUpload>,
    empty_chunks: HashMap<u64, usize>,
    sort_camera: Option<Camera>,
    last_resort: Instant,
    resort_count: u64,
    last_upload_ms: f32,
    last_upload_bytes: u64,
    uploaded_total: usize,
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
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        }),
    )
}

fn split_translucent_order(mesh: &GpuMesh, order: Vec<u32>) -> (Vec<u32>, Vec<u32>) {
    let mut other = Vec::with_capacity(order.len());
    let mut water = Vec::new();
    for tri in order.as_chunks::<3>().0 {
        let anim = tri
            .first()
            .and_then(|index| mesh.vertices.get(*index as usize))
            .map(|vertex| vertex.anim)
            .unwrap_or(0.0);
        if anim > 1.5 && anim < 2.5 {
            water.extend_from_slice(tri);
        } else {
            other.extend_from_slice(tri);
        }
    }
    (other, water)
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

fn changed_translucent_orders(
    chunks: &[RenderChunk],
    gpu_chunks: &HashMap<u64, GpuChunk>,
    camera: &Camera,
    view_proj: &[[f32; 4]; 4],
    anchor: [f64; 3],
) -> Vec<(u64, Vec<u32>)> {
    let mut updates = Vec::new();
    for chunk in chunks {
        if chunk.mesh.translucent.indices.len() < 6 {
            continue;
        }
        let Some(gpu_chunk) = gpu_chunks.get(&chunk.id) else {
            continue;
        };
        if gpu_chunk.mesh_ptr != Arc::as_ptr(&chunk.mesh) as usize {
            continue;
        }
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
        if !aabb_in_frustum(view_proj, min, max) {
            continue;
        }
        let order = sort_translucent_indices(&chunk.mesh.translucent, chunk.origin, camera);
        if order == gpu_chunk.translucent_order {
            continue;
        }
        updates.push((chunk.id, order));
    }
    updates
}

fn make_atlas_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    textures: [&wgpu::Texture; 6],
    shadow_view: &wgpu::TextureView,
    shadow_sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    let views = [
        textures[0].create_view(&wgpu::TextureViewDescriptor::default()),
        textures[1].create_view(&wgpu::TextureViewDescriptor::default()),
        textures[2].create_view(&wgpu::TextureViewDescriptor::default()),
        textures[3].create_view(&wgpu::TextureViewDescriptor::default()),
        textures[4].create_view(&wgpu::TextureViewDescriptor::default()),
        textures[5].create_view(&wgpu::TextureViewDescriptor::default()),
    ];
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("voxel-atlas-bind-group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&views[0]),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&views[1]),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&views[2]),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::TextureView(&views[3]),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: wgpu::BindingResource::TextureView(&views[4]),
            },
            wgpu::BindGroupEntry {
                binding: 9,
                resource: wgpu::BindingResource::TextureView(shadow_view),
            },
            wgpu::BindGroupEntry {
                binding: 10,
                resource: wgpu::BindingResource::Sampler(shadow_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 11,
                resource: wgpu::BindingResource::TextureView(&views[5]),
            },
        ],
    })
}

fn make_star_texture(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
    let (width, height, data) = crate::sky::star_texture();
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("voxel-star-texture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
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
        &data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    texture
}

fn make_detail_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    detail: Option<&mcseedr_core::DetailTexture>,
) -> wgpu::Texture {
    let valid = detail.filter(|detail| {
        detail.width > 0
            && detail.height > 0
            && detail.rgba.len() >= (detail.width as usize) * (detail.height as usize) * 4
    });
    let (width, height, fallback) = match valid {
        Some(detail) => (detail.width, detail.height, None),
        None => (1, 1, Some([0u8, 0, 0, 255])),
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let data: &[u8] = match valid {
        Some(detail) => &detail.rgba,
        None => fallback
            .as_ref()
            .map(|pixel| pixel.as_slice())
            .unwrap_or(&[]),
    };
    if !data.is_empty() {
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
    texture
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

const RAY_QUERY_IDENTITY: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];

struct RayQueryClass {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    prim_buffer: wgpu::Buffer,
    geometry_size: wgpu::BlasTriangleGeometrySizeDescriptor,
    blas: wgpu::Blas,
    tlas: wgpu::Tlas,
    mesh: crate::rayquery::RayQueryMesh,
}

struct RayQueryState {
    solid: RayQueryClass,
    water: RayQueryClass,
    entity: RayQueryClass,
    model_buffer: wgpu::Buffer,
    built: bool,
    entity_built: bool,
}

fn create_ray_query_class(
    device: &wgpu::Device,
    label: &str,
    mut mesh: crate::rayquery::RayQueryMesh,
) -> RayQueryClass {
    if mesh.indices.is_empty() {
        mesh.vertices = vec![
            [-8192.0, -8192.0, -8192.0],
            [-8176.0, -8192.0, -8192.0],
            [-8192.0, -8192.0, -8176.0],
        ];
        mesh.indices = vec![0, 1, 2];
        mesh.faces = vec![0xffff];
    }
    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(&mesh.vertices),
        usage: wgpu::BufferUsages::BLAS_INPUT | wgpu::BufferUsages::COPY_DST,
    });
    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(&mesh.indices),
        usage: wgpu::BufferUsages::BLAS_INPUT,
    });
    let prim_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(&mesh.faces),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let geometry_size = wgpu::BlasTriangleGeometrySizeDescriptor {
        vertex_format: wgpu::VertexFormat::Float32x3,
        vertex_count: mesh.vertices.len() as u32,
        index_format: Some(wgpu::IndexFormat::Uint32),
        index_count: Some(mesh.indices.len() as u32),
        flags: wgpu::AccelerationStructureGeometryFlags::OPAQUE,
    };
    let blas = device.create_blas(
        &wgpu::CreateBlasDescriptor {
            label: Some(label),
            flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
            update_mode: wgpu::AccelerationStructureUpdateMode::Build,
        },
        wgpu::BlasGeometrySizeDescriptors::Triangles {
            descriptors: vec![geometry_size.clone()],
        },
    );
    let mut tlas = device.create_tlas(&wgpu::CreateTlasDescriptor {
        label: Some(label),
        max_instances: 1,
        flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
        update_mode: wgpu::AccelerationStructureUpdateMode::Build,
    });
    tlas[0] = Some(wgpu::TlasInstance::new(&blas, RAY_QUERY_IDENTITY, 0, 0xff));
    RayQueryClass {
        vertex_buffer,
        index_buffer,
        prim_buffer,
        geometry_size,
        blas,
        tlas,
        mesh,
    }
}

fn update_ray_query_entities(
    state: &mut RayQueryState,
    queue: &wgpu::Queue,
    world: &RaymarchWorld,
) -> bool {
    let class = &mut state.entity;
    let prim_count = class.mesh.model_prims.len();
    if class.mesh.vertices.len() < prim_count * 4 {
        return false;
    }
    let mut changed = false;
    for model_index in 0..prim_count {
        let prim = class.mesh.model_prims[model_index];
        let mat_id = (prim[1] & 0xffff) as usize;
        let Some(material) = world.materials.get(mat_id) else {
            continue;
        };
        if material.flags & crate::raymarch::RAYMARCH_FLAG_ENTITY == 0 {
            continue;
        }
        let Some(quad) = world.quads.get(prim[0] as usize) else {
            return false;
        };
        let base = model_index * 4;
        class.mesh.vertices[base] = [quad.c0[0], quad.c0[1], quad.c0[2]];
        class.mesh.vertices[base + 1] = [quad.c1[0], quad.c1[1], quad.c1[2]];
        class.mesh.vertices[base + 2] = [quad.c2[0], quad.c2[1], quad.c2[2]];
        class.mesh.vertices[base + 3] = [quad.c3[0], quad.c3[1], quad.c3[2]];
        changed = true;
    }
    if changed {
        queue.write_buffer(
            &class.vertex_buffer,
            0,
            bytemuck::cast_slice(&class.mesh.vertices),
        );
    }
    true
}

fn build_ray_query_state(device: &wgpu::Device, world: &RaymarchWorld) -> RayQueryState {
    let crate::rayquery::RayQueryMeshes {
        solid,
        water,
        mut entity,
    } = crate::rayquery::build_ray_query_meshes(world);
    let solid_model_count = solid.model_prims.len() as u32;
    if solid_model_count > 0 {
        for face in &mut entity.faces {
            if (*face >> 29) == 7 {
                *face = (7u32 << 29) | ((*face & 0x1fff_ffff) + solid_model_count);
            }
        }
    }
    let mut model_words = solid.model_prims.clone();
    model_words.extend_from_slice(&entity.model_prims);
    if model_words.is_empty() {
        model_words.push([0u32; 4]);
    }
    let model_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("voxel-ray-query-models"),
        contents: bytemuck::cast_slice(&model_words),
        usage: wgpu::BufferUsages::STORAGE,
    });
    RayQueryState {
        solid: create_ray_query_class(device, "voxel-ray-query-solid", solid),
        water: create_ray_query_class(device, "voxel-ray-query-water", water),
        entity: create_ray_query_class(device, "voxel-ray-query-entity", entity),
        model_buffer,
        built: false,
        entity_built: false,
    }
}

impl VoxelRenderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        let scene_source = if std::env::var_os("MCSEEDR_OLD_SHADOW").is_some() {
            scene_shader_source()
                .replace(
                    "let radius = mix(0.8, 1.55, clamp(view_dist / 180.0, 0.0, 1.0));",
                    "let radius = 0.8;",
                )
                .replace(
                    "let shade_floor = mix(0.60, 0.72, sky_light_level);",
                    "let shade_floor = mix(0.56, 0.68, sky_light_level);",
                )
        } else {
            scene_shader_source()
        };
        let scene_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mcseedr-scene-shader"),
            source: wgpu::ShaderSource::Wgsl(scene_source.into()),
        });
        let bloom_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mcseedr-bloom-shader"),
            source: wgpu::ShaderSource::Wgsl(BLOOM_SHADER.into()),
        });
        let ray_bloom_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mcseedr-ray-bloom-shader"),
            source: wgpu::ShaderSource::Wgsl(RAY_BLOOM_SHADER.into()),
        });
        let post_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mcseedr-post-shader"),
            source: wgpu::ShaderSource::Wgsl(post_shader_source().into()),
        });
        let shadow_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mcseedr-shadow-shader"),
            source: wgpu::ShaderSource::Wgsl(SHADOW_SHADER.into()),
        });
        let raymarch_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mcseedr-raymarch-shader"),
            source: wgpu::ShaderSource::Wgsl(raymarch_dda_source().into()),
        });
        let raymarch_query_module = device
            .features()
            .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
            .then(|| {
                device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("mcseedr-raymarch-query-shader"),
                    source: wgpu::ShaderSource::Wgsl(raymarch_query_source().into()),
                })
            });

        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel-globals-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX
                    | wgpu::ShaderStages::FRAGMENT
                    | wgpu::ShaderStages::COMPUTE,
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
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 11,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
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
        let end_sky_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxel-end-sky-white"),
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
        let fx_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxel-fx-white"),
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
        let cloud_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxel-cloud-white"),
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
        let celestial_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxel-celestial-white"),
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
        let star_texture = make_star_texture(device, queue);
        let shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxel-shadow-map"),
            size: wgpu::Extent3d {
                width: SHADOW_SIZE,
                height: SHADOW_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("voxel-shadow-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let atlas_bind_group = make_atlas_bind_group(
            device,
            &atlas_layout,
            &atlas_sampler,
            [
                &atlas_texture,
                &end_sky_texture,
                &fx_texture,
                &cloud_texture,
                &celestial_texture,
                &star_texture,
            ],
            &shadow_view,
            &shadow_sampler,
        );

        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel-pipeline-layout"),
            bind_group_layouts: &[
                Some(&globals_layout),
                Some(&chunk_layout),
                Some(&atlas_layout),
            ],
            immediate_size: 0,
        });

        let vertex_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: VERTEX_BASE_BYTES as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX_ATTRIBUTES_BASE,
        })];
        let vertex_buffers_entity = [
            Some(wgpu::VertexBufferLayout {
                array_stride: VERTEX_BASE_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &VERTEX_ATTRIBUTES_BASE,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: VERTEX_EXTRA_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &VERTEX_ATTRIBUTES_EXTRA,
            }),
        ];
        let cloud_vertex_attributes = [wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 0,
            shader_location: 0,
        }];
        let cloud_vertex_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: 16,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &cloud_vertex_attributes,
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
                        buffers: if vs == "vs_sky" {
                            &[][..]
                        } else if vs == "vs_cloud" {
                            &cloud_vertex_buffers[..]
                        } else if vs == "vs_voxel_entity" {
                            &vertex_buffers_entity[..]
                        } else {
                            &vertex_buffers[..]
                        },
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
            &scene_layout,
            "vs_sky",
            "fs_sky",
            None,
            depth_state(false, wgpu::CompareFunction::Always),
            None,
        );
        let star_attributes = [wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        }];
        let star_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel-star-pipeline"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &scene_module,
                entry_point: Some("vs_star"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 12,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &star_attributes,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(depth_state(false, wgpu::CompareFunction::Always)),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &scene_module,
                entry_point: Some("fs_star"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let opaque_pipeline = create_scene_pipeline(
            "voxel-opaque-pipeline",
            &scene_layout,
            "vs_voxel",
            "fs_voxel",
            Some(wgpu::Face::Back),
            depth_state(true, wgpu::CompareFunction::LessEqual),
            None,
        );
        let opaque_entity_pipeline = create_scene_pipeline(
            "voxel-opaque-entity-pipeline",
            &scene_layout,
            "vs_voxel_entity",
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
        let translucent_entity_pipeline = create_scene_pipeline(
            "voxel-translucent-entity-pipeline",
            &scene_layout,
            "vs_voxel_entity",
            "fs_voxel_translucent",
            Some(wgpu::Face::Back),
            depth_state(false, wgpu::CompareFunction::LessEqual),
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let cloud_pipeline = create_scene_pipeline(
            "voxel-cloud-pipeline",
            &scene_layout,
            "vs_cloud",
            "fs_cloud",
            None,
            depth_state(false, wgpu::CompareFunction::LessEqual),
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let water_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel-water-pipeline"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &scene_module,
                entry_point: Some("vs_water"),
                buffers: &vertex_buffers,
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(depth_state(false, wgpu::CompareFunction::LessEqual)),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &scene_module,
                entry_point: Some("fs_water_surface"),
                targets: &[
                    Some(wgpu::ColorTargetState {
                        format: WATER_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: WATER_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                ],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let blit_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("voxel-blit-layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: NonZeroU64::new(
                                std::mem::size_of::<PostUniform>() as u64
                            ),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Texture {
                            multisampled: true,
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 7,
                        visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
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
        let water_entity_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("voxel-water-entity-pipeline"),
                layout: Some(&scene_layout),
                vertex: wgpu::VertexState {
                    module: &scene_module,
                    entry_point: Some("vs_water"),
                    buffers: &vertex_buffers,
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: Some(depth_state(false, wgpu::CompareFunction::LessEqual)),
                multisample: wgpu::MultisampleState {
                    count: MSAA_SAMPLES,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &scene_module,
                    entry_point: Some("fs_water_surface"),
                    targets: &[
                        Some(wgpu::ColorTargetState {
                            format: WATER_FORMAT,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        }),
                        Some(wgpu::ColorTargetState {
                            format: WATER_FORMAT,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        }),
                    ],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            });

        let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel-post-pipeline"),
            layout: Some(&blit_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &post_module,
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
                module: &post_module,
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
        let raymarch_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel-raymarch-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(
                            std::mem::size_of::<RaymarchUniform>() as u64
                        ),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(4),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(4),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(std::mem::size_of::<
                            crate::raymarch::RaymarchMaterial,
                        >() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba16Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba16Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 12,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba16Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 13,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 14,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(std::mem::size_of::<
                            crate::raymarch::RayQuad,
                        >() as u64),
                    },
                    count: None,
                },
            ],
        });
        let raymarch_denoise_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("voxel-raymarch-denoise-layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: NonZeroU64::new(
                                std::mem::size_of::<RaymarchUniform>() as u64,
                            ),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: wgpu::TextureFormat::Rgba16Float,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                ],
            });
        let raymarch_denoise_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("voxel-raymarch-denoise-pipeline-layout"),
                bind_group_layouts: &[Some(&raymarch_denoise_layout)],
                immediate_size: 0,
            });
        let make_denoise_pipeline = |entry: &'static str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&raymarch_denoise_pipeline_layout),
                module: &raymarch_module,
                entry_point: Some(entry),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })
        };
        let raymarch_denoise_pipelines = [
            make_denoise_pipeline("cs_denoise1"),
            make_denoise_pipeline("cs_denoise2"),
        ];
        let raymarch_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("voxel-raymarch-pipeline-layout"),
                bind_group_layouts: &[
                    Some(&globals_layout),
                    Some(&raymarch_layout),
                    Some(&atlas_layout),
                ],
                immediate_size: 0,
            });
        let raymarch_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("voxel-raymarch-pipeline"),
            layout: Some(&raymarch_pipeline_layout),
            module: &raymarch_module,
            entry_point: Some("cs_raytrace"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let raymarch_query_layout = raymarch_query_module.as_ref().map(|_| {
            let storage = |binding: u32, min_size: u64| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(min_size),
                },
                count: None,
            };
            let written = |binding: u32| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba16Float,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            };
            let sampled = |binding: u32| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    multisampled: false,
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            };
            let accel = |binding: u32| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::AccelerationStructure {
                    vertex_return: false,
                },
                count: None,
            };
            let entries = [
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(
                            std::mem::size_of::<RaymarchUniform>() as u64
                        ),
                    },
                    count: None,
                },
                storage(1, 4),
                storage(2, 4),
                storage(
                    3,
                    std::mem::size_of::<crate::raymarch::RaymarchMaterial>() as u64,
                ),
                written(4),
                sampled(5),
                written(6),
                sampled(7),
                accel(8),
                accel(9),
                storage(10, 4),
                storage(11, 4),
                written(12),
                sampled(13),
                storage(14, std::mem::size_of::<crate::raymarch::RayQuad>() as u64),
                storage(15, 16),
                accel(16),
                storage(17, 4),
            ];
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("voxel-raymarch-query-layout"),
                entries: &entries,
            })
        });
        let raymarch_query_pipeline = match (&raymarch_query_module, &raymarch_query_layout) {
            (Some(module), Some(layout)) => {
                let pipeline_layout =
                    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("voxel-raymarch-query-pipeline-layout"),
                        bind_group_layouts: &[
                            Some(&globals_layout),
                            Some(layout),
                            Some(&atlas_layout),
                        ],
                        immediate_size: 0,
                    });
                Some(
                    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                        label: Some("voxel-raymarch-query-pipeline"),
                        layout: Some(&pipeline_layout),
                        module,
                        entry_point: Some("cs_raytrace"),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        cache: None,
                    }),
                )
            }
            _ => None,
        };
        let raymarch_uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel-raymarch-uniform"),
            size: std::mem::size_of::<RaymarchUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bloom_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel-bloom-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let bloom_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("voxel-bloom-pipeline-layout"),
                bind_group_layouts: &[Some(&bloom_layout)],
                immediate_size: 0,
            });
        let bloom_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel-bloom-pipeline"),
            layout: Some(&bloom_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &bloom_module,
                entry_point: Some("vs_bloom"),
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
                module: &bloom_module,
                entry_point: Some("fs_bloom"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let bloom_ray_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel-bloom-ray-pipeline"),
            layout: Some(&bloom_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &ray_bloom_module,
                entry_point: Some("vs_bloom"),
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
                module: &ray_bloom_module,
                entry_point: Some("fs_bloom"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let post_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel-post-uniform"),
            size: std::mem::size_of::<PostUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel-shadow-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(std::mem::size_of::<ShadowUniform>() as u64),
                },
                count: None,
            }],
        });
        let shadow_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel-shadow-uniforms"),
            size: SHADOW_SLOT_BYTES * SHADOW_CASCADES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel-shadow-bind-group"),
            layout: &shadow_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &shadow_buffer,
                    offset: 0,
                    size: NonZeroU64::new(std::mem::size_of::<ShadowUniform>() as u64),
                }),
            }],
        });
        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("voxel-shadow-pipeline-layout"),
                bind_group_layouts: &[Some(&shadow_layout), Some(&chunk_layout)],
                immediate_size: 0,
            });
        let shadow_attributes = [wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        }];
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel-shadow-pipeline"),
            layout: Some(&shadow_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shadow_module,
                entry_point: Some("vs_shadow"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: VERTEX_BASE_BYTES as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &shadow_attributes,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        let star_triangles = crate::sky::star_triangles();
        let star_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxel-star-vertices"),
            contents: bytemuck::cast_slice(&star_triangles),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let profile_on = std::env::var_os("MCSEEDR_GPU_PROFILE").is_some()
            && device.features().contains(
                wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES,
            );
        let profile_queries = profile_on.then(|| {
            device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("voxel-profile-queries"),
                ty: wgpu::QueryType::Timestamp,
                count: 10,
            })
        });
        let profile_resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel-profile-resolve"),
            size: 80,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let profile_readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel-profile-readback"),
            size: 80,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let profile_period = queue.get_timestamp_period();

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
            end_sky_texture,
            fx_texture,
            cloud_texture,
            cloud_pipeline,
            cloud_mask: Vec::new(),
            cloud_mask_size: [0, 0],
            cloud_mask_generation: 0,
            cloud_mesh: None,
            cloud_mesh_key: None,
            celestial_texture,
            star_texture,
            star_buffer,
            atlas_id: u64::MAX,
            atlas_width: 1,
            atlas_height: 1,
            atlas_cell_size: 24,
            atlas_tile_cols: 85,
            atlas_pad: 4,
            animations: Vec::new(),
            animation_keys: Vec::new(),
            animation_generation: 0,
            raymarch_animation_generation: 0,
            opaque_pipeline,
            opaque_entity_pipeline,
            translucent_pipeline,
            translucent_entity_pipeline,
            water_pipeline,
            water_entity_pipeline,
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
            star_pipeline,
            blit_pipeline,
            blit_layout,
            blit_sampler,
            bloom_pipeline,
            bloom_ray_pipeline,
            bloom_layout,
            post_buffer,
            shadow_pipeline,
            shadow_bind_group,
            shadow_buffer,
            shadow_view,
            shadow_sampler,
            raymarch_pipeline,
            raymarch_denoise_layout,
            raymarch_denoise_pipelines,
            raymarch_layout,
            raymarch_uniform_buffer,
            raymarch_world_id: 0,
            raymarch_buffers: None,
            raymarch_active: false,
            ray_query_preferred: ray_query_requested(),
            raymarch_query_pipeline,
            raymarch_query_layout,
            ray_query_feature_enabled: device
                .features()
                .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY),
            raymarch_query_state: None,
            raymarch_query_world: 0,
            raymarch_query_pose: 0,
            raymarch_pose_generation: 0,
            raymarch_quads_bytes: 0,
            raymarch_query_last_used: None,
            raymarch_accum_parity: false,
            raymarch_history_valid: false,
            raymarch_history_frames: 0,
            raymarch_last_view_proj: [[0.0; 4]; 4],
            raymarch_last_anchor: [0.0; 3],
            raymarch_last_camera: None,
            raymarch_last_world_id: 0,
            raymarch_last_time: 0.0,
            raymarch_last_dimension: 0.0,
            raymarch_last_effects: false,
            raymarch_last_shadows: false,
            profile_raymarch_last: false,
            profile_scene_last: false,
            profile_queries,
            profile_resolve,
            profile_readback,
            profile_has_copy: false,
            profile_samples: 0,
            profile_sums: [0.0; 5],
            profile_period,
            viewport: None,
            gpu_chunks: HashMap::new(),
            leaving_chunks: HashMap::new(),
            upload_queue: VecDeque::new(),
            partial_upload: None,
            empty_chunks: HashMap::new(),
            sort_camera: None,
            last_resort: Instant::now(),
            resort_count: 0,
            last_upload_ms: 0.0,
            last_upload_bytes: 0,
            uploaded_total: 0,
        }
    }

    pub fn target_format(&self) -> wgpu::TextureFormat {
        self.target_format
    }

    pub fn globals_layout(&self) -> &wgpu::BindGroupLayout {
        &self.globals_layout
    }

    pub fn set_ray_query_enabled(&mut self, enabled: bool) {
        self.ray_query_preferred = enabled;
    }

    pub fn ray_query_supported(&self) -> bool {
        self.raymarch_query_pipeline.is_some()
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
        let make_texture = |label: &str,
                            texture_size: [u32; 2],
                            format: wgpu::TextureFormat,
                            samples: u32,
                            usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: texture_size[0],
                    height: texture_size[1],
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
        let requested_pixels = width as u64 * height as u64;
        let scale = if requested_pixels > MAX_SCENE_PIXELS {
            (MAX_SCENE_PIXELS as f32 / requested_pixels as f32).sqrt()
        } else {
            1.0
        };
        let scene_size = [
            ((width as f32 * scale).round() as u32).max(64),
            ((height as f32 * scale).round() as u32).max(64),
        ];
        let ray_size = [
            ((scene_size[0] as f32 * RAYMARCH_SCALE).round() as u32).max(64),
            ((scene_size[1] as f32 * RAYMARCH_SCALE).round() as u32).max(64),
        ];
        let resolved = make_texture(
            "voxel-resolved",
            scene_size,
            self.target_format,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let msaa = make_texture(
            "voxel-msaa",
            scene_size,
            self.target_format,
            MSAA_SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let depth = make_texture(
            "voxel-depth",
            scene_size,
            wgpu::TextureFormat::Depth32Float,
            MSAA_SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let water = make_texture(
            "voxel-water",
            scene_size,
            WATER_FORMAT,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let water_msaa = make_texture(
            "voxel-water-msaa",
            scene_size,
            WATER_FORMAT,
            MSAA_SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let water_geom = make_texture(
            "voxel-water-geom",
            scene_size,
            WATER_FORMAT,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let water_geom_msaa = make_texture(
            "voxel-water-geom-msaa",
            scene_size,
            WATER_FORMAT,
            MSAA_SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let bloom_size = [scene_size[0].div_ceil(4), scene_size[1].div_ceil(4)];
        let bloom = make_texture(
            "voxel-bloom",
            bloom_size,
            wgpu::TextureFormat::Rgba16Float,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let msaa_view = msaa.create_view(&wgpu::TextureViewDescriptor::default());
        let resolved_view = resolved.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        let water_msaa_view = water_msaa.create_view(&wgpu::TextureViewDescriptor::default());
        let water_resolved_view = water.create_view(&wgpu::TextureViewDescriptor::default());
        let water_geom_msaa_view =
            water_geom_msaa.create_view(&wgpu::TextureViewDescriptor::default());
        let water_geom_resolved_view =
            water_geom.create_view(&wgpu::TextureViewDescriptor::default());
        let raymarch_texture = make_texture(
            "voxel-raymarch",
            ray_size,
            wgpu::TextureFormat::Rgba16Float,
            1,
            wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let raymarch_view = raymarch_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let raymarch_accum_a = make_texture(
            "voxel-raymarch-accum-a",
            ray_size,
            wgpu::TextureFormat::Rgba16Float,
            1,
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let raymarch_accum_b = make_texture(
            "voxel-raymarch-accum-b",
            ray_size,
            wgpu::TextureFormat::Rgba16Float,
            1,
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let raymarch_accum_views = [
            raymarch_accum_a.create_view(&wgpu::TextureViewDescriptor::default()),
            raymarch_accum_b.create_view(&wgpu::TextureViewDescriptor::default()),
        ];
        let raymarch_gi_a = make_texture(
            "voxel-raymarch-gi-a",
            ray_size,
            wgpu::TextureFormat::Rgba16Float,
            1,
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let raymarch_gi_b = make_texture(
            "voxel-raymarch-gi-b",
            ray_size,
            wgpu::TextureFormat::Rgba16Float,
            1,
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let raymarch_gi_views = [
            raymarch_gi_a.create_view(&wgpu::TextureViewDescriptor::default()),
            raymarch_gi_b.create_view(&wgpu::TextureViewDescriptor::default()),
        ];
        let raymarch_denoise_texture = make_texture(
            "voxel-raymarch-denoise",
            ray_size,
            wgpu::TextureFormat::Rgba16Float,
            1,
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let raymarch_denoise_view =
            raymarch_denoise_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let raymarch_emissive_a = make_texture(
            "voxel-raymarch-emissive-a",
            ray_size,
            wgpu::TextureFormat::Rgba16Float,
            1,
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let raymarch_emissive_b = make_texture(
            "voxel-raymarch-emissive-b",
            ray_size,
            wgpu::TextureFormat::Rgba16Float,
            1,
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let raymarch_emissive_views = [
            raymarch_emissive_a.create_view(&wgpu::TextureViewDescriptor::default()),
            raymarch_emissive_b.create_view(&wgpu::TextureViewDescriptor::default()),
        ];
        let bloom_view = bloom.create_view(&wgpu::TextureViewDescriptor::default());
        let bloom_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel-bloom-bind-group"),
            layout: &self.bloom_layout,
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
        let post_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel-post-bind-group"),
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
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&bloom_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.blit_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: self.post_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&water_resolved_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&water_geom_resolved_view),
                },
            ],
        });
        let raymarch_bloom_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel-raymarch-bloom-bind-group"),
            layout: &self.bloom_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&raymarch_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.blit_sampler),
                },
            ],
        });
        let raymarch_post_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel-raymarch-post-bind-group"),
            layout: &self.blit_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&raymarch_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.blit_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&bloom_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.blit_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: self.post_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&water_resolved_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&water_geom_resolved_view),
                },
            ],
        });
        self.raymarch_history_valid = false;
        self.raymarch_history_frames = 0;
        self.raymarch_last_camera = None;
        self.raymarch_world_id = 0;
        self.raymarch_buffers = None;
        self.viewport = Some(ViewportTargets {
            size,
            scene_size,
            ray_size,
            msaa_view,
            resolved_view,
            water_msaa_view,
            water_resolved_view,
            water_geom_msaa_view,
            water_geom_resolved_view,
            raymarch_texture,
            raymarch_view,
            raymarch_accum_textures: [raymarch_accum_a, raymarch_accum_b],
            raymarch_accum_views,
            raymarch_gi_textures: [raymarch_gi_a, raymarch_gi_b],
            raymarch_gi_views,
            raymarch_denoise_texture,
            raymarch_denoise_view,
            raymarch_emissive_textures: [raymarch_emissive_a, raymarch_emissive_b],
            raymarch_emissive_views,
            raymarch_bloom_bind_group,
            raymarch_post_bind_group,
            depth_view,
            bloom_view,
            bloom_size,
            bloom_bind_group,
            post_bind_group,
        });
    }

    fn sync_chunks(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chunks: &[RenderChunk],
        camera: &Camera,
        animation: bool,
    ) -> usize {
        let wanted: HashSet<u64> = chunks.iter().map(|chunk| chunk.id).collect();
        let removed: Vec<u64> = self
            .gpu_chunks
            .keys()
            .filter(|id| !wanted.contains(id))
            .copied()
            .collect();
        for id in removed {
            if let Some(gpu) = self.gpu_chunks.remove(&id)
                && (gpu.opaque_indices > 0 || gpu.translucent_indices > 0)
            {
                self.leaving_chunks.insert(
                    id,
                    LeavingChunk {
                        gpu,
                        removed_at: Instant::now(),
                    },
                );
            }
        }
        self.leaving_chunks.retain(|id, leaving| {
            !wanted.contains(id) && leaving.removed_at.elapsed().as_secs_f32() < CHUNK_LEAVE_SECONDS
        });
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
        let mut uploaded_bytes = 0u64;
        let upload_started = Instant::now();
        let make_copy_buffer =
            |device: &wgpu::Device, label: &str, bytes: u64, usage: wgpu::BufferUsages| {
                (bytes > 0).then(|| {
                    device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some(label),
                        size: bytes,
                        usage: usage | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                })
            };
        loop {
            if uploaded >= MAX_UPLOADS_PER_FRAME {
                break;
            }
            if self
                .partial_upload
                .as_ref()
                .is_some_and(|partial| !wanted.contains(&partial.chunk.id))
            {
                self.partial_upload = None;
            }
            if self.partial_upload.is_none() {
                if upload_started.elapsed() >= UPLOAD_FRAME_BUDGET {
                    break;
                }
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
                    if let Some(old) = self.gpu_chunks.remove(&chunk.id)
                        && animation
                        && (old.opaque_indices > 0 || old.translucent_indices > 0)
                    {
                        self.leaving_chunks.insert(
                            chunk.id,
                            LeavingChunk {
                                gpu: old,
                                removed_at: Instant::now(),
                            },
                        );
                    }
                    self.empty_chunks.insert(chunk.id, mesh_ptr);
                    uploaded += 1;
                    continue;
                }
                let sorted_order =
                    sort_translucent_indices(&chunk.mesh.translucent, chunk.origin, camera);
                let (translucent_order, water_order) =
                    split_translucent_order(&chunk.mesh.translucent, sorted_order);
                let opaque_vb = make_copy_buffer(
                    device,
                    "chunk-opaque",
                    (chunk.mesh.opaque.vertices.len() * VERTEX_BASE_BYTES) as u64,
                    wgpu::BufferUsages::VERTEX,
                );
                let opaque_ib = make_copy_buffer(
                    device,
                    "chunk-opaque",
                    (chunk.mesh.opaque.indices.len() * 4) as u64,
                    wgpu::BufferUsages::INDEX,
                );
                let translucent_vb = make_copy_buffer(
                    device,
                    "chunk-translucent",
                    (chunk.mesh.translucent.vertices.len() * VERTEX_BASE_BYTES) as u64,
                    wgpu::BufferUsages::VERTEX,
                );
                let translucent_ib = make_copy_buffer(
                    device,
                    "chunk-translucent",
                    (translucent_order.len() * 4) as u64,
                    wgpu::BufferUsages::INDEX,
                );
                let water_ib = make_copy_buffer(
                    device,
                    "chunk-water",
                    (water_order.len() * 4) as u64,
                    wgpu::BufferUsages::INDEX,
                );
                let opaque_indices = chunk.mesh.opaque.indices.len() as u32;
                let translucent_indices = translucent_order.len() as u32;
                let water_indices = water_order.len() as u32;
                let triangles =
                    (opaque_indices as u64 + translucent_indices as u64 + water_indices as u64) / 3;
                let has_entities = chunk.mesh.has_entities;
                let opaque_extra_vb = (has_entities && !chunk.mesh.opaque.vertices.is_empty())
                    .then(|| {
                        let packed = pack_extra_range(&chunk.mesh.opaque.vertices);
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("chunk-opaque-extra"),
                            contents: &packed,
                            usage: wgpu::BufferUsages::VERTEX,
                        })
                    });
                let translucent_extra_vb =
                    (has_entities && !chunk.mesh.translucent.vertices.is_empty()).then(|| {
                        let packed = pack_extra_range(&chunk.mesh.translucent.vertices);
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("chunk-water-extra"),
                            contents: &packed,
                            usage: wgpu::BufferUsages::VERTEX,
                        })
                    });
                self.partial_upload = Some(PartialUpload {
                    chunk,
                    mesh_ptr,
                    has_entities,
                    opaque_vb,
                    opaque_extra_vb,
                    opaque_ib,
                    translucent_vb,
                    translucent_extra_vb,
                    translucent_ib,
                    translucent_order,
                    water_ib,
                    water_order,
                    opaque_indices,
                    translucent_indices,
                    water_indices,
                    triangles,
                    opaque_v: 0,
                    opaque_i: 0,
                    translucent_v: 0,
                    translucent_i: 0,
                    water_i: 0,
                });
            }
            let mut wrote = false;
            {
                let partial = self.partial_upload.as_mut().expect("partial upload");
                let mesh = &partial.chunk.mesh;
                if partial.opaque_v < mesh.opaque.vertices.len() {
                    let step = (512 * 1024 / VERTEX_BASE_BYTES).max(1);
                    let end = (partial.opaque_v + step).min(mesh.opaque.vertices.len());
                    let packed = pack_vertex_range(&mesh.opaque.vertices[partial.opaque_v..end]);
                    queue.write_buffer(
                        partial.opaque_vb.as_ref().expect("opaque vb"),
                        (partial.opaque_v * VERTEX_BASE_BYTES) as u64,
                        &packed,
                    );
                    uploaded_bytes += packed.len() as u64;
                    partial.opaque_v = end;
                    wrote = true;
                } else if partial.opaque_i < mesh.opaque.indices.len() {
                    let end = (partial.opaque_i + 131_072).min(mesh.opaque.indices.len());
                    let bytes = bytemuck::cast_slice(&mesh.opaque.indices[partial.opaque_i..end]);
                    queue.write_buffer(
                        partial.opaque_ib.as_ref().expect("opaque ib"),
                        (partial.opaque_i * 4) as u64,
                        bytes,
                    );
                    uploaded_bytes += bytes.len() as u64;
                    partial.opaque_i = end;
                    wrote = true;
                } else if partial.translucent_v < mesh.translucent.vertices.len() {
                    let step = (512 * 1024 / VERTEX_BASE_BYTES).max(1);
                    let end = (partial.translucent_v + step).min(mesh.translucent.vertices.len());
                    let packed =
                        pack_vertex_range(&mesh.translucent.vertices[partial.translucent_v..end]);
                    queue.write_buffer(
                        partial.translucent_vb.as_ref().expect("translucent vb"),
                        (partial.translucent_v * VERTEX_BASE_BYTES) as u64,
                        &packed,
                    );
                    uploaded_bytes += packed.len() as u64;
                    partial.translucent_v = end;
                    wrote = true;
                } else if partial.translucent_i < partial.translucent_order.len() {
                    let end =
                        (partial.translucent_i + 131_072).min(partial.translucent_order.len());
                    let bytes = bytemuck::cast_slice(
                        &partial.translucent_order[partial.translucent_i..end],
                    );
                    queue.write_buffer(
                        partial.translucent_ib.as_ref().expect("translucent ib"),
                        (partial.translucent_i * 4) as u64,
                        bytes,
                    );
                    uploaded_bytes += bytes.len() as u64;
                    partial.translucent_i = end;
                    wrote = true;
                } else if partial.water_i < partial.water_order.len() {
                    let end = (partial.water_i + 131_072).min(partial.water_order.len());
                    let bytes = bytemuck::cast_slice(&partial.water_order[partial.water_i..end]);
                    queue.write_buffer(
                        partial.water_ib.as_ref().expect("water ib"),
                        (partial.water_i * 4) as u64,
                        bytes,
                    );
                    uploaded_bytes += bytes.len() as u64;
                    partial.water_i = end;
                    wrote = true;
                }
            }
            if !wrote {
                let Some(partial) = self.partial_upload.take() else {
                    break;
                };
                let uploaded_at = self
                    .gpu_chunks
                    .get(&partial.chunk.id)
                    .map(|gpu| gpu.uploaded_at)
                    .unwrap_or_else(Instant::now);
                let fade_in = self
                    .gpu_chunks
                    .get(&partial.chunk.id)
                    .map(|gpu| gpu.fade_in)
                    .unwrap_or(partial.chunk.fade_in);
                self.leaving_chunks.remove(&partial.chunk.id);
                self.empty_chunks.remove(&partial.chunk.id);
                self.gpu_chunks.insert(
                    partial.chunk.id,
                    GpuChunk {
                        mesh_ptr: partial.mesh_ptr,
                        has_entities: partial.has_entities,
                        origin: partial.chunk.origin,
                        bounds_min: partial.chunk.bounds_min,
                        bounds_max: partial.chunk.bounds_max,
                        opaque_vb: partial.opaque_vb,
                        opaque_extra_vb: partial.opaque_extra_vb,
                        opaque_ib: partial.opaque_ib,
                        opaque_indices: partial.opaque_indices,
                        translucent_vb: partial.translucent_vb,
                        translucent_extra_vb: partial.translucent_extra_vb,
                        translucent_ib: partial.translucent_ib,
                        translucent_indices: partial.translucent_indices,
                        translucent_order: partial.translucent_order,
                        water_ib: partial.water_ib,
                        water_indices: partial.water_indices,
                        water_order: partial.water_order,
                        triangles: partial.triangles,
                        uploaded_at,
                        fade_in,
                    },
                );
                uploaded += 1;
            } else if upload_started.elapsed() >= UPLOAD_FRAME_BUDGET {
                break;
            }
        }
        let upload_ms = upload_started.elapsed().as_secs_f32() * 1000.0;
        self.last_upload_ms = upload_ms;
        self.last_upload_bytes = uploaded_bytes;
        self.uploaded_total = self.uploaded_total.saturating_add(uploaded);
        uploaded
    }

    fn resort_translucent_chunks(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chunks: &[RenderChunk],
        camera: &Camera,
        view_proj: &[[f32; 4]; 4],
        anchor: [f64; 3],
    ) -> u64 {
        let updates =
            changed_translucent_orders(chunks, &self.gpu_chunks, camera, view_proj, anchor);
        let mut resorted = 0u64;
        for (id, order) in updates {
            let Some(chunk) = chunks.iter().find(|chunk| chunk.id == id) else {
                continue;
            };
            let (order, water_order) = split_translucent_order(&chunk.mesh.translucent, order);
            let Some(gpu_chunk) = self.gpu_chunks.get_mut(&id) else {
                continue;
            };
            let bytes: &[u8] = bytemuck::cast_slice(&order);
            let fits = gpu_chunk
                .translucent_ib
                .as_ref()
                .is_some_and(|buffer| buffer.size() >= bytes.len() as u64);
            if fits {
                if let Some(buffer) = gpu_chunk.translucent_ib.as_ref() {
                    queue.write_buffer(buffer, 0, bytes);
                }
            } else if !order.is_empty() {
                let Some(index_buffer) =
                    upload_index_buffer(device, "chunk-translucent-resort", &order)
                else {
                    continue;
                };
                gpu_chunk.translucent_ib = Some(index_buffer);
            }
            gpu_chunk.translucent_indices = order.len() as u32;
            gpu_chunk.translucent_order = order;
            let water_bytes: &[u8] = bytemuck::cast_slice(&water_order);
            let water_fits = gpu_chunk
                .water_ib
                .as_ref()
                .is_some_and(|buffer| buffer.size() >= water_bytes.len() as u64);
            if water_fits {
                if let Some(buffer) = gpu_chunk.water_ib.as_ref() {
                    queue.write_buffer(buffer, 0, water_bytes);
                }
            } else if !water_order.is_empty() {
                let Some(index_buffer) =
                    upload_index_buffer(device, "chunk-water-resort", &water_order)
                else {
                    continue;
                };
                gpu_chunk.water_ib = Some(index_buffer);
            }
            gpu_chunk.water_indices = water_order.len() as u32;
            gpu_chunk.water_order = water_order;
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
        self.atlas_cell_size = atlas.map(|atlas| atlas.cell_size).unwrap_or(24);
        self.atlas_tile_cols = atlas.map(|atlas| atlas.tile_cols).unwrap_or(85);
        self.atlas_pad = atlas.map(|atlas| atlas.pad).unwrap_or(4);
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
            let end_sky = make_detail_texture(device, queue, "voxel-end-sky-white", None);
            let fx = make_detail_texture(device, queue, "voxel-fx-white", None);
            let clouds = make_detail_texture(device, queue, "voxel-cloud-white", None);
            let celestial = make_detail_texture(device, queue, "voxel-celestial-white", None);
            let star = make_star_texture(device, queue);
            self.atlas_bind_group = make_atlas_bind_group(
                device,
                &self.atlas_layout,
                &self.atlas_sampler,
                [&texture, &end_sky, &fx, &clouds, &celestial, &star],
                &self.shadow_view,
                &self.shadow_sampler,
            );
            self.atlas_texture = texture;
            self.end_sky_texture = end_sky;
            self.fx_texture = fx;
            self.cloud_texture = clouds;
            self.cloud_mask = Vec::new();
            self.cloud_mask_size = [0, 0];
            self.cloud_mask_generation = self.cloud_mask_generation.wrapping_add(1);
            self.cloud_mesh = None;
            self.cloud_mesh_key = None;
            self.celestial_texture = celestial;
            self.star_texture = star;
            return;
        };
        let max_mips = 32 - atlas.width.max(atlas.height).max(1).leading_zeros();
        let mip_count = (atlas.mip_levels.len() as u32).clamp(1, max_mips.max(1));
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxel-atlas"),
            size: wgpu::Extent3d {
                width: atlas.width,
                height: atlas.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: mip_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for level in 0..mip_count {
            let Some(data) = atlas.mip_levels.get(level as usize) else {
                break;
            };
            let width = (atlas.width >> level).max(1);
            let height = (atlas.height >> level).max(1);
            let expected = (width as usize) * (height as usize) * 4;
            if data.len() < expected {
                break;
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &data[..expected],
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
        let end_sky = make_detail_texture(device, queue, "voxel-end-sky", atlas.end_sky.as_ref());
        let fx = make_detail_texture(device, queue, "voxel-fx", atlas.fx.as_ref());
        let clouds = make_detail_texture(device, queue, "voxel-cloud", atlas.clouds.as_ref());
        let celestial =
            make_detail_texture(device, queue, "voxel-celestial", atlas.celestial.as_ref());
        let star = make_star_texture(device, queue);
        self.atlas_bind_group = make_atlas_bind_group(
            device,
            &self.atlas_layout,
            &self.atlas_sampler,
            [&texture, &end_sky, &fx, &clouds, &celestial, &star],
            &self.shadow_view,
            &self.shadow_sampler,
        );
        self.atlas_texture = texture;
        self.end_sky_texture = end_sky;
        self.fx_texture = fx;
        self.cloud_texture = clouds;
        let (mask, size) = cloud_mask_from_detail(atlas.clouds.as_ref());
        self.cloud_mask = mask;
        self.cloud_mask_size = size;
        self.cloud_mask_generation = self.cloud_mask_generation.wrapping_add(1);
        self.cloud_mesh = None;
        self.cloud_mesh_key = None;
        self.celestial_texture = celestial;
        self.star_texture = star;
    }

    fn update_atlas_animations(&mut self, queue: &wgpu::Queue, globals: &FrameGlobals) {
        if self.animations.is_empty() {
            return;
        }
        let time_ms = (globals.time.max(0.0) as f64 * 1000.0) as u64;
        let cell = self.atlas_cell_size.max(1);
        let pad = self.atlas_pad;
        let cols = (self.atlas_width / cell).max(1);
        let mut changed = false;
        for index in 0..self.animations.len() {
            let animation = &self.animations[index];
            if animation.frames.is_empty()
                || animation.frame_ms.len() != animation.frames.len()
                || animation.total_ms == 0
            {
                continue;
            }
            let (frame_index, blend) = animation.sample(time_ms, globals.animate);
            let key = ((frame_index as u64) << 32) | blend as u64;
            if self.animation_keys[index] == key {
                continue;
            }
            self.animation_keys[index] = key;
            changed = true;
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
            let x = (tile % cols) * cell + pad;
            let y = (tile / cols) * cell + pad;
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
        if changed {
            self.animation_generation = self.animation_generation.wrapping_add(1);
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
        raymarch_world: Option<&RaymarchWorld>,
        atlas_id: u64,
        atlas: Option<&AtlasImage>,
        camera: &Camera,
    ) -> FrameStats {
        let raymarch_enabled = globals.raymarch && raymarch_world.is_some();
        if let Some(queries) = &self.profile_queries {
            if self.profile_has_copy {
                let slice = self.profile_readback.slice(..);
                slice.map_async(wgpu::MapMode::Read, |_| {});
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
                let stamps: Vec<u64> = slice
                    .get_mapped_range()
                    .ok()
                    .map(|bytes| bytemuck::cast_slice::<u8, u64>(bytes.as_ref()).to_vec())
                    .unwrap_or_default();
                if stamps.len() >= 9 {
                    let scale = self.profile_period as f64 * 1e-6;
                    for i in 0..3 {
                        if stamps[i * 2 + 1] >= stamps[i * 2] {
                            let active = match i {
                                0 => self.profile_scene_last,
                                _ => true,
                            };
                            if active {
                                self.profile_sums[i] +=
                                    (stamps[i * 2 + 1] - stamps[i * 2]) as f64 * scale;
                            }
                        }
                    }
                    if self.profile_raymarch_last {
                        if stamps[8] >= stamps[6] {
                            self.profile_sums[3] += (stamps[8] - stamps[6]) as f64 * scale;
                        }
                        if stamps[7] >= stamps[6] {
                            self.profile_sums[4] += (stamps[7] - stamps[6]) as f64 * scale;
                        }
                    }
                    self.profile_samples += 1;
                    if self.profile_samples.is_multiple_of(30) {
                        let count = self.profile_samples as f64;
                        eprintln!(
                            "GPU_PROFILE scene_ms={:.3} bloom_ms={:.3} post_ms={:.3} total_ms={:.3} trace_ms={:.3} raymarch_ms={:.3} samples={} path={}",
                            self.profile_sums[0] / count,
                            self.profile_sums[1] / count,
                            self.profile_sums[2] / count,
                            (self.profile_sums[0]
                                + self.profile_sums[1]
                                + self.profile_sums[2]
                                + self.profile_sums[3])
                                / count,
                            self.profile_sums[4] / count,
                            self.profile_sums[3] / count,
                            self.profile_samples,
                            match self.raymarch_query_last_used {
                                Some(true) => "ray_query",
                                Some(false) => "dda",
                                None => "none",
                            }
                        );
                    }
                }
                self.profile_readback.unmap();
            }
            encoder.resolve_query_set(queries, 0..10, &self.profile_resolve, 0);
            encoder.copy_buffer_to_buffer(&self.profile_resolve, 0, &self.profile_readback, 0, 80);
            self.profile_has_copy = true;
        }
        self.profile_scene_last = !raymarch_enabled;
        self.profile_raymarch_last = false;
        self.raymarch_active = raymarch_enabled;
        self.ensure_viewport(device, viewport_size);
        self.ensure_atlas(device, queue, atlas_id, atlas);
        self.update_atlas_animations(queue, globals);
        let uploaded = self.sync_chunks(device, queue, chunks, camera, globals.chunk_animation);
        if self.sort_camera.is_none() {
            self.sort_camera = Some(*camera);
            self.last_resort = Instant::now();
        } else if self
            .sort_camera
            .as_ref()
            .is_some_and(|previous| camera_order_changed(previous, camera))
            && self.last_resort.elapsed() >= RESORT_INTERVAL
        {
            self.resort_count += self.resort_translucent_chunks(
                device,
                queue,
                chunks,
                camera,
                &globals.view_proj,
                globals.anchor,
            );
            self.sort_camera = Some(*camera);
            self.last_resort = Instant::now();
        }
        let anchor = globals.anchor;
        let animation = globals.chunk_animation;
        let now = Instant::now();
        let mut offsets: Vec<ChunkUniform> = Vec::new();
        let mut draw_list: Vec<(u64, u32, bool, bool)> = Vec::new();
        let mut triangles_drawn = 0u64;
        let mut translucent_triangles_drawn = 0u64;
        let mut animating_chunks = 0usize;
        let mut min_settle = 1.0f32;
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
            let settle = if animation {
                (now.saturating_duration_since(gpu_chunk.uploaded_at)
                    .as_secs_f32()
                    / CHUNK_RISE_SECONDS)
                    .clamp(0.0, 1.0)
            } else {
                1.0
            };
            if settle < 0.999 {
                animating_chunks += 1;
                min_settle = min_settle.min(settle);
            }
            let cross = if gpu_chunk.fade_in {
                (now.saturating_duration_since(gpu_chunk.uploaded_at)
                    .as_secs_f32()
                    / LOD_FADE_SECONDS)
                    .clamp(0.0, 1.0)
            } else {
                1.0
            };
            if cross < 0.999 {
                animating_chunks += 1;
                min_settle = min_settle.min(cross);
            }
            offsets.push(ChunkUniform {
                offset: [
                    (gpu_chunk.origin[0] - anchor[0]) as f32,
                    (gpu_chunk.origin[1] - anchor[1]) as f32,
                    (gpu_chunk.origin[2] - anchor[2]) as f32,
                    0.0,
                ],
                anim: [
                    settle,
                    1.0,
                    cross,
                    if gpu_chunk.fade_in { 0.0 } else { 1.0 },
                ],
            });
            let has_opaque = gpu_chunk.opaque_indices > 0;
            let has_translucent = gpu_chunk.translucent_indices > 0;
            let has_water = gpu_chunk.water_indices > 0;
            if has_opaque || has_translucent || has_water {
                triangles_drawn += gpu_chunk.triangles;
                draw_list.push((chunk.id, slot, has_opaque, has_translucent));
            }
        }
        let mut leaving_drawn = 0usize;
        {
            for (id, leaving) in &self.leaving_chunks {
                let gpu_chunk = &leaving.gpu;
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
                let progress = (now
                    .saturating_duration_since(leaving.removed_at)
                    .as_secs_f32()
                    / CHUNK_LEAVE_SECONDS)
                    .clamp(0.0, 1.0);
                let alpha = 1.0 - progress * progress * (3.0 - 2.0 * progress);
                if alpha <= 0.001 {
                    continue;
                }
                let slot = offsets.len() as u32;
                offsets.push(ChunkUniform {
                    offset: [
                        (gpu_chunk.origin[0] - anchor[0]) as f32,
                        (gpu_chunk.origin[1] - anchor[1]) as f32,
                        (gpu_chunk.origin[2] - anchor[2]) as f32,
                        0.0,
                    ],
                    anim: [1.0, alpha, 1.0, if gpu_chunk.fade_in { 0.0 } else { 1.0 }],
                });
                let has_opaque = gpu_chunk.opaque_indices > 0;
                let has_translucent = gpu_chunk.translucent_indices > 0;
                let has_water = gpu_chunk.water_indices > 0;
                if has_opaque || has_translucent || has_water {
                    triangles_drawn += gpu_chunk.triangles;
                    draw_list.push((*id, slot, has_opaque, has_translucent));
                    leaving_drawn += 1;
                }
            }
        }
        self.ensure_chunk_slots(device, offsets.len());
        if !offsets.is_empty() {
            let stride = (CHUNK_SLOT_BYTES as usize) / std::mem::size_of::<ChunkUniform>();
            let mut packed = vec![
                ChunkUniform {
                    offset: [0.0; 4],
                    anim: [0.0; 4],
                };
                offsets.len() * stride
            ];
            for (index, offset) in offsets.iter().enumerate() {
                packed[index * stride] = *offset;
            }
            queue.write_buffer(&self.chunk_buffer, 0, bytemuck::cast_slice(&packed));
        }
        let inv_view_proj = mat4_invert(&globals.view_proj);
        let shadow_data = if globals.visual_effects && globals.shadows {
            compute_shadow_cascades(globals)
        } else {
            None
        };
        let shadow_mats = shadow_data
            .as_ref()
            .map(|(mats, _)| *mats)
            .unwrap_or([[[0.0; 4]; 4]; SHADOW_CASCADES]);
        let shadow_params = shadow_data
            .as_ref()
            .map(|(_, params)| *params)
            .unwrap_or([0.0; 4]);
        let cloud_clock = if globals.animate { globals.time } else { 0.0 };
        let drift = cloud_clock * CLOUD_BLOCKS_PER_SECOND;
        let cloud_x = globals.eye[0] as f32 + drift;
        let cloud_z = globals.eye[2] as f32 + CLOUD_Z_OFFSET;
        let cloud_base_x_raw = (cloud_x / CLOUD_CELL_SIZE).floor() as i32;
        let cloud_base_z_raw = (cloud_z / CLOUD_CELL_SIZE).floor() as i32;
        let cloud_partial_x = cloud_x - cloud_base_x_raw as f32 * CLOUD_CELL_SIZE;
        let cloud_partial_z = cloud_z - cloud_base_z_raw as f32 * CLOUD_CELL_SIZE;
        let cloud_slab = if globals.eye[1] > globals.cloud_height as f64 + CLOUD_THICKNESS as f64 {
            1
        } else if globals.eye[1] < globals.cloud_height as f64 {
            0
        } else {
            2
        };
        let cloud_base_x = if self.cloud_mask_size[0] > 0 {
            cloud_base_x_raw.rem_euclid(self.cloud_mask_size[0] as i32)
        } else {
            0
        };
        let cloud_base_z = if self.cloud_mask_size[1] > 0 {
            cloud_base_z_raw.rem_euclid(self.cloud_mask_size[1] as i32)
        } else {
            0
        };
        let (water_a, water_b, water_c) =
            globals
                .water
                .vectors(globals.water_clock, globals.animate, globals.weather);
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
                globals.sky_fog_end,
            ],
            sky_cam: [
                globals.camera_forward[0],
                globals.camera_forward[1],
                globals.camera_forward[2],
                globals.tan_half_fov,
            ],
            sky_right: [
                globals.camera_right[0],
                globals.camera_right[1],
                globals.camera_right[2],
                globals.aspect,
            ],
            sky_up: [
                globals.camera_up[0],
                globals.camera_up[1],
                globals.camera_up[2],
                viewport_size[1] as f32,
            ],
            env: [
                globals.time_of_day,
                if globals.weather { 1.0 } else { 0.0 },
                globals.dimension_id,
                globals.cloud_height,
            ],
            env2: [
                globals.sun_tile,
                globals.moon_tile,
                globals.end_sky_tile,
                globals.weather_tile,
            ],
            env3: [
                globals.cloud_tile,
                if globals.weather_snow { 1.0 } else { 0.0 },
                if globals.animate { globals.time } else { 0.0 },
                if globals.dark_disc { 1.0 } else { 0.0 },
            ],
            layer_data: globals.layer_tiles,
            flash_data: [
                globals.end_flash_tile,
                globals.end_flash_intensity,
                globals.end_flash_x,
                globals.end_flash_y,
            ],
            sun_data: {
                let angle = globals.sun_angle.to_radians();
                let dir = [-angle.sin(), angle.cos(), 0.0];
                [
                    dir[0],
                    dir[1],
                    dir[2],
                    globals.sky_light_factor.clamp(0.0, 1.0),
                ]
            },
            sun_data2: {
                let angle = globals.moon_angle.to_radians();
                let dir = [-angle.sin(), angle.cos(), 0.0];
                [dir[0], dir[1], dir[2], 0.0]
            },
            sunrise_data: globals.sunrise_color,
            cloud_data: [
                globals.cloud_color[0],
                globals.cloud_color[1],
                globals.cloud_color[2],
                CLOUD_BLOCKS_PER_SECOND,
            ],
            cloud_params: [
                CLOUD_Z_OFFSET,
                CLOUD_FOG_END,
                CLOUD_ALPHA_THRESHOLD,
                CLOUD_TICKS_PER_CELL,
            ],
            cloud_offset: [
                -cloud_partial_x,
                globals.cloud_height - globals.eye[1] as f32,
                -cloud_partial_z,
                0.0,
            ],
            star_data: [
                globals.star_angle,
                globals.star_brightness,
                CLOUD_CELL_SIZE,
                CLOUD_THICKNESS,
            ],
            sky_extra: [
                globals.eye[1] as f32,
                globals.cloud_alpha,
                globals.moon_phase,
                if globals.ortho { 1.0 } else { 0.0 },
            ],
            eye_pos: [
                globals.eye[0] as f32,
                globals.eye[1] as f32,
                globals.eye[2] as f32,
                viewport_size[0] as f32,
            ],
            atlas_layout: [
                self.atlas_width as f32,
                self.atlas_cell_size as f32,
                self.atlas_pad as f32,
                self.atlas_tile_cols.max(1) as f32,
            ],
            effects: [
                if globals.visual_effects { 1.0 } else { 0.0 },
                if globals.visual_effects && globals.bloom {
                    1.0
                } else {
                    0.0
                },
                1.0,
                0.0,
            ],
            shadow_mats,
            shadow_params,
            light_data: [
                globals.sky_light_level.clamp(0.0, 1.0),
                globals.sky_light_color[0],
                globals.sky_light_color[1],
                globals.sky_light_color[2],
            ],
            particle_data: [
                globals.ambient_particle[0],
                globals.ambient_particle[1],
                globals.ambient_particle[2],
                if globals.animate { globals.time } else { 0.0 },
            ],
            water_a,
            water_b,
            water_c,
            water_tint: [
                globals.water_tint[0],
                globals.water_tint[1],
                globals.water_tint[2],
                1.0,
            ],
            water_fog: [
                globals.water_fog_color[0],
                globals.water_fog_color[1],
                globals.water_fog_color[2],
                if globals.underwater { 1.0 } else { 0.0 },
            ],
        };
        queue.write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&uniform));
        let cloud_key = CloudMeshKey {
            base_x: cloud_base_x,
            base_z: cloud_base_z,
            slab: cloud_slab,
            mask_generation: self.cloud_mask_generation,
        };
        if self.cloud_mesh_key != Some(cloud_key) {
            self.cloud_mesh_key = Some(cloud_key);
            let radius = ((CLOUD_RANGE_CHUNKS * 16.0) / CLOUD_CELL_SIZE).ceil() as i32;
            let vertices = build_cloud_vertices(
                &self.cloud_mask,
                self.cloud_mask_size,
                cloud_base_x,
                cloud_base_z,
                cloud_slab,
                radius,
            );
            self.cloud_mesh = if vertices.is_empty() {
                None
            } else {
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("voxel-cloud-vertices"),
                    contents: bytemuck::cast_slice(&vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                Some(CloudMesh {
                    buffer,
                    vertices: vertices.len() as u32,
                })
            };
        }
        for (index, view_proj) in shadow_mats.iter().enumerate() {
            if shadow_data.is_some() {
                queue.write_buffer(
                    &self.shadow_buffer,
                    index as u64 * SHADOW_SLOT_BYTES,
                    bytemuck::bytes_of(&ShadowUniform {
                        view_proj: *view_proj,
                    }),
                );
            }
        }
        let visual_effects = globals.visual_effects;
        let bloom_enabled = visual_effects && globals.bloom;
        let ssao_enabled = visual_effects && globals.ssao && !raymarch_enabled;
        let reflections_enabled = visual_effects && globals.reflections && !raymarch_enabled;
        if let Some(targets) = &self.viewport {
            let post = PostUniform {
                params: if visual_effects {
                    [1.05, 1.08, 1.04, 0.10]
                } else {
                    [1.0, 1.0, 1.0, 0.0]
                },
                flags: [
                    if visual_effects { 1.0 } else { 0.0 },
                    if bloom_enabled { 0.38 } else { 0.0 },
                    if ssao_enabled { 1.0 } else { 0.0 },
                    if reflections_enabled { 1.0 } else { 0.0 },
                ],
                texel: [
                    1.0 / targets.bloom_size[0] as f32,
                    1.0 / targets.bloom_size[1] as f32,
                    0.0,
                    0.0,
                ],
                inv_view_proj,
                extra: [globals.fog_start, globals.fog_end, 1.0, 0.0],
                view_proj: globals.view_proj,
                camera: [
                    (globals.eye[0] - anchor[0]) as f32,
                    (globals.eye[1] - anchor[1]) as f32,
                    (globals.eye[2] - anchor[2]) as f32,
                    0.0,
                ],
                sky: [
                    globals.sky_top[0],
                    globals.sky_top[1],
                    globals.sky_top[2],
                    1.0,
                ],
                water_a,
                water_b,
                water_c: [
                    water_c[0],
                    water_c[1],
                    water_c[2],
                    if raymarch_enabled { 0.0 } else { water_c[3] },
                ],
                water_fog: [
                    globals.water_fog_color[0],
                    globals.water_fog_color[1],
                    globals.water_fog_color[2],
                    if globals.underwater { 1.0 } else { 0.0 },
                ],
                sky_low: [
                    globals.sky_bottom[0],
                    globals.sky_bottom[1],
                    globals.sky_bottom[2],
                    1.0,
                ],
                sun: {
                    let angle = globals.sun_angle.to_radians();
                    let dir = [-angle.sin(), angle.cos(), 0.0];
                    [
                        dir[0],
                        dir[1],
                        dir[2],
                        globals.sky_light_factor.clamp(0.0, 1.0),
                    ]
                },
                moon: {
                    let angle = globals.moon_angle.to_radians();
                    let dir = [-angle.sin(), angle.cos(), 0.0];
                    [
                        dir[0],
                        dir[1],
                        dir[2],
                        (1.0 - globals.sky_light_factor).clamp(0.0, 1.0),
                    ]
                },
                water_tint: [
                    globals.water_tint[0],
                    globals.water_tint[1],
                    globals.water_tint[2],
                    if globals.weather { 1.0 } else { 0.0 },
                ],
            };
            queue.write_buffer(&self.post_buffer, 0, bytemuck::bytes_of(&post));
        }

        let raymarch_targets = self.viewport.as_ref().map(|targets| {
            (
                targets.ray_size,
                targets.raymarch_accum_views[0].clone(),
                targets.raymarch_accum_views[1].clone(),
                targets.raymarch_gi_views[0].clone(),
                targets.raymarch_gi_views[1].clone(),
                targets.raymarch_emissive_views[0].clone(),
                targets.raymarch_emissive_views[1].clone(),
                targets.raymarch_denoise_view.clone(),
                targets.raymarch_view.clone(),
            )
        });
        if raymarch_enabled
            && let Some(world) = raymarch_world
            && let Some((
                ray_size,
                accum_a,
                accum_b,
                gi_a,
                gi_b,
                emissive_a,
                emissive_b,
                denoise_temp,
                final_view,
            )) = raymarch_targets
        {
            let world_changed = self.raymarch_last_world_id != world.id;
            let pose_changed = self.raymarch_pose_generation != world.pose_generation;
            let delta_time = (globals.time_of_day - self.raymarch_last_time).abs();
            let mut camera_cut = true;
            let mut still = false;
            if let Some(previous) = self.raymarch_last_camera {
                let dx = camera.eye[0] - previous.eye[0];
                let dy = camera.eye[1] - previous.eye[1];
                let dz = camera.eye[2] - previous.eye[2];
                let distance_sq = dx * dx + dy * dy + dz * dz;
                let forward_dot = match (previous.basis(), camera.basis()) {
                    (Some(a), Some(b)) => {
                        a.forward[0] * b.forward[0]
                            + a.forward[1] * b.forward[1]
                            + a.forward[2] * b.forward[2]
                    }
                    _ => 0.0,
                };
                let fov_delta = (previous.fov_y_deg - camera.fov_y_deg).abs();
                camera_cut = distance_sq > 4.0 || forward_dot < 0.99939 || fov_delta > 0.01;
                still = distance_sq < 1e-10 && forward_dot > 0.9999999 && fov_delta < 1e-5;
            }
            let query_available = self.raymarch_query_pipeline.is_some();
            let use_query = self.ray_query_preferred && query_available;
            if use_query
                && (self.raymarch_query_world != world.id
                    || self.raymarch_query_pose != world.pose_generation
                    || self.raymarch_query_state.is_none())
            {
                let pose_only = world.id == self.raymarch_query_world
                    && self.raymarch_query_state.is_some()
                    && self.raymarch_query_pose != world.pose_generation;
                let reused = pose_only
                    && self.raymarch_query_state.as_mut().is_some_and(|state| {
                        if update_ray_query_entities(state, queue, world) {
                            state.entity_built = false;
                            true
                        } else {
                            false
                        }
                    });
                if !reused {
                    self.raymarch_query_state = Some(build_ray_query_state(device, world));
                }
                self.raymarch_query_world = world.id;
                self.raymarch_query_pose = world.pose_generation;
            }
            let use_query = use_query && self.raymarch_query_state.is_some();
            let path_changed = self.raymarch_query_last_used != Some(use_query);
            if path_changed {
                eprintln!(
                    "RAYMARCH_PATH {} supported={} preferred={}",
                    if use_query { "ray_query" } else { "dda" },
                    query_available,
                    self.ray_query_preferred
                );
                self.raymarch_query_last_used = Some(use_query);
            }
            let reset = !self.raymarch_history_valid
                || world_changed
                || camera_cut
                || delta_time > 0.01
                || self.raymarch_last_dimension != globals.dimension_id
                || self.raymarch_last_effects != globals.visual_effects
                || self.raymarch_last_shadows != globals.shadows
                || self.raymarch_animation_generation != self.animation_generation
                || pose_changed
                || path_changed;
            self.raymarch_animation_generation = self.animation_generation;
            let history_valid = !reset;
            let still_use = history_valid && still;
            let accum_index = if history_valid {
                self.raymarch_history_frames
            } else {
                0
            };
            let quad_dummy = [0u8; 112];
            let quads_bytes: &[u8] = if world.quads.is_empty() {
                &quad_dummy
            } else {
                bytemuck::cast_slice(&world.quads)
            };
            let pose_write = pose_changed
                && self.raymarch_world_id == world.id
                && self.raymarch_buffers.is_some()
                && quads_bytes.len() as u64 <= self.raymarch_quads_bytes;
            if pose_write {
                if let Some((_, _, _, quads)) = self.raymarch_buffers.as_ref() {
                    queue.write_buffer(quads, 0, quads_bytes);
                }
            } else if self.raymarch_world_id != world.id || self.raymarch_buffers.is_none() {
                let make = |label: &str, bytes: &[u8]| {
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(label),
                        contents: bytes,
                        usage: wgpu::BufferUsages::STORAGE,
                    })
                };
                let lookup = make(
                    "voxel-raymarch-bricks",
                    bytemuck::cast_slice(&world.brick_index),
                );
                let dummy = [0u8; 16];
                let mut combined = Vec::new();
                let voxels_bytes: &[u8] = if world.far_words.is_empty() {
                    if world.brick_voxels.is_empty() {
                        &dummy
                    } else {
                        bytemuck::cast_slice(&world.brick_voxels)
                    }
                } else {
                    combined.reserve(world.brick_voxels.len() + world.far_words.len());
                    combined.extend_from_slice(&world.brick_voxels);
                    combined.extend_from_slice(&world.far_words);
                    bytemuck::cast_slice(&combined)
                };
                let voxels = make("voxel-raymarch-voxels", voxels_bytes);
                let materials = make(
                    "voxel-raymarch-materials",
                    bytemuck::cast_slice(&world.materials),
                );
                let quads = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("voxel-raymarch-quads"),
                    contents: quads_bytes,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                });
                self.raymarch_world_id = world.id;
                self.raymarch_quads_bytes = quads_bytes.len() as u64;
                self.raymarch_buffers = Some((lookup, voxels, materials, quads));
            }
            if quads_bytes.len() as u64 > self.raymarch_quads_bytes
                && self.raymarch_buffers.is_some()
            {
                let quads = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("voxel-raymarch-quads"),
                    contents: quads_bytes,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                });
                if let Some((_, _, _, old)) = self.raymarch_buffers.as_mut() {
                    *old = quads;
                }
                self.raymarch_quads_bytes = quads_bytes.len() as u64;
            }
            self.raymarch_pose_generation = world.pose_generation;
            if use_query {
                let state = self.raymarch_query_state.as_mut().expect("ray query state");
                if !state.built {
                    let solid_entry = wgpu::BlasBuildEntry {
                        blas: &state.solid.blas,
                        geometry: wgpu::BlasGeometries::TriangleGeometries(vec![
                            wgpu::BlasTriangleGeometry {
                                size: &state.solid.geometry_size,
                                vertex_buffer: &state.solid.vertex_buffer,
                                first_vertex: 0,
                                vertex_stride: 12,
                                index_buffer: Some(&state.solid.index_buffer),
                                first_index: Some(0),
                                transform_buffer: None,
                                transform_buffer_offset: None,
                            },
                        ]),
                    };
                    let water_entry = wgpu::BlasBuildEntry {
                        blas: &state.water.blas,
                        geometry: wgpu::BlasGeometries::TriangleGeometries(vec![
                            wgpu::BlasTriangleGeometry {
                                size: &state.water.geometry_size,
                                vertex_buffer: &state.water.vertex_buffer,
                                first_vertex: 0,
                                vertex_stride: 12,
                                index_buffer: Some(&state.water.index_buffer),
                                first_index: Some(0),
                                transform_buffer: None,
                                transform_buffer_offset: None,
                            },
                        ]),
                    };
                    encoder.build_acceleration_structures(
                        [&solid_entry, &water_entry],
                        [&state.solid.tlas, &state.water.tlas],
                    );
                    state.built = true;
                }
                if !state.entity_built {
                    let entity_entry = wgpu::BlasBuildEntry {
                        blas: &state.entity.blas,
                        geometry: wgpu::BlasGeometries::TriangleGeometries(vec![
                            wgpu::BlasTriangleGeometry {
                                size: &state.entity.geometry_size,
                                vertex_buffer: &state.entity.vertex_buffer,
                                first_vertex: 0,
                                vertex_stride: 12,
                                index_buffer: Some(&state.entity.index_buffer),
                                first_index: Some(0),
                                transform_buffer: None,
                                transform_buffer_offset: None,
                            },
                        ]),
                    };
                    encoder.build_acceleration_structures([&entity_entry], [&state.entity.tlas]);
                    state.entity_built = true;
                }
            }
            let write_idx = usize::from(self.raymarch_accum_parity);
            let read_idx = 1 - write_idx;
            let accum_views = [accum_a, accum_b];
            let gi_views = [gi_a, gi_b];
            let uniform = RaymarchUniform {
                inv_view_proj,
                prev_view_proj: self.raymarch_last_view_proj,
                grid_origin: [
                    (f64::from(world.origin[0]) - anchor[0]) as f32,
                    (f64::from(world.origin[1]) - anchor[1]) as f32,
                    (f64::from(world.origin[2]) - anchor[2]) as f32,
                    0.0,
                ],
                grid_size: [
                    world.size[0],
                    world.size[1],
                    world.size[2],
                    world.materials.len() as u32,
                ],
                brick_dims: [
                    world.brick_dims[0],
                    world.brick_dims[1],
                    world.brick_dims[2],
                    0,
                ],
                prev_anchor_delta: if history_valid {
                    [
                        (anchor[0] - self.raymarch_last_anchor[0]) as f32,
                        (anchor[1] - self.raymarch_last_anchor[1]) as f32,
                        (anchor[2] - self.raymarch_last_anchor[2]) as f32,
                        0.0,
                    ]
                } else {
                    [0.0; 4]
                },
                params: [
                    accum_index as f32,
                    if history_valid { 1.0 } else { 0.0 },
                    if still_use { 1.0 } else { 0.0 },
                    0.12,
                ],
                params2: [0.0; 4],
                far_levels: world.far_levels,
                far_bases: world.far_bases,
                far_tile_base: world.far_tile_base,
                far_params: world.far_params,
            };
            queue.write_buffer(
                &self.raymarch_uniform_buffer,
                0,
                bytemuck::bytes_of(&uniform),
            );
            let emissive_views = [emissive_a, emissive_b];
            let (ray_bind_group, denoise_bind_groups) = {
                let (lookup, voxels, materials, quads) =
                    self.raymarch_buffers.as_ref().expect("raymarch buffers");
                let mut ray_entries = vec![
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.raymarch_uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: lookup.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: voxels.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: materials.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(&accum_views[write_idx]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(&accum_views[read_idx]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(&gi_views[write_idx]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::TextureView(&gi_views[read_idx]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 12,
                        resource: wgpu::BindingResource::TextureView(&emissive_views[write_idx]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 13,
                        resource: wgpu::BindingResource::TextureView(&emissive_views[read_idx]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 14,
                        resource: quads.as_entire_binding(),
                    },
                ];
                let ray_layout = if use_query {
                    let state = self.raymarch_query_state.as_ref().expect("ray query state");
                    ray_entries.extend([
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: wgpu::BindingResource::AccelerationStructure(
                                &state.solid.tlas,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 9,
                            resource: wgpu::BindingResource::AccelerationStructure(
                                &state.water.tlas,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 10,
                            resource: state.solid.prim_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 11,
                            resource: state.water.prim_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 15,
                            resource: state.model_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 16,
                            resource: wgpu::BindingResource::AccelerationStructure(
                                &state.entity.tlas,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 17,
                            resource: state.entity.prim_buffer.as_entire_binding(),
                        },
                    ]);
                    self.raymarch_query_layout
                        .as_ref()
                        .expect("ray query layout")
                } else {
                    &self.raymarch_layout
                };
                let ray_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("voxel-raymarch-bind-group"),
                    layout: ray_layout,
                    entries: &ray_entries,
                });
                let make_denoise =
                    |label: &str, input: &wgpu::TextureView, output: &wgpu::TextureView| {
                        device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some(label),
                            layout: &self.raymarch_denoise_layout,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: self.raymarch_uniform_buffer.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::TextureView(input),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: wgpu::BindingResource::TextureView(
                                        &accum_views[write_idx],
                                    ),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 3,
                                    resource: wgpu::BindingResource::TextureView(output),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 4,
                                    resource: wgpu::BindingResource::TextureView(
                                        &emissive_views[write_idx],
                                    ),
                                },
                            ],
                        })
                    };
                let denoise_bind_groups = [
                    make_denoise(
                        "voxel-raymarch-denoise-a",
                        &gi_views[write_idx],
                        &denoise_temp,
                    ),
                    make_denoise("voxel-raymarch-denoise-b", &denoise_temp, &final_view),
                ];
                (ray_bind_group, denoise_bind_groups)
            };
            let groups = (ray_size[0].div_ceil(8), ray_size[1].div_ceil(8), 1);
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("voxel-raymarch-trace-pass"),
                    timestamp_writes: self.profile_queries.as_ref().map(|queries| {
                        wgpu::ComputePassTimestampWrites {
                            query_set: queries,
                            beginning_of_pass_write_index: Some(6),
                            end_of_pass_write_index: Some(7),
                        }
                    }),
                });
                pass.set_pipeline(if use_query {
                    self.raymarch_query_pipeline
                        .as_ref()
                        .expect("ray query pipeline")
                } else {
                    &self.raymarch_pipeline
                });
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_bind_group(1, &ray_bind_group, &[]);
                pass.set_bind_group(2, &self.atlas_bind_group, &[]);
                pass.dispatch_workgroups(groups.0, groups.1, groups.2);
            }
            for (index, bind_group) in denoise_bind_groups.iter().enumerate() {
                let timestamp_writes = if index == 1 {
                    self.profile_queries
                        .as_ref()
                        .map(|queries| wgpu::ComputePassTimestampWrites {
                            query_set: queries,
                            beginning_of_pass_write_index: None,
                            end_of_pass_write_index: Some(8),
                        })
                } else {
                    None
                };
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("voxel-raymarch-denoise-pass"),
                    timestamp_writes,
                });
                pass.set_pipeline(&self.raymarch_denoise_pipelines[index]);
                pass.set_bind_group(0, bind_group, &[]);
                pass.dispatch_workgroups(groups.0, groups.1, groups.2);
            }
            self.raymarch_accum_parity = !self.raymarch_accum_parity;
            self.raymarch_history_valid = true;
            self.raymarch_history_frames = (accum_index + 1).min(1000);
            self.raymarch_last_view_proj = globals.view_proj;
            self.raymarch_last_anchor = anchor;
            self.raymarch_last_camera = Some(*camera);
            self.raymarch_last_world_id = world.id;
            self.raymarch_last_time = globals.time_of_day;
            self.raymarch_last_dimension = globals.dimension_id;
            self.raymarch_last_effects = globals.visual_effects;
            self.raymarch_last_shadows = globals.shadows;
            self.profile_raymarch_last = true;
        } else if !raymarch_enabled && self.raymarch_history_valid {
            self.raymarch_history_valid = false;
            self.raymarch_history_frames = 0;
            self.raymarch_last_camera = None;
        }

        if shadow_data.is_some() && !draw_list.is_empty() && !raymarch_enabled {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel-shadow-pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.shadow_pipeline);
            for (cascade, shadow_mat) in shadow_mats.iter().enumerate() {
                let tile = SHADOW_TILE as f32;
                let tile_x = (cascade % 2) as f32 * tile;
                let tile_y = (cascade / 2) as f32 * tile;
                pass.set_viewport(tile_x, tile_y, tile, tile, 0.0, 1.0);
                pass.set_bind_group(
                    0,
                    &self.shadow_bind_group,
                    &[(cascade as u32) * SHADOW_SLOT_BYTES as u32],
                );
                for (id, slot, has_opaque, _) in &draw_list {
                    if !*has_opaque {
                        continue;
                    }
                    let Some(gpu_chunk) = self.chunk_for_draw(*id) else {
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
                    if !aabb_in_frustum(shadow_mat, min, max) {
                        continue;
                    }
                    let (Some(vb), Some(ib)) = (&gpu_chunk.opaque_vb, &gpu_chunk.opaque_ib) else {
                        continue;
                    };
                    pass.set_bind_group(
                        1,
                        &self.chunk_bind_group,
                        &[slot * CHUNK_SLOT_BYTES as u32],
                    );
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..gpu_chunk.opaque_indices, 0, 0..1);
                }
            }
        }

        if let Some(targets) = &self.viewport
            && !raymarch_enabled
        {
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
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: self.profile_queries.as_ref().map(|queries| {
                    wgpu::RenderPassTimestampWrites {
                        query_set: queries,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }
                }),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_bind_group(1, &self.chunk_bind_group, &[0]);
            pass.set_bind_group(2, &self.atlas_bind_group, &[]);
            pass.set_pipeline(&self.sky_pipeline);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&self.star_pipeline);
            pass.set_vertex_buffer(0, self.star_buffer.slice(..));
            pass.draw(0..(self.star_buffer.size() / 12) as u32, 0..1);
            let mut opaque_entity = false;
            pass.set_pipeline(&self.opaque_pipeline);
            for (id, slot, has_opaque, _) in &draw_list {
                if !*has_opaque {
                    continue;
                }
                let Some(gpu_chunk) = self.chunk_for_draw(*id) else {
                    continue;
                };
                let (Some(vb), Some(ib)) = (&gpu_chunk.opaque_vb, &gpu_chunk.opaque_ib) else {
                    continue;
                };
                if gpu_chunk.has_entities != opaque_entity {
                    opaque_entity = gpu_chunk.has_entities;
                    pass.set_pipeline(if opaque_entity {
                        &self.opaque_entity_pipeline
                    } else {
                        &self.opaque_pipeline
                    });
                }
                pass.set_bind_group(1, &self.chunk_bind_group, &[slot * CHUNK_SLOT_BYTES as u32]);
                pass.set_vertex_buffer(0, vb.slice(..));
                if opaque_entity {
                    let Some(extra) = &gpu_chunk.opaque_extra_vb else {
                        continue;
                    };
                    pass.set_vertex_buffer(1, extra.slice(..));
                }
                pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..gpu_chunk.opaque_indices, 0, 0..1);
            }
            let mut translucent_entity = false;
            pass.set_pipeline(&self.translucent_pipeline);
            let eye_rel = [
                (globals.eye[0] - anchor[0]) as f32,
                (globals.eye[1] - anchor[1]) as f32,
                (globals.eye[2] - anchor[2]) as f32,
            ];
            let mut water_order: Vec<(f32, u64, u32)> = draw_list
                .iter()
                .filter_map(|(id, slot, _, _)| {
                    let gpu_chunk = self.chunk_for_draw(*id)?;
                    if gpu_chunk.water_indices == 0 {
                        return None;
                    }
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
            let mut translucent_draw: Vec<(f32, u64, u32)> = draw_list
                .iter()
                .filter(|(_, _, _, has_translucent)| *has_translucent)
                .filter_map(|(id, slot, _, _)| {
                    let gpu_chunk = self.chunk_for_draw(*id)?;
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
            translucent_draw
                .sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            water_order.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            for (_, id, slot) in &translucent_draw {
                let Some(gpu_chunk) = self.chunk_for_draw(*id) else {
                    continue;
                };
                let (Some(vb), Some(ib)) = (&gpu_chunk.translucent_vb, &gpu_chunk.translucent_ib)
                else {
                    continue;
                };
                if gpu_chunk.has_entities != translucent_entity {
                    translucent_entity = gpu_chunk.has_entities;
                    pass.set_pipeline(if translucent_entity {
                        &self.translucent_entity_pipeline
                    } else {
                        &self.translucent_pipeline
                    });
                }
                pass.set_bind_group(1, &self.chunk_bind_group, &[slot * CHUNK_SLOT_BYTES as u32]);
                pass.set_vertex_buffer(0, vb.slice(..));
                if translucent_entity {
                    let Some(extra) = &gpu_chunk.translucent_extra_vb else {
                        continue;
                    };
                    pass.set_vertex_buffer(1, extra.slice(..));
                }
                pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..gpu_chunk.translucent_indices, 0, 0..1);
                translucent_triangles_drawn += (gpu_chunk.translucent_indices / 3) as u64;
            }
            if globals.dimension_id < 0.5
                && globals.cloud_tile >= 0.5
                && globals.cloud_alpha > 0.0
                && let Some(mesh) = &self.cloud_mesh
            {
                pass.set_pipeline(&self.cloud_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, mesh.buffer.slice(..));
                pass.draw(0..mesh.vertices, 0..1);
            }
            drop(pass);
            if !water_order.is_empty() {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("voxel-water-pass"),
                    color_attachments: &[
                        Some(wgpu::RenderPassColorAttachment {
                            view: &targets.water_msaa_view,
                            depth_slice: None,
                            resolve_target: Some(&targets.water_resolved_view),
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Discard,
                            },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &targets.water_geom_msaa_view,
                            depth_slice: None,
                            resolve_target: Some(&targets.water_geom_resolved_view),
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Discard,
                            },
                        }),
                    ],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &targets.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.water_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_bind_group(2, &self.atlas_bind_group, &[]);
                for (_, id, slot) in &water_order {
                    let Some(gpu_chunk) = self.chunk_for_draw(*id) else {
                        continue;
                    };
                    let (Some(vb), Some(ib)) = (&gpu_chunk.translucent_vb, &gpu_chunk.water_ib)
                    else {
                        continue;
                    };
                    pass.set_pipeline(if gpu_chunk.has_entities {
                        &self.water_entity_pipeline
                    } else {
                        &self.water_pipeline
                    });
                    pass.set_bind_group(
                        1,
                        &self.chunk_bind_group,
                        &[slot * CHUNK_SLOT_BYTES as u32],
                    );
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..gpu_chunk.water_indices, 0, 0..1);
                }
            }
        }

        if bloom_enabled && let Some(targets) = &self.viewport {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel-bloom-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.bloom_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: self.profile_queries.as_ref().map(|queries| {
                    wgpu::RenderPassTimestampWrites {
                        query_set: queries,
                        beginning_of_pass_write_index: Some(2),
                        end_of_pass_write_index: Some(3),
                    }
                }),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if raymarch_enabled {
                pass.set_pipeline(&self.bloom_ray_pipeline);
                pass.set_bind_group(0, &targets.raymarch_bloom_bind_group, &[]);
            } else {
                pass.set_pipeline(&self.bloom_pipeline);
                pass.set_bind_group(0, &targets.bloom_bind_group, &[]);
            }
            pass.draw(0..3, 0..1);
        }

        FrameStats {
            visible_chunks: chunks.len(),
            gpu_chunks: self.gpu_chunks.len(),
            queued_uploads: self.upload_queue.len(),
            uploaded_this_frame: uploaded,
            uploaded_bytes_this_frame: self.last_upload_bytes,
            triangles_drawn,
            translucent_triangles_drawn,
            translucency: self.translucency,
            translucent_resorts: self.resort_count,
            animating_chunks,
            leaving_chunks: leaving_drawn,
            min_settle,
            upload_ms: self.last_upload_ms,
            uploaded_total: self.uploaded_total,
            ray_query_supported: self.raymarch_query_pipeline.is_some(),
            ray_query_active: raymarch_enabled && self.raymarch_query_last_used == Some(true),
            ray_query_preferred: self.ray_query_preferred,
            ray_query_feature_enabled: self.ray_query_feature_enabled,
        }
    }

    fn chunk_for_draw(&self, id: u64) -> Option<&GpuChunk> {
        self.gpu_chunks
            .get(&id)
            .or_else(|| self.leaving_chunks.get(&id).map(|leaving| &leaving.gpu))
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
        let final_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxel-readback-post"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let final_view = final_texture.create_view(&wgpu::TextureViewDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel-readback-post-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &final_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.paint(&mut pass);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &final_texture,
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
        Some((buffer, viewport.scene_size, bytes_per_row, bgra, srgb))
    }

    pub fn paint(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(targets) = &self.viewport else {
            return;
        };
        if let Some(queries) = &self.profile_queries {
            pass.write_timestamp(queries, 4);
        }
        pass.set_pipeline(&self.blit_pipeline);
        if self.raymarch_active {
            pass.set_bind_group(0, &targets.raymarch_post_bind_group, &[]);
        } else {
            pass.set_bind_group(0, &targets.post_bind_group, &[]);
        }
        pass.draw(0..3, 0..1);
        if let Some(queries) = &self.profile_queries {
            pass.write_timestamp(queries, 5);
        }
    }

    pub fn clear(&mut self) {
        self.gpu_chunks.clear();
        self.leaving_chunks.clear();
        self.upload_queue.clear();
        self.partial_upload = None;
        self.empty_chunks.clear();
        self.raymarch_history_valid = false;
        self.raymarch_history_frames = 0;
        self.raymarch_last_camera = None;
        self.raymarch_world_id = 0;
        self.raymarch_buffers = None;
        self.raymarch_query_state = None;
        self.raymarch_query_world = 0;
        self.raymarch_query_pose = 0;
        self.raymarch_pose_generation = 0;
        self.raymarch_quads_bytes = 0;
        self.raymarch_query_last_used = None;
    }

    pub fn gpu_chunk_count(&self) -> usize {
        self.gpu_chunks.len()
    }

    pub fn queued_upload_count(&self) -> usize {
        self.upload_queue.len()
    }
}

fn mat4_invert(m: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut a = [[0.0f32; 8]; 4];
    for row in 0..4 {
        for col in 0..4 {
            a[row][col] = m[col][row];
        }
        a[row][4 + row] = 1.0;
    }
    for col in 0..4 {
        let mut pivot = col;
        for row in col + 1..4 {
            if a[row][col].abs() > a[pivot][col].abs() {
                pivot = row;
            }
        }
        if a[pivot][col].abs() < 1e-12 {
            return [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ];
        }
        a.swap(col, pivot);
        let div = a[col][col];
        for value in &mut a[col] {
            *value /= div;
        }
        for row in 0..4 {
            if row != col {
                let factor = a[row][col];
                if factor != 0.0 {
                    for c in 0..8 {
                        a[row][c] -= factor * a[col][c];
                    }
                }
            }
        }
    }
    let mut out = [[0.0f32; 4]; 4];
    for row in 0..4 {
        for col in 0..4 {
            out[col][row] = a[row][4 + col];
        }
    }
    out
}

fn mat4_mul_gpu(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0f32;
            for k in 0..4 {
                sum += a[k][row] * b[col][k];
            }
            out[col][row] = sum;
        }
    }
    out
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = dot3(v, v).sqrt().max(1e-6);
    [v[0] / len, v[1] / len, v[2] / len]
}

type ShadowCascades = ([[[f32; 4]; 4]; SHADOW_CASCADES], [f32; 4]);

fn compute_shadow_cascades(globals: &FrameGlobals) -> Option<ShadowCascades> {
    let day = globals.sky_light_factor.clamp(0.0, 1.0);
    let (angle, strength) = if day >= 0.5 {
        (globals.sun_angle, day)
    } else {
        (globals.moon_angle, 1.0 - day)
    };
    if strength <= 0.02 {
        return None;
    }
    let a = angle.to_radians();
    let l = normalize3([-a.sin(), a.cos(), 0.0]);
    if l[1] <= 0.04 {
        return None;
    }
    let f = [-l[0], -l[1], -l[2]];
    let up_ref = if f[1].abs() > 0.95 {
        [0.0, 0.0, 1.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let right = normalize3(cross3(f, up_ref));
    let up = cross3(right, f);
    let view = [
        [right[0], up[0], f[0], 0.0],
        [right[1], up[1], f[1], 0.0],
        [right[2], up[2], f[2], 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let cam = [
        (globals.eye[0] - globals.anchor[0]) as f32,
        (globals.eye[1] - globals.anchor[1]) as f32,
        (globals.eye[2] - globals.anchor[2]) as f32,
    ];
    let far = globals.fog_end.max(96.0);
    let inv_vp = mat4_invert(&globals.view_proj);
    let fracs = [0.10f32, 0.32, 1.0];
    let mut mats = [[[0.0f32; 4]; 4]; SHADOW_CASCADES];
    for cascade in 0..SHADOW_CASCADES {
        let mut corners = [[0.0f32; 3]; 8];
        let mut index = 0usize;
        if !globals.ortho {
            let d0 = if cascade == 0 {
                0.25
            } else {
                far * fracs[cascade - 1] * 0.96
            };
            let d1 = if cascade == 2 {
                far
            } else {
                far * fracs[cascade] * 1.04
            };
            let tan_y = globals.tan_half_fov.max(0.01);
            let tan_x = tan_y * globals.aspect.max(0.1);
            for d in [d0, d1] {
                for sy in [-1.0f32, 1.0] {
                    for sx in [-1.0f32, 1.0] {
                        let mut p = [0.0f32; 3];
                        for axis in 0..3 {
                            let dir = globals.camera_forward[axis]
                                + globals.camera_right[axis] * sx * tan_x
                                + globals.camera_up[axis] * sy * tan_y;
                            p[axis] = cam[axis] + dir * d;
                        }
                        corners[index] = p;
                        index += 1;
                    }
                }
            }
        } else {
            let zs = [0.0f32, 0.3333, 0.6666, 1.0];
            for z in [zs[cascade], zs[cascade + 1]] {
                for sy in [-1.0f32, 1.0] {
                    for sx in [-1.0f32, 1.0] {
                        let clip = [sx, sy, z, 1.0f32];
                        let mut out = [0.0f32; 4];
                        for row in 0..4 {
                            out[row] = inv_vp[0][row] * clip[0]
                                + inv_vp[1][row] * clip[1]
                                + inv_vp[2][row] * clip[2]
                                + inv_vp[3][row] * clip[3];
                        }
                        let w = if out[3].abs() > 1e-6 { out[3] } else { 1.0 };
                        corners[index] = [out[0] / w, out[1] / w, out[2] / w];
                        index += 1;
                    }
                }
            }
        }
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut min_z = f32::INFINITY;
        let mut max_z = f32::NEG_INFINITY;
        for c in corners {
            let x = dot3(right, c);
            let y = dot3(up, c);
            let z = dot3(f, c);
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            min_z = min_z.min(z);
            max_z = max_z.max(z);
        }
        let half_x = ((max_x - min_x) * 0.5 + 2.0).max(1.0);
        let half_y = ((max_y - min_y) * 0.5 + 2.0).max(1.0);
        let mut center_x = (min_x + max_x) * 0.5;
        let mut center_y = (min_y + max_y) * 0.5;
        let texel_x = 2.0 * half_x / SHADOW_TILE as f32;
        let texel_y = 2.0 * half_y / SHADOW_TILE as f32;
        center_x = (center_x / texel_x).floor() * texel_x;
        center_y = (center_y / texel_y).floor() * texel_y;
        let z_min = min_z - 256.0;
        let z_max = max_z + 256.0;
        let z_range = (z_max - z_min).max(64.0);
        let ortho = [
            [1.0 / half_x, 0.0, 0.0, 0.0],
            [0.0, 1.0 / half_y, 0.0, 0.0],
            [0.0, 0.0, 1.0 / z_range, 0.0],
            [
                -center_x / half_x,
                -center_y / half_y,
                -z_min / z_range,
                1.0,
            ],
        ];
        mats[cascade] = mat4_mul_gpu(&ortho, &view);
    }
    Some((mats, [1.0, far * 0.10, far * 0.32, 0.0012]))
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

    #[test]
    fn terrain_translucent_order_resorts_after_camera_move() {
        use crate::mesh::Vertex;
        use crate::voxel::GpuMesh;
        let vertex = |position: [f32; 3], color: [u8; 4]| Vertex {
            position,
            color,
            uv: [0.25, 0.25],
            anim: 0.0,
            light: 1.0,
            glow: 0.0,
            anim_pivot: [0.0; 3],
            anim_parent: [0.0; 3],

            anim_entity: [0.0; 4],

            anim_params: [0.0; 4],
        };
        let mesh = Arc::new(GpuChunkMesh {
            origin: [0.0, 0.0, 0.0],
            translucent: GpuMesh {
                vertices: vec![
                    vertex([-2.0, -2.0, 5.0], [255, 0, 0, 160]),
                    vertex([2.0, -2.0, 5.0], [255, 0, 0, 160]),
                    vertex([0.0, 2.0, 5.0], [255, 0, 0, 160]),
                    vertex([-0.5, -0.5, 1.0], [0, 0, 255, 160]),
                    vertex([0.5, -0.5, 1.0], [0, 0, 255, 160]),
                    vertex([0.0, 0.5, 1.0], [0, 0, 255, 160]),
                ],
                indices: vec![0, 1, 2, 3, 4, 5],
            },
            ..GpuChunkMesh::default()
        });
        assert!(!mesh.has_entities);
        let front = Camera::look_at([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 60.0);
        let back = Camera::look_at([0.0, 0.0, 10.0], [0.0, 0.0, 0.0], 60.0);
        let initial = sort_translucent_indices(&mesh.translucent, mesh.origin, &front);
        assert_eq!(initial, vec![0, 1, 2, 3, 4, 5]);
        let mut gpu_chunks = HashMap::new();
        gpu_chunks.insert(
            7,
            GpuChunk {
                mesh_ptr: Arc::as_ptr(&mesh) as usize,
                has_entities: false,
                origin: mesh.origin,
                bounds_min: [-1.0, -1.0, 1.0],
                bounds_max: [1.0, 1.0, 5.0],
                opaque_vb: None,
                opaque_extra_vb: None,
                opaque_ib: None,
                opaque_indices: 0,
                translucent_vb: None,
                translucent_extra_vb: None,
                translucent_ib: None,
                translucent_indices: 6,
                translucent_order: initial,
                water_ib: None,
                water_indices: 0,
                water_order: Vec::new(),
                triangles: 2,
                uploaded_at: Instant::now(),
                fade_in: false,
            },
        );
        let chunk = RenderChunk {
            id: 7,
            origin: mesh.origin,
            bounds_min: [-1.0, -1.0, 1.0],
            bounds_max: [1.0, 1.0, 5.0],
            mesh: Arc::clone(&mesh),
            fade_in: false,
        };
        use crate::view_projection_matrix;
        let view_proj = view_projection_matrix(
            [0.0, 0.0, 10.0],
            [0.0, 0.0, 0.0],
            60.0,
            16.0 / 9.0,
            0.1,
            100.0,
        );
        let updates = changed_translucent_orders(
            std::slice::from_ref(&chunk),
            &gpu_chunks,
            &back,
            &view_proj,
            [0.0, 0.0, 0.0],
        );
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].1, vec![3, 4, 5, 0, 1, 2]);
        let alpha = 160.0 / 255.0;
        let red_first = 255.0 * alpha * (1.0 - alpha);
        let blue_first = 255.0 * alpha;
        assert!(blue_first - red_first > 50.0);
        gpu_chunks.get_mut(&7).unwrap().translucent_order = updates[0].1.clone();
        assert!(
            changed_translucent_orders(&[chunk], &gpu_chunks, &back, &view_proj, [0.0, 0.0, 0.0])
                .is_empty()
        );
    }

    #[test]
    fn shaders_validate_with_naga() {
        for (name, source) in [
            ("scene", scene_shader_source()),
            ("bloom", BLOOM_SHADER.to_string()),
            ("post", post_shader_source()),
            ("shadow", SHADOW_SHADER.to_string()),
            ("raymarch", raymarch_dda_source()),
            ("raymarch_query", raymarch_query_source()),
        ] {
            let module = naga::front::wgsl::parse_str(&source)
                .unwrap_or_else(|err| panic!("{name} shader parse: {err}"));
            let mut validator = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            );
            validator
                .validate(&module)
                .unwrap_or_else(|err| panic!("{name} shader validation: {err}"));
        }
    }
}
