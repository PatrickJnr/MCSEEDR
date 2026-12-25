use bytemuck::{Pod, Zeroable};
use mcseedr_core::{BannerInfo, BlockModel, ModelQuad};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

pub const RAYMARCH_FLAG_WATER: u32 = 1;
pub const RAYMARCH_FLAG_LAVA: u32 = 2;
pub const RAYMARCH_FLAG_OPAQUE: u32 = 4;
pub const RAYMARCH_FLAG_FULL_CUBE: u32 = 8;
pub const RAYMARCH_FLAG_WATERLOGGED: u32 = 16;
pub const RAYMARCH_FLAG_LAYER: u32 = 32;
pub const RAYMARCH_FLAG_BOX: u32 = 64;
pub const RAYMARCH_FLAG_BOX_TWO: u32 = 128;
pub const RAYMARCH_FLAG_MODEL: u32 = 65536;
pub const RAYMARCH_FLAG_PLANT: u32 = 131072;
pub const RAYMARCH_FLAG_ENTITY: u32 = 262144;
pub const RAYMARCH_FLAG_FAR: u32 = 1048576;
pub const FAR_LEVELS: usize = 10;
pub const FAR_TILE_WORDS: usize = 8;
pub const FAR_CELL_WORDS: usize = 10;

pub const RAY_QUAD_CUTOUT: u32 = 1;
pub const RAY_QUAD_SMOKE: u32 = 2;
pub const RAY_QUAD_ENTITY: u32 = 4;
pub const RAY_QUAD_EQUIPMENT: u32 = 8;

pub const RAYMARCH_BRICK: u32 = 16;
pub const RAYMARCH_BRICK_VOXELS: usize = 4096;

static NEXT_WORLD_ID: AtomicU64 = AtomicU64::new(1);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Pod, Zeroable)]
pub struct RaymarchMaterial {
    pub base_color: u32,
    pub tint: u32,
    pub top_tint: u32,
    pub tiles0: u32,
    pub tiles1: u32,
    pub tiles2: u32,
    pub plant_tile: u32,
    pub fluid_tile: u32,
    pub flags: u32,
    pub pad0: u32,
    pub pad1: u32,
    pub pad2: u32,
    pub geom_offset: u32,
    pub geom_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct RayQuad {
    pub c0: [f32; 4],
    pub c1: [f32; 4],
    pub c2: [f32; 4],
    pub c3: [f32; 4],
    pub uv0: [f32; 4],
    pub uv1: [f32; 4],
    pub tile: u32,
    pub tint: u32,
    pub shade: f32,
    pub qflags: u32,
}

#[derive(Clone)]
pub struct RaymarchWorld {
    pub id: u64,
    pub pose_generation: u64,
    pub origin: [i32; 3],
    pub size: [u32; 3],
    pub brick_dims: [u32; 3],
    pub brick_index: Vec<u32>,
    pub brick_voxels: Vec<u32>,
    pub materials: Vec<RaymarchMaterial>,
    pub quads: Vec<RayQuad>,
    pub far_words: Vec<u32>,
    pub far_levels: [[i32; 4]; FAR_LEVELS],
    pub far_bases: [[u32; 4]; FAR_LEVELS],
    pub far_tile_base: [u32; 4],
    pub far_params: [f32; 4],
}

impl RaymarchWorld {
    pub fn empty() -> Self {
        Self {
            id: NEXT_WORLD_ID.fetch_add(1, Ordering::Relaxed),
            pose_generation: 0,
            origin: [0, 0, 0],
            size: [16, 16, 16],
            brick_dims: [1, 1, 1],
            brick_index: vec![u32::MAX],
            brick_voxels: Vec::new(),
            materials: vec![RaymarchMaterial::default()],
            quads: Vec::new(),
            far_words: Vec::new(),
            far_levels: [[0; 4]; FAR_LEVELS],
            far_bases: [[0; 4]; FAR_LEVELS],
            far_tile_base: [0; 4],
            far_params: [0.0; 4],
        }
    }

    pub fn brick_count(&self) -> usize {
        self.brick_voxels.len() / RAYMARCH_BRICK_VOXELS
    }

    pub fn voxel_bytes(&self) -> usize {
        (self.brick_voxels.len() + self.far_words.len()) * std::mem::size_of::<u32>()
    }
}

pub struct RaymarchWorldBuilder {
    origin: [i32; 3],
    size: [u32; 3],
    brick_dims: [u32; 3],
    brick_index: Vec<u32>,
    brick_voxels: Vec<u32>,
    materials: Vec<RaymarchMaterial>,
    material_ids: HashMap<RaymarchMaterial, u32>,
    quads: Vec<RayQuad>,
    far_words: Vec<u32>,
    far_levels: [[i32; 4]; FAR_LEVELS],
    far_bases: [[u32; 4]; FAR_LEVELS],
    far_tile_base: [u32; 4],
    far_params: [f32; 4],
}

impl RaymarchWorldBuilder {
    pub fn new(
        origin_x: i32,
        min_y: i32,
        origin_z: i32,
        size_x: u32,
        size_y: u32,
        size_z: u32,
    ) -> Self {
        let size = [size_x.max(16), size_y.max(16), size_z.max(16)];
        let brick_dims = [
            size[0].div_ceil(RAYMARCH_BRICK),
            size[1].div_ceil(RAYMARCH_BRICK),
            size[2].div_ceil(RAYMARCH_BRICK),
        ];
        let count = brick_dims[0] as usize * brick_dims[1] as usize * brick_dims[2] as usize;
        Self {
            origin: [origin_x, min_y, origin_z],
            size,
            brick_dims,
            brick_index: vec![u32::MAX; count],
            brick_voxels: Vec::new(),
            materials: vec![RaymarchMaterial::default()],
            material_ids: HashMap::new(),
            quads: Vec::new(),
            far_words: Vec::new(),
            far_levels: [[0; 4]; FAR_LEVELS],
            far_bases: [[0; 4]; FAR_LEVELS],
            far_tile_base: [0; 4],
            far_params: [0.0; 4],
        }
    }

    pub fn brick_word_count(&self) -> u32 {
        self.brick_voxels.len() as u32
    }

    pub fn set_far(
        &mut self,
        far_words: Vec<u32>,
        far_levels: [[i32; 4]; FAR_LEVELS],
        far_bases: [[u32; 4]; FAR_LEVELS],
        far_tile_base: [u32; 4],
        far_params: [f32; 4],
    ) {
        self.far_words = far_words;
        self.far_levels = far_levels;
        self.far_bases = far_bases;
        self.far_tile_base = far_tile_base;
        self.far_params = far_params;
    }

    pub fn quad_count(&self) -> usize {
        self.quads.len()
    }

    pub fn add_quads(&mut self, quads: &[RayQuad]) -> (u32, u32) {
        let offset = self.quads.len() as u32;
        self.quads.extend_from_slice(quads);
        (offset, quads.len() as u32)
    }

