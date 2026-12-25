use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VoxelFluid {
    None,
    Water,
    Lava,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LodLayer {
    pub block: VoxelBlock,
    pub core: u16,
    pub bottom: f32,
    pub top: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LodColumn {
    pub ground: Option<LodLayer>,
    pub water: Option<LodLayer>,
    pub cover: Option<LodLayer>,
}

#[derive(Debug, Clone)]
pub struct LodTile {
    pub origin_x: i64,
    pub origin_z: i64,
    pub step: i32,
    pub cells: usize,
    pub columns: Vec<LodColumn>,
    pub biomes: Vec<u16>,
}

impl LodTile {
    pub fn column(&self, x: i32, z: i32) -> &LodColumn {
        &self.columns[(z + 1) as usize * (self.cells + 2) + (x + 1) as usize]
    }
}

pub const NO_FACE: u8 = 6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelQuad {
    pub corners: [[f32; 3]; 4],
    pub tile: u16,
    pub uv: [[f32; 2]; 4],
    pub shade: f32,
    pub dir: u8,
    pub cull: u8,
    pub emission: u8,
    pub tint_index: i8,
    pub translucent: bool,
    pub entity_slot: i16,
}

impl Default for ModelQuad {
    fn default() -> Self {
        Self {
            corners: [[0.0; 3]; 4],
            tile: 0,
            uv: [[0.0; 2]; 4],
            shade: 1.0,
            dir: 2,
            cull: NO_FACE,
            emission: 0,
            tint_index: -1,
            translucent: false,
            entity_slot: -1,
        }
    }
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

pub type ModelOption = (u32, Vec<ModelQuad>);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockModel {
    pub quads: Vec<ModelQuad>,
    pub parts: Vec<Vec<ModelOption>>,
    pub multipart: bool,
    pub ambient_occlusion: bool,
}

impl BlockModel {
    pub fn is_empty(&self) -> bool {
        self.quads.is_empty()
    }

    pub fn for_each_at(&self, position: [i32; 3], mut visit: impl FnMut(&ModelQuad)) {
        if self.parts.is_empty() {
            self.quads.iter().for_each(visit);
            return;
        }
        let mut random = JavaRandom::new(position_seed(position));
        let part_seed = self.multipart.then(|| random.next_long());
        for options in &self.parts {
            if let Some(seed) = part_seed {
                random = JavaRandom::new(seed);
            }
            let total: u32 = options.iter().map(|(weight, _)| weight).sum();
            let mut pick = if options.len() > 1 && total > 0 {
                random.next_int(total as i32) as u32
            } else {
                0
            };
            for (weight, quads) in options {
                if pick < *weight || options.len() == 1 {
                    quads.iter().for_each(&mut visit);
                    break;
                }
                pick -= weight;
            }
        }
    }
}

pub fn position_seed([x, y, z]: [i32; 3]) -> i64 {
    let mixed = i64::from(x.wrapping_mul(3_129_871))
        ^ i64::from(z).wrapping_mul(116_129_781)
        ^ i64::from(y);
    mixed
        .wrapping_mul(mixed)
        .wrapping_mul(42_317_861)
        .wrapping_add(mixed.wrapping_mul(11))
        >> 16
}

struct JavaRandom(u64);

impl JavaRandom {
    const MASK: u64 = (1 << 48) - 1;

    fn new(seed: i64) -> Self {
        Self((seed as u64 ^ 0x5_DEEC_E66D) & Self::MASK)
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.0 = self.0.wrapping_mul(0x5_DEEC_E66D).wrapping_add(11) & Self::MASK;
        (self.0 >> (48 - bits)) as i32
    }

    fn next_long(&mut self) -> i64 {
        (i64::from(self.next(32)) << 32).wrapping_add(i64::from(self.next(32)))
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        if bound & (bound - 1) == 0 {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let value = bits % bound;
            if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                return value;
            }
        }
    }
}

pub const TRAIT_SHADES: u8 = 1;
pub const TRAIT_SOLID: u8 = 2;
pub const TRAIT_FULL_BRIGHT: u8 = 4;
pub const TRAIT_FULL_COLLISION: u8 = 8;
pub const TRAIT_LEAVES: u8 = 16;
pub const TRAIT_SHEER: u8 = 32;
pub const TRAIT_SWAY: u8 = 64;
pub const TRAIT_SWAY_TOP: u8 = 128;
pub const SKIP_VERTICAL_ONLY: u16 = 0x8000;
pub const FLUID_FALLING: u8 = 0x10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ModelOffset {
    #[default]
    None,
    Flat,
    FlatHalf,
    Tall,
    TallHalf,
}

impl ModelOffset {
    pub fn at(self, x: i32, z: i32) -> [f32; 3] {
        let (width, height) = match self {
            Self::None => return [0.0; 3],
            Self::Flat => (0.25, 0.0),
            Self::FlatHalf => (0.125, 0.0),
            Self::Tall => (0.25, 0.2),
            Self::TallHalf => (0.25, 0.1),
        };
        let seed = position_seed([x, 0, z]);
        let part = |shift: u32| ((seed >> shift) & 15) as f32 / 15.0;
        [
            ((part(0) - 0.5) * 0.5).clamp(-width, width),
            (part(4) - 1.0) * height,
            ((part(8) - 0.5) * 0.5).clamp(-width, width),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct BlockTraits {
    pub occlusion: u8,
    pub dampening: u8,
    pub fluid_level: u8,
    pub flags: u8,
    pub skip: u16,
    pub offset: ModelOffset,
}

impl BlockTraits {
    pub const fn cube(opaque: bool) -> Self {
        Self {
            occlusion: if opaque { 0x3f } else { 0 },
            dampening: if opaque { 15 } else { 0 },
            fluid_level: 0,
            flags: if opaque {
                TRAIT_SHADES | TRAIT_SOLID | TRAIT_FULL_COLLISION
            } else {
                0
            },
            skip: 0,
            offset: ModelOffset::None,
        }
    }

    pub const fn source_fluid() -> Self {
        Self {
            occlusion: 0,
            dampening: 1,
            fluid_level: 8,
            flags: 0,
            skip: 0,
            offset: ModelOffset::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cell {
    pub traits: BlockTraits,
    pub emission: u8,
    pub fluid: VoxelFluid,
    pub air: bool,
}

impl Cell {
    pub const AIR: Self = Self {
        traits: BlockTraits::cube(false),
        emission: 0,
        fluid: VoxelFluid::None,
        air: true,
    };

    pub fn has(&self, flag: u8) -> bool {
        self.traits.flags & flag != 0
    }

    pub fn hides(&self, face: usize) -> bool {
        self.traits.occlusion & (1 << (face ^ 1)) != 0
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
    pub tinted: u8,
    pub overlay_tile: u16,
    pub cactus: bool,
    pub model_id: u16,
    pub waterlogged: bool,
    pub emission: u8,
    pub fluid_tile: u16,
    pub layer: u8,
    pub tint_kind: u8,
    pub traits: BlockTraits,
}

impl VoxelBlock {
    pub fn cell(&self) -> Cell {
        Cell {
            traits: self.traits,
            emission: if self.fluid == VoxelFluid::Lava {
                15
            } else {
                self.emission
            },
            fluid: if self.waterlogged {
                VoxelFluid::Water
            } else {
                self.fluid
            },
            air: self.air,
        }
    }

    pub fn face_tint(&self, face: usize) -> [u8; 3] {
        if self.tinted & 1 << face != 0 {
            self.tint
        } else {
            [255; 3]
        }
    }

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
            tinted: 0x3f,
            overlay_tile: 0,
            cactus: false,
            model_id: 0,
            waterlogged: false,
            emission: 0,
            fluid_tile: 0,
            layer: 0,
            tint_kind: 0,
            traits: match fluid {
                VoxelFluid::None => BlockTraits::cube(opaque),
                _ => BlockTraits::source_fluid(),
            },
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
            tinted: 0x3f,
            overlay_tile: 0,
            cactus: false,
            model_id: 0,
            waterlogged: false,
            emission: 0,
            fluid_tile: 0,
            layer: 0,
            tint_kind: 0,
            traits: BlockTraits::cube(false),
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
    fn cell(&self, local_x: i32, y: i32, local_z: i32) -> Option<Cell> {
        self.voxel(local_x, y, local_z).map(|block| block.cell())
    }
    fn top_y(&self) -> i32 {
        self.min_y() + self.height() - 1
    }
    fn cell_palette(&self) -> Option<(&[u16], Vec<Cell>)> {
        None
    }
    fn even_vertical_shade(&self) -> bool {
        false
    }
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
    pub size: [u32; 2],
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

    pub fn blended(&self, frame: usize, blend: u32) -> Cow<'_, [u8]> {
        let current = &self.frames[frame];
        if blend == 0 {
            return Cow::Borrowed(current);
        }
        let next = &self.frames[(frame + 1) % self.frames.len()];
        let mix = |(a, b): (&u8, &u8)| {
            ((u32::from(*a) * (16 - blend) + u32::from(*b) * blend + 8) / 16) as u8
        };
        Cow::Owned(current.iter().zip(next).map(mix).collect())
    }
}

pub fn atlas_source_texel(level: u32, pixel: usize, side: usize) -> usize {
    let unit = 1i32 << level;
    let base = (pixel as i32 * 2 + 1) * unit / 2 - ATLAS_PAD as i32;
    base.div_euclid(unit).clamp(0, side as i32 - 1) as usize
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

impl DetailTexture {
    fn sample(&self, u: f32, v: f32) -> Option<[f32; 3]> {
        let (width, height) = (self.width as usize, self.height as usize);
        let x = ((u.rem_euclid(1.0) * width as f32) as usize).min(width.checked_sub(1)?);
        let y = ((v.rem_euclid(1.0) * height as f32) as usize).min(height.checked_sub(1)?);
        let texel = self.rgba.as_chunks::<4>().0.get(y * width + x)?;
        Some([texel[0], texel[1], texel[2]].map(|channel| f32::from(channel) / 255.0))
    }
}

const PORTAL_COLORS: [[f32; 3]; 16] = [
    [0.022087, 0.098399, 0.110818],
    [0.011892, 0.095924, 0.089485],
    [0.027636, 0.101689, 0.100326],
    [0.046564, 0.109883, 0.114838],
    [0.064901, 0.117696, 0.097189],
    [0.063761, 0.086895, 0.123646],
    [0.084817, 0.111994, 0.166380],
    [0.097489, 0.154120, 0.091064],
    [0.106152, 0.131144, 0.195191],
    [0.097721, 0.110188, 0.187229],
    [0.133516, 0.138278, 0.148582],
    [0.070006, 0.243332, 0.235792],
    [0.196766, 0.142899, 0.214696],
    [0.047281, 0.315338, 0.321970],
    [0.204675, 0.390010, 0.302066],
    [0.080955, 0.314821, 0.661491],
];

#[derive(Clone, Debug, Default)]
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
    pub flow_tiles: [u16; 3],
    pub end_sky: Option<DetailTexture>,
    pub end_portal: Option<DetailTexture>,
    pub clouds: Option<DetailTexture>,
    pub environment: Option<DetailTexture>,
}

impl AtlasImage {
    pub fn animated_pixels(&self, base: &[u8], time: f32, animate: bool) -> Vec<u8> {
        let mut pixels = base.to_vec();
        if !animate || self.animations.is_empty() {
            return pixels;
        }
        let time_ms = (time.max(0.0) as f64 * 1000.0) as u64;
        let mapping = self.mapping();
        for animation in &self.animations {
            if animation.frames.is_empty()
                || animation.frame_ms.len() != animation.frames.len()
                || animation.total_ms == 0
            {
                continue;
            }
            let (frame_index, blend) = animation.sample(time_ms, animate);
            let data = animation.blended(frame_index, blend);
            let [width, height] = animation.size.map(|side| side as usize);
            let (x, y) = mapping.tile_origin(animation.tile);
            let (x, y) = (x as usize, y as usize);
            if data.len() < width * height * 4
                || x + width > self.width as usize
                || y + height > self.height as usize
            {
                continue;
            }
            for row in 0..height {
                let src = row * width * 4;
                let dst = ((y + row) * self.width as usize + x) * 4;
                pixels[dst..dst + width * 4].copy_from_slice(&data[src..src + width * 4]);
            }
        }
        pixels
    }
}

pub const ATLAS_SIZE: u32 = 4096;
pub const ATLAS_CELL: u32 = 32;
pub const ATLAS_PAD: u32 = 8;
pub const ATLAS_TILE_COLS: u32 = ATLAS_SIZE / ATLAS_CELL;
pub const ATLAS_MIP_LEVELS: u32 = 5;
pub const ENTITY_ATLAS_SIZE: u32 = 64;
pub const ENTITY_ATLAS_ROWS: u32 = 24;
pub const ENTITY_ATLAS_BASE_Y: u32 = 1536;
pub const ENTITY_ATLAS_EXTRA_BASE_Y: u32 = 2048;
pub const EQUIPMENT_ATLAS_SIZE: u32 = 64;
pub const EQUIPMENT_ATLAS_ROWS: u32 = 4;
pub const EQUIPMENT_ATLAS_BASE_Y: u32 =
    ENTITY_ATLAS_BASE_Y - EQUIPMENT_ATLAS_SIZE * EQUIPMENT_ATLAS_ROWS;
const _: () = {
    assert!(EQUIPMENT_ATLAS_BASE_Y.is_multiple_of(ATLAS_CELL));
    assert!(ATLAS_CELL >= 16 + 2 * ATLAS_PAD);
    assert!(ATLAS_PAD.is_multiple_of(1 << (ATLAS_MIP_LEVELS - 2)));
    assert!(ENTITY_ATLAS_EXTRA_BASE_Y >= ENTITY_ATLAS_BASE_Y + 8 * ENTITY_ATLAS_SIZE);
    assert!(ENTITY_ATLAS_EXTRA_BASE_Y + (ENTITY_ATLAS_ROWS - 4) * ENTITY_ATLAS_SIZE <= ATLAS_SIZE);
};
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

#[derive(Debug, Clone, Copy, Default, PartialEq)]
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
    pub flow_tiles: [u16; 3],
}

impl AtlasMapping {
    pub fn tile_origin(&self, tile: u16) -> (u32, u32) {
        let cols = self.tile_cols.max(1);
        let tile = u32::from(tile);
        (
            tile % cols * self.cell_size + self.pad,
            tile / cols * self.cell_size + self.pad,
        )
    }

    pub fn tile_uv(&self, tile: u16) -> [[f32; 2]; 4] {
        [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]].map(|[u, v]| self.tile_uv_at(tile, u, v))
    }

    pub fn tile_uv_at(&self, tile: u16, u: f32, v: f32) -> [f32; 2] {
        let (x, y) = self.tile_origin(tile);
        let size = self.tile_size as f32;
        [
            (x as f32 + u * size) / self.width as f32,
            (y as f32 + v * size) / self.height as f32,
        ]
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
    pub fn portal_color(&self, [x, y]: [f32; 2], layers: usize, time: f32) -> [f32; 3] {
        let sample = |texture: &Option<DetailTexture>, u: f32, v: f32| {
            let texture = texture.as_ref();
            texture
                .and_then(|texture| texture.sample(u, v))
                .unwrap_or_default()
        };
        let day = time * 20.0 / 24000.0 % 1.0;
        let sky = sample(&self.end_sky, x, y);
        let mut color: [f32; 3] = std::array::from_fn(|index| sky[index] * PORTAL_COLORS[0][index]);
        for (index, palette) in PORTAL_COLORS.iter().enumerate().take(layers) {
            let layer = (index + 1) as f32;
            let s = x * 0.5 + 0.25 + 17.0 / layer;
            let t = y * 0.5 + 0.25 + (2.0 + layer / 1.5) * (day * 1.5);
            let (sin, cos) = ((layer * layer * 4321.0 + layer * 9.0) * 2.0)
                .to_radians()
                .sin_cos();
            let scale = (4.5 - layer / 4.0) * 2.0;
            let (u, v) = (scale * (s * cos - t * sin), scale * (s * sin + t * cos));
            let texel = sample(&self.end_portal, u, v);
            for channel in 0..3 {
                color[channel] += texel[channel] * palette[channel];
            }
        }
        color
    }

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
            flow_tiles: self.flow_tiles,
        }
    }
}

#[cfg(test)]
mod model_tests {
    use super::*;

    #[test]
    fn tiles_map_to_padded_cells() {
        let mapping = AtlasMapping {
            width: ATLAS_SIZE,
            height: ATLAS_SIZE,
            tile_size: 16,
            cell_size: ATLAS_CELL,
            tile_cols: ATLAS_TILE_COLS,
            pad: ATLAS_PAD,
            ..AtlasMapping::default()
        };
        assert_eq!(mapping.tile_origin(129), (40, 40));
        assert_eq!(
            mapping.tile_uv(129)[2],
            [56.0 / ATLAS_SIZE as f32, 40.0 / ATLAS_SIZE as f32]
        );
        assert_eq!(mapping.tile_uv_at(0, 2.0, 0.0)[0] * ATLAS_SIZE as f32, 40.0);
    }

    #[test]
    fn java_random_matches_reference_values() {
        let mut random = JavaRandom::new(42);
        assert_eq!(random.next_int(10), 0);
        assert_eq!(random.next_int(10), 3);
        assert_eq!(random.next_int(16), 10);
        assert_eq!(JavaRandom::new(0).next_long(), -4962768465676381896);
    }

    #[test]
    fn weighted_options_follow_position_and_keep_single_options() {
        let quad = |tile| ModelQuad {
            tile,
            ..ModelQuad::default()
        };
        let model = BlockModel {
            quads: vec![quad(1), quad(9)],
            parts: vec![
                vec![(1, vec![quad(1)]), (3, vec![quad(2)])],
                vec![(1, vec![quad(9)])],
            ],
            ..BlockModel::default()
        };
        let mut counts = [0usize; 10];
        for x in 0..64 {
            for z in 0..64 {
                model.for_each_at([x, 70, z], |quad| counts[quad.tile as usize] += 1);
            }
        }
        assert_eq!(counts[9], 64 * 64);
        assert_eq!(counts[1] + counts[2], 64 * 64);
        assert!((900..1150).contains(&counts[1]), "{}", counts[1]);
    }
}
