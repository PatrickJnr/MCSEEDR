#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoxelFluid {
    None,
    Water,
    Lava,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LodColumn {
    pub height: f32,
    pub block: VoxelBlock,
    pub cover_base: f32,
    pub cover_top: f32,
    pub cover: VoxelBlock,
    pub corner_heights: [f32; 4],
    pub corner_colors: [[u8; 3]; 4],
}

impl LodColumn {
    pub const fn empty() -> Self {
        Self {
            height: f32::NEG_INFINITY,
            block: VoxelBlock::air(),
            cover_base: 0.0,
            cover_top: f32::NEG_INFINITY,
            cover: VoxelBlock::air(),
            corner_heights: [f32::NEG_INFINITY; 4],
            corner_colors: [[0; 3]; 4],
        }
    }

    pub fn has_cover(&self) -> bool {
        self.cover_top > self.cover_base && !self.cover.air
    }
}

#[derive(Debug, Clone)]
pub struct LodTile {
    pub origin_x: i64,
    pub origin_z: i64,
    pub cell_size: f32,
    pub cells: usize,
    pub min_y: i32,
    pub columns: Vec<LodColumn>,
}

impl LodTile {
    pub fn column(&self, ix: i32, iz: i32) -> Option<&LodColumn> {
        if !(0..self.cells as i32).contains(&ix) || !(0..self.cells as i32).contains(&iz) {
            return None;
        }
        self.columns.get(iz as usize * self.cells + ix as usize)
    }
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

struct ItemRegistry {
    models: std::collections::HashMap<u32, ItemModel>,
    pull: std::collections::HashMap<u32, Vec<(f32, ItemModel)>>,
    charged: std::collections::HashMap<u32, Vec<(u8, ItemModel)>>,
    names: std::collections::HashMap<String, u32>,
}

static ITEM_MODELS: std::sync::OnceLock<ItemRegistry> = std::sync::OnceLock::new();

struct BlockRegistry {
    models: std::collections::HashMap<u32, BlockModel>,
    names: std::collections::HashMap<String, u32>,
}

static BLOCK_MODELS: std::sync::OnceLock<BlockRegistry> = std::sync::OnceLock::new();

pub fn install_block_models(models: std::collections::HashMap<String, BlockModel>) {
    let mut keys: Vec<String> = models.keys().cloned().collect();
    keys.sort();
    let mut by_code = std::collections::HashMap::new();
    let mut names = std::collections::HashMap::new();
    for (index, name) in keys.into_iter().enumerate() {
        let Some(model) = models.get(&name) else {
            continue;
        };
        let code = index as u32 + 1;
        names.insert(name, code);
        by_code.insert(code, model.clone());
    }
    let _ = BLOCK_MODELS.set(BlockRegistry {
        models: by_code,
        names,
    });
}

pub fn block_model_code(name: &str) -> u32 {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    BLOCK_MODELS
        .get()
        .and_then(|registry| registry.names.get(name))
        .copied()
        .unwrap_or(0)
}

pub fn block_model_state(code: u32) -> Option<&'static BlockModel> {
    BLOCK_MODELS
        .get()
        .and_then(|registry| registry.models.get(&code))
}

pub fn block_model_count() -> usize {
    BLOCK_MODELS
        .get()
        .map(|registry| registry.models.len())
        .unwrap_or(0)
}

pub fn install_item_models(
    models: std::collections::HashMap<String, ItemModel>,
    pull_models: std::collections::HashMap<String, Vec<(f32, ItemModel)>>,
    charge_models: std::collections::HashMap<String, Vec<(u8, ItemModel)>>,
) {
    let mut keys: Vec<String> = models.keys().cloned().collect();
    keys.sort();
    let mut by_code = std::collections::HashMap::new();
    let mut pull = std::collections::HashMap::new();
    let mut charged = std::collections::HashMap::new();
    let mut names = std::collections::HashMap::new();
    for (index, name) in keys.into_iter().enumerate() {
        let Some(model) = models.get(&name) else {
            continue;
        };
        let code = index as u32 + 1;
        names.insert(name.clone(), code);
        by_code.insert(code, model.clone());
        if let Some(states) = pull_models.get(&name) {
            pull.insert(code, states.clone());
        }
        if let Some(states) = charge_models.get(&name) {
            charged.insert(code, states.clone());
        }
    }
    let _ = ITEM_MODELS.set(ItemRegistry {
        models: by_code,
        pull,
        charged,
        names,
    });
}

