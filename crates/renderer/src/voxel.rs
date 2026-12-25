use crate::camera::Camera;
use crate::entity_model;
use crate::light::LightVolume;
use crate::mesh::Vertex;
use mcseedr_core::{
    AtlasMapping, BlockModel, LodTile, VoxelBlock, VoxelFluid, VoxelSource, entity_slot,
};
use std::collections::VecDeque;

#[derive(Clone, Debug, Default)]
pub struct GpuMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl GpuMesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty() || self.vertices.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct GpuChunkMesh {
    pub origin: [f64; 3],
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub opaque: GpuMesh,
    pub translucent: GpuMesh,
    pub has_entities: bool,
}

pub fn sort_translucent_indices(mesh: &GpuMesh, origin: [f64; 3], camera: &Camera) -> Vec<u32> {
    let Some(basis) = camera.basis() else {
        return mesh.indices.clone();
    };
    let mut triangles: Vec<(usize, f64)> = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .enumerate()
        .map(|(triangle, indices)| {
            let mut total = 0.0;
            let mut valid = true;
            for &index in indices {
                let Some(vertex) = mesh.vertices.get(index as usize) else {
                    valid = false;
                    break;
                };
                let world = [
                    origin[0] + vertex.position[0] as f64,
                    origin[1] + vertex.position[1] as f64,
                    origin[2] + vertex.position[2] as f64,
                ];
                let delta = [
                    world[0] - camera.eye[0],
                    world[1] - camera.eye[1],
                    world[2] - camera.eye[2],
                ];
                let depth = delta[0] * basis.forward[0]
                    + delta[1] * basis.forward[1]
                    + delta[2] * basis.forward[2];
                total += depth;
            }
            let key = if valid {
                total / 3.0
            } else {
                f64::NEG_INFINITY
            };
            (triangle, key)
        })
        .collect();
    triangles.sort_by(|left, right| {
        right
            .1
            .partial_cmp(&left.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.0.cmp(&right.0))
    });
    let mut sorted = Vec::with_capacity(mesh.indices.len());
    for (triangle, _) in triangles {
        sorted.extend_from_slice(&mesh.indices[triangle * 3..triangle * 3 + 3]);
    }
    sorted
}

impl GpuChunkMesh {
    pub fn sort_translucent(&mut self, camera: &Camera) {
        if self.translucent.indices.len() < 6 {
            return;
        }
        self.translucent.indices = sort_translucent_indices(&self.translucent, self.origin, camera);
    }

    pub fn triangle_count(&self) -> usize {
        self.opaque.triangle_count() + self.translucent.triangle_count()
    }

