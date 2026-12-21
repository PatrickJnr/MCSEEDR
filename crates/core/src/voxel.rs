#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoxelFluid {
    None,
    Water,
    Lava,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelQuad {
    pub corners: [[f32; 3]; 4],
    pub tile: u16,
    pub uv: [[f32; 2]; 4],
    pub shade: f32,
    pub anim: u8,
    pub tint_index: i8,
    pub translucent: bool,
    pub entity_slot: i16,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockModel {
    pub quads: Vec<ModelQuad>,
}

impl BlockModel {
    pub fn is_empty(&self) -> bool {
        self.quads.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoxelBlock {
    pub color: [u8; 3],
    pub air: bool,
    pub opaque: bool,
    pub full_cube: bool,
    pub fluid: VoxelFluid,
    pub face_tiles: [u16; 6],
    pub plant_tile: u16,
    pub tint: [u8; 3],
    pub top_tint: [u8; 3],
    pub cactus: bool,
    pub model_id: u16,
    pub waterlogged: bool,
    pub emission: u8,
    pub fluid_tile: u16,
    pub layer: u8,
    pub tint_kind: u8,
}

impl VoxelBlock {
    pub const fn untextured(
        color: [u8; 3],
        opaque: bool,
        full_cube: bool,
        fluid: VoxelFluid,
    ) -> Self {
        Self {
            color,
            air: false,
            opaque,
            full_cube,
            fluid,
            face_tiles: [0; 6],
            plant_tile: 0,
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

    pub const fn air() -> Self {
        Self {
            color: [0, 0, 0],
            air: true,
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
            emission: 0,
            fluid_tile: 0,
            layer: 0,
            tint_kind: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SimpleEntity {
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    pub biome: u8,
    pub collar: u8,
}

pub trait VoxelSource {
    fn chunk_origin(&self) -> (i64, i64);
    fn min_y(&self) -> i32;
    fn height(&self) -> i32;
    fn voxel(&self, local_x: i32, y: i32, local_z: i32) -> Option<VoxelBlock>;
    fn biome_tint(&self, local_x: i32, y: i32, local_z: i32, kind: u8) -> Option<[u8; 3]> {
        let _ = (local_x, y, local_z, kind);
        None
    }
    fn model(&self, id: u16) -> Option<&BlockModel> {
        let _ = id;
        None
    }
    fn entities(&self) -> &[SimpleEntity] {
        &[]
    }
}

#[derive(Debug, Clone)]
pub struct AtlasAnimation {
    pub tile: u16,
    pub frames: Vec<Vec<u8>>,
    pub frame_ms: Vec<u32>,
    pub interpolate: bool,
    pub total_ms: u32,
}

#[derive(Clone, Debug)]
pub struct DetailTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct AtlasImage {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub mip_levels: Vec<Vec<u8>>,
    pub tile_size: u32,
    pub cell_size: u32,
    pub pad: u32,
    pub tile_count: u32,
    pub white_uv: [f32; 2],
    pub source: String,
    pub texture_count: u32,
    pub entity_mask: u128,
    pub entity_tall_mask: u128,
    pub animations: Vec<AtlasAnimation>,
    pub layer_tiles: [u16; 4],
    pub end_sky: Option<DetailTexture>,
    pub fx: Option<DetailTexture>,
    pub clouds: Option<DetailTexture>,
    pub celestial: Option<DetailTexture>,
}

pub const ENTITY_ATLAS_SIZE: u32 = 64;
pub const ENTITY_ATLAS_ROWS: u32 = 4;
pub const ENTITY_ATLAS_BASE_Y: u32 = 2048 - ENTITY_ATLAS_SIZE * ENTITY_ATLAS_ROWS;
pub const ENTITY_KINDS: [&str; 98] = [
    "cow",
    "pig",
    "sheep",
    "chicken",
    "creeper",
    "zombie",
    "skeleton",
    "villager",
    "player",
    "horse",
    "wolf",
    "cat",
    "enderman",
    "spider",
    "slime",
    "magma_cube",
    "squid",
    "glow_squid",
    "rabbit",
    "fox",
    "polar_bear",
    "panda",
    "iron_golem",
    "snow_golem",
    "witch",
    "guardian",
    "axolotl",
    "bat",
    "bee",
    "parrot",
    "dolphin",
    "turtle",
    "frog",
    "goat",
    "camel",
    "armadillo",
    "wandering_trader",
    "pillager",
    "vindicator",
    "evoker",
    "ravager",
    "blaze",
    "ghast",
    "wither_skeleton",
    "piglin",
    "hoglin",
    "strider",
    "shulker",
    "phantom",
    "drowned",
    "husk",
    "stray",
    "silverfish",
    "endermite",
    "wither",
    "cod",
    "salmon",
    "tropical_fish",
    "pufferfish",
    "tadpole",
    "allay",
    "vex",
    "warden",
    "elder_guardian",
    "ender_dragon",
    "llama",
    "trader_llama",
    "donkey",
    "mule",
    "mooshroom",
    "ocelot",
    "sniffer",
    "skeleton_horse",
    "zombie_horse",
    "zombie_villager",
    "villager_armorer",
    "villager_butcher",
    "villager_cartographer",
    "villager_cleric",
    "villager_farmer",
    "villager_fisherman",
    "villager_fletcher",
    "villager_leatherworker",
    "villager_librarian",
    "villager_mason",
    "villager_nitwit",
    "villager_shepherd",
    "villager_toolsmith",
    "villager_weaponsmith",
    "bogged",
    "parched",
    "breeze",
    "creaking",
    "happy_ghast",
    "copper_golem",
    "nautilus",
    "camel_husk",
    "sulfur_cube",
];

pub fn entity_slot(kind: &str) -> Option<u32> {
    ENTITY_KINDS
        .iter()
        .position(|name| *name == kind)
        .map(|index| index as u32)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtlasMapping {
    pub width: u32,
    pub height: u32,
    pub tile_size: u32,
    pub cell_size: u32,
    pub pad: u32,
    pub white_uv: [f32; 2],
    pub entity_mask: u128,
    pub entity_tall_mask: u128,
}

impl AtlasMapping {
    pub fn tile_uv(&self, tile: u16) -> [[f32; 2]; 4] {
        let cell = self.cell_size.max(1);
        let pad = self.pad;
        let size = self.tile_size as f32;
        let cols = (self.width / cell).max(1);
        let index = tile as u32;
        let col = index % cols;
        let row = index / cols;
        let x0 = col * cell + pad;
        let y0 = row * cell + pad;
        let inv_w = 1.0 / self.width as f32;
        let inv_h = 1.0 / self.height as f32;
        let u0 = x0 as f32 * inv_w;
        let v0 = y0 as f32 * inv_h;
        let u1 = (x0 as f32 + size) * inv_w;
        let v1 = (y0 as f32 + size) * inv_h;
        [[u0, v1], [u1, v1], [u1, v0], [u0, v0]]
    }

    pub fn tile_uv_at(&self, tile: u16, u: f32, v: f32) -> [f32; 2] {
        let cell = self.cell_size.max(1);
        let pad = self.pad;
        let size = self.tile_size as f32;
        let cols = (self.width / cell).max(1);
        let index = tile as u32;
        let col = index % cols;
        let row = index / cols;
        let x0 = col * cell + pad;
        let y0 = row * cell + pad;
        let px = x0 as f32 + u.clamp(0.0, 1.0) * size;
        let py = y0 as f32 + v.clamp(0.0, 1.0) * size;
        [px / self.width as f32, py / self.height as f32]
    }

    pub fn white_quad(&self) -> [[f32; 2]; 4] {
        let [u, v] = self.white_uv;
        [[u, v]; 4]
    }

    pub fn has_entity(&self, slot: u32) -> bool {
        slot < ENTITY_ATLAS_ROWS * 32 && self.entity_mask & (1u128 << slot) != 0
    }

    pub fn has_tall_entity(&self, slot: u32) -> bool {
        slot < ENTITY_ATLAS_ROWS * 32 && self.entity_tall_mask & (1u128 << slot) != 0
    }

    pub fn entity_uv(&self, slot: u32, u: f32, v: f32) -> [f32; 2] {
        let col = slot % 32;
        let row = slot / 32;
        let x = (col * ENTITY_ATLAS_SIZE) as f32
            + (u.clamp(0.0, 1.0) * ENTITY_ATLAS_SIZE as f32).round();
        let y = ENTITY_ATLAS_BASE_Y as f32
            + (row * ENTITY_ATLAS_SIZE) as f32
            + (v.clamp(0.0, 1.0) * ENTITY_ATLAS_SIZE as f32).round();
        [x / self.width as f32, y / self.height as f32]
    }
}

impl AtlasImage {
    pub fn tile_uv(&self, tile: u16) -> [[f32; 2]; 4] {
        self.mapping().tile_uv(tile)
    }

    pub fn mapping(&self) -> AtlasMapping {
        AtlasMapping {
            width: self.width,
            height: self.height,
            tile_size: self.tile_size,
            cell_size: self.cell_size,
            pad: self.pad,
            white_uv: self.white_uv,
            entity_mask: self.entity_mask,
            entity_tall_mask: self.entity_tall_mask,
        }
    }
}