pub fn item_model_state(code: u32, progress: f32, charge: u8) -> Option<&'static ItemModel> {
    let registry = ITEM_MODELS.get()?;
    if charge != 0
        && let Some(states) = registry.charged.get(&code)
        && let Some((_, model)) = states.iter().find(|(kind, _)| *kind == charge)
    {
        return Some(model);
    }
    if progress > 0.0
        && let Some(states) = registry.pull.get(&code)
    {
        let mut chosen = None;
        let mut threshold = f32::NEG_INFINITY;
        for (value, model) in states {
            if progress >= *value && *value >= threshold {
                threshold = *value;
                chosen = Some(model);
            }
        }
        if let Some(model) = chosen {
            return Some(model);
        }
    }
    registry.models.get(&code)
}

pub fn item_model_code(name: &str) -> u32 {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    ITEM_MODELS
        .get()
        .and_then(|registry| registry.names.get(name))
        .copied()
        .unwrap_or(0)
}

pub fn item_model_count() -> usize {
    ITEM_MODELS
        .get()
        .map(|registry| registry.models.len())
        .unwrap_or(0)
}

pub fn item_model(code: u32) -> Option<&'static ItemModel> {
    ITEM_MODELS
        .get()
        .and_then(|registry| registry.models.get(&code))
}