    pub fn is_empty(&self) -> bool {
        self.opaque.is_empty() && self.translucent.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LightingMode {
    Simple,
    #[default]
    Full15,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GpuMeshOptions {
    pub max_y: Option<i32>,
    pub lod_step: u8,
    pub mapping: Option<AtlasMapping>,
    pub lighting: LightingMode,
    pub entity_variant: u8,
    pub model_version: Option<&'static str>,
    pub anim_time: Option<f32>,
}

struct Face {
    normal: [i32; 3],
    corners: [[f32; 3]; 4],
    shade: f32,
}

const FACES: [Face; 6] = [
    Face {
        normal: [1, 0, 0],
        corners: [
            [1.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 1.0, 1.0],
        ],
        shade: 0.91,
    },
    Face {
        normal: [-1, 0, 0],
        corners: [
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 1.0, 0.0],
        ],
        shade: 0.77,
    },
    Face {
        normal: [0, 1, 0],
        corners: [
            [0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
        shade: 1.0,
    },
    Face {
        normal: [0, -1, 0],
        corners: [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
        ],
        shade: 0.54,
    },
    Face {
        normal: [0, 0, 1],
        corners: [
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ],
        shade: 0.87,
    },
    Face {
        normal: [0, 0, -1],
        corners: [
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ],
        shade: 0.71,
    },
];

const AO_BRIGHTNESS: [f32; 4] = [0.52, 0.7, 0.86, 1.0];
const WHITE_QUAD: [[f32; 2]; 4] = [[0.5, 0.5], [0.5, 0.5], [0.5, 0.5], [0.5, 0.5]];

struct Sampler<'a> {
    sources: &'a [Option<&'a dyn VoxelSource>; 9],
    min_y: i32,
    max_y_exclusive: i32,
    limit_y: Option<i32>,
}

impl<'a> Sampler<'a> {
    fn source_local(&self, x: i32, z: i32) -> Option<(&'a dyn VoxelSource, i32, i32)> {
        let (dx, lx) = if (0..16).contains(&x) {
            (0, x)
        } else {
            (x.div_euclid(16), x.rem_euclid(16))
        };
        let (dz, lz) = if (0..16).contains(&z) {
            (0, z)
        } else {
            (z.div_euclid(16), z.rem_euclid(16))
        };
        if !(-1..=1).contains(&dx) || !(-1..=1).contains(&dz) {
            return None;
        }
        let source = self.sources[((dz + 1) * 3 + (dx + 1)) as usize]?;
        Some((source, lx, lz))
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<VoxelBlock> {
        if y < self.min_y || y >= self.max_y_exclusive {
            return None;
        }
        if let Some(limit) = self.limit_y
            && y > limit
        {
            return None;
        }
        let (source, lx, lz) = self.source_local(x, z)?;
        source.voxel(lx, y, lz)
    }

    fn biome_tint(&self, x: i32, y: i32, z: i32, kind: u8) -> Option<[u8; 3]> {
        if y < self.min_y || y >= self.max_y_exclusive {
            return None;
        }
        let (source, lx, lz) = self.source_local(x, z)?;
        source.biome_tint(lx, y, lz, kind)
    }

    fn blended_biome_tint(&self, x: i32, y: i32, z: i32, kind: u8) -> Option<[u8; 3]> {
        let mut sum = [0u32; 3];
        let mut total = 0u32;
        for dz in -2..=2i32 {
            for dx in -2..=2i32 {
                if let Some(color) = self.biome_tint(x + dx, y, z + dz, kind) {
                    sum[0] += color[0] as u32;
                    sum[1] += color[1] as u32;
                    sum[2] += color[2] as u32;
                    total += 1;
                }
            }
        }
        (total > 0).then(|| {
            [
                (sum[0] / total) as u8,
                (sum[1] / total) as u8,
                (sum[2] / total) as u8,
            ]
        })
    }

    fn occludes(&self, x: i32, y: i32, z: i32) -> bool {
        self.block(x, y, z)
            .map(|block| block.opaque)
            .unwrap_or(false)
    }

    fn blocks_fluid(&self, x: i32, y: i32, z: i32, fluid: VoxelFluid) -> bool {
        self.block(x, y, z)
            .map(|block| {
                if block.air {
                    return false;
                }
                if fluid == VoxelFluid::Water {
                    return true;
                }
                block.opaque || block.fluid == fluid
            })
            .unwrap_or(false)
    }
}

fn shade_channel(value: u8, factor: f32) -> u8 {
    (value as f32 * factor).round().clamp(0.0, 255.0) as u8
}

fn shaded(color: [u8; 3], factor: f32, alpha: u8) -> [u8; 4] {
    [
        shade_channel(color[0], factor),
        shade_channel(color[1], factor),
        shade_channel(color[2], factor),
        alpha,
    ]
}

#[allow(clippy::too_many_arguments)]
fn push_quad_lit(
    mesh: &mut GpuMesh,
    corners: [[f32; 3]; 4],
    colors: [[u8; 4]; 4],
    uvs: [[f32; 2]; 4],
    flip: bool,
    anim: f32,
    lights: [f32; 4],
    glows: [f32; 4],
) {
    let base = mesh.vertices.len() as u32;
    for index in 0..4 {
        mesh.vertices.push(Vertex {
            position: corners[index],
            color: colors[index],
            uv: uvs[index],
            anim,
            light: lights[index],
            glow: glows[index],
            anim_pivot: [0.0; 3],
            anim_parent: [0.0; 3],

            anim_entity: [0.0; 4],

            anim_params: [0.0; 4],
        });
    }
    if flip {
        mesh.indices
            .extend_from_slice(&[base + 1, base + 2, base + 3, base + 1, base + 3, base]);
    } else {
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_quad(
    mesh: &mut GpuMesh,
    corners: [[f32; 3]; 4],
    colors: [[u8; 4]; 4],
    uvs: [[f32; 2]; 4],
    flip: bool,
    anim: f32,
    light: f32,
    glow: f32,
) {
    push_quad_lit(
        mesh, corners, colors, uvs, flip, anim, [light; 4], [glow; 4],
    );
}

fn water_depth_at(sampler: &Sampler<'_>, x: i32, y: i32, z: i32) -> f32 {
    let mut depth = 0.0f32;
    for step in 0..16 {
        let Some(block) = sampler.block(x, y - step, z) else {
            break;
        };
        if block.fluid == VoxelFluid::Water || block.waterlogged {
            depth += 1.0;
        } else {
            break;
        }
    }
    depth.max(0.35)
}

fn water_shore_at(sampler: &Sampler<'_>, x: i32, y: i32, z: i32) -> f32 {
    let mut nearest = 4.0f32;
    for dz in -3..=3i32 {
        for dx in -3..=3i32 {
            if dx == 0 && dz == 0 {
                continue;
            }
            let dist = ((dx * dx + dz * dz) as f32).sqrt();
            if dist >= nearest {
                continue;
            }
            let Some(block) = sampler.block(x + dx, y, z + dz) else {
                continue;
            };
            if block.opaque || (block.fluid == VoxelFluid::None && !block.air && !block.waterlogged)
            {
                nearest = dist;
            }
        }
    }
    (1.0 - (nearest - 1.0) / 3.0).clamp(0.0, 1.0)
}

#[allow(clippy::too_many_arguments)]
fn push_water_grid(
    mesh: &mut GpuChunkMesh,
    corners: [[f32; 3]; 4],
    color: [u8; 4],
    uvs: [[f32; 2]; 4],
    light: f32,
    glow: f32,
    depth: f32,
    shore: f32,
    n: usize,
) {
    let base = mesh.translucent.vertices.len() as u32;
    for iz in 0..=n {
        let v = iz as f32 / n as f32;
        for ix in 0..=n {
            let u = ix as f32 / n as f32;
            let top_a = [
                corners[0][0] + (corners[1][0] - corners[0][0]) * u,
                corners[0][1] + (corners[1][1] - corners[0][1]) * u,
                corners[0][2] + (corners[1][2] - corners[0][2]) * u,
            ];
            let top_b = [
                corners[3][0] + (corners[2][0] - corners[3][0]) * u,
                corners[3][1] + (corners[2][1] - corners[3][1]) * u,
                corners[3][2] + (corners[2][2] - corners[3][2]) * u,
            ];
            let position = [
                top_a[0] + (top_b[0] - top_a[0]) * v,
                top_a[1] + (top_b[1] - top_a[1]) * v,
                top_a[2] + (top_b[2] - top_a[2]) * v,
            ];
            let uv_a = [
                uvs[0][0] + (uvs[1][0] - uvs[0][0]) * u,
                uvs[0][1] + (uvs[1][1] - uvs[0][1]) * u,
            ];
            let uv_b = [
                uvs[3][0] + (uvs[2][0] - uvs[3][0]) * u,
                uvs[3][1] + (uvs[2][1] - uvs[3][1]) * u,
            ];
            let uv = [
                uv_a[0] + (uv_b[0] - uv_a[0]) * v,
                uv_a[1] + (uv_b[1] - uv_a[1]) * v,
            ];
            mesh.bounds_min[1] = mesh.bounds_min[1].min(position[1] - 0.42);
            mesh.bounds_max[1] = mesh.bounds_max[1].max(position[1] + 0.42);
            mesh.translucent.vertices.push(Vertex {
                position,
                color,
                uv,
                anim: 2.0,
                light,
                glow,
                anim_pivot: [depth, shore, 1.0],
                anim_parent: [1.0, 0.0, 0.0],
                anim_entity: [0.0; 4],
                anim_params: [0.0; 4],
            });
        }
    }
    let stride = (n + 1) as u32;
    for iz in 0..n {
        for ix in 0..n {
            let a = base + iz as u32 * stride + ix as u32;
            let b = a + 1;
            let d = a + stride;
            let c = d + 1;
            mesh.translucent
                .indices
                .extend_from_slice(&[a, b, c, a, c, d]);
        }
    }
}

struct EntityPart {
    min: [f32; 3],
    max: [f32; 3],
    color: [u8; 3],
}

fn rotate_part_point(point: [f32; 3], pivot: [f32; 3], rot: [f32; 3]) -> [f32; 3] {
    let mut p = [
        point[0] - pivot[0],
        point[1] - pivot[1],
        point[2] - pivot[2],
    ];
    let x = rot[0];
    if x != 0.0 {
        let (s, c) = x.sin_cos();
        let y = p[1] * c - p[2] * s;
        let z = p[1] * s + p[2] * c;
        p[1] = y;
        p[2] = z;
    }
    let y = rot[1];
    if y != 0.0 {
        let (s, c) = y.sin_cos();
        let x = p[0] * c + p[2] * s;
        let z = -p[0] * s + p[2] * c;
        p[0] = x;
        p[2] = z;
    }
    let z = rot[2];
    if z != 0.0 {
        let (s, c) = z.sin_cos();
        let x = p[0] * c - p[1] * s;
        let y = p[0] * s + p[1] * c;
        p[0] = x;
        p[1] = y;
    }
    [p[0] + pivot[0], p[1] + pivot[1], p[2] + pivot[2]]
}

fn entity_part(min: [f32; 3], max: [f32; 3], color: [u8; 3]) -> EntityPart {
    EntityPart { min, max, color }
}

fn entity_parts(kind: &str) -> Vec<EntityPart> {
    let humanoid = |body: [u8; 3], skin: [u8; 3]| {
        vec![
            entity_part([-0.22, 0.0, -0.15], [-0.03, 0.7, 0.15], [60, 70, 95]),
            entity_part([0.03, 0.0, -0.15], [0.22, 0.7, 0.15], [60, 70, 95]),
            entity_part([-0.25, 0.7, -0.16], [0.25, 1.35, 0.16], body),
            entity_part([-0.22, 1.35, -0.22], [0.22, 1.8, 0.22], skin),
        ]
    };
    let quadruped = |body: [u8; 3], head: [u8; 3]| {
        vec![
            entity_part([-0.32, 0.55, -0.55], [0.32, 1.15, 0.55], body),
            entity_part([-0.22, 0.8, -0.88], [0.22, 1.28, -0.48], head),
            entity_part([-0.3, 0.0, -0.5], [-0.16, 0.55, -0.34], head),
            entity_part([0.16, 0.0, -0.5], [0.3, 0.55, -0.34], head),
            entity_part([-0.3, 0.0, 0.34], [-0.16, 0.55, 0.5], head),
            entity_part([0.16, 0.0, 0.34], [0.3, 0.55, 0.5], head),
        ]
    };
    match kind {
        "villager" | "wandering_trader" => {
            let robe = if kind == "wandering_trader" {
                [48, 86, 156]
            } else {
                [110, 72, 48]
            };
            let trim = if kind == "wandering_trader" {
                [218, 178, 72]
            } else {
                [88, 120, 72]
            };
            let darker = [robe[0] / 2 + 18, robe[1] / 2 + 18, robe[2] / 2 + 18];
            vec![
                entity_part([-0.26, 0.0, -0.2], [-0.04, 0.34, 0.16], darker),
                entity_part([0.04, 0.0, -0.2], [0.26, 0.34, 0.16], darker),
                entity_part([-0.3, 0.34, -0.24], [0.3, 0.9, 0.24], robe),
                entity_part([-0.28, 0.9, -0.22], [0.28, 1.42, 0.22], robe),
                entity_part([-0.31, 0.86, -0.25], [0.31, 1.0, 0.25], trim),
                entity_part([-0.44, 0.96, -0.24], [-0.29, 1.36, -0.02], darker),
                entity_part([0.29, 0.96, -0.24], [0.44, 1.36, -0.02], darker),
                entity_part([-0.3, 1.02, -0.38], [0.3, 1.17, -0.22], darker),
                entity_part([-0.25, 1.42, -0.25], [0.25, 1.86, 0.25], [188, 150, 120]),
                entity_part([-0.07, 1.5, -0.4], [0.07, 1.7, -0.25], [166, 128, 102]),
                entity_part([-0.19, 1.64, -0.27], [-0.1, 1.74, -0.25], [60, 48, 42]),
                entity_part([0.1, 1.64, -0.27], [0.19, 1.74, -0.25], [60, 48, 42]),
            ]
        }
        "zombie_villager" => vec![
            entity_part([-0.3, 0.0, -0.24], [0.3, 1.3, 0.24], [110, 72, 48]),
            entity_part([-0.25, 1.3, -0.25], [0.25, 1.8, 0.25], [92, 140, 82]),
        ],
        "iron_golem" => vec![
            entity_part([-0.36, 0.15, -0.3], [0.36, 1.55, 0.3], [214, 214, 208]),
            entity_part([-0.26, 1.55, -0.26], [0.26, 2.12, 0.26], [198, 198, 192]),
            entity_part([-0.72, 0.8, -0.16], [-0.36, 1.5, 0.16], [204, 204, 198]),
            entity_part([0.36, 0.8, -0.16], [0.72, 1.5, 0.16], [204, 204, 198]),
        ],
        "cow" => {
            let brown = [110, 78, 52];
            let dark = [40, 36, 34];
            let patch = [224, 220, 210];
            vec![
                entity_part([-0.34, 0.55, -0.55], [0.34, 1.12, 0.55], brown),
                entity_part([-0.35, 0.68, -0.32], [-0.335, 1.0, 0.04], patch),
                entity_part([0.335, 0.75, -0.1], [0.35, 1.08, 0.3], patch),
                entity_part([-0.25, 0.78, -0.92], [0.25, 1.24, -0.5], dark),
                entity_part([-0.09, 1.02, -0.94], [0.09, 1.23, -0.91], patch),
                entity_part([-0.17, 0.78, -1.04], [0.17, 0.98, -0.91], [190, 150, 138]),
                entity_part([-0.3, 1.18, -0.78], [-0.2, 1.36, -0.68], [214, 204, 184]),
                entity_part([0.2, 1.18, -0.78], [0.3, 1.36, -0.68], [214, 204, 184]),
                entity_part([-0.36, 1.02, -0.78], [-0.25, 1.16, -0.64], [88, 64, 46]),
                entity_part([0.25, 1.02, -0.78], [0.36, 1.16, -0.64], [88, 64, 46]),
                entity_part([-0.3, 0.16, -0.5], [-0.16, 0.58, -0.34], brown),
                entity_part([-0.3, 0.0, -0.5], [-0.16, 0.16, -0.34], dark),
                entity_part([0.16, 0.16, -0.5], [0.3, 0.58, -0.34], brown),
                entity_part([0.16, 0.0, -0.5], [0.3, 0.16, -0.34], dark),
                entity_part([-0.3, 0.16, 0.34], [-0.16, 0.58, 0.5], brown),
                entity_part([-0.3, 0.0, 0.34], [-0.16, 0.16, 0.5], dark),
                entity_part([0.16, 0.16, 0.34], [0.3, 0.58, 0.5], brown),
                entity_part([0.16, 0.0, 0.34], [0.3, 0.16, 0.5], dark),
            ]
        }
        "sheep" => vec![
            entity_part([-0.36, 0.48, -0.58], [0.36, 1.15, 0.58], [232, 228, 216]),
            entity_part([-0.24, 0.55, -0.66], [0.24, 0.98, -0.56], [240, 236, 224]),
            entity_part([-0.21, 0.7, -0.88], [0.21, 1.08, -0.52], [204, 188, 172]),
            entity_part([-0.23, 1.04, -0.84], [0.23, 1.22, -0.54], [236, 232, 220]),
            entity_part([-0.32, 0.88, -0.78], [-0.21, 1.02, -0.64], [188, 164, 150]),
            entity_part([0.21, 0.88, -0.78], [0.32, 1.02, -0.64], [188, 164, 150]),
            entity_part([-0.19, 0.87, -0.89], [-0.13, 0.93, -0.88], [62, 50, 44]),
            entity_part([0.13, 0.87, -0.89], [0.19, 0.93, -0.88], [62, 50, 44]),
            entity_part([-0.12, 0.72, 0.56], [0.12, 1.0, 0.68], [236, 232, 220]),
            entity_part([-0.3, 0.0, -0.5], [-0.17, 0.5, -0.37], [204, 188, 172]),
            entity_part([0.17, 0.0, -0.5], [0.3, 0.5, -0.37], [204, 188, 172]),
            entity_part([-0.3, 0.0, 0.37], [-0.17, 0.5, 0.5], [204, 188, 172]),
            entity_part([0.17, 0.0, 0.37], [0.3, 0.5, 0.5], [204, 188, 172]),
        ],
        "pig" => vec![
            entity_part([-0.3, 0.42, -0.5], [0.3, 0.95, 0.5], [232, 158, 164]),
            entity_part([-0.23, 0.58, -0.86], [0.23, 1.02, -0.46], [238, 170, 176]),
            entity_part([-0.11, 0.64, -0.98], [0.11, 0.82, -0.85], [222, 138, 146]),
            entity_part([-0.07, 0.7, -0.985], [-0.03, 0.76, -0.975], [150, 86, 96]),
            entity_part([0.03, 0.7, -0.985], [0.07, 0.76, -0.975], [150, 86, 96]),
            entity_part([-0.27, 0.98, -0.72], [-0.18, 1.16, -0.56], [216, 140, 148]),
            entity_part([0.18, 0.98, -0.72], [0.27, 1.16, -0.56], [216, 140, 148]),
            entity_part([-0.19, 0.84, -0.875], [-0.14, 0.9, -0.86], [74, 58, 60]),
            entity_part([0.14, 0.84, -0.875], [0.19, 0.9, -0.86], [74, 58, 60]),
            entity_part([-0.27, 0.0, -0.43], [-0.15, 0.46, -0.31], [222, 142, 150]),
            entity_part([0.15, 0.0, -0.43], [0.27, 0.46, -0.31], [222, 142, 150]),
            entity_part([-0.27, 0.0, 0.31], [-0.15, 0.46, 0.43], [222, 142, 150]),
            entity_part([0.15, 0.0, 0.31], [0.27, 0.46, 0.43], [222, 142, 150]),
            entity_part([-0.05, 0.72, 0.5], [0.05, 0.86, 0.62], [232, 158, 164]),
        ],
        "horse" => {
            let coat = [138, 96, 58];
            let dark = [54, 40, 32];
            vec![
                entity_part([-0.32, 0.75, -0.62], [0.32, 1.35, 0.62], coat),
                entity_part([-0.23, 1.1, -0.82], [0.23, 1.55, -0.42], coat),
                entity_part([-0.19, 1.45, -0.98], [0.19, 1.82, -0.58], coat),
                entity_part([-0.18, 1.5, -1.2], [0.18, 1.9, -0.86], coat),
                entity_part([-0.14, 1.48, -1.34], [0.14, 1.68, -1.18], [122, 84, 52]),
                entity_part([-0.05, 1.66, -1.345], [0.05, 1.88, -1.33], [224, 214, 198]),
                entity_part([-0.17, 1.9, -1.02], [-0.09, 2.06, -0.92], coat),
                entity_part([0.09, 1.9, -1.02], [0.17, 2.06, -0.92], coat),
                entity_part([-0.07, 1.82, -0.98], [0.07, 2.0, -0.5], dark),
                entity_part([-0.07, 0.95, 0.6], [0.07, 1.45, 0.92], dark),
                entity_part([-0.28, 0.4, -0.55], [-0.16, 0.82, -0.43], coat),
                entity_part([-0.27, 0.14, -0.54], [-0.17, 0.4, -0.44], [108, 74, 46]),
                entity_part([-0.27, 0.0, -0.54], [-0.17, 0.14, -0.44], dark),
                entity_part([0.16, 0.4, -0.55], [0.28, 0.82, -0.43], coat),
                entity_part([0.17, 0.14, -0.54], [0.27, 0.4, -0.44], [108, 74, 46]),
                entity_part([0.17, 0.0, -0.54], [0.27, 0.14, -0.44], dark),
                entity_part([-0.28, 0.4, 0.43], [-0.16, 0.82, 0.55], coat),
                entity_part([-0.27, 0.14, 0.44], [-0.17, 0.4, 0.54], [108, 74, 46]),
                entity_part([-0.27, 0.0, 0.44], [-0.17, 0.14, 0.54], dark),
                entity_part([0.16, 0.4, 0.43], [0.28, 0.82, 0.55], coat),
                entity_part([0.17, 0.14, 0.44], [0.27, 0.4, 0.54], [108, 74, 46]),
                entity_part([0.17, 0.0, 0.44], [0.27, 0.14, 0.54], dark),
            ]
        }
        "donkey" | "mule" => quadruped([138, 96, 58], [120, 82, 50]),
        "llama" => quadruped([214, 194, 156], [226, 210, 178]),
        "goat" => quadruped([204, 196, 178], [182, 172, 154]),
        "cat" | "ocelot" => vec![
            entity_part([-0.22, 0.27, -0.35], [0.22, 0.58, 0.35], [214, 142, 70]),
            entity_part([-0.2, 0.54, -0.5], [0.2, 0.96, -0.12], [224, 156, 82]),
            entity_part([-0.21, 0.0, -0.31], [-0.09, 0.3, -0.19], [196, 126, 60]),
            entity_part([0.09, 0.0, -0.31], [0.21, 0.3, -0.19], [196, 126, 60]),
            entity_part([-0.21, 0.0, 0.16], [-0.09, 0.3, 0.28], [196, 126, 60]),
            entity_part([0.09, 0.0, 0.16], [0.21, 0.3, 0.28], [196, 126, 60]),
            entity_part([-0.05, 0.42, 0.33], [0.05, 0.78, 0.43], [214, 142, 70]),
        ],
        "wolf" => vec![
            entity_part([-0.25, 0.34, -0.42], [0.25, 0.78, 0.42], [190, 188, 180]),
            entity_part([-0.22, 0.68, -0.6], [0.22, 1.14, -0.18], [202, 200, 192]),
            entity_part([-0.24, 0.0, -0.38], [-0.1, 0.37, -0.24], [170, 168, 160]),
            entity_part([0.1, 0.0, -0.38], [0.24, 0.37, -0.24], [170, 168, 160]),
            entity_part([-0.24, 0.0, 0.22], [-0.1, 0.37, 0.36], [170, 168, 160]),
            entity_part([0.1, 0.0, 0.22], [0.24, 0.37, 0.36], [170, 168, 160]),
            entity_part([-0.06, 0.5, 0.4], [0.06, 0.82, 0.55], [178, 176, 168]),
        ],
        "creeper" => vec![
            entity_part([-0.25, 0.34, -0.25], [0.25, 1.24, 0.25], [92, 164, 86]),
            entity_part([-0.27, 1.2, -0.27], [0.27, 1.78, 0.27], [100, 176, 94]),
            entity_part([-0.17, 1.42, -0.29], [-0.06, 1.56, -0.27], [28, 48, 30]),
            entity_part([0.06, 1.42, -0.29], [0.17, 1.56, -0.27], [28, 48, 30]),
            entity_part([-0.12, 1.25, -0.29], [0.12, 1.39, -0.27], [40, 66, 42]),
            entity_part([-0.25, 0.0, -0.24], [-0.09, 0.38, -0.08], [72, 140, 68]),
            entity_part([0.09, 0.0, -0.24], [0.25, 0.38, -0.08], [72, 140, 68]),
            entity_part([-0.25, 0.0, 0.08], [-0.09, 0.38, 0.24], [72, 140, 68]),
            entity_part([0.09, 0.0, 0.08], [0.25, 0.38, 0.24], [72, 140, 68]),
        ],
        "fox" => vec![
            entity_part([-0.22, 0.18, -0.36], [0.22, 0.55, 0.36], [206, 112, 46]),
            entity_part([-0.19, 0.5, -0.52], [0.19, 0.9, -0.14], [218, 126, 54]),
        ],
        "rabbit" => vec![
            entity_part([-0.18, 0.08, -0.26], [0.18, 0.44, 0.26], [176, 142, 104]),
            entity_part([-0.15, 0.4, -0.24], [0.15, 0.72, 0.12], [188, 154, 116]),
        ],
        "chicken" => vec![
            entity_part([-0.2, 0.3, -0.28], [0.2, 0.64, 0.3], [240, 238, 228]),
            entity_part([-0.27, 0.38, -0.18], [-0.19, 0.58, 0.18], [224, 220, 210]),
            entity_part([0.19, 0.38, -0.18], [0.27, 0.58, 0.18], [224, 220, 210]),
            entity_part([-0.15, 0.54, 0.26], [0.15, 0.78, 0.42], [230, 226, 214]),
            entity_part([-0.13, 0.62, -0.4], [0.13, 0.9, -0.12], [246, 244, 234]),
            entity_part([-0.05, 0.88, -0.32], [0.05, 1.0, -0.18], [204, 52, 48]),
            entity_part([-0.06, 0.68, -0.52], [0.06, 0.78, -0.39], [224, 168, 58]),
            entity_part([-0.04, 0.58, -0.46], [0.04, 0.69, -0.39], [204, 52, 48]),
            entity_part([-0.12, 0.0, -0.12], [-0.05, 0.32, -0.05], [224, 178, 64]),
            entity_part([0.05, 0.0, -0.12], [0.12, 0.32, -0.05], [224, 178, 64]),
            entity_part([-0.12, 0.0, -0.2], [-0.05, 0.05, -0.05], [224, 178, 64]),
            entity_part([0.05, 0.0, -0.2], [0.12, 0.05, -0.05], [224, 178, 64]),
        ],
        "skeleton" | "stray" | "wither_skeleton" => humanoid([188, 186, 176], [202, 200, 190]),
        "zombie" | "husk" => humanoid([54, 92, 76], [92, 140, 104]),
        "drowned" => humanoid([44, 114, 126], [78, 140, 142]),
        "painting" => vec![
            entity_part([-0.5, 0.1, -0.07], [-0.43, 0.78, 0.07], [104, 70, 42]),
            entity_part([0.43, 0.1, -0.07], [0.5, 0.78, 0.07], [104, 70, 42]),
            entity_part([-0.5, 0.71, -0.07], [0.5, 0.78, 0.07], [104, 70, 42]),
            entity_part([-0.5, 0.1, -0.07], [0.5, 0.17, 0.07], [104, 70, 42]),
            entity_part([-0.43, 0.17, -0.04], [0.43, 0.71, 0.04], [220, 204, 160]),
            entity_part([-0.36, 0.42, -0.045], [0.36, 0.65, 0.045], [150, 186, 214]),
            entity_part([-0.36, 0.21, -0.05], [0.36, 0.44, 0.05], [116, 148, 86]),
            entity_part([-0.24, 0.52, -0.055], [-0.12, 0.64, 0.055], [232, 200, 108]),
        ],
        "item_frame" | "glow_item_frame" => vec![entity_part(
            [-0.32, 0.2, -0.05],
            [0.32, 0.8, 0.05],
            [134, 96, 56],
        )],
        "armor_stand" => vec![
            entity_part([-0.12, 0.0, -0.12], [0.12, 1.05, 0.12], [178, 142, 96]),
            entity_part([-0.42, 1.0, -0.08], [0.42, 1.1, 0.08], [188, 152, 106]),
            entity_part([-0.16, 1.35, -0.14], [0.16, 1.72, 0.14], [196, 162, 116]),
        ],
        "item" => vec![entity_part(
            [-0.16, 0.08, -0.16],
            [0.16, 0.38, 0.16],
            [204, 178, 88],
        )],
        _ => {
            let hash = kind.bytes().fold(37u32, |acc, value| {
                acc.wrapping_mul(31).wrapping_add(value as u32)
            });
            let color = [
                140 + (hash % 80) as u8,
                130 + ((hash >> 8) % 80) as u8,
                120 + ((hash >> 16) % 80) as u8,
            ];
            vec![entity_part([-0.26, 0.0, -0.26], [0.26, 0.95, 0.26], color)]
        }
    }
}

fn entity_part_anim(part: &EntityPart) -> f32 {
    entity_part_anim_box(part.min, part.max)
}

#[allow(clippy::too_many_arguments)]
fn push_entity_parts(
    mesh: &mut GpuChunkMesh,
    entity: &mcseedr_core::SimpleEntity,
    kind: &str,
    slot: u32,
    equipment: bool,
    map: &AtlasMapping,
    parts: &[entity_model::TexturedPart],
    tint: [u8; 3],
    cos: f32,
    sin: f32,
    light: [f32; 4],
    glow: [f32; 4],
    anim_time: Option<f32>,
) {
    let frames = anim_time.and_then(|time| {
        if kind == "ender_dragon" {
            Some(crate::entity_animation::dragon_frames(time))
        } else {
            crate::entity_animation::keyframe_frames(kind, entity, time)
        }
    });
    for part in parts {
        let animation = if frames.is_some() {
            crate::entity_animation::PartAnimation::default()
        } else {
            crate::entity_animation::part_animation(kind, entity, parts, part)
        };
        let steps = frames
            .as_ref()
            .map(|frames| crate::entity_animation::keyframe_steps(part, parts, frames))
            .unwrap_or_default();
        let animated = animation.role > 0.5;
        let part_anim = if part.anim > 24.5 {
            part.anim
        } else {
            entity_part_anim_for(kind, part)
        };
        let pivot = if animated {
            animation.pivot
        } else {
            part.pivot
        };
        let parent_pivot = if part.parent.is_empty() {
            pivot
        } else {
            parts
                .iter()
                .find(|candidate| candidate.name == part.parent)
                .map_or(pivot, |candidate| candidate.pivot)
        };
        let pivot_world = [
            entity.x + pivot[0] * cos - pivot[2] * sin,
            entity.y + pivot[1],
            entity.z + pivot[0] * sin + pivot[2] * cos,
        ];
        let parent_world = [
            entity.x + parent_pivot[0] * cos - parent_pivot[2] * sin,
            entity.y + parent_pivot[1],
            entity.z + parent_pivot[0] * sin + parent_pivot[2] * cos,
        ];
        let part_rot = if part.anim > 24.5 && !animated {
            [0.0; 3]
        } else {
            part.rot
        };
        let ancestors: Vec<&entity_model::TexturedPart> = {
            let mut chain = Vec::new();
            let mut parent = part.parent;
            while !parent.is_empty() {
                match parts.iter().find(|candidate| candidate.name == parent) {
                    Some(candidate) => {
                        chain.push(candidate);
                        parent = candidate.parent;
                    }
                    None => break,
                }
            }
            chain
        };
        for (face_index, face) in FACES.iter().enumerate() {
            let mut corners = [[0.0f32; 3]; 4];
            for index in 0..4 {
                let corner = face.corners[index];
                let lx = if corner[0] > 0.5 {
                    part.max[0]
                } else {
                    part.min[0]
                };
                let ly = if corner[1] > 0.5 {
                    part.max[1]
                } else {
                    part.min[1]
                };
                let lz = if corner[2] > 0.5 {
                    part.max[2]
                } else {
                    part.min[2]
                };
                let mut local = [lx, ly, lz];
                for ancestor in ancestors.iter().rev() {
                    if ancestor.rot != [0.0; 3] {
                        local = rotate_part_point(local, ancestor.pivot, ancestor.rot);
                    }
                }
                if part_rot != [0.0; 3] {
                    let mut pivot = part.pivot;
                    for ancestor in ancestors.iter().rev() {
                        if ancestor.rot != [0.0; 3] {
                            pivot = rotate_part_point(pivot, ancestor.pivot, ancestor.rot);
                        }
                    }
                    local = rotate_part_point(local, pivot, part_rot);
                }
                for step in &steps {
                    local = crate::entity_animation::apply_keyframe_step(local, step);
                }
                corners[index] = [
                    entity.x + local[0] * cos - local[2] * sin,
                    entity.y + local[1],
                    entity.z + local[0] * sin + local[2] * cos,
                ];
                let y = corners[index][1];
                if y < mesh.bounds_min[1] {
                    mesh.bounds_min[1] = y;
                }
                if y > mesh.bounds_max[1] {
                    mesh.bounds_max[1] = y;
                }
            }
            let color = shaded(tint, face.shade, 255);
            let uvs = entity_model::face_uvs(
                map,
                slot,
                part.uv[face_index],
                face_index,
                part.mirror,
                equipment,
            );
            let target = if part.translucent {
                &mut mesh.translucent
            } else {
                &mut mesh.opaque
            };
            let start = target.vertices.len();
            push_quad_lit(
                target, corners, [color; 4], uvs, false, part_anim, light, glow,
            );
            for vertex in &mut target.vertices[start..] {
                vertex.anim = part_anim;
                vertex.anim_pivot = pivot_world;
                vertex.anim_parent = parent_world;
                vertex.anim_entity = animation.entity_data();
                vertex.anim_params = animation.params();
            }
        }
    }
}

fn equipment_layer(
    parts: &[entity_model::TexturedPart],
    upper: Option<bool>,
    inflate: f32,
) -> Vec<entity_model::TexturedPart> {
    parts
        .iter()
        .filter(|part| match upper {
            Some(true) => part.min[1] >= 0.65,
            Some(false) => part.max[1] <= 0.8,
            None => true,
        })
        .map(|part| {
            let mut copy = *part;
            for axis in 0..3 {
                copy.min[axis] -= inflate;
                copy.max[axis] += inflate;
            }
            copy
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn push_equipment_layer(
    mesh: &mut GpuChunkMesh,
    entity: &mcseedr_core::SimpleEntity,
    kind: &str,
    slot: u32,
    map: &AtlasMapping,
    parts: &[entity_model::TexturedPart],
    upper: Option<bool>,
    inflate: f32,
    cos: f32,
    sin: f32,
    light: [f32; 4],
    glow: [f32; 4],
) {
    if !map.has_equipment(slot) {
        return;
    }
    let layer = equipment_layer(parts, upper, inflate);
    push_entity_parts(
        mesh,
        entity,
        kind,
        slot,
        true,
        map,
        &layer,
        [255, 255, 255],
        cos,
        sin,
        light,
        glow,
        None,
    );
}

fn rotate_xyz(point: [f32; 3], rotation: [f32; 3]) -> [f32; 3] {
    let mut p = point;
    let (sx, cx) = rotation[0].to_radians().sin_cos();
    p = [p[0], p[1] * cx - p[2] * sx, p[1] * sx + p[2] * cx];
    let (sy, cy) = rotation[1].to_radians().sin_cos();
    p = [p[0] * cy + p[2] * sy, p[1], -p[0] * sy + p[2] * cy];
    let (sz, cz) = rotation[2].to_radians().sin_cos();
    [p[0] * cz - p[1] * sz, p[0] * sz + p[1] * cz, p[2]]
}

fn held_sprite_part(side: f32) -> entity_model::TexturedPart {
    entity_model::TexturedPart {
        name: "held_item",
        parent: "",
        min: [side * 0.36, 0.58, -0.46],
        max: [side * 0.36 + 0.68, 1.26, -0.44],
        uv: [[0.0, 0.0, 1.0, 1.0]; 6],
        translucent: false,
        rot: [0.0, 0.0, side * 0.45],
        pivot: [side * 0.40, 0.82, -0.45],
        anim: 21.0,
        mirror: side < 0.0,
    }
}

#[allow(clippy::too_many_arguments)]
fn push_item_model_quads(
    mesh: &mut GpuChunkMesh,
    entity: &mcseedr_core::SimpleEntity,
    model: &mcseedr_core::ItemModel,
    transform: mcseedr_core::ItemTransform,
    side: f32,
    cos: f32,
    sin: f32,
    map: &mcseedr_core::AtlasMapping,
    light: [f32; 4],
    glow: [f32; 4],
) {
    let anchor = [side * 0.46, 0.94, -0.50];
    let size = [
        model.bounds_max[0] - model.bounds_min[0],
        model.bounds_max[1] - model.bounds_min[1],
        model.bounds_max[2] - model.bounds_min[2],
    ];
    let center = [
        (model.bounds_min[0] + model.bounds_max[0]) * 0.5,
        (model.bounds_min[1] + model.bounds_max[1]) * 0.5,
        (model.bounds_min[2] + model.bounds_max[2]) * 0.5,
    ];
    let tall = size[1] > size[0].max(size[2]) * 1.5;
    let grip = [
        center[0],
        if tall {
            model.bounds_min[1] + size[1] * 0.12
        } else {
            center[1]
        },
        center[2],
    ];
    for quad in &model.quads {
        let mut corners = [[0.0f32; 3]; 4];
        let mut uvs = [[0.0f32; 2]; 4];
        for index in 0..4 {
            let corner = quad.corners[index];
            let mut p = [
                (corner[0] - grip[0]) * 16.0 * transform.scale[0],
                (corner[1] - grip[1]) * 16.0 * transform.scale[1],
                (corner[2] - grip[2]) * 16.0 * transform.scale[2],
            ];
            p = rotate_xyz(p, transform.rotation);
            p = [
                anchor[0] + (p[0] + transform.translation[0]) * 0.032,
                anchor[1] + (p[1] + transform.translation[1]) * 0.032,
                anchor[2] + (p[2] + transform.translation[2]) * 0.032,
            ];
            corners[index] = [
                entity.x + p[0] * cos - p[2] * sin,
                entity.y + p[1],
                entity.z + p[0] * sin + p[2] * cos,
            ];
            uvs[index] = map.tile_uv_at(quad.tile, quad.uv[index][0], quad.uv[index][1]);
        }
        let shade = (255.0 * quad.shade).round().clamp(1.0, 255.0) as u8;
        let color = [shade, shade, shade, 255];
        let target = if quad.translucent {
            &mut mesh.translucent
        } else {
            &mut mesh.opaque
        };
        push_quad_lit(target, corners, [color; 4], uvs, false, 21.0, light, glow);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_shield(
    mesh: &mut GpuChunkMesh,
    entity: &mcseedr_core::SimpleEntity,
    transform: mcseedr_core::ItemTransform,
    side: f32,
    cos: f32,
    sin: f32,
    map: &mcseedr_core::AtlasMapping,
    light: [f32; 4],
    glow: [f32; 4],
) {
    let slot = entity_model::SHIELD_BASE;
    if !map.has_entity(slot) {
        return;
    }
    let anchor = [side * 0.55, 0.95, 0.0];
    let translation = [0.0; 3];
    let parts = entity_model::shield_parts();
    for part in &parts {
        for (face_index, face) in FACES.iter().enumerate() {
            let mut corners = [[0.0f32; 3]; 4];
            for index in 0..4 {
                let corner = face.corners[index];
                let lx = if corner[0] > 0.5 {
                    part.max[0]
                } else {
                    part.min[0]
                };
                let ly = if corner[1] > 0.5 {
                    part.max[1]
                } else {
                    part.min[1]
                };
                let lz = if corner[2] > 0.5 {
                    part.max[2]
                } else {
                    part.min[2]
                };
                let mut p = [
                    lx * 16.0 * transform.scale[0],
                    ly * 16.0 * transform.scale[1],
                    lz * 16.0 * transform.scale[2],
                ];
                p = rotate_xyz(p, transform.rotation);
                let p = [
                    anchor[0] + (p[0] + translation[0]) * 0.0625,
                    anchor[1] + (p[1] + translation[1]) * 0.0625,
                    anchor[2] + (p[2] + translation[2]) * 0.0625,
                ];
                corners[index] = [
                    entity.x + p[0] * cos - p[2] * sin,
                    entity.y + p[1],
                    entity.z + p[0] * sin + p[2] * cos,
                ];
            }
            let uvs =
                entity_model::face_uvs(map, slot, part.uv[face_index], face_index, false, false);
            let shade = (255.0 * face.shade).round().clamp(1.0, 255.0) as u8;
            push_quad_lit(
                &mut mesh.opaque,
                corners,
                [[shade, shade, shade, 255]; 4],
                uvs,
                false,
                21.0,
                light,
                glow,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_item_sprite_tile(
    mesh: &mut GpuChunkMesh,
    entity: &mcseedr_core::SimpleEntity,
    model: &mcseedr_core::ItemModel,
    tile: u16,
    transform: mcseedr_core::ItemTransform,
    side: f32,
    cos: f32,
    sin: f32,
    map: &mcseedr_core::AtlasMapping,
    light: [f32; 4],
    glow: [f32; 4],
) {
    let anchor = [side * 0.34, 0.72, -0.28];
    let center = [
        (model.bounds_min[0] + model.bounds_max[0]) * 0.5,
        (model.bounds_min[1] + model.bounds_max[1]) * 0.5,
        (model.bounds_min[2] + model.bounds_max[2]) * 0.5,
    ];
    let local = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let mut corners = [[0.0f32; 3]; 4];
    let mut uvs = [[0.0f32; 2]; 4];
    for (index, [u, v]) in local.into_iter().enumerate() {
        let mut p = [
            (u - center[0]) * 16.0 * transform.scale[0],
            (v - center[1]) * 16.0 * transform.scale[1],
            -center[2] * 16.0 * transform.scale[2],
        ];
        p = rotate_xyz(p, transform.rotation);
        let p = [
            anchor[0] + (p[0] + transform.translation[0]) * 0.032,
            anchor[1] + (p[1] + transform.translation[1]) * 0.032,
            anchor[2] + (p[2] + transform.translation[2]) * 0.032,
        ];
        corners[index] = [
            entity.x + p[0] * cos - p[2] * sin,
            entity.y + p[1],
            entity.z + p[0] * sin + p[2] * cos,
        ];
        uvs[index] = map.tile_uv_at(tile, u, if index < 2 { 1.0 } else { 0.0 });
    }
    push_quad_lit(
        &mut mesh.opaque,
        corners,
        [[255, 255, 255, 255]; 4],
        uvs,
        false,
        21.0,
        light,
        glow,
    );
    let reversed = [corners[3], corners[2], corners[1], corners[0]];
    let reversed_uvs = [uvs[3], uvs[2], uvs[1], uvs[0]];
    push_quad_lit(
        &mut mesh.opaque,
        reversed,
        [[255, 255, 255, 255]; 4],
        reversed_uvs,
        false,
        21.0,
        light,
        glow,
    );
}

#[allow(clippy::too_many_arguments)]
type ItemEntityQuad = ([[f32; 3]; 4], [[f32; 2]; 4], f32, bool, bool);

fn push_item_entity(
    mesh: &mut GpuChunkMesh,
    entity: &mcseedr_core::SimpleEntity,
    map: &AtlasMapping,
    light: [f32; 4],
    glow: [f32; 4],
) {
    let Some(model) = mcseedr_core::item_model(entity.carried) else {
        return;
    };
    let transform = model.ground;
    let translation = [
        (transform.translation[0] * 0.0625).clamp(-5.0, 5.0),
        (transform.translation[1] * 0.0625).clamp(-5.0, 5.0),
        (transform.translation[2] * 0.0625).clamp(-5.0, 5.0),
    ];
    let place = |corner: [f32; 3]| -> [f32; 3] {
        let scaled = [
            (corner[0] - 0.5) * transform.scale[0],
            (corner[1] - 0.5) * transform.scale[1],
            (corner[2] - 0.5) * transform.scale[2],
        ];
        let rotated = rotate_xyz(scaled, transform.rotation);
        [
            rotated[0] + translation[0],
            rotated[1] + translation[1],
            rotated[2] + translation[2],
        ]
    };
    let mut quads: Vec<ItemEntityQuad> = Vec::new();
    if !model.quads.is_empty() {
        for quad in &model.quads {
            let mut corners = [[0.0f32; 3]; 4];
            let mut uvs = [[0.0f32; 2]; 4];
            for index in 0..4 {
                corners[index] = place(quad.corners[index]);
                uvs[index] = map.tile_uv_at(quad.tile, quad.uv[index][0], quad.uv[index][1]);
            }
            quads.push((corners, uvs, quad.shade, quad.translucent, false));
        }
    } else if let Some(tile) = model.fallback_tile {
        let local = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let mut corners = [[0.0f32; 3]; 4];
        let mut uvs = [[0.0f32; 2]; 4];
        for (index, [u, v]) in local.into_iter().enumerate() {
            corners[index] = place([u, v, 0.5]);
            uvs[index] = map.tile_uv_at(tile, u, if index < 2 { 1.0 } else { 0.0 });
        }
        quads.push((corners, uvs, 1.0, false, true));
    } else {
        return;
    }
    let min_y = quads
        .iter()
        .flat_map(|quad| quad.0.iter())
        .map(|corner| corner[1])
        .fold(f32::INFINITY, f32::min);
    let bob = (entity.age / 10.0).sin() * 0.1 + 0.1;
    let offset = -min_y + 0.0625 + bob;
    let spin = entity.age / 20.0;
    let (sin, cos) = spin.sin_cos();
    for (corners, uvs, shade, translucent, double_sided) in quads {
        let mut world = [[0.0f32; 3]; 4];
        for index in 0..4 {
            let corner = corners[index];
            world[index] = [
                entity.x + corner[0] * cos - corner[2] * sin,
                entity.y + corner[1] + offset,
                entity.z + corner[0] * sin + corner[2] * cos,
            ];
            if world[index][1] < mesh.bounds_min[1] {
                mesh.bounds_min[1] = world[index][1];
            }
            if world[index][1] > mesh.bounds_max[1] {
                mesh.bounds_max[1] = world[index][1];
            }
        }
        let color = shaded([255, 255, 255], shade, 255);
        let target = if translucent {
            &mut mesh.translucent
        } else {
            &mut mesh.opaque
        };
        push_quad_lit(target, world, [color; 4], uvs, false, 0.0, light, glow);
        if double_sided {
            let reversed = [world[3], world[2], world[1], world[0]];
            let reversed_uvs = [uvs[3], uvs[2], uvs[1], uvs[0]];
            push_quad_lit(
                target,
                reversed,
                [color; 4],
                reversed_uvs,
                false,
                0.0,
                light,
                glow,
            );
        }
    }
}

fn push_falling_block(
    mesh: &mut GpuChunkMesh,
    entity: &mcseedr_core::SimpleEntity,
    map: &AtlasMapping,
    light: f32,
    glow: f32,
) {
    let Some(model) = mcseedr_core::block_model_state(entity.carried) else {
        return;
    };
    for quad in &model.quads {
        let mut corners = [[0.0f32; 3]; 4];
        let mut uvs = [[0.0f32; 2]; 4];
        for index in 0..4 {
            let corner = quad.corners[index];
            corners[index] = [
                entity.x - 0.5 + corner[0],
                entity.y + corner[1],
                entity.z - 0.5 + corner[2],
            ];
            if corners[index][1] < mesh.bounds_min[1] {
                mesh.bounds_min[1] = corners[index][1];
            }
            if corners[index][1] > mesh.bounds_max[1] {
                mesh.bounds_max[1] = corners[index][1];
            }
            uvs[index] = map.tile_uv_at(quad.tile, quad.uv[index][0], quad.uv[index][1]);
        }
        let color = shaded([255, 255, 255], quad.shade, 255);
        let target = if quad.translucent {
            &mut mesh.translucent
        } else {
            &mut mesh.opaque
        };
        push_quad(target, corners, [color; 4], uvs, false, 0.0, light, glow);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_entity_equipment(
    mesh: &mut GpuChunkMesh,
    entity: &mcseedr_core::SimpleEntity,
    kind: &str,
    map: &AtlasMapping,
    parts: &[entity_model::TexturedPart],
    cos: f32,
    sin: f32,
    light: [f32; 4],
    glow: [f32; 4],
) {
    let armor = match kind {
        "skeleton" | "stray" | "bogged" | "parched" | "wither_skeleton" => Some((3, 11)),
        "piglin" => Some((1, 9)),
        "player" => Some((2, 10)),
        "zombie" | "husk" | "drowned" | "zombie_villager" => Some((0, 8)),
        "copper_golem" => Some((5, 13)),
        _ => None,
    };
    if let Some((upper_slot, lower_slot)) = armor
        && (entity.equipment[0] != 0
            || entity.equipment[1] != 0
            || entity.equipment[2] != 0
            || entity.equipment[3] != 0)
    {
        push_equipment_layer(
            mesh,
            entity,
            kind,
            upper_slot,
            map,
            parts,
            Some(true),
            0.018,
            cos,
            sin,
            light,
            glow,
        );
        push_equipment_layer(
            mesh,
            entity,
            kind,
            lower_slot,
            map,
            parts,
            Some(false),
            0.014,
            cos,
            sin,
            light,
            glow,
        );
    }
    if matches!(kind, "horse" | "skeleton_horse" | "zombie_horse")
        && let Some(slot) = entity_model::horse_armor_tile(entity.equipment[6])
    {
        push_equipment_layer(
            mesh, entity, kind, slot, map, parts, None, 0.022, cos, sin, light, glow,
        );
    }
    let mounted = match kind {
        "horse" => Some(17),
        "camel" | "camel_husk" => Some(18),
        "pig" => Some(19),
        "strider" => Some(20),
        "donkey" => Some(21),
        "mule" => Some(22),
        "skeleton_horse" => Some(23),
        "zombie_horse" => Some(24),
        "nautilus" => Some(25),
        _ => None,
    };
    if let Some(slot) = mounted
        && entity.saddle()
    {
        push_equipment_layer(
            mesh, entity, kind, slot, map, parts, None, 0.022, cos, sin, light, glow,
        );
    }
    for (slot, code) in entity_model::held_item_codes(entity) {
        let hand_index = if slot == 4 { 0 } else { 1 };
        let Some(model) = mcseedr_core::item_model_state(
            code,
            entity.held_use[hand_index],
            entity.held_charge[hand_index],
        ) else {
            continue;
        };
        let side = if slot == 4 { 1.0 } else { -1.0 };
        if code == mcseedr_core::item_model_code("shield") {
            let transform = if slot == 4 {
                model.hand_right
            } else {
                model.hand_left
            };
            push_shield(mesh, entity, transform, side, cos, sin, map, light, glow);
            continue;
        }
        if !model.quads.is_empty() {
            let transform = if slot == 4 {
                model.hand_right
            } else {
                model.hand_left
            };
            push_item_model_quads(
                mesh, entity, model, transform, side, cos, sin, map, light, glow,
            );
        } else if let Some(tile) = model.fallback_tile {
            let transform = if slot == 4 {
                model.hand_right
            } else {
                model.hand_left
            };
            push_item_sprite_tile(
                mesh, entity, model, tile, transform, side, cos, sin, map, light, glow,
            );
        } else if let Some(texture_slot) = model.fallback_slot
            && map.has_equipment(texture_slot)
        {
            let item = held_sprite_part(side);
            push_entity_parts(
                mesh,
                entity,
                kind,
                texture_slot,
                true,
                map,
                &[item],
                [255, 255, 255],
                cos,
                sin,
                light,
                glow,
                None,
            );
        }
    }
    if matches!(kind, "llama" | "trader_llama") && entity.chest() {
        let chest = entity_model::llama_chest_parts(kind);
        let base_slot = mcseedr_core::entity_slot(kind)
            .map(|slot| entity_model::skin_tile(kind, entity).unwrap_or(slot))
            .unwrap_or(0);
        let base_equipment = entity_model::skin_tile(kind, entity).is_some();
        push_entity_parts(
            mesh,
            entity,
            kind,
            base_slot,
            base_equipment,
            map,
            &chest,
            [255, 255, 255],
            cos,
            sin,
            light,
            glow,
            None,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn push_entity_layers(
    mesh: &mut GpuChunkMesh,
    entity: &mcseedr_core::SimpleEntity,
    kind: &str,
    map: &AtlasMapping,
    parts: &[entity_model::TexturedPart],
    version: Option<&str>,
    cos: f32,
    sin: f32,
    light: [f32; 4],
    glow: [f32; 4],
) {
    for (slot, layer, tint) in entity_model::layer_passes_entity(kind, parts, entity, version) {
        if !map.has_equipment(slot) {
            continue;
        }
        push_entity_parts(
            mesh, entity, kind, slot, true, map, &layer, tint, cos, sin, light, glow, None,
        );
    }
}

pub(crate) struct GalleryEntityLayer<'a> {
    pub kind: &'a str,
    pub parts: &'a [entity_model::TexturedPart],
    pub slot: u32,
    pub tint: [u8; 3],
}

pub(crate) fn gallery_entity_mesh(
    mapping: AtlasMapping,
    entity_kind: &str,
    x: f32,
    z: f32,
    layers: &[GalleryEntityLayer<'_>],
) -> GpuChunkMesh {
    let mut mesh = GpuChunkMesh {
        bounds_min: [f32::INFINITY; 3],
        bounds_max: [f32::NEG_INFINITY; 3],
        has_entities: true,
        ..GpuChunkMesh::default()
    };
    let entity = mcseedr_core::SimpleEntity {
        kind: entity_kind.to_string(),
        x,
        y: 0.0,
        z,
        yaw: 0.0,
        biome: 255,
        collar: 255,
        variant: 0,
        marking: 0,
        color: 0,
        flags: 0,
        strength: 0,
        equipment: [0; 8],
        held_items: [0; 2],
        held_use: [0.0; 2],
        held_charge: [0; 2],
        carried: 0,
        age: 0.0,
    };
    for layer in layers {
        push_entity_parts(
            &mut mesh,
            &entity,
            layer.kind,
            layer.slot,
            false,
            &mapping,
            layer.parts,
            layer.tint,
            1.0,
            0.0,
            [1.0; 4],
            [0.0; 4],
            None,
        );
    }
    mesh
}

fn entity_part_anim_for(kind: &str, part: &entity_model::TexturedPart) -> f32 {
    match kind {
        "slime" if part.translucent => 8.0,
        "ghast" if part.max[0] - part.min[0] <= 0.1 || part.max[2] - part.min[2] <= 0.1 => 9.0,
        "squid" | "glow_squid" if part.min[1] < 0.5 => 9.0,
        "phantom" if part.min[0].abs() > 0.45 || part.max[0].abs() > 0.45 => 10.0,
        "allay" | "vex" if part.translucent => 10.0,
        "guardian" if part.min[2] > 0.3 => 11.0,
        "blaze" if part.max[0] - part.min[0] <= 0.1 || part.max[2] - part.min[2] <= 0.1 => 12.0,
        "ender_dragon" if part.max[0] - part.min[0] > 1.0 => 13.0,
        "ender_dragon" if part.max[2] < -0.2 => 14.0,
        "bat" if part.min[0].abs() > 0.2 || part.max[0].abs() > 0.2 => 13.0,
        "cod" | "salmon" if part.min[2] < -0.5 => 15.0,
        "tropical_fish" if part.min[2] > 0.18 => 15.0,
        "spider" if part.max[0].abs() > 0.5 || part.min[0].abs() > 0.5 => 16.0,
        "enderman"
            if part.min[1] >= 0.7 && part.max[1] > 2.0 && part.max[0] - part.min[0] <= 0.2 =>
        {
            17.0
        }
        "enderman"
            if part.min[1] <= 0.1 && part.max[1] > 1.5 && part.max[0] - part.min[0] <= 0.2 =>
        {
            23.0
        }
        "warden" if part.max[1] - part.min[1] > 1.0 && part.min[1] > 0.5 => 18.0,
        "wither" if part.max[1] - part.min[1] > 0.7 && part.min[1] > 0.5 => 19.0,
        "creeper" if part.max[1] - part.min[1] > 0.6 && part.min[1] > 0.3 => 20.0,
        "shulker" if part.max[1] - part.min[1] > 0.6 && part.max[0] - part.min[0] > 0.8 => 22.0,
        _ => {
            let class = entity_model::animation_class(kind);
            match class {
                entity_model::AnimationClass::Idle => 4.0,
                entity_model::AnimationClass::Sit => 24.0,
                entity_model::AnimationClass::Hop => 8.0,
                entity_model::AnimationClass::Crawl => 16.0,
                entity_model::AnimationClass::Float => 11.0,
                entity_model::AnimationClass::Swim => 9.0,
                entity_model::AnimationClass::Fly => 10.0,
                entity_model::AnimationClass::Humanoid
                    if has_pose_arms(kind)
                        && part.min[1] >= 0.7
                        && part.max[1] <= 1.6
                        && part.max[0] - part.min[0] <= 0.3
                        && part.min[0].abs() >= 0.2 =>
                {
                    21.0
                }
                _ => entity_part_anim_box(part.min, part.max),
            }
        }
    }
}

fn has_pose_arms(kind: &str) -> bool {
    matches!(
        kind,
        "villager"
            | "wandering_trader"
            | "pillager"
            | "vindicator"
            | "evoker"
            | "witch"
            | "piglin"
            | "player"
            | "zombie"
            | "husk"
            | "drowned"
            | "skeleton"
            | "stray"
            | "wither_skeleton"
            | "bogged"
            | "parched"
            | "creaking"
            | "copper_golem"
    ) || kind.starts_with("villager_")
}

fn entity_part_anim_box(min: [f32; 3], max: [f32; 3]) -> f32 {
    let width = max[0] - min[0];
    let depth = max[2] - min[2];
    let height = max[1] - min[1];
    let base = min[1];
    let center_y = (min[1] + max[1]) * 0.5;
    let center_z = (min[2] + max[2]) * 0.5;
    let max_abs_x = min[0].abs().max(max[0].abs());
    if base <= 0.3
        && max[1] <= 0.9
        && width <= 0.34
        && depth <= 0.34
        && height >= 0.04
        && (width <= 0.26 || max_abs_x > 0.16)
    {
        let side = if min[0] + max[0] >= 0.0 { 1.0 } else { -1.0 };
        let front = if center_z <= 0.0 { 1.0 } else { -1.0 };
        if side * front >= 0.0 { 6.0 } else { 7.0 }
    } else if center_y >= 0.75 && center_z < -0.18 && height <= 0.72 {
        5.0
    } else {
        4.0
    }
}

fn corner_light(
    volume: &LightVolume,
    face: &Face,
    x: i32,
    y: i32,
    z: i32,
    corner: &[f32; 3],
) -> (f32, f32) {
    let base = [x + face.normal[0], y + face.normal[1], z + face.normal[2]];
    let axis = if face.normal[0] != 0 {
        0
    } else if face.normal[1] != 0 {
        1
    } else {
        2
    };
    let (t1, t2) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let dir1 = if corner[t1] > 0.5 { 1 } else { -1 };
    let dir2 = if corner[t2] > 0.5 { 1 } else { -1 };
    let mut side1 = base;
    side1[t1] += dir1;
    let mut side2 = base;
    side2[t2] += dir2;
    let mut diagonal = base;
    diagonal[t1] += dir1;
    diagonal[t2] += dir2;
    let mut sky_sum = 0u16;
    let mut block_sum = 0u16;
    let mut count = 0u16;
    for cell in [base, side1, side2, diagonal] {
        if volume.opaque_at(cell[0], cell[1], cell[2]) {
            continue;
        }
        let (sky, block) = volume.levels(cell[0], cell[1], cell[2]);
        sky_sum += sky as u16;
        block_sum += block as u16;
        count += 1;
    }
    if count == 0 {
        let (sky, block) = volume.levels(base[0], base[1], base[2]);
        return (sky as f32 / 15.0, block as f32 / 15.0);
    }
    let divisor = 15.0 * count as f32;
    (sky_sum as f32 / divisor, block_sum as f32 / divisor)
}

fn tile_uvs(
    block: &VoxelBlock,
    face_index: usize,
    mapping: Option<AtlasMapping>,
) -> (bool, [[f32; 2]; 4]) {
    match mapping {
        Some(mapping) if block.face_tiles[face_index] != 0 => {
            (true, mapping.tile_uv(block.face_tiles[face_index]))
        }
        Some(mapping) => (false, mapping.white_quad()),
        None => (false, WHITE_QUAD),
    }
}

fn corner_ao(sampler: &Sampler<'_>, x: i32, y: i32, z: i32, face: &Face, corner: &[f32; 3]) -> u8 {
    let base = [x + face.normal[0], y + face.normal[1], z + face.normal[2]];
    let axis = if face.normal[0] != 0 {
        0
    } else if face.normal[1] != 0 {
        1
    } else {
        2
    };
    let (t1, t2) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let dir1 = if corner[t1] > 0.5 { 1 } else { -1 };
    let dir2 = if corner[t2] > 0.5 { 1 } else { -1 };
    let mut side1 = base;
    side1[t1] += dir1;
    let mut side2 = base;
    side2[t2] += dir2;
    let mut diagonal = base;
    diagonal[t1] += dir1;
    diagonal[t2] += dir2;
    let s1 = sampler.occludes(side1[0], side1[1], side1[2]);
    let s2 = sampler.occludes(side2[0], side2[1], side2[2]);
    let c = sampler.occludes(diagonal[0], diagonal[1], diagonal[2]);
    if s1 && s2 {
        0
    } else {
        3u8.saturating_sub(s1 as u8 + s2 as u8 + c as u8)
    }
}

fn emit_plant_piece(
    mesh: &mut GpuMesh,
    corners: [[f32; 3]; 4],
    color: [u8; 4],
    uvs: [[f32; 2]; 4],
    light: f32,
    glow: f32,
) {
    push_quad(mesh, corners, [color; 4], uvs, false, 1.0, light, glow);
    let reversed = [corners[1], corners[0], corners[3], corners[2]];
    let reversed_uvs = [uvs[1], uvs[0], uvs[3], uvs[2]];
    push_quad(
        mesh,
        reversed,
        [color; 4],
        reversed_uvs,
        false,
        1.0,
        light,
        glow,
    );
}

#[allow(clippy::too_many_arguments)]
fn push_plant(
    mesh: &mut GpuChunkMesh,
    x: i32,
    y: i32,
    z: i32,
    block: &VoxelBlock,
    mapping: Option<AtlasMapping>,
    light: f32,
    glow: f32,
) {
    let textured = mapping.is_some() && block.plant_tile != 0;
    let uvs = match mapping {
        Some(mapping) if block.plant_tile != 0 => mapping.tile_uv(block.plant_tile),
        Some(mapping) => mapping.white_quad(),
        None => WHITE_QUAD,
    };
    let base = if textured { block.tint } else { block.color };
    let color = shaded(base, 1.0, 255);
    let fx = x as f32;
    let fy = y as f32;
    let fz = z as f32;
    let plane_a = [
        [fx + 0.95, fy, fz + 0.95],
        [fx + 0.05, fy, fz + 0.05],
        [fx + 0.05, fy + 1.0, fz + 0.05],
        [fx + 0.95, fy + 1.0, fz + 0.95],
    ];
    let plane_b = [
        [fx + 0.95, fy, fz + 0.05],
        [fx + 0.05, fy, fz + 0.95],
        [fx + 0.05, fy + 1.0, fz + 0.95],
        [fx + 0.95, fy + 1.0, fz + 0.05],
    ];
    emit_plant_piece(&mut mesh.opaque, plane_a, color, uvs, light, glow);
    emit_plant_piece(&mut mesh.opaque, plane_b, color, uvs, light, glow);
    if fy < mesh.bounds_min[1] {
        mesh.bounds_min[1] = fy;
    }
    if fy + 1.0 > mesh.bounds_max[1] {
        mesh.bounds_max[1] = fy + 1.0;
    }
}

#[allow(clippy::too_many_arguments)]
fn push_banner(
    mesh: &mut GpuChunkMesh,
    x: i32,
    y: i32,
    z: i32,
    block: &VoxelBlock,
    banner: &mcseedr_core::BannerInfo,
    mapping: Option<AtlasMapping>,
    world_pos: [i32; 3],
    light: f32,
    glow: f32,
) {
    let fx = x as f32;
    let fy = y as f32;
    let fz = z as f32;
    for quad in mcseedr_core::banner_quads(banner, world_pos) {
        let mut corners = [[0.0f32; 3]; 4];
        for index in 0..4 {
            corners[index] = [
                fx + quad.corners[index][0],
                fy + quad.corners[index][1],
                fz + quad.corners[index][2],
            ];
        }
        let uvs = match mapping {
            Some(mapping) => [
                mapping.entity_uv(quad.entity_slot as u32, quad.uv[0][0], quad.uv[0][1]),
                mapping.entity_uv(quad.entity_slot as u32, quad.uv[1][0], quad.uv[1][1]),
                mapping.entity_uv(quad.entity_slot as u32, quad.uv[2][0], quad.uv[2][1]),
                mapping.entity_uv(quad.entity_slot as u32, quad.uv[3][0], quad.uv[3][1]),
            ],
            None => WHITE_QUAD,
        };
        let base = if mapping.is_some() {
            quad.tint
        } else {
            block.color
        };
        let color = shaded(base, quad.shade, 255);
        push_quad(
            &mut mesh.opaque,
            corners,
            [color; 4],
            uvs,
            false,
            0.0,
            light,
            glow,
        );
        for corner in corners {
            if corner[1] < mesh.bounds_min[1] {
                mesh.bounds_min[1] = corner[1];
            }
            if corner[1] > mesh.bounds_max[1] {
                mesh.bounds_max[1] = corner[1];
            }
        }
    }
}

fn apply_blended_tint(sampler: &Sampler<'_>, x: i32, y: i32, z: i32, block: &mut VoxelBlock) {
    let (kind, sample_y) = match block.tint_kind {
        1 | 2 => (1, y),
        12 => (1, y - 1),
        3 => (2, y),
        7 => (3, y),
        6 => (4, y),
        _ => return,
    };
    if let Some(tint) = sampler.blended_biome_tint(x, sample_y, z, kind) {
        block.tint = tint;
        block.top_tint = tint;
    }
}

#[allow(clippy::too_many_arguments)]
fn push_model(
    mesh: &mut GpuChunkMesh,
    x: i32,
    y: i32,
    z: i32,
    block: &VoxelBlock,
    model: &BlockModel,
    mapping: Option<AtlasMapping>,
    sampler: &Sampler<'_>,
    center: &dyn VoxelSource,
    light: f32,
    glow: f32,
) {
    let fx = x as f32;
    let fy = y as f32;
    let fz = z as f32;
    let mut model_min = [f32::INFINITY; 3];
    let mut model_max = [f32::NEG_INFINITY; 3];
    if model.quads.len() == 6 && block.model_id != 0 {
        for quad in &model.quads {
            for corner in &quad.corners {
                for axis in 0..3 {
                    model_min[axis] = model_min[axis].min(corner[axis]);
                    model_max[axis] = model_max[axis].max(corner[axis]);
                }
            }
        }
    }
    let full_box = model_min[0] <= 0.01
        && model_min[1] <= 0.01
        && model_min[2] <= 0.01
        && model_max[0] >= 15.99
        && model_max[1] >= 15.99
        && model_max[2] >= 15.99;
    let cube_model = model.quads.len() == 6 && block.model_id != 0 && full_box;
    for quad in &model.quads {
        if quad.anim & 0x80 != 0 {
            let options = ((quad.anim >> 5) & 3) as u32 + 1;
            let part = ((quad.anim >> 2) & 7) as i64;
            let option = (quad.anim & 3) as u32;
            let seed = ((x as i64).wrapping_mul(3129871)
                ^ (z as i64).wrapping_mul(116129781)
                ^ (y as i64))
                .wrapping_add(part.wrapping_mul(0x9e3779b9));
            let mixed = seed
                .wrapping_mul(seed)
                .wrapping_mul(42317861)
                .wrapping_add(seed.wrapping_mul(11));
            let pick = ((mixed >> 16) as u32) % options;
            if option != pick {
                continue;
            }
        }
        let mut corners = [[0.0f32; 3]; 4];
        for index in 0..4 {
            let corner = quad.corners[index];
            corners[index] = [fx + corner[0], fy + corner[1], fz + corner[2]];
            if corners[index][1] < mesh.bounds_min[1] {
                mesh.bounds_min[1] = corners[index][1];
            }
            if corners[index][1] > mesh.bounds_max[1] {
                mesh.bounds_max[1] = corners[index][1];
            }
        }
        if cube_model {
            let a = [
                quad.corners[1][0] - quad.corners[0][0],
                quad.corners[1][1] - quad.corners[0][1],
                quad.corners[1][2] - quad.corners[0][2],
            ];
            let b = [
                quad.corners[3][0] - quad.corners[0][0],
                quad.corners[3][1] - quad.corners[0][1],
                quad.corners[3][2] - quad.corners[0][2],
            ];
            let n = [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ];
            let step = |value: f32| -> i32 {
                if value > 0.5 {
                    1
                } else if value < -0.5 {
                    -1
                } else {
                    0
                }
            };
            let next = [x + step(n[0]), y + step(n[1]), z + step(n[2])];
            if next != [x, y, z] {
                if sampler.occludes(next[0], next[1], next[2]) {
                    continue;
                }
                if let Some(neighbor) = center.voxel(next[0], next[1], next[2])
                    && !neighbor.air
                    && neighbor.model_id == block.model_id
                {
                    continue;
                }
            }
        }
        let textured = mapping.is_some() && (quad.tile != 0 || quad.entity_slot >= 0);
        let uvs = match mapping {
            Some(mapping) if quad.entity_slot >= 0 => [
                mapping.entity_uv(quad.entity_slot as u32, quad.uv[0][0], quad.uv[0][1]),
                mapping.entity_uv(quad.entity_slot as u32, quad.uv[1][0], quad.uv[1][1]),
                mapping.entity_uv(quad.entity_slot as u32, quad.uv[2][0], quad.uv[2][1]),
                mapping.entity_uv(quad.entity_slot as u32, quad.uv[3][0], quad.uv[3][1]),
            ],
            Some(mapping) if quad.tile != 0 => [
                mapping.tile_uv_at(quad.tile, quad.uv[0][0], quad.uv[0][1]),
                mapping.tile_uv_at(quad.tile, quad.uv[1][0], quad.uv[1][1]),
                mapping.tile_uv_at(quad.tile, quad.uv[2][0], quad.uv[2][1]),
                mapping.tile_uv_at(quad.tile, quad.uv[3][0], quad.uv[3][1]),
            ],
            Some(mapping) => mapping.white_quad(),
            None => WHITE_QUAD,
        };
        let base = if textured {
            if quad.tint_index >= 0 {
                block.tint
            } else {
                [255, 255, 255]
            }
        } else {
            block.color
        };
        let color = shaded(base, quad.shade, 255);
        let target = if quad.translucent {
            &mut mesh.translucent
        } else {
            &mut mesh.opaque
        };
        push_quad(target, corners, [color; 4], uvs, false, 0.0, light, glow);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_waterlogged(
    mesh: &mut GpuChunkMesh,
    x: i32,
    y: i32,
    z: i32,
    block: &VoxelBlock,
    sampler: &Sampler<'_>,
    mapping: Option<AtlasMapping>,
    light: f32,
    glow: f32,
) {
    if block.full_cube || block.fluid_tile == 0 {
        return;
    }
    if sampler.source_local(x, z).is_none() {
        return;
    }
    if sampler.blocks_fluid(x, y + 1, z, VoxelFluid::Water) {
        return;
    }
    let tile = block.fluid_tile;
    let (textured, uvs) = match mapping {
        Some(mapping) if tile != 0 => (true, mapping.tile_uv(tile)),
        Some(mapping) => (false, mapping.white_quad()),
        None => (false, WHITE_QUAD),
    };
    let base = if textured {
        sampler.blended_biome_tint(x, y, z, 4).unwrap_or(block.tint)
    } else {
        [52, 104, 220]
    };
    let color = shaded(base, 1.0, 176);
    let top = 8.0 / 9.0;
    let corners = [
        [x as f32, y as f32 + top, z as f32 + 1.0],
        [x as f32 + 1.0, y as f32 + top, z as f32 + 1.0],
        [x as f32 + 1.0, y as f32 + top, z as f32],
        [x as f32, y as f32 + top, z as f32],
    ];
    push_water_grid(mesh, corners, color, uvs, light, glow, 0.25, 1.0, 4);
}

type LayerFace = ([[f32; 3]; 4], [[f32; 2]; 4]);

fn layer_quad(mesh: &mut GpuChunkMesh, corners: [[f32; 3]; 4], uvs: [[f32; 2]; 4], anim: f32) {
    for corner in &corners {
        if corner[1] < mesh.bounds_min[1] {
            mesh.bounds_min[1] = corner[1];
        }
        if corner[1] > mesh.bounds_max[1] {
            mesh.bounds_max[1] = corner[1];
        }
    }
    let color = [255u8, 255, 255, 255];
    push_quad_lit(
        &mut mesh.translucent,
        corners,
        [color; 4],
        uvs,
        false,
        anim,
        [1.0; 4],
        [0.0; 4],
    );
    push_quad_lit(
        &mut mesh.translucent,
        [corners[0], corners[3], corners[2], corners[1]],
        [color; 4],
        [uvs[0], uvs[3], uvs[2], uvs[1]],
        false,
        anim,
        [1.0; 4],
        [0.0; 4],
    );
}

#[allow(clippy::too_many_arguments)]
fn layer_prism(
    mesh: &mut GpuChunkMesh,
    cx: f32,
    cz: f32,
    y0: f32,
    y1: f32,
    radius: f32,
    v_repeat: f32,
    anim: f32,
) {
    let x0 = cx - radius;
    let x1 = cx + radius;
    let z0 = cz - radius;
    let z1 = cz + radius;
    let sides: [LayerFace; 4] = [
        (
            [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]],
            [[0.0, 0.0], [1.0, 0.0], [1.0, v_repeat], [0.0, v_repeat]],
        ),
        (
            [[x1, y0, z1], [x0, y0, z1], [x0, y1, z1], [x1, y1, z1]],
            [[0.0, 0.0], [1.0, 0.0], [1.0, v_repeat], [0.0, v_repeat]],
        ),
        (
            [[x1, y0, z0], [x1, y0, z1], [x1, y1, z1], [x1, y1, z0]],
            [[0.0, 0.0], [1.0, 0.0], [1.0, v_repeat], [0.0, v_repeat]],
        ),
        (
            [[x0, y0, z1], [x0, y0, z0], [x0, y1, z0], [x0, y1, z1]],
            [[0.0, 0.0], [1.0, 0.0], [1.0, v_repeat], [0.0, v_repeat]],
        ),
    ];
    for (corners, uvs) in sides {
        layer_quad(mesh, corners, uvs, anim);
    }
}

fn push_layer(mesh: &mut GpuChunkMesh, x: i32, y: i32, z: i32, layer: u8) {
    let fx = x as f32;
    let fy = y as f32;
    let fz = z as f32;
    match layer {
        1 => {
            let top = fy + 0.75;
            layer_quad(
                mesh,
                [
                    [fx, top, fz],
                    [fx + 1.0, top, fz],
                    [fx + 1.0, top, fz + 1.0],
                    [fx, top, fz + 1.0],
                ],
                [
                    [fx * 0.25, fz * 0.25],
                    [fx * 0.25 + 0.25, fz * 0.25],
                    [fx * 0.25 + 0.25, fz * 0.25 + 0.25],
                    [fx * 0.25, fz * 0.25 + 0.25],
                ],
                50.0,
            );
        }
        2 => {
            layer_prism(
                mesh,
                fx + 0.5,
                fz + 0.5,
                fy + 1.0,
                fy + 16.0,
                0.35,
                4.0,
                51.0,
            );
        }
        3 => {
            layer_prism(mesh, fx + 0.5, fz + 0.5, fy + 1.0, 2048.0, 0.22, 16.0, 52.0);
        }
        4 => {
            let lo = [fx + 0.2, fy + 0.2, fz + 0.2];
            let hi = [fx + 0.8, fy + 0.8, fz + 0.8];
            let faces: [LayerFace; 6] = [
                (
                    [
                        [lo[0], hi[1], lo[2]],
                        [hi[0], hi[1], lo[2]],
                        [hi[0], hi[1], hi[2]],
                        [lo[0], hi[1], hi[2]],
                    ],
                    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                ),
                (
                    [
                        [lo[0], lo[1], hi[2]],
                        [hi[0], lo[1], hi[2]],
                        [hi[0], lo[1], lo[2]],
                        [lo[0], lo[1], lo[2]],
                    ],
                    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                ),
                (
                    [
                        [lo[0], lo[1], lo[2]],
                        [hi[0], lo[1], lo[2]],
                        [hi[0], hi[1], lo[2]],
                        [lo[0], hi[1], lo[2]],
                    ],
                    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                ),
                (
                    [
                        [hi[0], lo[1], hi[2]],
                        [lo[0], lo[1], hi[2]],
                        [lo[0], hi[1], hi[2]],
                        [hi[0], hi[1], hi[2]],
                    ],
                    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                ),
                (
                    [
                        [lo[0], lo[1], hi[2]],
                        [lo[0], lo[1], lo[2]],
                        [lo[0], hi[1], lo[2]],
                        [lo[0], hi[1], hi[2]],
                    ],
                    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                ),
                (
                    [
                        [hi[0], lo[1], lo[2]],
                        [hi[0], lo[1], hi[2]],
                        [hi[0], hi[1], hi[2]],
                        [hi[0], hi[1], lo[2]],
                    ],
                    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                ),
            ];
            for (corners, uvs) in faces {
                layer_quad(mesh, corners, uvs, 54.0);
            }
        }
        5 => {
            let cx = fx + 0.5;
            let cz = fz + 0.5;
            let y0 = fy + 1.05;
            let y1 = fy + 2.65;
            let r = 0.32;
            let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
            layer_quad(
                mesh,
                [
                    [cx - r, y0, cz],
                    [cx + r, y0, cz],
                    [cx + r, y1, cz],
                    [cx - r, y1, cz],
                ],
                uv,
                53.0,
            );
            layer_quad(
                mesh,
                [
                    [cx, y0, cz - r],
                    [cx, y0, cz + r],
                    [cx, y1, cz + r],
                    [cx, y1, cz - r],
                ],
                uv,
                53.0,
            );
        }
        _ => {}
    }
}

pub fn mesh_gpu_chunk(
    sources: &[Option<&dyn VoxelSource>; 9],
    options: &GpuMeshOptions,
) -> GpuChunkMesh {
    let Some(center) = sources[4] else {
        return GpuChunkMesh::default();
    };
    let (origin_x, origin_z) = center.chunk_origin();
    let min_y = center.min_y();
    let height = center.height().max(0);
    let max_y = min_y.saturating_add(height);
    let mapping = options.mapping;
    let sampler = Sampler {
        sources,
        min_y,
        max_y_exclusive: max_y,
        limit_y: options.max_y,
    };
    let mut mesh = GpuChunkMesh {
        origin: [origin_x as f64, 0.0, origin_z as f64],
        bounds_min: [0.0, f32::INFINITY, 0.0],
        bounds_max: [16.0, f32::NEG_INFINITY, 16.0],
        opaque: GpuMesh::default(),
        translucent: GpuMesh::default(),
        has_entities: !center.entities().is_empty(),
    };
    let track = |y: f32, mesh: &mut GpuChunkMesh| {
        if y < mesh.bounds_min[1] {
            mesh.bounds_min[1] = y;
        }
        if y > mesh.bounds_max[1] {
            mesh.bounds_max[1] = y;
        }
    };
    let light_volume = (options.lighting == LightingMode::Full15)
        .then(|| LightVolume::build(sources, min_y, max_y, options.max_y));
    let mut sky_tops = [[min_y - 1i32; 16]; 16];
    let light_index = |x: i32, y: i32, z: i32| -> usize {
        ((y - min_y) as usize) * 256 + (z as usize) * 16 + x as usize
    };
    let mut block_light = if light_volume.is_none() {
        vec![0u8; height as usize * 256]
    } else {
        Vec::new()
    };
    if light_volume.is_none() {
        for z in 0..16 {
            for x in 0..16 {
                for y in (min_y..max_y).rev() {
                    if let Some(block) = center.voxel(x, y, z)
                        && block.opaque
                    {
                        sky_tops[z as usize][x as usize] = y;
                        break;
                    }
                }
            }
        }
        let mut queue: VecDeque<(i32, i32, i32, u8)> = VecDeque::new();
        for y in min_y..max_y {
            for z in 0..16 {
                for x in 0..16 {
                    let Some(block) = center.voxel(x, y, z) else {
                        continue;
                    };
                    let emission = block.emission.max(if block.fluid == VoxelFluid::Lava {
                        15
                    } else {
                        0
                    });
                    if emission > 0 {
                        let index = light_index(x, y, z);
                        if block_light[index] < emission {
                            block_light[index] = emission;
                            queue.push_back((x, y, z, emission));
                        }
                    }
                }
            }
        }
        while let Some((lx, ly, lz, level)) = queue.pop_front() {
            if level <= 1 {
                continue;
            }
            let next = level - 1;
            for (dx, dy, dz) in [
                (1, 0, 0),
                (-1, 0, 0),
                (0, 1, 0),
                (0, -1, 0),
                (0, 0, 1),
                (0, 0, -1),
            ] {
                let nx = lx + dx;
                let ny = ly + dy;
                let nz = lz + dz;
                if !(0..16).contains(&nx) || !(0..16).contains(&nz) || ny < min_y || ny >= max_y {
                    continue;
                }
                let index = light_index(nx, ny, nz);
                if block_light[index] < next {
                    block_light[index] = next;
                    if !center.voxel(nx, ny, nz).is_some_and(|block| block.opaque) {
                        queue.push_back((nx, ny, nz, next));
                    }
                }
            }
        }
    }
    for y in min_y..max_y {
        if let Some(limit) = options.max_y
            && y > limit
        {
            break;
        }
        for z in 0..16 {
            for x in 0..16 {
                let Some(mut block) = center.voxel(x, y, z) else {
                    continue;
                };
                if block.air {
                    continue;
                }
                apply_blended_tint(&sampler, x, y, z, &mut block);
                let (sky, glow) = if let Some(volume) = &light_volume {
                    let (sky_level, block_level) = volume.levels(x, y, z);
                    (sky_level as f32 / 15.0, block_level as f32 / 15.0)
                } else {
                    let depth = sky_tops[z as usize][x as usize] - y;
                    let sky = if block.emission > 0 || block.fluid == VoxelFluid::Lava {
                        1.0
                    } else {
                        (1.0 - depth.max(0) as f32 * 0.055).clamp(0.22, 1.0)
                    };
                    let glow = (block_light[light_index(x, y, z)] as f32 / 15.0)
                        .max(block.emission as f32 / 15.0);
                    (sky, glow)
                };
                let plant_here = block.plant_tile != 0 && !block.full_cube;
                if plant_here {
                    push_plant(&mut mesh, x, y, z, &block, mapping, sky, glow);
                }
                if block.fluid == VoxelFluid::None {
                    if let Some(banner) = center.banner(x, y, z) {
                        let (origin_x, origin_z) = center.chunk_origin();
                        let world_pos = [origin_x as i32 + x, y, origin_z as i32 + z];
                        push_banner(
                            &mut mesh, x, y, z, &block, &banner, mapping, world_pos, sky, glow,
                        );
                        continue;
                    }
                    let mut handled_model = false;
                    if let Some(model) = center.model(block.model_id)
                        && !model.is_empty()
                    {
                        push_model(
                            &mut mesh, x, y, z, &block, model, mapping, &sampler, center, sky, glow,
                        );
                        handled_model = true;
                    }
                    if !handled_model && block.full_cube {
                        for (face_index, face) in FACES.iter().enumerate() {
                            let next = [x + face.normal[0], y + face.normal[1], z + face.normal[2]];
                            if sampler.occludes(next[0], next[1], next[2]) {
                                continue;
                            }
                            let (textured, uvs) = tile_uvs(&block, face_index, mapping);
                            let base = if textured {
                                if face_index == 2 {
                                    block.top_tint
                                } else {
                                    block.tint
                                }
                            } else {
                                block.color
                            };
                            let mut corners = [[0.0f32; 3]; 4];
                            let mut colors = [[0u8; 4]; 4];
                            let mut levels = [3u8; 4];
                            let mut lights = [sky; 4];
                            let mut glows = [glow; 4];
                            for index in 0..4 {
                                let corner = face.corners[index];
                                corners[index] = [
                                    x as f32 + corner[0],
                                    y as f32 + corner[1],
                                    z as f32 + corner[2],
                                ];
                                let level = corner_ao(&sampler, x, y, z, face, &corner);
                                levels[index] = level;
                                colors[index] =
                                    shaded(base, face.shade * AO_BRIGHTNESS[level as usize], 255);
                                if let Some(volume) = &light_volume {
                                    let (light, glow) =
                                        corner_light(volume, face, x, y, z, &corner);
                                    let own_glow = volume.levels(x, y, z).1 as f32 / 15.0;
                                    lights[index] = light;
                                    glows[index] = glow.max(own_glow);
                                }
                                track(corners[index][1], &mut mesh);
                            }
                            let flip = (levels[0] as u16 + levels[2] as u16)
                                < (levels[1] as u16 + levels[3] as u16);
                            push_quad_lit(
                                &mut mesh.opaque,
                                corners,
                                colors,
                                uvs,
                                flip,
                                0.0,
                                lights,
                                glows,
                            );
                        }
                    }
                    if block.waterlogged {
                        push_waterlogged(&mut mesh, x, y, z, &block, &sampler, mapping, sky, glow);
                    }
                } else {
                    let alpha = if block.fluid == VoxelFluid::Water {
                        176
                    } else {
                        255
                    };
                    for (face_index, face) in FACES.iter().enumerate() {
                        let next = [x + face.normal[0], y + face.normal[1], z + face.normal[2]];
                        if block.fluid == VoxelFluid::Water
                            && face.normal[1] == 0
                            && sampler.source_local(next[0], next[2]).is_none()
                        {
                            continue;
                        }
                        if sampler.blocks_fluid(next[0], next[1], next[2], block.fluid) {
                            continue;
                        }
                        let tile = if block.fluid_tile != 0 {
                            block.fluid_tile
                        } else {
                            block.face_tiles[face_index]
                        };
                        let (textured, uvs) = match mapping {
                            Some(mapping) if tile != 0 => (true, mapping.tile_uv(tile)),
                            Some(mapping) => (false, mapping.white_quad()),
                            None => (false, WHITE_QUAD),
                        };
                        let base = if block.fluid == VoxelFluid::Water {
                            sampler.blended_biome_tint(x, y, z, 4).unwrap_or(
                                if block.tint == [255, 255, 255] {
                                    [52, 104, 220]
                                } else {
                                    block.tint
                                },
                            )
                        } else if textured {
                            block.tint
                        } else {
                            block.color
                        };
                        let color = shaded(base, face.shade, alpha);
                        let mut corners = [[0.0f32; 3]; 4];
                        let mut lights = [sky; 4];
                        let mut glows = [glow; 4];
                        if block.fluid == VoxelFluid::Water
                            && let Some(volume) = &light_volume
                        {
                            let (light, glow_here) = volume.levels(x, y + 1, z);
                            let own_glow = volume.levels(x, y, z).1 as f32 / 15.0;
                            let shared_light = light as f32 / 15.0;
                            let shared_glow = (glow_here as f32 / 15.0).max(own_glow);
                            lights = [shared_light; 4];
                            glows = [shared_glow; 4];
                        }
                        for index in 0..4 {
                            let corner = face.corners[index];
                            let top = corner[1] > 0.5;
                            corners[index] = [
                                x as f32 + corner[0],
                                y as f32 + if top { 8.0 / 9.0 } else { corner[1] },
                                z as f32 + corner[2],
                            ];
                            if block.fluid != VoxelFluid::Water
                                && let Some(volume) = &light_volume
                            {
                                let (light, glow) = corner_light(volume, face, x, y, z, &corner);
                                let own_glow = volume.levels(x, y, z).1 as f32 / 15.0;
                                lights[index] = light;
                                glows[index] = glow.max(own_glow);
                            }
                            track(corners[index][1], &mut mesh);
                        }
                        let anim = if block.fluid == VoxelFluid::Water {
                            2.0
                        } else {
                            3.0
                        };
                        if alpha < 255 {
                            if block.fluid == VoxelFluid::Water && face_index == 2 {
                                let depth = water_depth_at(&sampler, x, y, z);
                                let shore = water_shore_at(&sampler, x, y, z);
                                push_water_grid(
                                    &mut mesh, corners, color, uvs, lights[0], glows[0], depth,
                                    shore, 4,
                                );
                            } else {
                                push_quad_lit(
                                    &mut mesh.translucent,
                                    corners,
                                    [color; 4],
                                    uvs,
                                    false,
                                    anim,
                                    lights,
                                    glows,
                                );
                            }
                        } else {
                            push_quad_lit(
                                &mut mesh.opaque,
                                corners,
                                [color; 4],
                                uvs,
                                false,
                                anim,
                                lights,
                                glows,
                            );
                        }
                    }
                }
                if block.layer != 0 {
                    push_layer(&mut mesh, x, y, z, block.layer);
                }
            }
        }
    }
    let entity_debug = std::env::var_os("MCSEEDR_ENTITY_DEBUG").is_some();
    let entity_verts_before = mesh.opaque.vertices.len() + mesh.translucent.vertices.len();
    for entity in center.entities() {
        if entity_debug {
            let slot = entity_slot(&entity.kind);
            eprintln!(
                "MESH_ENTITY chunk={},{} kind={} pos={},{},{} slot={:?} textured={:?}",
                origin_x,
                origin_z,
                entity.kind,
                entity.x,
                entity.y,
                entity.z,
                slot,
                slot.zip(mapping).map(|(slot, map)| map.has_entity(slot))
            );
        }
        let (light, glow) = if let Some(volume) = &light_volume {
            let sample_x = entity.x.floor() as i32;
            let sample_y = (entity.y + 0.6).floor() as i32;
            let sample_z = entity.z.floor() as i32;
            let (sky_level, block_level) = volume.levels(sample_x, sample_y, sample_z);
            (sky_level as f32 / 15.0, block_level as f32 / 15.0)
        } else {
            (1.0, 0.0)
        };
        let yaw = entity.yaw.to_radians();
        let (sin, cos) = yaw.sin_cos();
        if let Some(map) = mapping {
            if entity.kind == "item" {
                push_item_entity(&mut mesh, entity, &map, [light; 4], [glow; 4]);
                continue;
            }
            if entity.kind == "falling_block" {
                push_falling_block(&mut mesh, entity, &map, light, glow);
                continue;
            }
        }
        let textured = entity_slot(&entity.kind)
            .zip(mapping)
            .filter(|(slot, map)| map.has_entity(*slot));
        if let Some((slot, map)) = textured {
            let tall = map.has_tall_entity(slot);
            let profession = (75..=88).contains(&slot);
            let model_slot = if profession { 7 } else { slot };
            let skin_tile = entity_model::skin_tile(&entity.kind, entity);
            let extra_tile = match entity.kind.as_str() {
                "boat" => Some(132),
                "minecart" => Some(134),
                "arrow" => Some(149),
                _ => None,
            };
            let base_slot = extra_tile.or(skin_tile).unwrap_or(slot);
            let base_equipment = extra_tile.is_none() && skin_tile.is_some_and(|tile| tile < 128);
            let baby_parts = entity.baby().then_some(()).and_then(|_| {
                let kind = mcseedr_core::ENTITY_KINDS.get(model_slot as usize)?;
                let (baby, _) = entity_model::baby_override(kind)?;
                crate::extracted_models::parts(baby)
            });
            let chosen_parts = baby_parts.or_else(|| {
                entity_model::variant_model(
                    model_slot,
                    tall,
                    options.entity_variant,
                    options.model_version,
                )
            });
            if let Some(parts) = chosen_parts {
                if profession {
                    let type_slot = if entity.biome <= 6 {
                        119 + entity.biome as u32
                    } else {
                        7
                    };
                    let base_slot = if map.has_entity(type_slot) {
                        type_slot
                    } else {
                        7
                    };
                    push_entity_parts(
                        &mut mesh,
                        entity,
                        "villager",
                        base_slot,
                        false,
                        &map,
                        &parts,
                        [255, 255, 255],
                        cos,
                        sin,
                        [light; 4],
                        [glow; 4],
                        None,
                    );
                    push_entity_parts(
                        &mut mesh,
                        entity,
                        "villager",
                        slot,
                        false,
                        &map,
                        &parts,
                        [255, 255, 255],
                        cos,
                        sin,
                        [light; 4],
                        [glow; 4],
                        None,
                    );
                } else {
                    let (base_parts, hair_parts) = if entity.kind == "strider" {
                        entity_model::strider_hair(&parts)
                    } else if matches!(entity.kind.as_str(), "llama" | "trader_llama") {
                        (entity_model::without_llama_chest(&parts), Vec::new())
                    } else {
                        (parts.clone(), Vec::new())
                    };
                    push_entity_parts(
                        &mut mesh,
                        entity,
                        &entity.kind,
                        base_slot,
                        base_equipment,
                        &map,
                        &base_parts,
                        [255, 255, 255],
                        cos,
                        sin,
                        [light; 4],
                        [glow; 4],
                        options.anim_time,
                    );
                    if !hair_parts.is_empty() {
                        push_entity_parts(
                            &mut mesh,
                            entity,
                            "strider",
                            base_slot,
                            base_equipment,
                            &map,
                            &hair_parts,
                            [255, 255, 255],
                            cos,
                            sin,
                            [light; 4],
                            [glow; 4],
                            None,
                        );
                    }
                    push_entity_layers(
                        &mut mesh,
                        entity,
                        &entity.kind,
                        &map,
                        &parts,
                        options.model_version,
                        cos,
                        sin,
                        [light; 4],
                        [glow; 4],
                    );
                    let sheep_wool_slot = if entity.baby() {
                        entity_model::SHEEP_WOOL_BABY
                    } else {
                        118
                    };
                    if slot == 2 && !entity.sheared() && map.has_entity(sheep_wool_slot) {
                        let wool = if entity.baby() {
                            crate::extracted_models::parts("baby_sheep")
                        } else {
                            entity_model::overlay_model("sheep_wool", options.model_version)
                        };
                        if let Some(wool) = wool {
                            let tint = entity_model::DYE_TINT
                                [(entity.color as usize).min(entity_model::DYE_TINT.len() - 1)];
                            push_entity_parts(
                                &mut mesh,
                                entity,
                                "sheep",
                                sheep_wool_slot,
                                false,
                                &map,
                                &wool,
                                tint,
                                cos,
                                sin,
                                [light; 4],
                                [glow; 4],
                                None,
                            );
                        }
                    }
                    let collar_slot = if slot == 10 {
                        127
                    } else if entity.baby() {
                        entity_model::CAT_COLLAR_BABY
                    } else {
                        126
                    };
                    if (slot == 10 || slot == 11)
                        && entity.tame()
                        && entity.collar < 16
                        && map.has_entity(collar_slot)
                    {
                        let slot = collar_slot;
                        let tint = entity_model::DYE_TINT[entity.collar as usize];
                        push_entity_parts(
                            &mut mesh,
                            entity,
                            &entity.kind,
                            slot,
                            false,
                            &map,
                            &parts,
                            tint,
                            cos,
                            sin,
                            [light; 4],
                            [glow; 4],
                            None,
                        );
                    }
                    if slot == 49
                        && map.has_entity(49)
                        && let Some(outer) =
                            entity_model::overlay_model("drowned_outer", options.model_version)
                    {
                        push_entity_parts(
                            &mut mesh,
                            entity,
                            "drowned",
                            49,
                            false,
                            &map,
                            &outer,
                            [255, 255, 255],
                            cos,
                            sin,
                            [light; 4],
                            [glow; 4],
                            None,
                        );
                    }
                    push_entity_equipment(
                        &mut mesh,
                        entity,
                        &entity.kind,
                        &map,
                        &base_parts,
                        cos,
                        sin,
                        [light; 4],
                        [glow; 4],
                    );
                }
            }
        } else {
            for part in entity_parts(&entity.kind) {
                let part_anim = entity_part_anim(&part);
                for face in FACES.iter() {
                    let mut corners = [[0.0f32; 3]; 4];
                    for index in 0..4 {
                        let corner = face.corners[index];
                        let lx = if corner[0] > 0.5 {
                            part.max[0]
                        } else {
                            part.min[0]
                        };
                        let ly = if corner[1] > 0.5 {
                            part.max[1]
                        } else {
                            part.min[1]
                        };
                        let lz = if corner[2] > 0.5 {
                            part.max[2]
                        } else {
                            part.min[2]
                        };
                        corners[index] = [
                            entity.x + lx * cos - lz * sin,
                            entity.y + ly,
                            entity.z + lx * sin + lz * cos,
                        ];
                        track(corners[index][1], &mut mesh);
                    }
                    let color = shaded(part.color, face.shade, 255);
                    push_quad_lit(
                        &mut mesh.opaque,
                        corners,
                        [color; 4],
                        mapping.map_or(WHITE_QUAD, |map| map.white_quad()),
                        false,
                        part_anim,
                        [light; 4],
                        [glow; 4],
                    );
                }
            }
        }
    }
    if entity_debug {
        eprintln!(
            "MESH_ENTITY_DONE chunk={},{} entities={} verts_before={} verts_after={}",
            origin_x,
            origin_z,
            center.entities().len(),
            entity_verts_before,
            mesh.opaque.vertices.len() + mesh.translucent.vertices.len()
        );
    }
    if !mesh.bounds_min[1].is_finite() {
        mesh.bounds_min[1] = 0.0;
        mesh.bounds_max[1] = 0.0;
    }
    mesh
}

fn lod_tile_neighbor<'a>(
    neighbors: &'a [Option<&'a LodTile>; 9],
    dx: i32,
    dz: i32,
) -> Option<&'a LodTile> {
    if !(-1..=1).contains(&dx) || !(-1..=1).contains(&dz) || (dx == 0 && dz == 0) {
        return None;
    }
    neighbors[((dz + 1) * 3 + (dx + 1)) as usize]
}

fn lod_column_height(
    center: &LodTile,
    neighbors: &[Option<&LodTile>; 9],
    ix: i32,
    iz: i32,
) -> Option<f32> {
    let n = center.cells as i32;
    let (dx, lx) = if ix < 0 {
        (-1, ix + n)
    } else if ix >= n {
        (1, ix - n)
    } else {
        (0, ix)
    };
    let (dz, lz) = if iz < 0 {
        (-1, iz + n)
    } else if iz >= n {
        (1, iz - n)
    } else {
        (0, iz)
    };
    if dx == 0 && dz == 0 {
        return center.column(ix, iz).map(|column| column.height);
    }
    let tile = lod_tile_neighbor(neighbors, dx, dz)?;
    if tile.cells != center.cells || (tile.cell_size - center.cell_size).abs() > 0.001 {
        return None;
    }
    tile.column(lx, lz).map(|column| column.height)
}

fn lod_cover_height(
    center: &LodTile,
    neighbors: &[Option<&LodTile>; 9],
    ix: i32,
    iz: i32,
) -> Option<f32> {
    let n = center.cells as i32;
    let (dx, lx) = if ix < 0 {
        (-1, ix + n)
    } else if ix >= n {
        (1, ix - n)
    } else {
        (0, ix)
    };
    let (dz, lz) = if iz < 0 {
        (-1, iz + n)
    } else if iz >= n {
        (1, iz - n)
    } else {
        (0, iz)
    };
    let column = if dx == 0 && dz == 0 {
        center.column(ix, iz)
    } else {
        let tile = lod_tile_neighbor(neighbors, dx, dz)?;
        if tile.cells != center.cells || (tile.cell_size - center.cell_size).abs() > 0.001 {
            return None;
        }
        tile.column(lx, lz)
    }?;
    if column.has_cover() {
        Some(column.cover_top)
    } else {
        Some(f32::NEG_INFINITY)
    }
}

fn lod_tile_glow(block: &VoxelBlock) -> f32 {
    if block.fluid == VoxelFluid::Lava {
        1.0
    } else {
        block.emission as f32 / 15.0
    }
}

struct LodColumnSide<'a> {
    block: &'a VoxelBlock,
    x0: f32,
    x1: f32,
    z0: f32,
    z1: f32,
    low: f32,
    high: f32,
    face: usize,
    shade: f32,
    alpha: u8,
    mapping: Option<AtlasMapping>,
}

fn push_lod_column_side(mesh: &mut GpuChunkMesh, side: &LodColumnSide) {
    let LodColumnSide {
        block,
        x0,
        x1,
        z0,
        z1,
        low,
        high,
        face,
        shade,
        alpha,
        mapping,
    } = *side;
    if high <= low {
        return;
    }
    let water = block.fluid == VoxelFluid::Water;
    let (textured, uvs) = if water {
        (
            false,
            mapping
                .map(|value| value.white_quad())
                .unwrap_or(WHITE_QUAD),
        )
    } else {
        tile_uvs(block, face, mapping)
    };
    let base = if water {
        [52, 104, 220]
    } else if textured {
        block.tint
    } else {
        block.color
    };
    let color = shaded(base, shade, alpha);
    let corners = match face {
        0 => [[x1, low, z1], [x1, low, z0], [x1, high, z0], [x1, high, z1]],
        1 => [[x0, low, z0], [x0, low, z1], [x0, high, z1], [x0, high, z0]],
        4 => [[x0, low, z1], [x1, low, z1], [x1, high, z1], [x0, high, z1]],
        _ => [[x1, low, z0], [x0, low, z0], [x0, high, z0], [x1, high, z0]],
    };
    let glow = lod_tile_glow(block);
    if block.fluid == VoxelFluid::Water {
        push_quad(
            &mut mesh.translucent,
            corners,
            [color; 4],
            uvs,
            false,
            2.0,
            1.0,
            glow,
        );
    } else {
        push_quad(
            &mut mesh.opaque,
            corners,
            [color; 4],
            uvs,
            false,
            0.0,
            1.0,
            glow,
        );
    }
    mesh.bounds_min[1] = mesh.bounds_min[1].min(low);
    mesh.bounds_max[1] = mesh.bounds_max[1].max(high);
}

fn far_block_rgb(block: &VoxelBlock) -> [u8; 3] {
    if block.fluid == VoxelFluid::Water {
        return block.tint;
    }
    match block.tint_kind {
        1 | 2 | 12 => [
            (block.top_tint[0] as u16 * 198 / 255) as u8,
            (block.top_tint[1] as u16 * 198 / 255) as u8,
            (block.top_tint[2] as u16 * 198 / 255) as u8,
        ],
        3 | 7 => [
            (block.top_tint[0] as u16 * 160 / 255) as u8,
            (block.top_tint[1] as u16 * 160 / 255) as u8,
            (block.top_tint[2] as u16 * 160 / 255) as u8,
        ],
        4 | 5 => [
            (block.top_tint[0] as u16 * 184 / 255) as u8,
            (block.top_tint[1] as u16 * 184 / 255) as u8,
            (block.top_tint[2] as u16 * 184 / 255) as u8,
        ],
        _ => block.color,
    }
}

fn push_far_water_quad(
    mesh: &mut GpuChunkMesh,
    corners: [[f32; 3]; 4],
    colors: [[u8; 4]; 4],
    uvs: [[f32; 2]; 4],
) {
    let base = mesh.translucent.vertices.len() as u32;
    for index in 0..4 {
        mesh.translucent.vertices.push(Vertex {
            position: corners[index],
            color: colors[index],
            uv: uvs[index],
            anim: 2.0,
            light: 1.0,
            glow: 0.0,
            anim_pivot: [4.0, 0.0, 1.0],
            anim_parent: [1.0, 0.0, 0.0],
            anim_entity: [0.0; 4],
            anim_params: [0.0; 4],
        });
    }
    mesh.translucent.indices.extend_from_slice(&[
        base,
        base + 1,
        base + 2,
        base,
        base + 2,
        base + 3,
    ]);
    for corner in corners {
        mesh.bounds_min[1] = mesh.bounds_min[1].min(corner[1] - 0.42);
        mesh.bounds_max[1] = mesh.bounds_max[1].max(corner[1] + 0.42);
    }
}

fn mesh_gpu_lod_far(
    center: &LodTile,
    neighbors: &[Option<&LodTile>; 9],
    mapping: Option<AtlasMapping>,
    max_y: Option<i32>,
) -> GpuChunkMesh {
    let extent = center.cells as f32 * center.cell_size;
    let mut mesh = GpuChunkMesh {
        origin: [center.origin_x as f64, 0.0, center.origin_z as f64],
        bounds_min: [0.0, f32::INFINITY, 0.0],
        bounds_max: [extent, f32::NEG_INFINITY, extent],
        opaque: GpuMesh::default(),
        translucent: GpuMesh::default(),
        has_entities: false,
    };
    let top_limit = max_y.map(|limit| limit as f32 + 1.0);
    let size = center.cell_size;
    let white = mapping
        .map(|value| value.white_quad())
        .unwrap_or(WHITE_QUAD);
    let edges: [(i32, i32, f32, usize); 4] = [
        (1, 0, 0.86, 0),
        (-1, 0, 0.78, 1),
        (0, 1, 0.82, 4),
        (0, -1, 0.74, 5),
    ];
    for iz in 0..center.cells {
        for ix in 0..center.cells {
            let Some(column) = center.column(ix as i32, iz as i32) else {
                continue;
            };
            if !column.height.is_finite() || column.block.air {
                continue;
            }
            let if_let_guard = top_limit.is_some_and(|limit| column.height > limit);
            if if_let_guard {
                continue;
            }
            let height = column.height;
            let x0 = ix as f32 * size;
            let z0 = iz as f32 * size;
            let x1 = x0 + size;
            let z1 = z0 + size;
            let water = column.block.fluid == VoxelFluid::Water;
            if water {
                let fluid_uvs = if let Some(value) = mapping
                    && column.block.fluid_tile != 0
                {
                    value.tile_uv(column.block.fluid_tile)
                } else {
                    white
                };
                let tint = if mapping.is_some() && column.block.fluid_tile != 0 {
                    column.block.top_tint
                } else {
                    far_block_rgb(&column.block)
                };
                let color = shaded(tint, 1.0, 176);
                let color4 = [color[0], color[1], color[2], 176];
                let n = if size <= 2.0 {
                    (size as usize).max(1)
                } else if size <= 8.0 {
                    2
                } else {
                    1
                };
                for sz in 0..n {
                    for sx in 0..n {
                        let u0 = sx as f32 / n as f32;
                        let u1 = (sx + 1) as f32 / n as f32;
                        let v0 = sz as f32 / n as f32;
                        let v1 = (sz + 1) as f32 / n as f32;
                        let corners = [
                            [x0 + (x1 - x0) * u0, height, z0 + (z1 - z0) * v1],
                            [x0 + (x1 - x0) * u1, height, z0 + (z1 - z0) * v1],
                            [x0 + (x1 - x0) * u1, height, z0 + (z1 - z0) * v0],
                            [x0 + (x1 - x0) * u0, height, z0 + (z1 - z0) * v0],
                        ];
                        push_far_water_quad(&mut mesh, corners, [color4; 4], fluid_uvs);
                    }
                }
                continue;
            }
            let heights = [
                if column.corner_heights[3].is_finite() {
                    column.corner_heights[3]
                } else {
                    height
                },
                if column.corner_heights[2].is_finite() {
                    column.corner_heights[2]
                } else {
                    height
                },
                if column.corner_heights[1].is_finite() {
                    column.corner_heights[1]
                } else {
                    height
                },
                if column.corner_heights[0].is_finite() {
                    column.corner_heights[0]
                } else {
                    height
                },
            ];
            let brightness = 0.94f32;
            let (textured, top_uvs) = tile_uvs(&column.block, 2, mapping);
            if !textured {
                let flat = far_block_rgb(&column.block);
                let mut colors = [[0u8; 4]; 4];
                for index in 0..4 {
                    let color = column.corner_colors[index];
                    let base = if color == [0, 0, 0] { flat } else { color };
                    colors[index] = shaded(base, brightness, 255);
                }
                let corners = [
                    [x0, heights[0], z1],
                    [x1, heights[1], z1],
                    [x1, heights[2], z0],
                    [x0, heights[3], z0],
                ];
                push_quad(
                    &mut mesh.opaque,
                    corners,
                    colors,
                    white,
                    false,
                    0.0,
                    1.0,
                    lod_tile_glow(&column.block),
                );
                for corner in corners {
                    mesh.bounds_min[1] = mesh.bounds_min[1].min(corner[1]);
                    mesh.bounds_max[1] = mesh.bounds_max[1].max(corner[1]);
                }
            } else {
                let corners = [
                    [x0, heights[0], z1],
                    [x1, heights[1], z1],
                    [x1, heights[2], z0],
                    [x0, heights[3], z0],
                ];
                for corner in corners {
                    mesh.bounds_min[1] = mesh.bounds_min[1].min(corner[1]);
                    mesh.bounds_max[1] = mesh.bounds_max[1].max(corner[1]);
                }
                let mut tints = [[255u8; 3]; 4];
                for index in 0..4 {
                    let color = column.corner_colors[index];
                    if color != [0, 0, 0] {
                        tints[index] = color;
                    }
                }
                let n = if size <= 2.0 {
                    (size as usize).max(1)
                } else if size <= 8.0 {
                    2
                } else {
                    1
                };
                let h_z0x0 = heights[3];
                let h_z0x1 = heights[2];
                let h_z1x0 = heights[0];
                let h_z1x1 = heights[1];
                let t_z0x0 = tints[0];
                let t_z0x1 = tints[1];
                let t_z1x0 = tints[3];
                let t_z1x1 = tints[2];
                let edge = |a: f32, b: f32, f: f32| a + (b - a) * f;
                let lerp3 = |a: [u8; 3], b: [u8; 3], f: f32| -> [u8; 3] {
                    [
                        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * f) as u8,
                        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * f) as u8,
                        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * f) as u8,
                    ]
                };
                for sz in 0..n {
                    for sx in 0..n {
                        let u0 = sx as f32 / n as f32;
                        let u1 = (sx + 1) as f32 / n as f32;
                        let v0 = sz as f32 / n as f32;
                        let v1 = (sz + 1) as f32 / n as f32;
                        let pos = |u: f32, v: f32| -> [f32; 3] {
                            let h_z0 = edge(h_z0x0, h_z0x1, u);
                            let h_z1 = edge(h_z1x0, h_z1x1, u);
                            [x0 + (x1 - x0) * u, edge(h_z0, h_z1, v), z0 + (z1 - z0) * v]
                        };
                        let tint_at = |u: f32, v: f32| -> [u8; 3] {
                            let a = lerp3(t_z0x0, t_z0x1, u);
                            let b = lerp3(t_z1x0, t_z1x1, u);
                            lerp3(a, b, v)
                        };
                        let sub_corners = [pos(u0, v1), pos(u1, v1), pos(u1, v0), pos(u0, v0)];
                        let sub_colors = [
                            shaded(tint_at(u0, v1), brightness, 255),
                            shaded(tint_at(u1, v1), brightness, 255),
                            shaded(tint_at(u1, v0), brightness, 255),
                            shaded(tint_at(u0, v0), brightness, 255),
                        ];
                        push_quad(
                            &mut mesh.opaque,
                            sub_corners,
                            sub_colors,
                            top_uvs,
                            false,
                            0.0,
                            1.0,
                            lod_tile_glow(&column.block),
                        );
                    }
                }
            }
            if column.has_cover() {
                let low = column.cover_base.max(center.min_y as f32);
                let high = column.cover_top;
                let (cover_textured, cover_uvs) = tile_uvs(&column.cover, 2, mapping);
                let cover_base = if cover_textured {
                    column.cover.top_tint
                } else {
                    far_block_rgb(&column.cover)
                };
                let cover_color = shaded(cover_base, brightness, 255);
                let cover_corners = [
                    [x0, high, z1],
                    [x1, high, z1],
                    [x1, high, z0],
                    [x0, high, z0],
                ];
                push_quad(
                    &mut mesh.opaque,
                    cover_corners,
                    [cover_color; 4],
                    if cover_textured { cover_uvs } else { white },
                    false,
                    0.0,
                    1.0,
                    lod_tile_glow(&column.cover),
                );
                for (dx, dz, shade, face) in edges {
                    let neighbor_top =
                        lod_cover_height(center, neighbors, ix as i32 + dx, iz as i32 + dz);
                    if let Some(top) = neighbor_top
                        && top >= high - 0.01
                    {
                        continue;
                    }
                    let cover_low = match neighbor_top {
                        Some(top) if top > low => top,
                        _ => low,
                    };
                    if high <= cover_low {
                        continue;
                    }
                    let side_corners = match (dx, dz) {
                        (1, 0) => [
                            [x1, cover_low, z1],
                            [x1, cover_low, z0],
                            [x1, high, z0],
                            [x1, high, z1],
                        ],
                        (-1, 0) => [
                            [x0, cover_low, z0],
                            [x0, cover_low, z1],
                            [x0, high, z1],
                            [x0, high, z0],
                        ],
                        (0, 1) => [
                            [x0, cover_low, z1],
                            [x1, cover_low, z1],
                            [x1, high, z1],
                            [x0, high, z1],
                        ],
                        _ => [
                            [x1, cover_low, z0],
                            [x0, cover_low, z0],
                            [x0, high, z0],
                            [x1, high, z0],
                        ],
                    };
                    let side_color = shaded(cover_base, shade, 255);
                    let (_, side_uvs) = tile_uvs(&column.cover, face, mapping);
                    push_quad(
                        &mut mesh.opaque,
                        side_corners,
                        [side_color; 4],
                        if cover_textured { side_uvs } else { white },
                        false,
                        0.0,
                        1.0,
                        lod_tile_glow(&column.cover),
                    );
                }
                mesh.bounds_min[1] = mesh.bounds_min[1].min(low);
                mesh.bounds_max[1] = mesh.bounds_max[1].max(high);
            }
        }
    }
    if !mesh.bounds_min[1].is_finite() {
        mesh.bounds_min[1] = 0.0;
        mesh.bounds_max[1] = 0.0;
    }
    mesh
}

pub fn mesh_gpu_lod_tile(
    center: &LodTile,
    neighbors: &[Option<&LodTile>; 9],
    mapping: Option<AtlasMapping>,
    max_y: Option<i32>,
) -> GpuChunkMesh {
    if center.cell_size > 1.5 {
        return mesh_gpu_lod_far(center, neighbors, mapping, max_y);
    }
    let extent = center.cells as f32 * center.cell_size;
    let mut mesh = GpuChunkMesh {
        origin: [center.origin_x as f64, 0.0, center.origin_z as f64],
        bounds_min: [0.0, f32::INFINITY, 0.0],
        bounds_max: [extent, f32::NEG_INFINITY, extent],
        opaque: GpuMesh::default(),
        translucent: GpuMesh::default(),
        has_entities: false,
    };
    let light_dir = [0.45f32, 0.8, 0.35];
    let light_len =
        (light_dir[0] * light_dir[0] + light_dir[1] * light_dir[1] + light_dir[2] * light_dir[2])
            .sqrt();
    let top_limit = max_y.map(|limit| limit as f32 + 1.0);
    let size = center.cell_size;
    for iz in 0..center.cells {
        for ix in 0..center.cells {
            let Some(column) = center.column(ix as i32, iz as i32) else {
                continue;
            };
            if !column.height.is_finite() || column.block.air {
                continue;
            }
            if let Some(limit) = top_limit
                && column.height > limit
            {
                continue;
            }
            let height = column.height;
            let x0 = ix as f32 * size;
            let z0 = iz as f32 * size;
            let x1 = x0 + size;
            let z1 = z0 + size;
            let left =
                lod_column_height(center, neighbors, ix as i32 - 1, iz as i32).unwrap_or(height);
            let right =
                lod_column_height(center, neighbors, ix as i32 + 1, iz as i32).unwrap_or(height);
            let front =
                lod_column_height(center, neighbors, ix as i32, iz as i32 - 1).unwrap_or(height);
            let back =
                lod_column_height(center, neighbors, ix as i32, iz as i32 + 1).unwrap_or(height);
            let mut normal = [
                -(right - left) / (size * 2.0),
                1.0,
                -(back - front) / (size * 2.0),
            ];
            let normal_len =
                (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
            normal = [
                normal[0] / normal_len,
                normal[1] / normal_len,
                normal[2] / normal_len,
            ];
            let dot =
                (normal[0] * light_dir[0] + normal[1] * light_dir[1] + normal[2] * light_dir[2])
                    / light_len;
            let brightness = (0.72 + 0.38 * dot.max(0.0)).clamp(0.66, 1.08);
            let water = column.block.fluid == VoxelFluid::Water;
            let alpha = if water { 176 } else { 255 };
            let (top_textured, top_uvs) = if water {
                match mapping {
                    Some(value) if column.block.fluid_tile != 0 => {
                        (true, value.tile_uv(column.block.fluid_tile))
                    }
                    Some(value) => (false, value.white_quad()),
                    None => (false, WHITE_QUAD),
                }
            } else {
                tile_uvs(&column.block, 2, mapping)
            };
            let base = if top_textured {
                column.block.top_tint
            } else if water {
                [52, 104, 220]
            } else {
                column.block.color
            };
            let top_color = shaded(base, brightness, alpha);
            let corners = [
                [x0, height, z1],
                [x1, height, z1],
                [x1, height, z0],
                [x0, height, z0],
            ];
            let glow = lod_tile_glow(&column.block);
            if water {
                push_quad(
                    &mut mesh.translucent,
                    corners,
                    [top_color; 4],
                    top_uvs,
                    false,
                    2.0,
                    1.0,
                    glow,
                );
            } else {
                push_quad(
                    &mut mesh.opaque,
                    corners,
                    [top_color; 4],
                    top_uvs,
                    false,
                    0.0,
                    1.0,
                    glow,
                );
            }
            mesh.bounds_min[1] = mesh.bounds_min[1].min(height);
            mesh.bounds_max[1] = mesh.bounds_max[1].max(height);
            let low_skirt = (height - 24.0).max(center.min_y as f32);
            let edges: [(i32, i32, f32, usize); 4] = [
                (1, 0, 0.86, 0),
                (-1, 0, 0.78, 1),
                (0, 1, 0.82, 4),
                (0, -1, 0.74, 5),
            ];
            for (dx, dz, shade, face) in edges {
                let neighbor = lod_column_height(center, neighbors, ix as i32 + dx, iz as i32 + dz);
                let low = match neighbor {
                    Some(value) if value < height => value,
                    Some(_) => continue,
                    None => {
                        if water {
                            continue;
                        }
                        low_skirt
                    }
                };
                push_lod_column_side(
                    &mut mesh,
                    &LodColumnSide {
                        block: &column.block,
                        x0,
                        x1,
                        z0,
                        z1,
                        low,
                        high: height,
                        face,
                        shade,
                        alpha,
                        mapping,
                    },
                );
            }
            if column.has_cover() {
                let low = column.cover_base.max(center.min_y as f32);
                let high = column.cover_top;
                let (cover_textured, cover_uvs) = tile_uvs(&column.cover, 2, mapping);
                let cover_base = if cover_textured {
                    column.cover.top_tint
                } else {
                    column.cover.color
                };
                let cover_color = shaded(cover_base, brightness, 255);
                let cover_corners = [
                    [x0, high, z1],
                    [x1, high, z1],
                    [x1, high, z0],
                    [x0, high, z0],
                ];
                push_quad(
                    &mut mesh.opaque,
                    cover_corners,
                    [cover_color; 4],
                    cover_uvs,
                    false,
                    0.0,
                    1.0,
                    lod_tile_glow(&column.cover),
                );
                for (dx, dz, shade, face) in edges {
                    let neighbor_top =
                        lod_cover_height(center, neighbors, ix as i32 + dx, iz as i32 + dz);
                    if let Some(top) = neighbor_top
                        && top >= high - 0.01
                    {
                        continue;
                    }
                    let cover_low = match neighbor_top {
                        Some(top) if top > low => top,
                        _ => low,
                    };
                    push_lod_column_side(
                        &mut mesh,
                        &LodColumnSide {
                            block: &column.cover,
                            x0,
                            x1,
                            z0,
                            z1,
                            low: cover_low,
                            high,
                            face,
                            shade,
                            alpha: 255,
                            mapping,
                        },
                    );
                }
                mesh.bounds_min[1] = mesh.bounds_min[1].min(low);
                mesh.bounds_max[1] = mesh.bounds_max[1].max(high);
            }
        }
    }
    if !mesh.bounds_min[1].is_finite() {
        mesh.bounds_min[1] = 0.0;
        mesh.bounds_max[1] = 0.0;
    }
    mesh
}

pub fn mesh_gpu_lod(center: &dyn VoxelSource) -> GpuChunkMesh {
    let sources: [Option<&dyn VoxelSource>; 9] =
        [None, None, None, None, Some(center), None, None, None, None];
    mesh_gpu_lod_with(&sources, None, None)
}

pub fn mesh_gpu_lod_with(
    sources: &[Option<&dyn VoxelSource>; 9],
    mapping: Option<AtlasMapping>,
    max_y: Option<i32>,
) -> GpuChunkMesh {
    let Some(center) = sources[4] else {
        return GpuChunkMesh::default();
    };
    let (origin_x, origin_z) = center.chunk_origin();
    let min_y = center.min_y();
    let height = center.height().max(0);
    let max_exclusive = min_y.saturating_add(height);
    let top_limit = match max_y {
        Some(limit) => limit.saturating_add(1).clamp(min_y, max_exclusive),
        None => max_exclusive,
    };
    const CELLS: usize = 16;
    const CELL_SIZE: f32 = 1.0;
    const TILE: f32 = 16.0;
    let mut heights = [[f32::NAN; CELLS]; CELLS];
    let mut blocks = [[VoxelBlock::air(); CELLS]; CELLS];
    let mut block_ys = [[min_y; CELLS]; CELLS];
    for (iz, height_row) in heights.iter_mut().enumerate() {
        for (ix, height_cell) in height_row.iter_mut().enumerate() {
            let sx = ix as i32;
            let sz = iz as i32;
            for y in (min_y..top_limit).rev() {
                if let Some(block) = center.voxel(sx, y, sz)
                    && !block.air
                    && (block.full_cube
                        || block.cactus
                        || block.fluid != VoxelFluid::None
                        || block.model_id != 0)
                {
                    *height_cell = y as f32
                        + if block.fluid == VoxelFluid::Water {
                            8.0 / 9.0
                        } else {
                            1.0
                        };
                    blocks[iz][ix] = block;
                    block_ys[iz][ix] = y;
                    break;
                }
            }
        }
    }
    let sampler = Sampler {
        sources,
        min_y,
        max_y_exclusive: max_exclusive,
        limit_y: None,
    };
    for iz in 0..CELLS {
        for ix in 0..CELLS {
            let mut block = blocks[iz][ix];
            if !block.air {
                apply_blended_tint(&sampler, ix as i32, block_ys[iz][ix], iz as i32, &mut block);
                blocks[iz][ix] = block;
            }
        }
    }
    let neighbor_height = |ix: i32, iz: i32| -> Option<f32> {
        let (dx, cx) = if ix < 0 {
            (-1i32, ix + CELLS as i32)
        } else if ix >= CELLS as i32 {
            (1i32, ix - CELLS as i32)
        } else {
            (0i32, ix)
        };
        let (dz, cz) = if iz < 0 {
            (-1i32, iz + CELLS as i32)
        } else if iz >= CELLS as i32 {
            (1i32, iz - CELLS as i32)
        } else {
            (0i32, iz)
        };
        if dx == 0 && dz == 0 {
            let value = heights[iz as usize][ix as usize];
            return value.is_finite().then_some(value);
        }
        let source = sources[((dz + 1) * 3 + (dx + 1)) as usize]?;
        let sx = cx;
        let sz = cz;
        for y in (min_y..top_limit).rev() {
            if let Some(block) = source.voxel(sx, y, sz)
                && !block.air
                && (block.full_cube
                    || block.cactus
                    || block.fluid != VoxelFluid::None
                    || block.model_id != 0)
            {
                return Some(
                    y as f32
                        + if block.fluid == VoxelFluid::Water {
                            8.0 / 9.0
                        } else {
                            1.0
                        },
                );
            }
        }
        None
    };
    let mut mesh = GpuChunkMesh {
        origin: [origin_x as f64, 0.0, origin_z as f64],
        bounds_min: [0.0, f32::INFINITY, 0.0],
        bounds_max: [TILE, f32::NEG_INFINITY, TILE],
        opaque: GpuMesh::default(),
        translucent: GpuMesh::default(),
        has_entities: false,
    };
    let light_dir = [0.45f32, 0.8, 0.35];
    let light_len =
        (light_dir[0] * light_dir[0] + light_dir[1] * light_dir[1] + light_dir[2] * light_dir[2])
            .sqrt();
    for (iz, height_row) in heights.iter().enumerate() {
        for (ix, &height) in height_row.iter().enumerate() {
            if !height.is_finite() {
                continue;
            }
            let block = &blocks[iz][ix];
            let glow = if block.fluid == VoxelFluid::Lava {
                1.0
            } else {
                block.emission as f32 / 15.0
            };
            let water = block.fluid == VoxelFluid::Water;
            let alpha = if water { 176 } else { 255 };
            let (top_textured, top_uvs) = tile_uvs(block, 2, mapping);
            let x0 = ix as f32 * CELL_SIZE;
            let z0 = iz as f32 * CELL_SIZE;
            let x1 = x0 + CELL_SIZE;
            let z1 = z0 + CELL_SIZE;
            if !water {
                let left = neighbor_height(ix as i32 - 1, iz as i32).unwrap_or(height);
                let right = neighbor_height(ix as i32 + 1, iz as i32).unwrap_or(height);
                let front = neighbor_height(ix as i32, iz as i32 - 1).unwrap_or(height);
                let back = neighbor_height(ix as i32, iz as i32 + 1).unwrap_or(height);
                let mut normal = [
                    -(right - left) / (CELL_SIZE * 2.0),
                    1.0,
                    -(back - front) / (CELL_SIZE * 2.0),
                ];
                let normal_len =
                    (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
                normal = [
                    normal[0] / normal_len,
                    normal[1] / normal_len,
                    normal[2] / normal_len,
                ];
                let dot = (normal[0] * light_dir[0]
                    + normal[1] * light_dir[1]
                    + normal[2] * light_dir[2])
                    / light_len;
                let brightness = (0.72 + 0.38 * dot.max(0.0)).clamp(0.66, 1.08);
                let base = if top_textured {
                    block.top_tint
                } else {
                    block.color
                };
                let top_color = shaded(base, brightness, 255);
                let corners = [
                    [x0, height, z1],
                    [x1, height, z1],
                    [x1, height, z0],
                    [x0, height, z0],
                ];
                mesh.bounds_min[1] = mesh.bounds_min[1].min(height);
                mesh.bounds_max[1] = mesh.bounds_max[1].max(height);
                push_quad(
                    &mut mesh.opaque,
                    corners,
                    [top_color; 4],
                    top_uvs,
                    false,
                    0.0,
                    1.0,
                    glow,
                );
            } else {
                let base = if top_textured {
                    block.top_tint
                } else {
                    block.color
                };
                let color = shaded(base, 1.0, alpha);
                mesh.bounds_min[1] = mesh.bounds_min[1].min(height);
                mesh.bounds_max[1] = mesh.bounds_max[1].max(height);
                {
                    let grid_corners = [
                        [x0, height, z1],
                        [x1, height, z1],
                        [x1, height, z0],
                        [x0, height, z0],
                    ];
                    let shore = neighbor_height(ix as i32 - 1, iz as i32)
                        .map(|value| value < height - 0.05)
                        .unwrap_or(false) as u8 as f32
                        + neighbor_height(ix as i32 + 1, iz as i32)
                            .map(|value| value < height - 0.05)
                            .unwrap_or(false) as u8 as f32
                        + neighbor_height(ix as i32, iz as i32 - 1)
                            .map(|value| value < height - 0.05)
                            .unwrap_or(false) as u8 as f32
                        + neighbor_height(ix as i32, iz as i32 + 1)
                            .map(|value| value < height - 0.05)
                            .unwrap_or(false) as u8 as f32;
                    push_water_grid(
                        &mut mesh,
                        grid_corners,
                        color,
                        top_uvs,
                        1.0,
                        glow,
                        1.5,
                        (shore * 0.3).clamp(0.0, 1.0),
                        2,
                    );
                }
            }
            let edges: [(i32, i32, f32, usize); 4] = [
                (1, 0, 0.86, 0),
                (-1, 0, 0.78, 1),
                (0, 1, 0.82, 4),
                (0, -1, 0.74, 5),
            ];
            for (dx, dz, shade, face_index) in edges {
                let nx = ix as i32 + dx;
                let nz = iz as i32 + dz;
                if water && (nx < 0 || nx >= CELLS as i32 || nz < 0 || nz >= CELLS as i32) {
                    let sx = if nx < 0 {
                        -1
                    } else if nx >= CELLS as i32 {
                        1
                    } else {
                        0
                    };
                    let sz = if nz < 0 {
                        -1
                    } else if nz >= CELLS as i32 {
                        1
                    } else {
                        0
                    };
                    if sources[((sz + 1) * 3 + (sx + 1)) as usize].is_none() {
                        continue;
                    }
                }
                let neighbor = neighbor_height(nx, nz);
                let low = match neighbor {
                    Some(value) if value < height => value,
                    Some(_) => continue,
                    None => (height - 24.0).max(min_y as f32),
                };
                let (side_textured, side_uvs) = tile_uvs(block, face_index, mapping);
                let base = if side_textured {
                    block.tint
                } else {
                    block.color
                };
                let color = shaded(base, shade, alpha);
                let corners = match (dx, dz) {
                    (1, 0) => [
                        [x1, low, z1],
                        [x1, low, z0],
                        [x1, height, z0],
                        [x1, height, z1],
                    ],
                    (-1, 0) => [
                        [x0, low, z0],
                        [x0, low, z1],
                        [x0, height, z1],
                        [x0, height, z0],
                    ],
                    (0, 1) => [
                        [x0, low, z1],
                        [x1, low, z1],
                        [x1, height, z1],
                        [x0, height, z1],
                    ],
                    _ => [
                        [x1, low, z0],
                        [x0, low, z0],
                        [x0, height, z0],
                        [x1, height, z0],
                    ],
                };
                if water {
                    push_quad(
                        &mut mesh.translucent,
                        corners,
                        [color; 4],
                        side_uvs,
                        false,
                        2.0,
                        1.0,
                        glow,
                    );
                } else {
                    push_quad(
                        &mut mesh.opaque,
                        corners,
                        [color; 4],
                        side_uvs,
                        false,
                        0.0,
                        1.0,
                        glow,
                    );
                }
                mesh.bounds_min[1] = mesh.bounds_min[1].min(low);
            }
        }
    }
    if !mesh.bounds_min[1].is_finite() {
        mesh.bounds_min[1] = 0.0;
        mesh.bounds_max[1] = 0.0;
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcseedr_core::ModelQuad;

    struct Single {
        origin: (i64, i64),
        blocks: Vec<(i32, i32, i32, VoxelBlock)>,
    }

    impl VoxelSource for Single {
        fn chunk_origin(&self) -> (i64, i64) {
            self.origin
        }

        fn min_y(&self) -> i32 {
            0
        }

        fn height(&self) -> i32 {
            8
        }

        fn voxel(&self, local_x: i32, y: i32, local_z: i32) -> Option<VoxelBlock> {
            self.blocks
                .iter()
                .find(|(x, by, z, _)| *x == local_x && *by == y && *z == local_z)
                .map(|(_, _, _, block)| *block)
        }
    }

    fn stone() -> VoxelBlock {
        VoxelBlock::untextured([125, 125, 125], true, true, VoxelFluid::None)
    }

    fn water() -> VoxelBlock {
        VoxelBlock::untextured([52, 104, 220], false, false, VoxelFluid::Water)
    }

    fn plant() -> VoxelBlock {
        VoxelBlock {
            color: [0, 124, 0],
            air: false,
            opaque: false,
            full_cube: false,
            fluid: VoxelFluid::None,
            face_tiles: [0; 6],
            plant_tile: 12,
            tint: [255, 255, 255],
            top_tint: [255, 255, 255],
            cactus: false,
            model_id: 0,
            waterlogged: false,
            emission: 0,
            fluid_tile: 0,
            layer: 0,
            tint_kind: 0,
        }
    }

    fn water_vertices(mesh: &GpuChunkMesh) -> Vec<&Vertex> {
        mesh.translucent
            .vertices
            .iter()
            .filter(|vertex| (vertex.anim - 2.0).abs() < 0.01 && vertex.anim_pivot[2] == 1.0)
            .collect()
    }

    #[test]
    fn water_top_uses_jar_height_and_subdivided_grid() {
        let center = Single {
            origin: (0, 0),
            blocks: vec![(8, 1, 8, water())],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        let mesh = mesh_gpu_chunk(&sources, &GpuMeshOptions::default());
        let tops = water_vertices(&mesh);
        assert_eq!(tops.len(), 25);
        for vertex in tops {
            assert!((vertex.position[1] - (1.0 + 8.0 / 9.0)).abs() < 0.001);
            assert!(vertex.anim_pivot[0] > 0.0);
            assert!(vertex.anim_pivot[2] == 1.0);
        }
    }

    #[test]
    fn dry_stone_has_no_water_surface() {
        let center = Single {
            origin: (0, 0),
            blocks: vec![(8, 1, 8, stone())],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        let mesh = mesh_gpu_chunk(&sources, &GpuMeshOptions::default());
        assert!(water_vertices(&mesh).is_empty());
    }

    #[test]
    fn waterlogged_block_gets_top_only_water_surface() {
        let mut logged = plant();
        logged.waterlogged = true;
        logged.fluid = VoxelFluid::None;
        logged.fluid_tile = 1;
        logged.plant_tile = 0;
        let center = Single {
            origin: (0, 0),
            blocks: vec![(8, 1, 8, logged)],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        let mesh = mesh_gpu_chunk(&sources, &GpuMeshOptions::default());
        let tops = water_vertices(&mesh);
        assert_eq!(tops.len(), 25);
        for vertex in tops {
            assert!((vertex.position[1] - (1.0 + 8.0 / 9.0)).abs() < 0.001);
            assert!((vertex.anim_pivot[0] - 0.25).abs() < 0.001);
            assert!((vertex.anim_pivot[1] - 1.0).abs() < 0.001);
        }
    }

    #[test]
    fn water_heights_match_across_chunk_seam() {
        let west = Single {
            origin: (0, 0),
            blocks: vec![(15, 1, 8, water())],
        };
        let east = Single {
            origin: (16, 0),
            blocks: vec![(0, 1, 8, water())],
        };
        let west_sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&west),
            Some(&east),
            None,
            None,
            None,
        ];
        let east_sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&east),
            None,
            Some(&west),
            None,
            None,
        ];
        let west_mesh = mesh_gpu_chunk(&west_sources, &GpuMeshOptions::default());
        let east_mesh = mesh_gpu_chunk(&east_sources, &GpuMeshOptions::default());
        let seam_y = |mesh: &GpuChunkMesh| -> Vec<f32> {
            water_vertices(mesh)
                .into_iter()
                .filter(|vertex| (vertex.position[0] + mesh.origin[0] as f32 - 16.0).abs() < 0.001)
                .map(|vertex| vertex.position[1])
                .collect()
        };
        let west_heights = seam_y(&west_mesh);
        let east_heights = seam_y(&east_mesh);
        assert!(!west_heights.is_empty());
        assert_eq!(west_heights.len(), east_heights.len());
        for (a, b) in west_heights.iter().zip(east_heights.iter()) {
            assert!((a - b).abs() < 0.001);
        }
    }

    #[test]
    fn single_cube_is_indexed_and_culled_per_face() {
        let center = Single {
            origin: (0, 0),
            blocks: vec![(8, 1, 8, stone())],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        let mesh = mesh_gpu_chunk(&sources, &GpuMeshOptions::default());
        assert_eq!(mesh.opaque.triangle_count(), 12);
        assert_eq!(mesh.opaque.vertices.len(), 24);
        assert_eq!(mesh.opaque.indices.len(), 36);
        assert!(mesh.translucent.is_empty());
    }

    #[test]
    fn neighbor_chunk_hides_boundary_faces() {
        let center = Single {
            origin: (0, 0),
            blocks: vec![(15, 1, 8, stone())],
        };
        let east = Single {
            origin: (16, 0),
            blocks: vec![(0, 1, 8, stone())],
        };
        let alone: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        assert_eq!(
            mesh_gpu_chunk(&alone, &GpuMeshOptions::default())
                .opaque
                .triangle_count(),
            12
        );
        let joined: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            Some(&east),
            None,
            None,
            None,
        ];
        assert_eq!(
            mesh_gpu_chunk(&joined, &GpuMeshOptions::default())
                .opaque
                .triangle_count(),
            10
        );
    }

    #[test]
    fn cut_limit_emits_top_face_at_the_limit() {
        let center = Single {
            origin: (0, 0),
            blocks: vec![(4, 1, 4, stone()), (4, 2, 4, stone())],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        let full = mesh_gpu_chunk(&sources, &GpuMeshOptions::default());
        let cut = mesh_gpu_chunk(
            &sources,
            &GpuMeshOptions {
                max_y: Some(1),
                lod_step: 1,
                mapping: None,
                lighting: LightingMode::Simple,
                entity_variant: 0,
                model_version: None,
                anim_time: None,
            },
        );
        assert!(cut.opaque.triangle_count() > 0);
        assert!(cut.opaque.triangle_count() < full.opaque.triangle_count());
        assert!(cut.bounds_max[1] <= 2.0);
    }

    #[test]
    fn water_is_translucent_and_keeps_floor() {
        let center = Single {
            origin: (0, 0),
            blocks: vec![(2, 1, 2, stone()), (2, 2, 2, water())],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        let mesh = mesh_gpu_chunk(&sources, &GpuMeshOptions::default());
        assert!(!mesh.opaque.is_empty());
        assert_eq!(mesh.translucent.triangle_count(), 40);
        assert!(mesh.translucent.vertices.iter().all(|v| v.color[3] == 176));
    }

    #[test]
    fn water_surface_matches_across_chunk_borders() {
        let west = Single {
            origin: (0, 0),
            blocks: (0..16)
                .flat_map(|z| [(15, 2, z, water()), (14, 2, z, water())])
                .collect(),
        };
        let east = Single {
            origin: (16, 0),
            blocks: (0..16)
                .flat_map(|z| [(0, 2, z, water()), (1, 2, z, water())])
                .collect(),
        };
        let west_sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&west),
            Some(&east),
            None,
            None,
            None,
        ];
        let east_sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            Some(&west),
            Some(&east),
            None,
            None,
            None,
            None,
        ];
        let west_mesh = mesh_gpu_chunk(&west_sources, &GpuMeshOptions::default());
        let east_mesh = mesh_gpu_chunk(&east_sources, &GpuMeshOptions::default());
        let top = 2.0 + 8.0 / 9.0;
        let mut matched = 0usize;
        for west_vertex in &west_mesh.translucent.vertices {
            if (west_vertex.position[1] - top).abs() > 1e-4 || west_vertex.color[0] != 52 {
                continue;
            }
            let world_x = west_vertex.position[0] + west_mesh.origin[0] as f32;
            let world_z = west_vertex.position[2] + west_mesh.origin[2] as f32;
            if (world_x - 16.0).abs() > 1e-4 {
                continue;
            }
            let east_vertex = east_mesh.translucent.vertices.iter().find(|vertex| {
                (vertex.position[1] - top).abs() < 1e-4
                    && vertex.color[0] == 52
                    && (vertex.position[0] + east_mesh.origin[0] as f32 - world_x).abs() < 1e-4
                    && (vertex.position[2] + east_mesh.origin[2] as f32 - world_z).abs() < 1e-4
            });
            let east_vertex = east_vertex.expect("border water vertex");
            assert_eq!(west_vertex.color, east_vertex.color);
            assert_eq!(west_vertex.uv, east_vertex.uv);
            assert!((west_vertex.light - east_vertex.light).abs() < 1e-4);
            assert!((west_vertex.glow - east_vertex.glow).abs() < 1e-4);
            matched += 1;
        }
        assert!(matched >= 4);
        for mesh in [&west_mesh, &east_mesh] {
            for vertex in &mesh.translucent.vertices {
                assert!((vertex.light - 1.0).abs() < 1e-4);
                assert!(vertex.glow.abs() < 1e-4);
            }
        }
    }

    #[test]
    fn lod_and_full_water_meet_across_chunk_borders() {
        let west = Single {
            origin: (0, 0),
            blocks: (0..16)
                .flat_map(|z| [(15, 2, z, water()), (14, 2, z, water())])
                .collect(),
        };
        let east = Single {
            origin: (16, 0),
            blocks: (0..16)
                .flat_map(|z| [(0, 2, z, water()), (1, 2, z, water())])
                .collect(),
        };
        let west_sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&west),
            Some(&east),
            None,
            None,
            None,
        ];
        let east_sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            Some(&west),
            Some(&east),
            None,
            None,
            None,
            None,
        ];
        let full = mesh_gpu_chunk(&west_sources, &GpuMeshOptions::default());
        let lod = mesh_gpu_lod_with(&east_sources, None, None);
        let top = 2.0 + 8.0 / 9.0;
        let full_border: Vec<_> = full
            .translucent
            .vertices
            .iter()
            .filter(|vertex| {
                (vertex.position[0] - 16.0).abs() < 1e-4 && (vertex.position[1] - top).abs() < 1e-4
            })
            .collect();
        let lod_border: Vec<_> = lod
            .translucent
            .vertices
            .iter()
            .filter(|vertex| {
                vertex.position[0].abs() < 1e-4 && (vertex.position[1] - top).abs() < 1e-4
            })
            .collect();
        assert_eq!(full_border.len(), 80);
        assert_eq!(lod_border.len(), 48);
    }

    #[test]
    fn water_skips_side_faces_against_unloaded_chunk() {
        let center = Single {
            origin: (0, 0),
            blocks: vec![(15, 2, 8, water())],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        let top = 2.0 + 8.0 / 9.0;
        let full = mesh_gpu_chunk(&sources, &GpuMeshOptions::default());
        let lod = mesh_gpu_lod_with(&sources, None, None);
        assert_eq!(full.translucent.triangle_count(), 40);
        assert_eq!(lod.translucent.triangle_count(), 14);
        for mesh in [&full, &lod] {
            assert!(
                mesh.translucent
                    .vertices
                    .iter()
                    .any(|vertex| (vertex.position[1] - top).abs() < 1e-4)
            );
        }
    }

    #[test]
    fn water_surface_covers_water_plants() {
        let mut water_blocks = Vec::new();
        let mut plant_blocks = Vec::new();
        for z in 7..=9 {
            for x in 7..=9 {
                let block = water();
                water_blocks.push((x, 1, z, block));
                if x == 8 && z == 8 {
                    plant_blocks.push((
                        x,
                        1,
                        z,
                        VoxelBlock {
                            fluid: VoxelFluid::Water,
                            plant_tile: 12,
                            ..block
                        },
                    ));
                } else {
                    plant_blocks.push((x, 1, z, block));
                }
            }
        }
        let plain = Single {
            origin: (0, 0),
            blocks: water_blocks,
        };
        let planted = Single {
            origin: (0, 0),
            blocks: plant_blocks,
        };
        let plain_sources: [Option<&dyn VoxelSource>; 9] =
            [None, None, None, None, Some(&plain), None, None, None, None];
        let planted_sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&planted),
            None,
            None,
            None,
            None,
        ];
        let plain_mesh = mesh_gpu_chunk(&plain_sources, &GpuMeshOptions::default());
        let planted_mesh = mesh_gpu_chunk(&planted_sources, &GpuMeshOptions::default());
        assert!(plain_mesh.opaque.is_empty());
        assert!(!planted_mesh.opaque.is_empty());
        assert_eq!(
            planted_mesh.translucent.vertices.len(),
            plain_mesh.translucent.vertices.len()
        );
        assert_eq!(
            planted_mesh.translucent.triangle_count(),
            plain_mesh.translucent.triangle_count()
        );
        let top = 1.0 + 8.0 / 9.0;
        let top_faces = planted_mesh
            .translucent
            .vertices
            .iter()
            .filter(|vertex| (vertex.position[1] - top).abs() < 1e-4)
            .count();
        assert!(top_faces >= 9 * 4);
    }

    #[test]
    fn end_portal_layer_avoids_entity_animation_codes() {
        let portal = VoxelBlock {
            color: [20, 5, 35],
            air: false,
            opaque: false,
            full_cube: false,
            fluid: VoxelFluid::None,
            face_tiles: [0; 6],
            plant_tile: 0,
            tint: [255, 255, 255],
            top_tint: [255, 255, 255],
            cactus: false,
            model_id: 0,
            waterlogged: false,
            emission: 15,
            fluid_tile: 0,
            layer: 1,
            tint_kind: 0,
        };
        let center = Single {
            origin: (0, 0),
            blocks: vec![(4, 3, 4, portal)],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        let mesh = mesh_gpu_chunk(&sources, &GpuMeshOptions::default());
        assert!(mesh.opaque.is_empty());
        assert_eq!(mesh.translucent.vertices.len(), 8);
        for vertex in &mesh.translucent.vertices {
            assert!((vertex.anim - 50.0).abs() < 1e-4);
            assert!((vertex.position[1] - 3.75).abs() < 1e-4);
        }
    }

    #[test]
    fn portal_room_lava_surface_is_flat_and_below_floor() {
        let mut blocks = Vec::new();
        let lava = VoxelBlock::untextured([255, 120, 40], false, false, VoxelFluid::Lava);
        for x in 4..7 {
            for z in 4..7 {
                blocks.push((x, 1, z, lava));
            }
        }
        let center = Single {
            origin: (0, 0),
            blocks,
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        let mesh = mesh_gpu_chunk(&sources, &GpuMeshOptions::default());
        assert!(mesh.translucent.is_empty());
        let expected_top = 1.0 + 8.0 / 9.0;
        let mut top_vertices = 0usize;
        for vertex in &mesh.opaque.vertices {
            let y = vertex.position[1];
            assert!((y - 1.0).abs() < 1e-4 || (y - expected_top).abs() < 1e-4);
            if (y - expected_top).abs() < 1e-4 {
                top_vertices += 1;
                assert!(vertex.position[0] >= 4.0 && vertex.position[0] <= 7.0);
                assert!(vertex.position[2] >= 4.0 && vertex.position[2] <= 7.0);
                assert!(vertex.uv[0].is_finite() && vertex.uv[1].is_finite());
            }
        }
        assert!(top_vertices > 0);
        assert!(mesh.bounds_max[1] <= expected_top + 1e-4);
        let top_face_vertices: Vec<_> = mesh
            .opaque
            .vertices
            .iter()
            .filter(|vertex| {
                (vertex.position[1] - expected_top).abs() < 1e-4
                    && vertex.position[0] > 4.0
                    && vertex.position[0] < 7.0
                    && vertex.position[2] > 4.0
                    && vertex.position[2] < 7.0
            })
            .collect();
        assert!(!top_face_vertices.is_empty());
    }

    #[test]
    fn cross_plant_emits_two_double_sided_planes() {
        let center = Single {
            origin: (0, 0),
            blocks: vec![(5, 1, 5, plant())],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        let mesh = mesh_gpu_chunk(&sources, &GpuMeshOptions::default());
        assert_eq!(mesh.opaque.triangle_count(), 8);
        assert_eq!(mesh.opaque.vertices.len(), 16);
        assert!(mesh.translucent.is_empty());
    }

    fn cactus() -> VoxelBlock {
        VoxelBlock {
            color: [89, 130, 45],
            air: false,
            opaque: false,
            full_cube: false,
            fluid: VoxelFluid::None,
            face_tiles: [2, 2, 1, 3, 2, 2],
            plant_tile: 0,
            tint: [255, 255, 255],
            top_tint: [255, 255, 255],
            cactus: true,
            model_id: 1,
            waterlogged: false,
            emission: 0,
            fluid_tile: 0,
            layer: 0,
            tint_kind: 0,
        }
    }

    struct TintSource {
        origin: (i64, i64),
        color: [u8; 3],
    }

    impl VoxelSource for TintSource {
        fn chunk_origin(&self) -> (i64, i64) {
            self.origin
        }

        fn min_y(&self) -> i32 {
            0
        }

        fn height(&self) -> i32 {
            64
        }

        fn voxel(&self, local_x: i32, y: i32, local_z: i32) -> Option<VoxelBlock> {
            let _ = (local_x, y, local_z);
            None
        }

        fn biome_tint(&self, local_x: i32, y: i32, local_z: i32, kind: u8) -> Option<[u8; 3]> {
            let _ = (local_x, y, local_z);
            (kind == 1).then_some(self.color)
        }
    }

    #[test]
    fn biome_grass_tint_blends_five_by_five_around_border() {
        let west = TintSource {
            origin: (-16, 0),
            color: [10, 20, 30],
        };
        let center = TintSource {
            origin: (0, 0),
            color: [200, 100, 50],
        };
        let east = TintSource {
            origin: (16, 0),
            color: [50, 200, 100],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            Some(&west),
            Some(&center),
            Some(&east),
            None,
            None,
            None,
        ];
        let sampler = Sampler {
            sources: &sources,
            min_y: 0,
            max_y_exclusive: 64,
            limit_y: None,
        };
        assert_eq!(sampler.blended_biome_tint(8, 2, 8, 1), Some([200, 100, 50]));
        assert_eq!(
            sampler.blended_biome_tint(15, 2, 8, 1),
            Some([140, 140, 70])
        );
        assert_eq!(sampler.blended_biome_tint(0, 2, 8, 1), Some([124, 68, 42]));
        assert_eq!(sampler.blended_biome_tint(8, 2, 8, 2), None);
    }

    struct ModelSource {
        block: VoxelBlock,
        model: BlockModel,
    }

    impl VoxelSource for ModelSource {
        fn chunk_origin(&self) -> (i64, i64) {
            (0, 0)
        }

        fn min_y(&self) -> i32 {
            0
        }

        fn height(&self) -> i32 {
            8
        }

        fn voxel(&self, x: i32, y: i32, z: i32) -> Option<VoxelBlock> {
            if x == 5 && y == 1 && z == 5 {
                Some(self.block)
            } else {
                None
            }
        }

        fn model(&self, id: u16) -> Option<&BlockModel> {
            if id == 1 { Some(&self.model) } else { None }
        }
    }

    fn quad(corners: [[f32; 3]; 4], tile: u16) -> ModelQuad {
        ModelQuad {
            corners,
            tile,
            uv: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            shade: 1.0,
            anim: 0,
            tint_index: -1,
            translucent: false,
            entity_slot: -1,
        }
    }

    #[test]
    fn cactus_model_keeps_all_six_faces_without_cube_culling() {
        let [lo, hi] = [1.0, 15.0];
        let model = BlockModel {
            quads: vec![
                quad(
                    [[lo, 0.0, lo], [lo, 0.0, hi], [hi, 0.0, hi], [hi, 0.0, lo]],
                    3,
                ),
                quad(
                    [
                        [lo, 16.0, lo],
                        [hi, 16.0, lo],
                        [hi, 16.0, hi],
                        [lo, 16.0, hi],
                    ],
                    1,
                ),
                quad(
                    [[lo, 0.0, lo], [hi, 0.0, lo], [hi, 16.0, lo], [lo, 16.0, lo]],
                    2,
                ),
                quad(
                    [[hi, 0.0, hi], [lo, 0.0, hi], [lo, 16.0, hi], [hi, 16.0, hi]],
                    2,
                ),
                quad(
                    [[hi, 0.0, lo], [hi, 0.0, hi], [hi, 16.0, hi], [hi, 16.0, lo]],
                    2,
                ),
                quad(
                    [[lo, 0.0, hi], [lo, 0.0, lo], [lo, 16.0, lo], [lo, 16.0, hi]],
                    2,
                ),
            ],
        };
        let center = ModelSource {
            block: cactus(),
            model,
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        let mesh = mesh_gpu_chunk(&sources, &GpuMeshOptions::default());
        assert_eq!(mesh.opaque.triangle_count(), 12);
        assert!(mesh.translucent.is_empty());
        assert!(mesh.opaque.vertices.iter().all(|vertex| {
            let x = vertex.position[0];
            let z = vertex.position[2];
            (5.0 + lo..=5.0 + hi).contains(&x) && (5.0 + lo..=5.0 + hi).contains(&z)
        }));
        assert!(mesh.opaque.vertices.iter().all(|vertex| {
            vertex.color[1] > vertex.color[0] && vertex.color[1] > vertex.color[2]
        }));
    }

    #[test]
    fn textured_cube_uses_tile_coordinates() {
        let mut block = stone();
        block.face_tiles = [3; 6];
        let center = Single {
            origin: (0, 0),
            blocks: vec![(1, 1, 1, block)],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        let mapping = AtlasMapping {
            width: 1024,
            height: 1024,
            tile_size: 16,
            cell_size: 24,
            tile_cols: 64,
            pad: 4,
            white_uv: [12.0 / 1024.0, 12.0 / 1024.0],
            entity_mask: [0; 4],
            entity_tall_mask: [0; 4],
            equipment_mask: 0,
        };
        let mesh = mesh_gpu_chunk(
            &sources,
            &GpuMeshOptions {
                max_y: None,
                lod_step: 1,
                mapping: Some(mapping),
                lighting: LightingMode::Full15,
                entity_variant: 0,
                model_version: None,
                anim_time: None,
            },
        );
        let expected = mapping.tile_uv(3);
        assert!(
            mesh.opaque
                .vertices
                .iter()
                .all(|vertex| expected.contains(&vertex.uv))
        );
        assert!(mesh.opaque.vertices.iter().all(|vertex| {
            vertex.color[0] == vertex.color[1]
                && vertex.color[1] == vertex.color[2]
                && vertex.color[3] == 255
        }));
        assert!(
            mesh.opaque
                .vertices
                .iter()
                .any(|vertex| vertex.color[0] > 200)
        );
    }

    #[test]
    fn sky_depth_and_emissive_glow_reach_vertices() {
        let mut light_block = stone();
        light_block.emission = 15;
        let mut blocks = vec![
            (8, 1, 8, stone()),
            (14, 7, 14, stone()),
            (5, 1, 5, light_block),
            (7, 1, 5, stone()),
            (5, 1, 10, stone()),
        ];
        for x in 0..16 {
            for z in 0..16 {
                blocks.push((x, 7, z, stone()));
            }
        }
        let center = Single {
            origin: (0, 0),
            blocks,
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&center),
            None,
            None,
            None,
            None,
        ];
        let mesh = mesh_gpu_chunk(&sources, &GpuMeshOptions::default());
        let lower: Vec<_> = mesh
            .opaque
            .vertices
            .iter()
            .filter(|vertex| {
                (vertex.position[0] - 8.0).abs() < 2.0
                    && (vertex.position[2] - 8.0).abs() < 2.0
                    && vertex.position[1] < 2.5
            })
            .collect();
        assert!(!lower.is_empty());
        let bright: Vec<_> = lower
            .iter()
            .filter(|vertex| vertex.light >= 0.75)
            .map(|vertex| (vertex.position, vertex.light))
            .collect();
        assert!(bright.is_empty(), "{bright:?}");
        assert!(mesh.opaque.vertices.iter().any(|vertex| {
            vertex.position[0] > 14.5
                && vertex.position[1] > 7.5
                && vertex.light > 0.99
                && vertex.glow < 0.01
        }));
        let source_glow = mesh
            .opaque
            .vertices
            .iter()
            .filter(|vertex| {
                (5.0..=6.0).contains(&vertex.position[0])
                    && (5.0..=6.0).contains(&vertex.position[2])
            })
            .map(|vertex| vertex.glow)
            .fold(0.0f32, f32::max);
        assert!(source_glow > 0.99);
        let near_glow = mesh
            .opaque
            .vertices
            .iter()
            .filter(|vertex| {
                (7.0..=8.0).contains(&vertex.position[0])
                    && (5.0..=6.0).contains(&vertex.position[2])
            })
            .map(|vertex| vertex.glow)
            .fold(0.0f32, f32::max);
        let far_glow = mesh
            .opaque
            .vertices
            .iter()
            .filter(|vertex| {
                (5.0..=6.0).contains(&vertex.position[0])
                    && (10.0..=11.0).contains(&vertex.position[2])
            })
            .map(|vertex| vertex.glow)
            .fold(0.0f32, f32::max);
        assert!((near_glow - 13.0 / 15.0).abs() < 0.02);
        assert!(far_glow > 0.5 && far_glow < near_glow - 0.1);
    }

    #[test]
    fn simple_entities_render_as_lit_stand_in_boxes() {
        struct EntitySource {
            base: Single,
            entities: Vec<mcseedr_core::SimpleEntity>,
        }
        impl VoxelSource for EntitySource {
            fn chunk_origin(&self) -> (i64, i64) {
                self.base.chunk_origin()
            }
            fn min_y(&self) -> i32 {
                self.base.min_y()
            }
            fn height(&self) -> i32 {
                self.base.height()
            }
            fn voxel(&self, local_x: i32, y: i32, local_z: i32) -> Option<VoxelBlock> {
                self.base.voxel(local_x, y, local_z)
            }
            fn entities(&self) -> &[mcseedr_core::SimpleEntity] {
                &self.entities
            }
        }
        let plain = Single {
            origin: (0, 0),
            blocks: vec![(8, 0, 8, stone())],
        };
        let empty = mesh_gpu_chunk(
            &[None, None, None, None, Some(&plain), None, None, None, None],
            &GpuMeshOptions::default(),
        );
        let populated = EntitySource {
            base: Single {
                origin: (0, 0),
                blocks: vec![(8, 0, 8, stone())],
            },
            entities: vec![
                mcseedr_core::SimpleEntity {
                    kind: "villager".to_string(),
                    x: 8.5,
                    y: 1.0,
                    z: 8.5,
                    yaw: 45.0,
                    biome: 255,
                    collar: 255,
                    variant: 0,
                    marking: 0,
                    color: 0,
                    flags: 0,
                    strength: 0,
                    equipment: [0; 8],
                    held_items: [0; 2],
                    held_use: [0.0; 2],
                    held_charge: [0; 2],
                    carried: 0,
                    age: 0.0,
                },
                mcseedr_core::SimpleEntity {
                    kind: "painting".to_string(),
                    x: 4.0,
                    y: 1.0,
                    z: 4.0,
                    yaw: 0.0,
                    biome: 255,
                    collar: 255,
                    variant: 0,
                    marking: 0,
                    color: 0,
                    flags: 0,
                    strength: 0,
                    equipment: [0; 8],
                    held_items: [0; 2],
                    held_use: [0.0; 2],
                    held_charge: [0; 2],
                    carried: 0,
                    age: 0.0,
                },
            ],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&populated),
            None,
            None,
            None,
            None,
        ];
        let mesh = mesh_gpu_chunk(&sources, &GpuMeshOptions::default());
        assert!(mesh.opaque.vertices.len() > empty.opaque.vertices.len());
        assert!(mesh.bounds_max[1] >= 2.79);
        assert!(mesh.opaque.vertices.iter().any(|vertex| {
            vertex.position[1] > 2.0 && vertex.light > 0.99 && vertex.glow < 0.01
        }));
    }

    #[test]
    fn extracted_models_cover_common_mobs_and_bake_rotations() {
        let kinds = [
            "cow",
            "pig",
            "sheep",
            "chicken",
            "horse",
            "wolf",
            "cat",
            "rabbit",
            "squid",
            "cod",
            "salmon",
            "tropical_fish",
            "zombie",
            "skeleton",
            "creeper",
            "spider",
            "villager",
        ];
        for kind in kinds {
            let parts = crate::extracted_models::parts(kind).expect("extracted model");
            assert!(!parts.is_empty(), "{kind}");
            for part in &parts {
                assert!(
                    part.uv
                        .iter()
                        .flatten()
                        .all(|value| (0.0..=1.0).contains(value)),
                    "{kind} uv {:?}",
                    part.uv
                );
                assert!(part.min[0] <= part.max[0] && part.min[1] <= part.max[1]);
                assert!(part.min[2] <= part.max[2]);
            }
        }
        let mut parsed_kinds = 0usize;
        for (version, count) in crate::extracted_versions::model_counts() {
            assert!(count >= 17, "{version} models {count}");
            if let Some(parts) = crate::extracted_versions::version_model(version, "cow") {
                assert!(!parts.is_empty(), "{version} cow");
                parsed_kinds += 1;
            }
        }
        assert!(parsed_kinds > 0);
        let villager = crate::extracted_models::parts("villager").unwrap();
        assert!(villager.iter().any(|part| part.rot != [0.0; 3]));
        let rotated = rotate_part_point([1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 1.5707964]);
        assert!(rotated[0].abs() < 0.001 && (rotated[1] - 1.0).abs() < 0.001);
    }

    #[test]
    fn textured_entities_use_entity_atlas_slots() {
        for slot in 0..mcseedr_core::ENTITY_KINDS.len() as u32 {
            if matches!(
                mcseedr_core::ENTITY_KINDS.get(slot as usize),
                Some(&"item") | Some(&"falling_block")
            ) {
                continue;
            }
            for tall in [false, true] {
                let parts = crate::entity_model::model(slot, tall, None).expect("entity model");
                assert!(!parts.is_empty());
                for part in parts {
                    for rect in part.uv {
                        assert!(
                            rect.iter().all(|value| (0.0..=1.0).contains(value)),
                            "slot {slot} tall {tall} rect {rect:?}"
                        );
                    }
                }
            }
        }
        struct EntitySource {
            base: Single,
            entities: Vec<mcseedr_core::SimpleEntity>,
        }
        impl VoxelSource for EntitySource {
            fn chunk_origin(&self) -> (i64, i64) {
                self.base.chunk_origin()
            }
            fn min_y(&self) -> i32 {
                self.base.min_y()
            }
            fn height(&self) -> i32 {
                self.base.height()
            }
            fn voxel(&self, local_x: i32, y: i32, local_z: i32) -> Option<VoxelBlock> {
                self.base.voxel(local_x, y, local_z)
            }
            fn entities(&self) -> &[mcseedr_core::SimpleEntity] {
                &self.entities
            }
        }
        let populated = EntitySource {
            base: Single {
                origin: (0, 0),
                blocks: vec![(8, 0, 8, stone())],
            },
            entities: vec![mcseedr_core::SimpleEntity {
                kind: "cow".to_string(),
                x: 8.5,
                y: 1.0,
                z: 8.5,
                yaw: 30.0,
                biome: 255,
                collar: 255,
                variant: 0,
                marking: 0,
                color: 0,
                flags: 0,
                strength: 0,
                equipment: [0; 8],
                held_items: [0; 2],
                held_use: [0.0; 2],
                held_charge: [0; 2],
                carried: 0,
                age: 0.0,
            }],
        };
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&populated),
            None,
            None,
            None,
            None,
        ];
        let mapping = AtlasMapping {
            width: 2048,
            height: 2048,
            tile_size: 16,
            cell_size: 24,
            tile_cols: 64,
            pad: 4,
            white_uv: [0.01, 0.01],
            entity_mask: [1, 0, 0, 0],
            entity_tall_mask: [0; 4],
            equipment_mask: 0,
        };
        let mesh = mesh_gpu_chunk(
            &sources,
            &GpuMeshOptions {
                max_y: None,
                lod_step: 1,
                mapping: Some(mapping),
                lighting: LightingMode::Simple,
                entity_variant: 0,
                model_version: None,
                anim_time: None,
            },
        );
        let entity_verts: Vec<_> = mesh
            .opaque
            .vertices
            .iter()
            .filter(|vertex| vertex.position[1] > 1.4)
            .collect();
        assert!(!entity_verts.is_empty());
        assert!(entity_verts.iter().all(|vertex| {
            let u = vertex.uv[0] * 2048.0;
            let v = vertex.uv[1] * 2048.0;
            (0.0..=64.0).contains(&u) && (1536.0..=1600.0).contains(&v)
        }));
        assert!(
            entity_verts
                .iter()
                .all(|vertex| vertex.color[0] == vertex.color[1])
        );
    }

    #[test]
    fn leg_animation_covers_large_quadruped_legs_and_skips_frog_head() {
        let cow_leg = entity_part_anim_box([-0.5, 0.0, -0.5], [-0.22, 0.75, -0.22]);
        assert!(cow_leg > 5.5, "cow leg anim {cow_leg}");
        let frog_head =
            entity_part_anim_box([-0.15625, 0.21875, -0.53125], [0.15625, 0.53125, -0.28125]);
        assert_eq!(frog_head, 4.0);
    }

    #[test]
    fn pose_parts_cover_spider_legs_enderman_arms_and_humanoid_arms() {
        let part = |min: [f32; 3], max: [f32; 3]| entity_model::TexturedPart {
            name: "",
            parent: "",
            min,
            max,
            uv: [[0.0; 4]; 6],
            translucent: false,
            rot: [0.0; 3],
            pivot: [0.0; 3],
            anim: 0.0,
            mirror: false,
        };
        let spider_leg = entity_part_anim_for(
            "spider",
            &part(
                [-15.0 / 16.0, 7.0 / 16.0, -8.0 / 16.0],
                [-3.0 / 16.0, 9.0 / 16.0, -6.0 / 16.0],
            ),
        );
        assert_eq!(spider_leg, 16.0);
        let enderman_arm = entity_part_anim_for(
            "enderman",
            &part(
                [-10.0 / 16.0, 12.0 / 16.0, -1.0 / 16.0],
                [-8.0 / 16.0, 42.0 / 16.0, 1.0 / 16.0],
            ),
        );
        assert_eq!(enderman_arm, 17.0);
        let villager_arm = entity_part_anim_for(
            "villager",
            &part(
                [-8.0 / 16.0, 12.0 / 16.0, -2.0 / 16.0],
                [-4.0 / 16.0, 20.0 / 16.0, 2.0 / 16.0],
            ),
        );
        assert_eq!(villager_arm, 21.0);
    }

    #[test]
    fn lod_mesh_builds_surface_from_real_columns() {
        let center = Single {
            origin: (0, 0),
            blocks: vec![(9, 3, 9, stone())],
        };
        let mesh = mesh_gpu_lod(&center);
        assert!(!mesh.opaque.is_empty());
        assert_eq!(mesh.origin, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn translucent_triangle_indices_are_sorted_far_to_near() {
        let vertex = |x: f32, z: f32| Vertex {
            position: [x, 0.0, z],
            color: [255, 255, 255, 255],
            uv: [0.0, 0.0],
            anim: 0.0,
            light: 1.0,
            glow: 0.0,
            anim_pivot: [0.0; 3],
            anim_parent: [0.0; 3],

            anim_entity: [0.0; 4],

            anim_params: [0.0; 4],
        };
        let mesh = GpuMesh {
            vertices: vec![
                vertex(0.0, 1.0),
                vertex(1.0, 1.0),
                vertex(0.0, 2.0),
                vertex(0.0, 4.0),
                vertex(1.0, 4.0),
                vertex(0.0, 5.0),
            ],
            indices: vec![0, 1, 2, 3, 4, 5],
        };
        let camera = Camera::look_at([0.0, 2.0, 0.0], [0.0, 2.0, 1.0], 60.0);
        let sorted = sort_translucent_indices(&mesh, [0.0, 0.0, 0.0], &camera);
        assert_eq!(sorted, vec![3, 4, 5, 0, 1, 2]);
        let mut chunk = GpuChunkMesh {
            origin: [0.0, 0.0, 0.0],
            translucent: mesh,
            ..GpuChunkMesh::default()
        };
        chunk.sort_translucent(&camera);
        assert_eq!(chunk.translucent.indices, vec![3, 4, 5, 0, 1, 2]);
        let moved = Camera::look_at([0.0, 2.0, 6.0], [0.0, 2.0, 1.0], 60.0);
        assert_eq!(
            sort_translucent_indices(&chunk.translucent, [0.0, 0.0, 0.0], &moved),
            vec![0, 1, 2, 3, 4, 5]
        );
        chunk.sort_translucent(&moved);
        assert_eq!(chunk.translucent.indices, vec![0, 1, 2, 3, 4, 5]);
    }
}
