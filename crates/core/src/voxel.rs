use crate::actor::Mob;
use crate::particle::Spray;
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
    pub lit: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LodBox {
    pub block: VoxelBlock,
    pub low: [f32; 3],
    pub high: [f32; 3],
    pub faces: u8,
}

#[derive(Debug, Clone)]
pub struct LodTile {
    pub origin_x: i64,
    pub origin_z: i64,
    pub step: i32,
    pub cells: usize,
    pub columns: Vec<LodColumn>,
    pub boxes: Vec<LodBox>,
    pub biomes: Vec<u16>,
}

impl LodTile {
    pub fn sheets(&self) -> usize {
        self.columns.len() / (self.cells + 2).pow(2)
    }

    pub fn column(&self, x: i32, z: i32) -> &LodColumn {
        self.layer(0, x, z)
    }

    pub fn layer(&self, sheet: usize, x: i32, z: i32) -> &LodColumn {
        let side = self.cells + 2;
        &self.columns[(sheet * side + (z + 1) as usize) * side + (x + 1) as usize]
    }

    pub fn floors(&self) -> Vec<Option<(f32, &VoxelBlock)>> {
        let side = self.cells as i32;
        (0..side * side)
            .map(|index| {
                let column = self.column(index % side, index / side);
                let layers = [&column.ground, &column.water, &column.cover];
                let layers = layers.into_iter().flatten();
                layers
                    .max_by(|a, b| a.top.total_cmp(&b.top))
                    .map(|layer| (layer.top, &layer.block))
            })
            .collect()
    }

    pub fn tops(&self) -> Vec<Option<(f32, &VoxelBlock)>> {
        const UP: u8 = 1 << 2;
        let mut tops = self.floors();
        for part in self.boxes.iter().filter(|part| part.faces & UP != 0) {
            let cell = |edge: f32| (edge / self.step as f32 - 0.5).ceil().max(0.0) as usize;
            let [left, front] = [part.low[0], part.low[2]].map(cell);
            let [right, back] = [part.high[0], part.high[2]].map(|edge| cell(edge).min(self.cells));
            for index in (front..back).flat_map(|z| (left..right).map(move |x| z * self.cells + x))
            {
                if tops[index].is_none_or(|(top, _)| top < part.high[1]) {
                    tops[index] = Some((part.high[1], &part.block));
                }
            }
        }
        tops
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
    pub dull: bool,
    pub tint_index: i8,
    pub translucent: bool,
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
            dull: false,
            tint_index: -1,
            translucent: false,
        }
    }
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
pub const FACE_STEPS: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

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
    pub spray: Spray,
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
            spray: Spray::None,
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
            spray: Spray::None,
            tint_kind: 0,
            traits: BlockTraits::cube(false),
        }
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
    fn mobs(&self) -> &[Mob] {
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
    pub animations: Vec<AtlasAnimation>,
    pub flow_tiles: [u16; 3],
    pub speck_tiles: Vec<Vec<u16>>,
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
pub const SHEET_TOP: u32 = 1280;
pub const SHEET_BOTTOM: u32 = 4000;
const _: () = {
    assert!(SHEET_TOP.is_multiple_of(ATLAS_CELL));
    assert!(ATLAS_CELL >= 16 + 2 * ATLAS_PAD);
    assert!(ATLAS_PAD.is_multiple_of(1 << (ATLAS_MIP_LEVELS - 2)));
};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AtlasMapping {
    pub width: u32,
    pub height: u32,
    pub tile_size: u32,
    pub cell_size: u32,
    pub tile_cols: u32,
    pub pad: u32,
    pub white_uv: [f32; 2],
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