    pub fn intern_material(&mut self, material: RaymarchMaterial) -> u32 {
        if let Some(id) = self.material_ids.get(&material) {
            return *id;
        }
        let id = self.materials.len() as u32;
        if id >= 0xFFFE {
            return 0;
        }
        self.materials.push(material);
        self.material_ids.insert(material, id);
        id
    }

    pub fn set_brick(&mut self, bx: u32, by: u32, bz: u32, voxels: &[u32; RAYMARCH_BRICK_VOXELS]) {
        if bx >= self.brick_dims[0] || by >= self.brick_dims[1] || bz >= self.brick_dims[2] {
            return;
        }
        let slot = ((bz * self.brick_dims[1] + by) * self.brick_dims[0] + bx) as usize;
        let brick = (self.brick_voxels.len() / RAYMARCH_BRICK_VOXELS) as u32;
        self.brick_index[slot] = brick;
        self.brick_voxels.extend_from_slice(voxels);
    }

    pub fn put_voxel(&mut self, x: i32, y: i32, z: i32, value: u32) {
        let rx = x - self.origin[0];
        let ry = y - self.origin[1];
        let rz = z - self.origin[2];
        if rx < 0
            || ry < 0
            || rz < 0
            || rx as u32 >= self.size[0]
            || ry as u32 >= self.size[1]
            || rz as u32 >= self.size[2]
        {
            return;
        }
        let bx = rx as u32 / RAYMARCH_BRICK;
        let by = ry as u32 / RAYMARCH_BRICK;
        let bz = rz as u32 / RAYMARCH_BRICK;
        let slot = ((bz * self.brick_dims[1] + by) * self.brick_dims[0] + bx) as usize;
        let brick = if self.brick_index[slot] == u32::MAX {
            let brick = (self.brick_voxels.len() / RAYMARCH_BRICK_VOXELS) as u32;
            self.brick_voxels
                .resize(self.brick_voxels.len() + RAYMARCH_BRICK_VOXELS, 0);
            self.brick_index[slot] = brick;
            brick
        } else {
            self.brick_index[slot]
        };
        let lx = (rx as u32 % RAYMARCH_BRICK) as usize;
        let ly = (ry as u32 % RAYMARCH_BRICK) as usize;
        let lz = (rz as u32 % RAYMARCH_BRICK) as usize;
        let index = brick as usize * RAYMARCH_BRICK_VOXELS + (ly * 16 + lz) * 16 + lx;
        if let Some(cell) = self.brick_voxels.get_mut(index) {
            *cell = value;
        }
    }