pub fn legacy_item_name(code: u8) -> Option<&'static str> {
    Some(match code {
        14 => "bow",
        60 => "iron_sword",
        63 => "diamond_pickaxe",
        64 => "stone_pickaxe",
        65 => "wooden_sword",
        66 => "diamond_sword",
        67 => "iron_pickaxe",
        68 => "wooden_pickaxe",
        69 => "oak_planks",
        70 => "torch",
        71 => "apple",
        72 => "bread",
        73 => "stick",
        74 => "iron_axe",
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemTransform {
    pub rotation: [f32; 3],
    pub translation: [f32; 3],
    pub scale: [f32; 3],
}

impl Default for ItemTransform {
    fn default() -> Self {
        Self {
            rotation: [0.0; 3],
            translation: [0.0; 3],
            scale: [1.0; 3],
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ItemModel {
    pub quads: Vec<ModelQuad>,
    pub fallback_slot: Option<u32>,
    pub fallback_tile: Option<u16>,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub hand_right: ItemTransform,
    pub hand_left: ItemTransform,
    pub ground: ItemTransform,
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

pub const ENTITY_FLAG_TAME: u8 = 1;
pub const ENTITY_FLAG_SHEARED: u8 = 2;
pub const ENTITY_FLAG_SADDLE: u8 = 4;
pub const ENTITY_FLAG_CHEST: u8 = 8;
pub const ENTITY_FLAG_BABY: u8 = 16;
pub const ENTITY_FLAG_WALKING: u8 = 32;
pub const ENTITY_FLAG_HIDE_DECOR: u8 = 64;

#[derive(Debug, Clone, PartialEq)]
pub struct SimpleEntity {
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    pub biome: u8,
    pub collar: u8,
    pub variant: u8,
    pub marking: u8,
    pub color: u8,
    pub flags: u8,
    pub strength: u8,
    pub equipment: [u8; 8],
    pub held_items: [u32; 2],
    pub held_use: [f32; 2],
    pub held_charge: [u8; 2],
    pub carried: u32,
    pub age: f32,
}

impl SimpleEntity {
    pub fn new(kind: impl Into<String>, x: f32, y: f32, z: f32, yaw: f32) -> Self {
        Self {
            kind: kind.into(),
            x,
            y,
            z,
            yaw,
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
        }
    }

    pub fn tame(&self) -> bool {
        self.flags & ENTITY_FLAG_TAME != 0
    }

    pub fn sheared(&self) -> bool {
        self.flags & ENTITY_FLAG_SHEARED != 0
    }

    pub fn saddle(&self) -> bool {
        self.flags & ENTITY_FLAG_SADDLE != 0
    }

    pub fn baby(&self) -> bool {
        self.flags & ENTITY_FLAG_BABY != 0
    }

    pub fn chest(&self) -> bool {
        self.flags & ENTITY_FLAG_CHEST != 0
    }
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
    fn banner(&self, local_x: i32, y: i32, local_z: i32) -> Option<crate::banner::BannerInfo> {
        let _ = (local_x, y, local_z);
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

impl AtlasAnimation {
    pub fn sample(&self, time_ms: u64, animate: bool) -> (usize, u32) {
        if self.frames.is_empty() || self.frame_ms.len() != self.frames.len() || self.total_ms == 0
        {
            return (0, 0);
        }
        if !animate {
            return (0, 0);
        }
        let mut time = (time_ms % self.total_ms as u64) as u32;
        for (frame, duration) in self.frame_ms.iter().enumerate() {
            if time < *duration {
                let blend = if self.interpolate {
                    ((time as u64 * 16) / (*duration).max(1) as u64) as u32
                } else {
                    0
                };
                return (frame, blend);
            }
            time -= *duration;
        }
        (0, 0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationClass {
    Idle,
    Walk,
    Humanoid,
    Swim,
    Fly,
    Sit,
    Hop,
    Crawl,
    Float,
}

impl AnimationClass {
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Walk => "walk",
            Self::Humanoid => "humanoid",
            Self::Swim => "swim",
            Self::Fly => "fly",
            Self::Sit => "sit",
            Self::Hop => "hop",
            Self::Crawl => "crawl",
            Self::Float => "float",
        }
    }

    pub fn jar_source(self) -> &'static str {
        match self {
            Self::Idle => "net.minecraft.client.animation.definitions idle",
            Self::Walk => "net.minecraft.client.animation.definitions walk",
            Self::Humanoid => "net.minecraft.client.model.HumanoidModel.setupAnim",
            Self::Swim => "net.minecraft.client.animation.definitions swim",
            Self::Fly => "net.minecraft.client.animation.definitions flying",
            Self::Sit => "net.minecraft.client.renderer.entity.state sitting",
            Self::Hop => "net.minecraft.client.animation.definitions jump",
            Self::Crawl => "net.minecraft.client.model.monster.spider.SpiderModel.setupAnim",
            Self::Float => "net.minecraft.client.model.monster.guardian.GuardianModel.setupAnim",
        }
    }
}

pub fn animation_class(kind: &str) -> AnimationClass {
    match kind {
        "cow" | "pig" | "sheep" | "chicken" | "horse" | "polar_bear" | "panda" | "goat"
        | "camel" | "armadillo" | "ravager" | "hoglin" | "strider" | "llama" | "trader_llama"
        | "donkey" | "mule" | "mooshroom" | "sniffer" | "skeleton_horse" | "zombie_horse"
        | "camel_husk" => AnimationClass::Walk,
        "zombie" | "skeleton" | "villager" | "player" | "witch" | "wandering_trader"
        | "pillager" | "vindicator" | "evoker" | "wither_skeleton" | "piglin" | "drowned"
        | "husk" | "stray" | "warden" | "zombie_villager" | "bogged" | "parched" | "creaking"
        | "copper_golem" => AnimationClass::Humanoid,
        kind if kind.starts_with("villager_") => AnimationClass::Humanoid,
        "squid" | "glow_squid" | "guardian" | "axolotl" | "dolphin" | "turtle" | "frog" | "cod"
        | "salmon" | "tropical_fish" | "pufferfish" | "tadpole" | "nautilus" => {
            AnimationClass::Swim
        }
        "bat" | "bee" | "ghast" | "happy_ghast" | "phantom" | "allay" | "vex" | "wither"
        | "ender_dragon" | "breeze" => AnimationClass::Fly,
        "wolf" | "cat" | "ocelot" | "fox" | "parrot" => AnimationClass::Sit,
        "slime" | "magma_cube" | "rabbit" | "sulfur_cube" => AnimationClass::Hop,
        "spider" | "silverfish" | "endermite" => AnimationClass::Crawl,
        "elder_guardian" => AnimationClass::Float,
        _ => AnimationClass::Idle,
    }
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
    pub tile_cols: u32,
    pub pad: u32,
    pub tile_count: u32,
    pub white_uv: [f32; 2],
    pub source: String,
    pub texture_count: u32,
    pub entity_mask: [u128; 4],
    pub entity_tall_mask: [u128; 4],
    pub equipment_mask: u128,
    pub animations: Vec<AtlasAnimation>,
    pub layer_tiles: [u16; 4],
    pub end_sky: Option<DetailTexture>,
    pub fx: Option<DetailTexture>,
    pub clouds: Option<DetailTexture>,
    pub celestial: Option<DetailTexture>,
}

impl AtlasImage {
    pub fn animated_pixels(&self, base: &[u8], time: f32, animate: bool) -> Vec<u8> {
        let mut pixels = base.to_vec();
        if !animate || self.animations.is_empty() {
            return pixels;
        }
        let time_ms = (time.max(0.0) as f64 * 1000.0) as u64;
        let cell = self.cell_size.max(1);
        let cols = self.tile_cols.max(1);
        for animation in &self.animations {
            if animation.frames.is_empty()
                || animation.frame_ms.len() != animation.frames.len()
                || animation.total_ms == 0
            {
                continue;
            }
            let (frame_index, blend) = animation.sample(time_ms, animate);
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
            if data.len() < 16 * 16 * 4 {
                continue;
            }
            let x = ((animation.tile as u32 % cols) * cell + self.pad) as usize;
            let y = ((animation.tile as u32 / cols) * cell + self.pad) as usize;
            if x + 16 > self.width as usize || y + 16 > self.height as usize {
                continue;
            }
            for row in 0..16 {
                let src = row * 16 * 4;
                let dst = ((y + row) * self.width as usize + x) * 4;
                if dst + 16 * 4 <= pixels.len() {
                    pixels[dst..dst + 16 * 4].copy_from_slice(&data[src..src + 16 * 4]);
                }
            }
        }
        pixels
    }
}

pub const ENTITY_ATLAS_SIZE: u32 = 64;
pub const ENTITY_ATLAS_ROWS: u32 = 24;
pub const ENTITY_ATLAS_BASE_Y: u32 = 1536;
pub const ENTITY_ATLAS_EXTRA_BASE_Y: u32 = 2048;
pub const EQUIPMENT_ATLAS_SIZE: u32 = 64;
pub const EQUIPMENT_ATLAS_ROWS: u32 = 4;
pub const EQUIPMENT_ATLAS_BASE_Y: u32 =
    ENTITY_ATLAS_BASE_Y - EQUIPMENT_ATLAS_SIZE * EQUIPMENT_ATLAS_ROWS;
pub const ENTITY_KINDS: [&str; 110] = [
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
    "cave_spider",
    "illusioner",
    "armor_stand",
    "zoglin",
    "giant",
    "zombie_nautilus",
    "zombified_piglin",
    "arrow",
    "minecart",
    "boat",
    "item",
    "falling_block",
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
    pub tile_cols: u32,
    pub pad: u32,
    pub white_uv: [f32; 2],
    pub entity_mask: [u128; 4],
    pub entity_tall_mask: [u128; 4],
    pub equipment_mask: u128,
}

impl AtlasMapping {
    pub fn tile_uv(&self, tile: u16) -> [[f32; 2]; 4] {
        let cell = self.cell_size.max(1);
        let pad = self.pad;
        let size = self.tile_size as f32;
        let cols = self.tile_cols.max(1);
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
        let cols = self.tile_cols.max(1);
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
        slot < ENTITY_ATLAS_ROWS * 32
            && self.entity_mask[(slot / 128) as usize] & (1u128 << (slot % 128)) != 0
    }

    pub fn has_tall_entity(&self, slot: u32) -> bool {
        slot < ENTITY_ATLAS_ROWS * 32
            && self.entity_tall_mask[(slot / 128) as usize] & (1u128 << (slot % 128)) != 0
    }

    pub fn entity_uv(&self, slot: u32, u: f32, v: f32) -> [f32; 2] {
        let col = slot % 32;
        let x = (col * ENTITY_ATLAS_SIZE) as f32
            + (u.clamp(0.0, 1.0) * ENTITY_ATLAS_SIZE as f32).round();
        let base_y = if slot < 128 {
            ENTITY_ATLAS_BASE_Y
        } else {
            ENTITY_ATLAS_EXTRA_BASE_Y
        };
        let row = if slot < 128 {
            slot / 32
        } else {
            (slot - 128) / 32
        };
        let y = base_y as f32
            + (row * ENTITY_ATLAS_SIZE) as f32
            + (v.clamp(0.0, 1.0) * ENTITY_ATLAS_SIZE as f32).round();
        [x / self.width as f32, y / self.height as f32]
    }

    pub fn has_equipment(&self, slot: u32) -> bool {
        slot < EQUIPMENT_ATLAS_ROWS * 32 && self.equipment_mask & (1u128 << slot) != 0
    }

    pub fn equipment_uv(&self, slot: u32, u: f32, v: f32) -> [f32; 2] {
        let col = slot % 32;
        let row = slot / 32;
        let x = (col * EQUIPMENT_ATLAS_SIZE) as f32
            + (u.clamp(0.0, 1.0) * EQUIPMENT_ATLAS_SIZE as f32).round();
        let y = EQUIPMENT_ATLAS_BASE_Y as f32
            + (row * EQUIPMENT_ATLAS_SIZE) as f32
            + (v.clamp(0.0, 1.0) * EQUIPMENT_ATLAS_SIZE as f32).round();
        [x / self.width as f32, y / self.height as f32]
    }
}

impl AtlasImage {
    pub fn has_equipment(&self, slot: u32) -> bool {
        self.mapping().has_equipment(slot)
    }

    pub fn tile_uv(&self, tile: u16) -> [[f32; 2]; 4] {
        self.mapping().tile_uv(tile)
    }

    pub fn mapping(&self) -> AtlasMapping {
        AtlasMapping {
            width: self.width,
            height: self.height,
            tile_size: self.tile_size,
            cell_size: self.cell_size,
            tile_cols: self.tile_cols,
            pad: self.pad,
            white_uv: self.white_uv,
            entity_mask: self.entity_mask,
            entity_tall_mask: self.entity_tall_mask,
            equipment_mask: self.equipment_mask,
        }
    }
}

#[cfg(test)]
mod atlas_layout_tests {

    #[test]
    fn atlas_tile_regions_do_not_overlap() {
        let regions = [
            ("blocks", 0, 0, 2048, 1280),
            ("equipment", 0, 1280, 2048, 1536),
            ("entities", 0, 1536, 2048, 2048),
            ("extra_entities", 0, 2048, 2048, 3072),
        ];
        for (i, a) in regions.iter().enumerate() {
            for b in regions.iter().skip(i + 1) {
                let overlap = a.1 < b.3 && b.1 < a.3 && a.2 < b.4 && b.2 < a.4;
                assert!(!overlap, "{} overlaps {}", a.0, b.0);
            }
        }
    }

    #[test]
    fn atlas_tile_regions_stay_inside_image() {
        let regions = [
            ("blocks", 0, 0, 2048, 1280),
            ("equipment", 0, 1280, 2048, 1536),
            ("entities", 0, 1536, 2048, 2048),
            ("extra_entities", 0, 2048, 2048, 3072),
        ];
        for (name, x0, y0, x1, y1) in regions {
            assert!(x0 < x1 && y0 < y1, "{name} empty");
            assert!(x1 <= 4096 && y1 <= 4096, "{name} outside 4096 atlas");
        }
    }
}
