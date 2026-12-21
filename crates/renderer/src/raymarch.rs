use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

pub const RAYMARCH_FLAG_WATER: u32 = 1;
pub const RAYMARCH_FLAG_LAVA: u32 = 2;
pub const RAYMARCH_FLAG_OPAQUE: u32 = 4;
pub const RAYMARCH_FLAG_FULL_CUBE: u32 = 8;
pub const RAYMARCH_FLAG_WATERLOGGED: u32 = 16;
pub const RAYMARCH_FLAG_LAYER: u32 = 32;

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
}

pub struct RaymarchWorld {
    pub id: u64,
    pub origin: [i32; 3],
    pub size: [u32; 3],
    pub brick_dims: [u32; 3],
    pub brick_index: Vec<u32>,
    pub brick_voxels: Vec<u32>,
    pub materials: Vec<RaymarchMaterial>,
}

impl RaymarchWorld {
    pub fn empty() -> Self {
        Self {
            id: NEXT_WORLD_ID.fetch_add(1, Ordering::Relaxed),
            origin: [0, 0, 0],
            size: [16, 16, 16],
            brick_dims: [1, 1, 1],
            brick_index: vec![u32::MAX],
            brick_voxels: Vec::new(),
            materials: vec![RaymarchMaterial::default()],
        }
    }

    pub fn brick_count(&self) -> usize {
        self.brick_voxels.len() / RAYMARCH_BRICK_VOXELS
    }

    pub fn voxel_bytes(&self) -> usize {
        self.brick_voxels.len() * std::mem::size_of::<u32>()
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
        }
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
            origin: self.origin,
            size: self.size,
            brick_dims: self.brick_dims,
            brick_index: self.brick_index,
            brick_voxels: self.brick_voxels,
            materials: self.materials,
        }
    }
}