    pub fn finish(self) -> RaymarchWorld {
        RaymarchWorld {
            id: NEXT_WORLD_ID.fetch_add(1, Ordering::Relaxed),
            pose_generation: 0,
            origin: self.origin,
            size: self.size,
            brick_dims: self.brick_dims,
            brick_index: self.brick_index,
            brick_voxels: self.brick_voxels,
            materials: self.materials,
            quads: self.quads,
            far_words: self.far_words,
            far_levels: self.far_levels,
            far_bases: self.far_bases,
            far_tile_base: self.far_tile_base,
            far_params: self.far_params,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

pub fn pack_ray_boxes(boxes: &[RayBox]) -> Option<(u32, u32, u32)> {
    if boxes.is_empty() || boxes.len() > 2 {
        return None;
    }
    let mut bytes = [0u8; 12];
    for (index, ray_box) in boxes.iter().enumerate() {
        let values = [
            ray_box.min[0],
            ray_box.min[1],
            ray_box.min[2],
            ray_box.max[0],
            ray_box.max[1],
            ray_box.max[2],
        ];
        let offset = index * 6;
        for (slot, value) in values.iter().enumerate() {
            bytes[offset + slot] = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    let word = |offset: usize| {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    };
    Some((word(0), word(4), word(8)))
}

pub fn unpack_ray_boxes(pad0: u32, pad1: u32, pad2: u32, two: bool) -> Vec<RayBox> {
    let words = [pad0, pad1, pad2];
    let byte =
        |index: usize| -> f32 { ((words[index / 4] >> ((index % 4) * 8)) & 0xff) as f32 / 255.0 };
    let count = if two { 2 } else { 1 };
    (0..count)
        .map(|index| {
            let base = index * 6;
            RayBox {
                min: [byte(base), byte(base + 1), byte(base + 2)],
                max: [byte(base + 3), byte(base + 4), byte(base + 5)],
            }
        })
        .collect()
}

fn model_box(min: [f32; 3], max: [f32; 3]) -> Option<RayBox> {
    let mut lo = [0.0f32; 3];
    let mut hi = [0.0f32; 3];
    for axis in 0..3 {
        let mut a = min[axis].clamp(0.0, 1.0);
        let mut b = max[axis].clamp(0.0, 1.0);
        if b - a < 0.01 {
            let mid = ((a + b) * 0.5).clamp(0.03, 0.97);
            a = (mid - 0.03125).max(0.0);
            b = (mid + 0.03125).min(1.0);
        }
        if b <= a + 0.002 {
            return None;
        }
        lo[axis] = a;
        hi[axis] = b;
    }
    Some(RayBox { min: lo, max: hi })
}

fn model_bounds(model: &BlockModel) -> Option<RayBox> {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for quad in &model.quads {
        for corner in quad.corners {
            for axis in 0..3 {
                min[axis] = min[axis].min(corner[axis]);
                max[axis] = max[axis].max(corner[axis]);
            }
        }
    }
    if min.iter().any(|value| !value.is_finite()) {
        return None;
    }
    model_box(min, max)
}

fn quad_box(quad: &ModelQuad) -> Option<RayBox> {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for corner in quad.corners {
        for axis in 0..3 {
            min[axis] = min[axis].min(corner[axis]);
            max[axis] = max[axis].max(corner[axis]);
        }
    }
    for axis in 0..3 {
        if max[axis] - min[axis] < 0.02 {
            if min[axis] <= 0.02 {
                min[axis] = 0.0;
                max[axis] = 0.0625;
            } else if max[axis] >= 0.98 {
                min[axis] = 0.9375;
                max[axis] = 1.0;
            } else {
                let mid = (min[axis] + max[axis]) * 0.5;
                min[axis] = (mid - 0.03125).max(0.0);
                max[axis] = (mid + 0.03125).min(1.0);
            }
        }
    }
    model_box(min, max)
}

fn glow_lichen_boxes(model: Option<&BlockModel>) -> Vec<RayBox> {
    let mut boxes: Vec<(f32, RayBox)> = model
        .map(|model| {
            model
                .quads
                .iter()
                .filter_map(|quad| {
                    let ray_box = quad_box(quad)?;
                    let span = [0, 1, 2]
                        .iter()
                        .map(|axis| ray_box.max[*axis] - ray_box.min[*axis])
                        .fold([0.0f32; 2], |mut best, value| {
                            if value > best[0] {
                                best[1] = best[0];
                                best[0] = value;
                            } else if value > best[1] {
                                best[1] = value;
                            }
                            best
                        });
                    Some((span[0] * span[1], ray_box))
                })
                .collect()
        })
        .unwrap_or_default();
    boxes.sort_by(|left, right| right.0.total_cmp(&left.0));
    boxes
        .into_iter()
        .take(2)
        .map(|(_, ray_box)| ray_box)
        .collect()
}

fn pack_rgb_bytes(rgb: [u8; 3]) -> u32 {
    (u32::from(rgb[0]) << 16) | (u32::from(rgb[1]) << 8) | u32::from(rgb[2])
}

fn raymarch_rotate_item(point: [f32; 3], rotation: [f32; 3]) -> [f32; 3] {
    let mut p = point;
    let (sx, cx) = rotation[0].to_radians().sin_cos();
    p = [p[0], p[1] * cx - p[2] * sx, p[1] * sx + p[2] * cx];
    let (sy, cy) = rotation[1].to_radians().sin_cos();
    p = [p[0] * cy + p[2] * sy, p[1], -p[0] * sy + p[2] * cy];
    let (sz, cz) = rotation[2].to_radians().sin_cos();
    [p[0] * cz - p[1] * sz, p[0] * sz + p[1] * cz, p[2]]
}

fn model_quad(quad: &ModelQuad, tint: [u8; 3]) -> RayQuad {
    let tint_pack = if quad.tint_index >= 0 {
        pack_rgb_bytes(tint)
    } else {
        0x00ff_ffff
    };
    let entity = quad.entity_slot >= 0;
    RayQuad {
        c0: [
            quad.corners[0][0],
            quad.corners[0][1],
            quad.corners[0][2],
            1.0,
        ],
        c1: [
            quad.corners[1][0],
            quad.corners[1][1],
            quad.corners[1][2],
            1.0,
        ],
        c2: [
            quad.corners[2][0],
            quad.corners[2][1],
            quad.corners[2][2],
            1.0,
        ],
        c3: [
            quad.corners[3][0],
            quad.corners[3][1],
            quad.corners[3][2],
            1.0,
        ],
        uv0: [quad.uv[0][0], quad.uv[0][1], quad.uv[1][0], quad.uv[1][1]],
        uv1: [quad.uv[3][0], quad.uv[3][1], quad.uv[2][0], quad.uv[2][1]],
        tile: if entity {
            quad.entity_slot as u32
        } else {
            u32::from(quad.tile)
        },
        tint: tint_pack,
        shade: quad.shade,
        qflags: RAY_QUAD_CUTOUT | if entity { RAY_QUAD_ENTITY } else { 0 },
    }
}

const ENTITY_FACES: [[[f32; 3]; 4]; 6] = [
    [
        [1.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [1.0, 1.0, 1.0],
    ],
    [
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
        [0.0, 1.0, 0.0],
    ],
    [
        [0.0, 1.0, 1.0],
        [1.0, 1.0, 1.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ],
    [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
    ],
    [
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
    ],
    [
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
    ],
];

fn entity_static_rot(part: &crate::entity_model::TexturedPart) -> [f32; 3] {
    let mut rot = part.rot;
    match part.anim {
        a if a > 26.9 && a < 35.5 => {
            let idx = a - 27.0;
            rot[0] = -(0.2 * idx.sin() + 0.4);
        }
        a if a > 25.5 && a < 26.35 => {
            let sign = if a >= 26.2 { 1.0 } else { -1.0 };
            rot[2] += sign * 16.0 * 0.017453292;
        }
        a if a > 26.35 && a < 26.6 => {
            rot[0] += -10.0 * 0.017453292;
        }
        _ => {}
    }
    rot
}

pub fn entity_ray_quads(
    kind: &str,
    slot: u32,
    x: f32,
    y: f32,
    z: f32,
    yaw_deg: f32,
) -> Vec<RayQuad> {
    let entity = mcseedr_core::SimpleEntity::new(kind, x, y, z, yaw_deg);
    entity_ray_quads_with(&entity, slot, 0.0)
}

pub fn entity_ray_quads_entity(entity: &mcseedr_core::SimpleEntity) -> Vec<RayQuad> {
    entity_ray_quads_entity_at(entity, 0.0)
}

pub fn entity_ray_quads_entity_at(entity: &mcseedr_core::SimpleEntity, time: f32) -> Vec<RayQuad> {
    if entity.kind == "item" {
        return item_entity_ray_quads(entity);
    }
    if entity.kind == "falling_block" {
        return falling_block_ray_quads(entity);
    }
    let Some(slot) = mcseedr_core::entity_slot(&entity.kind) else {
        return Vec::new();
    };
    entity_ray_quads_with(entity, slot, time)
}

type ItemEntityRayQuad = ([[f32; 3]; 4], [[f32; 2]; 4], f32, u16, bool);

fn item_entity_ray_quads(entity: &mcseedr_core::SimpleEntity) -> Vec<RayQuad> {
    let Some(model) = mcseedr_core::item_model(entity.carried) else {
        return Vec::new();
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
        let rotated = raymarch_rotate_item(scaled, transform.rotation);
        [
            rotated[0] + translation[0],
            rotated[1] + translation[1],
            rotated[2] + translation[2],
        ]
    };
    let mut quads: Vec<ItemEntityRayQuad> = Vec::new();
    if !model.quads.is_empty() {
        for quad in &model.quads {
            let mut corners = [[0.0f32; 3]; 4];
            let mut uvs = [[0.0f32; 2]; 4];
            for index in 0..4 {
                corners[index] = place(quad.corners[index]);
                uvs[index] = quad.uv[index];
            }
            quads.push((corners, uvs, quad.shade, quad.tile, false));
        }
    } else if let Some(tile) = model.fallback_tile {
        let local = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let mut corners = [[0.0f32; 3]; 4];
        let mut uvs = [[0.0f32; 2]; 4];
        for (index, [u, v]) in local.into_iter().enumerate() {
            corners[index] = place([u, v, 0.5]);
            uvs[index] = [u, if index < 2 { 1.0 } else { 0.0 }];
        }
        quads.push((corners, uvs, 1.0, tile, true));
    } else {
        return Vec::new();
    }
    let min_y = quads
        .iter()
        .flat_map(|quad| quad.0.iter())
        .map(|corner| corner[1])
        .fold(f32::INFINITY, f32::min);
    let bob = (entity.age / 10.0).sin() * 0.1 + 0.1;
    let offset = -min_y + 0.0625 + bob;
    let spin = entity.age / 20.0;
    let (sy, cy) = spin.sin_cos();
    let mut out = Vec::new();
    for (corners, uvs, shade, tile, double_sided) in quads {
        let mut world = [[0.0f32; 4]; 4];
        for index in 0..4 {
            let corner = corners[index];
            world[index] = [
                entity.x + corner[0] * cy - corner[2] * sy,
                entity.y + corner[1] + offset,
                entity.z + corner[0] * sy + corner[2] * cy,
                1.0,
            ];
        }
        out.push(RayQuad {
            c0: world[0],
            c1: world[1],
            c2: world[2],
            c3: world[3],
            uv0: [uvs[0][0], uvs[0][1], uvs[1][0], uvs[1][1]],
            uv1: [uvs[3][0], uvs[3][1], uvs[2][0], uvs[2][1]],
            tile: u32::from(tile),
            tint: 0x00ff_ffff,
            shade,
            qflags: RAY_QUAD_CUTOUT,
        });
        if double_sided {
            let reversed = [world[3], world[2], world[1], world[0]];
            let reversed_uvs = [uvs[3], uvs[2], uvs[1], uvs[0]];
            out.push(RayQuad {
                c0: reversed[0],
                c1: reversed[1],
                c2: reversed[2],
                c3: reversed[3],
                uv0: [
                    reversed_uvs[0][0],
                    reversed_uvs[0][1],
                    reversed_uvs[1][0],
                    reversed_uvs[1][1],
                ],
                uv1: [
                    reversed_uvs[3][0],
                    reversed_uvs[3][1],
                    reversed_uvs[2][0],
                    reversed_uvs[2][1],
                ],
                tile: u32::from(tile),
                tint: 0x00ff_ffff,
                shade,
                qflags: RAY_QUAD_CUTOUT,
            });
        }
    }
    out
}

fn falling_block_ray_quads(entity: &mcseedr_core::SimpleEntity) -> Vec<RayQuad> {
    let Some(model) = mcseedr_core::block_model_state(entity.carried) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for quad in &model.quads {
        let mut corners = [[0.0f32; 4]; 4];
        for index in 0..4 {
            let corner = quad.corners[index];
            corners[index] = [
                entity.x - 0.5 + corner[0],
                entity.y + corner[1],
                entity.z - 0.5 + corner[2],
                1.0,
            ];
        }
        out.push(RayQuad {
            c0: corners[0],
            c1: corners[1],
            c2: corners[2],
            c3: corners[3],
            uv0: [quad.uv[0][0], quad.uv[0][1], quad.uv[1][0], quad.uv[1][1]],
            uv1: [quad.uv[3][0], quad.uv[3][1], quad.uv[2][0], quad.uv[2][1]],
            tile: u32::from(quad.tile),
            tint: 0x00ff_ffff,
            shade: quad.shade,
            qflags: RAY_QUAD_CUTOUT,
        });
    }
    out
}

const RAY_DYE: [[u8; 3]; 16] = [
    [249, 255, 254],
    [249, 128, 29],
    [199, 78, 189],
    [58, 179, 218],
    [254, 216, 61],
    [112, 185, 25],
    [243, 139, 170],
    [71, 79, 82],
    [157, 157, 151],
    [22, 156, 156],
    [137, 50, 184],
    [60, 68, 170],
    [131, 84, 50],
    [94, 124, 22],
    [176, 46, 38],
    [29, 29, 33],
];

fn entity_ray_quads_with(
    entity: &mcseedr_core::SimpleEntity,
    slot: u32,
    time: f32,
) -> Vec<RayQuad> {
    let kind = entity.kind.as_str();
    let x = entity.x;
    let y = entity.y;
    let z = entity.z;
    let (sy, cy) = entity.yaw.to_radians().sin_cos();
    let Some(parts) = crate::entity_model::model_entity(slot, false, entity, Some("26.3")) else {
        return Vec::new();
    };
    let (animation_profile, animation_seed, animation_walking) =
        crate::entity_animation::animation_context(kind, entity);
    let keyframes = if kind == "ender_dragon" {
        Some(crate::entity_animation::dragon_frames(time))
    } else {
        crate::entity_animation::keyframe_frames(kind, entity, time)
    };
    let mut out = Vec::new();
    let mut push_parts =
        |parts: &[crate::entity_model::TexturedPart], tile: u32, tint: [u8; 3], equipment: bool| {
            for part in parts {
                let animation = if keyframes.is_some() {
                    crate::entity_animation::PartAnimation::default()
                } else {
                    crate::entity_animation::part_animation_prepared(
                        kind,
                        entity,
                        parts,
                        part,
                        animation_profile,
                        animation_seed,
                        animation_walking,
                    )
                };
                let mut rot = if animation.role > 0.5 {
                    part.rot
                } else {
                    entity_static_rot(part)
                };
                let base_rot = rot;
                let mut lid_offset = 0.0f32;
                if kind == "shulker" && part.name == "lid" {
                    let peek = 0.75f32;
                    let f = (0.5 + peek) * std::f32::consts::PI;
                    lid_offset = (1.0 - f.sin()) * 8.0 / 16.0;
                    rot[1] = if peek > 0.3 {
                        f.sin().powi(4) * std::f32::consts::PI * 0.125
                    } else {
                        0.0
                    };
                }
                let base_rot = if kind == "shulker" && part.name == "lid" {
                    rot
                } else {
                    base_rot
                };
                let transform = crate::entity_animation::prepare_part_transform(
                    part.pivot, base_rot, &animation, time,
                );
                let steps = keyframes
                    .as_ref()
                    .map(|frames| crate::entity_animation::keyframe_steps(part, parts, frames))
                    .unwrap_or_default();
                for (face_index, face) in ENTITY_FACES.iter().enumerate() {
                    let [u0, v0, u1, v1] = part.uv[face_index];
                    let sheet = match face_index {
                        0 | 5 => [[u1, v1], [u0, v1], [u0, v0], [u1, v0]],
                        1 | 2 | 4 => [[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
                        _ => [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                    };
                    let mut corners = [[0.0f32; 4]; 4];
                    for index in 0..4 {
                        let corner = face[index];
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
                        let mut local =
                            crate::entity_animation::apply_part_transform([lx, ly, lz], &transform);
                        for step in &steps {
                            local = crate::entity_animation::apply_keyframe_step(local, step);
                        }
                        local[1] += lid_offset;
                        corners[index] = [
                            x + local[0] * cy - local[2] * sy,
                            y + local[1],
                            z + local[0] * sy + local[2] * cy,
                            1.0,
                        ];
                    }
                    let mut uv0 = [0.0f32; 4];
                    let mut uv1 = [0.0f32; 4];
                    for (index, [mut u, v]) in sheet.into_iter().enumerate() {
                        if part.mirror {
                            u = u0 + u1 - u;
                        }
                        match index {
                            0 => {
                                uv0[0] = u;
                                uv0[1] = v;
                            }
                            1 => {
                                uv0[2] = u;
                                uv0[3] = v;
                            }
                            2 => {
                                uv1[2] = u;
                                uv1[3] = v;
                            }
                            _ => {
                                uv1[0] = u;
                                uv1[1] = v;
                            }
                        }
                    }
                    let mut qflags = RAY_QUAD_CUTOUT | RAY_QUAD_ENTITY;
                    if equipment {
                        qflags |= RAY_QUAD_EQUIPMENT;
                    }
                    out.push(RayQuad {
                        c0: corners[0],
                        c1: corners[1],
                        c2: corners[2],
                        c3: corners[3],
                        uv0,
                        uv1,
                        tile,
                        tint: pack_rgb_bytes(tint),
                        shade: 1.0,
                        qflags,
                    });
                }
            }
        };
    let skin_tile = crate::entity_model::skin_tile(kind, entity);
    let base_slot = skin_tile.unwrap_or(slot);
    let base_equipment = skin_tile.is_some();
    if kind == "strider" {
        let (base, hair) = crate::entity_model::strider_hair(&parts);
        push_parts(&base, base_slot, [255, 255, 255], base_equipment);
        push_parts(&hair, base_slot, [255, 255, 255], base_equipment);
    } else {
        push_parts(&parts, base_slot, [255, 255, 255], base_equipment);
    }
    if kind == "sheep"
        && !entity.sheared()
        && let Some(wool) = crate::entity_model::overlay_model("sheep_wool", Some("26.3"))
    {
        let tint = RAY_DYE[(entity.color as usize).min(RAY_DYE.len() - 1)];
        push_parts(&wool, 118, tint, false);
    }
    for (layer_slot, layer, tint) in
        crate::entity_model::layer_passes_entity(kind, &parts, entity, Some("26.3"))
    {
        push_parts(&layer, layer_slot, tint, true);
    }
    if (kind == "wolf" || kind == "cat") && entity.tame() && entity.collar < 16 {
        let mut inflated = parts.clone();
        for part in &mut inflated {
            for axis in 0..3 {
                part.min[axis] -= 0.006;
                part.max[axis] += 0.006;
            }
        }
        let tile = if kind == "wolf" { 127 } else { 126 };
        push_parts(&inflated, tile, RAY_DYE[entity.collar as usize], false);
    }
    if entity.saddle() {
        let saddle = match kind {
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
        if let Some(tile) = saddle {
            let mut inflated = parts.clone();
            for part in &mut inflated {
                for axis in 0..3 {
                    part.min[axis] -= 0.022;
                    part.max[axis] += 0.022;
                }
            }
            push_parts(&inflated, tile, [255, 255, 255], true);
        }
    }
    if matches!(kind, "llama" | "trader_llama") && entity.chest() {
        let chest = crate::entity_model::llama_chest_parts(kind);
        let slot = mcseedr_core::entity_slot(kind)
            .map(|slot| crate::entity_model::skin_tile(kind, entity).unwrap_or(slot))
            .unwrap_or(0);
        let equipment = crate::entity_model::skin_tile(kind, entity).is_some();
        push_parts(&chest, slot, [255, 255, 255], equipment);
    }
    drop(push_parts);
    for (slot, code) in crate::entity_model::held_item_codes(entity) {
        let hand_index = if slot == 4 { 0 } else { 1 };
        let Some(model) = mcseedr_core::item_model_state(
            code,
            entity.held_use[hand_index],
            entity.held_charge[hand_index],
        ) else {
            continue;
        };
        let side = if slot == 4 { 1.0 } else { -1.0 };
        if !model.quads.is_empty() {
            let transform = if slot == 4 {
                model.hand_right
            } else {
                model.hand_left
            };
            let anchor = [side * 0.46, 0.94, -0.50];
            let bounds_size = [
                model.bounds_max[0] - model.bounds_min[0],
                model.bounds_max[1] - model.bounds_min[1],
                model.bounds_max[2] - model.bounds_min[2],
            ];
            let bounds_center = [
                (model.bounds_min[0] + model.bounds_max[0]) * 0.5,
                (model.bounds_min[1] + model.bounds_max[1]) * 0.5,
                (model.bounds_min[2] + model.bounds_max[2]) * 0.5,
            ];
            let tall = bounds_size[1] > bounds_size[0].max(bounds_size[2]) * 1.5;
            let grip = [
                bounds_center[0],
                if tall {
                    model.bounds_min[1] + bounds_size[1] * 0.12
                } else {
                    bounds_center[1]
                },
                bounds_center[2],
            ];
            for quad in &model.quads {
                let mut corners = [[0.0f32; 4]; 4];
                for (index, corner) in quad.corners.iter().enumerate() {
                    let mut p = [
                        (corner[0] - grip[0]) * 16.0 * transform.scale[0],
                        (corner[1] - grip[1]) * 16.0 * transform.scale[1],
                        (corner[2] - grip[2]) * 16.0 * transform.scale[2],
                    ];
                    p = raymarch_rotate_item(p, transform.rotation);
                    p = [
                        anchor[0] + (p[0] + transform.translation[0]) * 0.032,
                        anchor[1] + (p[1] + transform.translation[1]) * 0.032,
                        anchor[2] + (p[2] + transform.translation[2]) * 0.032,
                    ];
                    corners[index] = [
                        x + p[0] * cy - p[2] * sy,
                        y + p[1],
                        z + p[0] * sy + p[2] * cy,
                        1.0,
                    ];
                }
                out.push(RayQuad {
                    c0: corners[0],
                    c1: corners[1],
                    c2: corners[2],
                    c3: corners[3],
                    uv0: [quad.uv[0][0], quad.uv[0][1], quad.uv[1][0], quad.uv[1][1]],
                    uv1: [quad.uv[3][0], quad.uv[3][1], quad.uv[2][0], quad.uv[2][1]],
                    tile: u32::from(quad.tile),
                    tint: 0x00ff_ffff,
                    shade: quad.shade,
                    qflags: RAY_QUAD_CUTOUT,
                });
            }
        } else if let Some(tile) = model.fallback_tile {
            let anchor = [side * 0.46, 0.94, -0.50];
            let half = 0.35;
            let angle = side * 0.55;
            let (sa, ca) = angle.sin_cos();
            let local = [[-half, -half], [half, -half], [half, half], [-half, half]];
            let mut corners = [[0.0f32; 4]; 4];
            for (index, [lx, ly]) in local.into_iter().enumerate() {
                let p = [
                    anchor[0] + lx * ca - ly * sa,
                    anchor[1] + lx * sa + ly * ca,
                    anchor[2],
                ];
                corners[index] = [
                    x + p[0] * cy - p[2] * sy,
                    y + p[1],
                    z + p[0] * sy + p[2] * cy,
                    1.0,
                ];
            }
            out.push(RayQuad {
                c0: corners[0],
                c1: corners[1],
                c2: corners[2],
                c3: corners[3],
                uv0: [0.0, 1.0, 1.0, 1.0],
                uv1: [0.0, 0.0, 1.0, 0.0],
                tile: u32::from(tile),
                tint: 0x00ff_ffff,
                shade: 1.0,
                qflags: RAY_QUAD_CUTOUT,
            });
        }
    }
    out
}

pub fn model_ray_quads(model: &BlockModel, tint: [u8; 3]) -> Vec<RayQuad> {
    model
        .quads
        .iter()
        .map(|quad| model_quad(quad, tint))
        .collect()
}

fn banner_ray_quad(
    corners: [[f32; 3]; 4],
    uv: [[f32; 2]; 4],
    slot: u16,
    tint: [u8; 3],
    shade: f32,
) -> RayQuad {
    RayQuad {
        c0: [corners[0][0], corners[0][1], corners[0][2], 1.0],
        c1: [corners[1][0], corners[1][1], corners[1][2], 1.0],
        c2: [corners[2][0], corners[2][1], corners[2][2], 1.0],
        c3: [corners[3][0], corners[3][1], corners[3][2], 1.0],
        uv0: [uv[0][0], uv[0][1], uv[1][0], uv[1][1]],
        uv1: [uv[3][0], uv[3][1], uv[2][0], uv[2][1]],
        tile: u32::from(slot),
        tint: pack_rgb_bytes(tint),
        shade,
        qflags: RAY_QUAD_CUTOUT | RAY_QUAD_ENTITY,
    }
}

pub fn banner_ray_quads(info: &BannerInfo, world_pos: [i32; 3]) -> Vec<RayQuad> {
    let mut out = Vec::new();
    for quad in mcseedr_core::banner_quads(info, world_pos) {
        if quad.layer == 0 {
            out.push(banner_ray_quad(
                quad.corners,
                quad.uv,
                quad.entity_slot,
                quad.tint,
                quad.shade,
            ));
            continue;
        }
        let a = quad.corners[0];
        let e1 = [
            quad.corners[1][0] - a[0],
            quad.corners[1][1] - a[1],
            quad.corners[1][2] - a[2],
        ];
        let e2 = [
            quad.corners[3][0] - a[0],
            quad.corners[3][1] - a[1],
            quad.corners[3][2] - a[2],
        ];
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
        let eps = f32::from(quad.layer) * 0.0005;
        for sign in [1.0f32, -1.0] {
            let mut corners = quad.corners;
            for corner in &mut corners {
                for axis in 0..3 {
                    corner[axis] += n[axis] / len * eps * sign;
                }
            }
            out.push(banner_ray_quad(
                corners,
                quad.uv,
                quad.entity_slot,
                quad.tint,
                quad.shade,
            ));
        }
    }
    out
}

pub fn plant_ray_quads(tile: u16, tint: [u8; 3]) -> Vec<RayQuad> {
    let uv = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let planes = [
        [
            [0.95, 0.0, 0.95],
            [0.05, 0.0, 0.05],
            [0.05, 1.0, 0.05],
            [0.95, 1.0, 0.95],
        ],
        [
            [0.95, 0.0, 0.05],
            [0.05, 0.0, 0.95],
            [0.05, 1.0, 0.95],
            [0.95, 1.0, 0.05],
        ],
    ];
    planes
        .into_iter()
        .map(|corners| RayQuad {
            c0: [corners[0][0], corners[0][1], corners[0][2], 1.0],
            c1: [corners[1][0], corners[1][1], corners[1][2], 1.0],
            c2: [corners[2][0], corners[2][1], corners[2][2], 1.0],
            c3: [corners[3][0], corners[3][1], corners[3][2], 1.0],
            uv0: [uv[0][0], uv[0][1], uv[1][0], uv[1][1]],
            uv1: [uv[3][0], uv[3][1], uv[2][0], uv[2][1]],
            tile: u32::from(tile),
            tint: pack_rgb_bytes(tint),
            shade: 1.0,
            qflags: RAY_QUAD_CUTOUT,
        })
        .collect()
}

fn smoke_quad(corners: [[f32; 3]; 4], uv: [[f32; 2]; 4]) -> RayQuad {
    RayQuad {
        c0: [corners[0][0], corners[0][1], corners[0][2], 1.0],
        c1: [corners[1][0], corners[1][1], corners[1][2], 1.0],
        c2: [corners[2][0], corners[2][1], corners[2][2], 1.0],
        c3: [corners[3][0], corners[3][1], corners[3][2], 1.0],
        uv0: [uv[0][0], uv[0][1], uv[1][0], uv[1][1]],
        uv1: [uv[3][0], uv[3][1], uv[2][0], uv[2][1]],
        tile: 0,
        tint: 0x00ff_ffff,
        shade: 1.0,
        qflags: RAY_QUAD_CUTOUT | RAY_QUAD_SMOKE,
    }
}

fn append_smoke_quads(quads: &mut Vec<RayQuad>) {
    let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let y0 = 1.05;
    let y1 = 2.65;
    let r = 0.32;
    let cx = 0.5;
    let cz = 0.5;
    for plane in 0..2 {
        let corners = if plane == 0 {
            [
                [cx - r, y0, cz],
                [cx + r, y0, cz],
                [cx + r, y1, cz],
                [cx - r, y1, cz],
            ]
        } else {
            [
                [cx, y0, cz - r],
                [cx, y0, cz + r],
                [cx, y1, cz + r],
                [cx, y1, cz - r],
            ]
        };
        quads.push(smoke_quad(corners, uv));
    }
}

pub fn emitter_quads(path: &str, model: Option<&BlockModel>) -> Option<Vec<RayQuad>> {
    let path = path.strip_prefix("minecraft:").unwrap_or(path);
    if !matches!(
        path,
        "fire" | "soul_fire" | "campfire" | "soul_campfire" | "glow_lichen"
    ) {
        return None;
    }
    let model = model?;
    if model.quads.is_empty() {
        return None;
    }
    let mut seen: Vec<([u32; 12], u32)> = Vec::new();
    let mut quads: Vec<RayQuad> = Vec::new();
    for quad in &model.quads {
        let mut corners = [[0u32; 3]; 4];
        for (slot, corner) in corners.iter_mut().zip(quad.corners.iter()) {
            for axis in 0..3 {
                let value = corner[axis] + 0.0;
                slot[axis] = if value == 0.0 { 0 } else { value.to_bits() };
            }
        }
        corners.sort_unstable();
        let mut key = [0u32; 12];
        for (slot, corner) in key.as_chunks_mut::<3>().0.iter_mut().zip(corners.iter()) {
            slot.copy_from_slice(corner);
        }
        let tile = u32::from(quad.tile);
        if seen
            .iter()
            .any(|(existing, existing_tile)| *existing_tile == tile && existing == &key)
        {
            continue;
        }
        seen.push((key, tile));
        quads.push(model_quad(quad, [255, 255, 255]));
    }
    if matches!(path, "campfire" | "soul_campfire") {
        append_smoke_quads(&mut quads);
    }
    Some(quads)
}

pub fn emitter_boxes(path: &str, model: Option<&BlockModel>) -> Vec<RayBox> {
    let path = path.strip_prefix("minecraft:").unwrap_or(path);
    match path {
        "fire" | "soul_fire" => vec![
            RayBox {
                min: [0.0, 0.0, 0.45],
                max: [1.0, 1.0, 0.55],
            },
            RayBox {
                min: [0.45, 0.0, 0.0],
                max: [0.55, 1.0, 1.0],
            },
        ],
        "campfire" | "soul_campfire" => vec![RayBox {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 0.4375, 1.0],
        }],
        "glow_lichen" => {
            let boxes = glow_lichen_boxes(model);
            if boxes.is_empty() {
                vec![RayBox {
                    min: [0.0, 0.0, 0.0],
                    max: [1.0, 1.0, 0.0625],
                }]
            } else {
                boxes
            }
        }
        _ => model.and_then(model_bounds).into_iter().collect::<Vec<_>>(),
    }
}

fn pack_uv_rect(rect: Option<([f32; 2], [f32; 2])>) -> u32 {
    let Some((min, max)) = rect else {
        return 0;
    };
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    byte(min[0]) | (byte(min[1]) << 8) | (byte(max[0]) << 16) | (byte(max[1]) << 24)
}

pub fn emitter_uvs(model: Option<&BlockModel>) -> [u32; 2] {
    let mut side: Option<([f32; 2], [f32; 2])> = None;
    let mut cap: Option<([f32; 2], [f32; 2])> = None;
    if let Some(model) = model {
        for quad in &model.quads {
            let a = quad.corners[0];
            let e1 = [
                quad.corners[1][0] - a[0],
                quad.corners[1][1] - a[1],
                quad.corners[1][2] - a[2],
            ];
            let e2 = [
                quad.corners[2][0] - a[0],
                quad.corners[2][1] - a[1],
                quad.corners[2][2] - a[2],
            ];
            let normal = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let is_side = normal[1].abs() <= normal[0].abs().max(normal[2].abs());
            let target = if is_side { &mut side } else { &mut cap };
            for uv in quad.uv {
                if !uv[0].is_finite() || !uv[1].is_finite() {
                    continue;
                }
                let rect = target.get_or_insert(([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]));
                for axis in 0..2 {
                    rect.0[axis] = rect.0[axis].min(uv[axis]);
                    rect.1[axis] = rect.1[axis].max(uv[axis]);
                }
            }
        }
    }
    let side_pack = pack_uv_rect(side);
    let cap_pack = if cap.is_some() {
        pack_uv_rect(cap)
    } else {
        side_pack
    };
    [side_pack, cap_pack]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_pack_rounds_to_byte_grid() {
        let boxes = vec![
            RayBox {
                min: [0.0, 0.1, 0.25],
                max: [0.5, 0.75, 1.0],
            },
            RayBox {
                min: [0.4, 0.0, 0.4],
                max: [0.6, 0.4375, 0.6],
            },
        ];
        let (pad0, pad1, pad2) = pack_ray_boxes(&boxes).unwrap();
        let unpacked = unpack_ray_boxes(pad0, pad1, pad2, true);
        assert_eq!(unpacked.len(), 2);
        for (original, result) in boxes.iter().zip(unpacked.iter()) {
            for axis in 0..3 {
                assert!((original.min[axis] - result.min[axis]).abs() <= 0.51 / 255.0);
                assert!((original.max[axis] - result.max[axis]).abs() <= 0.51 / 255.0);
            }
        }
    }

    #[test]
    fn emitter_shapes_use_jar_model_bounds() {
        let fire = emitter_boxes("minecraft:fire", None);
        assert_eq!(fire.len(), 2);
        assert_eq!(fire[0].min, [0.0, 0.0, 0.45]);
        assert_eq!(fire[0].max, [1.0, 1.0, 0.55]);
        assert_eq!(fire[1].min, [0.45, 0.0, 0.0]);
        assert_eq!(fire[1].max, [0.55, 1.0, 1.0]);
        let campfire = emitter_boxes("campfire", None);
        assert_eq!(campfire.len(), 1);
        assert_eq!(campfire[0].min, [0.0, 0.0, 0.0]);
        assert_eq!(campfire[0].max, [1.0, 0.4375, 1.0]);
        let lichen = emitter_boxes("glow_lichen", None);
        assert_eq!(lichen.len(), 1);
        assert_eq!(lichen[0].min, [0.0, 0.0, 0.0]);
        assert_eq!(lichen[0].max, [1.0, 1.0, 0.0625]);
    }

    #[test]
    fn emitter_uvs_crop_to_model_quad_rects() {
        let quad = |corners: [[f32; 3]; 4], uv: [[f32; 2]; 4]| ModelQuad {
            corners,
            tile: 1,
            uv,
            shade: 1.0,
            anim: 0,
            tint_index: -1,
            translucent: false,
            entity_slot: -1,
        };
        let model = BlockModel {
            quads: vec![
                quad(
                    [
                        [0.0, 0.0, 0.0],
                        [1.0, 0.0, 0.0],
                        [1.0, 1.0, 0.0],
                        [0.0, 1.0, 0.0],
                    ],
                    [[0.0, 0.5], [1.0, 0.5], [1.0, 0.0], [0.0, 0.0]],
                ),
                quad(
                    [
                        [0.0, 1.0, 0.0],
                        [1.0, 1.0, 0.0],
                        [1.0, 1.0, 1.0],
                        [0.0, 1.0, 1.0],
                    ],
                    [[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]],
                ),
            ],
        };
        let uvs = emitter_uvs(Some(&model));
        assert_eq!(uvs[0], (255u32 << 16) | (128u32 << 24));
        assert_eq!(uvs[1], 64 | (64u32 << 8) | (191u32 << 16) | (191u32 << 24));
        assert_eq!(emitter_uvs(None), [0, 0]);
    }

    #[test]
    fn banner_quads_preserve_layers_slots_tints_and_entity_flag() {
        let rhombus = mcseedr_core::banner_pattern_index("minecraft:rhombus").unwrap();
        let border = mcseedr_core::banner_pattern_index("minecraft:border").unwrap();
        let info = BannerInfo {
            base: 0,
            wall: true,
            facing: 0,
            rotation: 0,
            patterns: vec![
                mcseedr_core::BannerPattern {
                    pattern: rhombus,
                    color: 9,
                },
                mcseedr_core::BannerPattern {
                    pattern: border,
                    color: 15,
                },
            ],
        };
        let quads = banner_ray_quads(&info, [0, 0, 0]);
        assert!(quads.iter().all(|quad| quad.qflags & RAY_QUAD_ENTITY != 0));
        assert!(quads.iter().all(|quad| quad.qflags & RAY_QUAD_CUTOUT != 0));
        let flag: Vec<_> = quads
            .iter()
            .filter(|quad| quad.tile == u32::from(mcseedr_core::BANNER_FLAG_SLOT))
            .collect();
        assert_eq!(flag.len(), 6);
        assert!(flag.iter().all(|quad| quad.tint == 0x00f9fffe));
        let rhombus_quads: Vec<_> = quads
            .iter()
            .filter(|quad| {
                quad.tile == u32::from(mcseedr_core::BANNER_PATTERN_SLOT_BASE + u16::from(rhombus))
            })
            .collect();
        assert_eq!(rhombus_quads.len(), 12);
        assert!(rhombus_quads.iter().all(|quad| quad.tint == 0x00169c9c));
        assert!(
            quads
                .iter()
                .any(|quad| quad.tile == u32::from(mcseedr_core::BANNER_POLE_SLOT))
        );
        assert!(quads.iter().any(|quad| quad.tile
            == u32::from(mcseedr_core::BANNER_PATTERN_SLOT_BASE + u16::from(border))));
    }

    #[test]
    fn plant_ray_quads_match_jar_cross_geometry_and_cutout() {
        let quads = plant_ray_quads(383, [120, 180, 90]);
        assert_eq!(quads.len(), 2);
        assert_eq!(quads[0].c0, [0.95, 0.0, 0.95, 1.0]);
        assert_eq!(quads[0].c1, [0.05, 0.0, 0.05, 1.0]);
        assert_eq!(quads[0].c2, [0.05, 1.0, 0.05, 1.0]);
        assert_eq!(quads[0].c3, [0.95, 1.0, 0.95, 1.0]);
        assert_eq!(quads[1].c0, [0.95, 0.0, 0.05, 1.0]);
        assert_eq!(quads[1].c1, [0.05, 0.0, 0.95, 1.0]);
        for quad in &quads {
            assert_eq!(quad.tile, 383);
            assert_eq!(quad.tint, 0x0078b45a);
            assert_eq!(quad.uv0, [0.0, 1.0, 1.0, 1.0]);
            assert_eq!(quad.uv1, [0.0, 0.0, 1.0, 0.0]);
            assert_eq!(quad.shade, 1.0);
            assert_eq!(quad.qflags, RAY_QUAD_CUTOUT);
        }
        let quad = ModelQuad {
            corners: [
                [0.95, 0.0, 0.95],
                [0.05, 0.0, 0.05],
                [0.05, 1.0, 0.05],
                [0.95, 1.0, 0.95],
            ],
            tile: 383,
            uv: [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
            shade: 1.0,
            anim: 0,
            tint_index: 0,
            translucent: false,
            entity_slot: -1,
        };
        let model = BlockModel { quads: vec![quad] };
        let model_quads = model_ray_quads(&model, [120, 180, 90]);
        assert_eq!(model_quads.len(), 1);
        assert_eq!(model_quads[0].tint, 0x0078b45a);
        assert_eq!(model_quads[0].qflags, RAY_QUAD_CUTOUT);
    }

    #[test]
    fn emitter_quads_use_jar_quads_and_add_campfire_smoke() {
        let quad = |corners: [[f32; 3]; 4]| ModelQuad {
            corners,
            tile: 486,
            uv: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            shade: 0.9,
            anim: 0,
            tint_index: -1,
            translucent: false,
            entity_slot: -1,
        };
        let model = BlockModel {
            quads: vec![quad([
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
            ])],
        };
        assert!(emitter_quads("stone", Some(&model)).is_none());
        assert!(emitter_quads("fire", None).is_none());
        let fire = emitter_quads("minecraft:fire", Some(&model)).unwrap();
        assert_eq!(fire.len(), 1);
        assert_eq!(fire[0].tile, 486);
        assert_eq!(fire[0].qflags, RAY_QUAD_CUTOUT);
        assert_eq!(fire[0].c0, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(fire[0].uv0, [0.0, 0.0, 1.0, 0.0]);
        assert_eq!(fire[0].uv1, [0.0, 1.0, 1.0, 1.0]);
        assert_eq!(fire[0].shade, 0.9);
        let campfire = emitter_quads("campfire", Some(&model)).unwrap();
        assert_eq!(campfire.len(), 3);
        let smoke: Vec<_> = campfire
            .iter()
            .filter(|quad| quad.qflags & RAY_QUAD_SMOKE != 0)
            .collect();
        assert_eq!(smoke.len(), 2);
        for quad in smoke {
            assert!(quad.c0[1] >= 1.0 && quad.c2[1] <= 2.7);
            assert_eq!(quad.tile, 0);
        }
    }
}

#[cfg(test)]
mod variant_tests {
    use super::*;

    fn entity(kind: &str) -> mcseedr_core::SimpleEntity {
        mcseedr_core::SimpleEntity::new(kind, 0.0, 0.0, 0.0, 0.0)
    }

    #[test]
    fn variant_bytes_change_entity_quads() {
        if mcseedr_core::item_model(60).is_none() {
            let _ = mcseedr_java::BlockTextures::load();
        }
        let mut red = entity("mooshroom");
        red.variant = 0;
        let mut brown = entity("mooshroom");
        brown.variant = 1;
        assert_ne!(
            entity_ray_quads_entity(&red),
            entity_ray_quads_entity(&brown)
        );
        let mut white = entity("sheep");
        white.color = 0;
        let mut black = entity("sheep");
        black.color = 15;
        assert_ne!(
            entity_ray_quads_entity(&white),
            entity_ray_quads_entity(&black)
        );
        let plain = entity("horse");
        let mut marked = entity("horse");
        marked.marking = 1;
        assert_ne!(
            entity_ray_quads_entity(&plain),
            entity_ray_quads_entity(&marked)
        );
        let mut llama = entity("llama");
        llama.equipment[6] = 16 + 14;
        assert_ne!(
            entity_ray_quads_entity(&entity("llama")),
            entity_ray_quads_entity(&llama)
        );
        let mut tame = entity("wolf");
        tame.collar = 14;
        tame.flags |= mcseedr_core::ENTITY_FLAG_TAME;
        let mut wild = entity("wolf");
        wild.collar = 14;
        assert_ne!(
            entity_ray_quads_entity(&tame),
            entity_ray_quads_entity(&wild)
        );
        let mut armed = entity("vindicator");
        armed.equipment[4] = 60;
        assert_ne!(
            entity_ray_quads_entity(&entity("vindicator")),
            entity_ray_quads_entity(&armed)
        );
    }

    #[test]
    fn ray_entity_pose_follows_animation_time() {
        let zombie = entity("zombie");
        let first = entity_ray_quads_entity_at(&zombie, 0.0);
        let second = entity_ray_quads_entity_at(&zombie, 0.35);
        assert_ne!(first, second);
        assert_eq!(first.len(), second.len());
    }
}
