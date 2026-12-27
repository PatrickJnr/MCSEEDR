use crate::actors::MobSpot;
use crate::light::ColumnLight;
use crate::mesh::Vertex;
use crate::voxel::{GpuChunkMesh, GpuMesh, SpraySpot, unit_byte};
use bytemuck::{Pod, Zeroable};
use mcseedr_core::{ATLAS_CELL, ATLAS_PAD, ATLAS_SIZE, AtlasImage, SHEET_TOP};
use std::f32::consts::TAU;

pub(crate) const KIND_PLAIN: u8 = 0;
pub(crate) const KIND_WATER_TOP: u8 = 1;
pub(crate) const KIND_WATER_SIDE: u8 = 2;
pub(crate) const KIND_LAVA: u8 = 3;
pub(crate) const KIND_PORTAL: u8 = 4;
pub(crate) const KIND_PLANT: u8 = 5;
pub(crate) const KIND_LEAVES: u8 = 6;
pub(crate) const KIND_GATEWAY: u8 = 7;
pub(crate) const KIND_FAR: u8 = 8;
pub(crate) const KIND_CULLED: u8 = 16;
pub(crate) const KIND_GLOW: u8 = 17;
pub(crate) const LEAF_SWAY: u8 = 30;
pub(crate) const WATER_DEPTH_SPAN: f32 = 16.0;
pub(crate) const MOST_SECTIONS: usize = 64;
pub(crate) const FACINGS: [(usize, f32); 7] = [
    (0, 1.0),
    (2, 1.0),
    (0, -1.0),
    (2, -1.0),
    (1, 1.0),
    (1, 0.0),
    (1, -1.0),
];
const SECTION_HEIGHT: f32 = 16.0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct BlockVertex {
    pub position: [f32; 3],
    pub uv: [u16; 2],
    pub color: [u8; 4],
    pub shade: [u8; 4],
    pub light: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Section {
    pub low: [f32; 3],
    pub high: [f32; 3],
    pub hidden_by: u64,
    pub water: [u32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Layer {
    Solid,
    Cutout,
    Water,
    Blend,
}

pub(crate) type LayeredQuad = (Layer, i32, [BlockVertex; 4]);

pub fn mesh_id(level: u8, x: i64, z: i64) -> u64 {
    let part = |value: i64| (value & 0xFFF_FFFF) as u64;
    (u64::from(level) + 1) << 56 | part(x) << 28 | part(z)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PackedMesh {
    pub origin: [f64; 3],
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub blocks: Vec<BlockVertex>,
    pub mobs: Vec<MobSpot>,
    pub sprays: Vec<SpraySpot>,
    pub light: ColumnLight,
    pub sections: Vec<Section>,
    pub solid: Vec<u32>,
    pub cutout: Vec<u32>,
    pub blend: [u32; 2],
    pub water_level: [f32; 2],
}

#[derive(Clone, Debug, Default)]
pub struct SolidTiles(Vec<bool>);

impl SolidTiles {
    pub fn of(atlas: &AtlasImage) -> Self {
        let Some(pixels) = atlas.mip_levels.first() else {
            return Self::default();
        };
        let columns = ATLAS_SIZE / ATLAS_CELL;
        let opaque = |cell: u32| {
            let (left, top) = (cell % columns * ATLAS_CELL, cell / columns * ATLAS_CELL);
            (top + ATLAS_PAD..top + ATLAS_CELL - ATLAS_PAD).all(|y| {
                (left + ATLAS_PAD..left + ATLAS_CELL - ATLAS_PAD)
                    .all(|x| pixels.get(((y * atlas.width + x) * 4 + 3) as usize) == Some(&255))
            })
        };
        let mut solid: Vec<bool> = (0..SHEET_TOP / ATLAS_CELL * columns).map(opaque).collect();
        for animation in &atlas.animations {
            let see_through = animation.frames.iter().any(|frame| {
                let [width, height] = animation.size.map(|side| side as usize);
                let level = &frame[..(width * height * 4).min(frame.len())];
                level.iter().skip(3).step_by(4).any(|alpha| *alpha < 255)
            });
            if let Some(tile) = solid.get_mut(usize::from(animation.tile)) {
                *tile &= !see_through;
            }
        }
        Self(solid)
    }

    fn covers(&self, corners: &[Vertex]) -> bool {
        let center = |axis: usize| corners.iter().map(|vertex| vertex.uv[axis]).sum::<f32>() / 4.0;
        let cell = |value: f32| (value * (ATLAS_SIZE / ATLAS_CELL) as f32) as usize;
        self.0
            .get(cell(center(1)) * (ATLAS_SIZE / ATLAS_CELL) as usize + cell(center(0)))
            .is_some_and(|solid| *solid)
    }
}

fn unit_word(value: f32) -> u16 {
    (value * 65535.0).round().clamp(0.0, 65535.0) as u16
}

fn kind_of(corners: &[Vertex]) -> u8 {
    match corners[0].kind {
        KIND_PLAIN if corners.iter().all(|vertex| vertex.shade[2] == LEAF_SWAY) => KIND_LEAVES,
        KIND_PLAIN if corners.iter().any(|vertex| vertex.shade[2] != 0) => KIND_PLANT,
        kind => kind,
    }
}

fn pack_vertex(vertex: &Vertex, kind: u8) -> BlockVertex {
    let mut shade = vertex.shade;
    let mut flow = 0;
    if kind == KIND_WATER_TOP {
        let [depth, shore, open] = vertex.water;
        shade[1] = unit_byte(open);
        shade[2] = unit_byte(depth / WATER_DEPTH_SPAN);
        shade[3] = unit_byte(shore);
    }
    if matches!(kind, KIND_WATER_TOP | KIND_WATER_SIDE) {
        let [x, z] = vertex.flow;
        if x != 0.0 || z != 0.0 {
            flow = 1 + (z.atan2(x).rem_euclid(TAU) / TAU * 254.0).round() as u8;
        }
    }
    BlockVertex {
        position: vertex.position,
        uv: vertex.uv.map(unit_word),
        color: vertex.color,
        shade,
        light: [unit_byte(vertex.light), unit_byte(vertex.glow), kind, flow],
    }
}

fn widest_level(quads: &[LayeredQuad]) -> [f32; 2] {
    let mut levels: Vec<[f32; 2]> = Vec::new();
    for (_, _, corners) in quads {
        let [a, b, c, d] = corners.map(|vertex| vertex.position);
        let water = corners[0].light[2] & (KIND_FAR - 1) == KIND_WATER_TOP;
        if !water || [b, c, d].iter().any(|at| at[1] != a[1]) {
            continue;
        }
        let area = (c[0] - a[0]).abs() * (c[2] - a[2]).abs();
        match levels.iter_mut().find(|[level, _]| *level == a[1]) {
            Some([_, total]) => *total += area,
            None => levels.push([a[1], area]),
        }
    }
    levels
        .into_iter()
        .max_by(|left, right| left[1].total_cmp(&right[1]))
        .unwrap_or_default()
}

fn quads(mesh: &GpuMesh) -> impl Iterator<Item = [Vertex; 4]> + '_ {
    let corners = mesh.vertices.as_chunks::<4>().0;
    let indices = mesh.indices.as_chunks::<6>().0;
    corners.iter().zip(indices).map(|(corners, order)| {
        let mut corners = *corners;
        corners.rotate_left((order[0] % 4) as usize);
        corners
    })
}

pub(crate) fn facing(corners: &[BlockVertex; 4]) -> usize {
    let [a, b, c, d] = corners.map(|vertex| vertex.position);
    let across: [f32; 3] = std::array::from_fn(|axis| c[axis] - a[axis]);
    let other: [f32; 3] = std::array::from_fn(|axis| d[axis] - b[axis]);
    let normal: [f32; 3] = std::array::from_fn(|axis| {
        let (next, last) = ((axis + 1) % 3, (axis + 2) % 3);
        across[next] * other[last] - across[last] * other[next]
    });
    let length = normal.iter().map(|part| part * part).sum::<f32>().sqrt();
    let toward = |(axis, sign): &(usize, f32)| normal[*axis] * sign > 0.9999 * length;
    let slanted = FACINGS.iter().position(|(_, sign)| *sign == 0.0);
    let found = FACINGS.iter().position(toward).or(slanted);
    found.unwrap_or_default()
}

pub(crate) fn layered(mesh: &GpuChunkMesh, solid: &SolidTiles) -> Vec<LayeredQuad> {
    let mut found: Vec<LayeredQuad> =
        Vec::with_capacity((mesh.opaque.vertices.len() + mesh.translucent.vertices.len()) / 4);
    let mut add = |layer: Option<Layer>, corners: [Vertex; 4]| {
        let kind = kind_of(&corners);
        let layer = layer.unwrap_or(match kind {
            KIND_WATER_TOP | KIND_WATER_SIDE => Layer::Water,
            _ => Layer::Blend,
        });
        let heights = corners.map(|vertex| vertex.position[1]);
        let low = heights.iter().copied().fold(f32::INFINITY, f32::min);
        let high = heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let section = ((low + high) * 0.5 / SECTION_HEIGHT).floor() as i32;
        let packed = corners.map(|vertex| pack_vertex(&vertex, kind));
        found.push((layer, section, packed));
    };
    for corners in quads(&mesh.opaque) {
        let covers = solid.covers(&corners);
        let layer = if covers { Layer::Solid } else { Layer::Cutout };
        add(Some(layer), corners);
    }
    quads(&mesh.translucent).for_each(|corners| add(None, corners));
    found
}

impl PackedMesh {
    pub fn new(mesh: &GpuChunkMesh, solid: &SolidTiles) -> Self {
        Self {
            origin: mesh.origin,
            bounds_min: mesh.bounds_min,
            bounds_max: mesh.bounds_max,
            mobs: mesh.mobs.clone(),
            sprays: mesh.sprays.clone(),
            light: mesh.light.clone(),
            ..Self::grouped(layered(mesh, solid), |_| 0)
        }
    }

    pub(crate) fn grouped(mut quads: Vec<LayeredQuad>, hidden_by: impl Fn(i32) -> u64) -> Self {
        quads.sort_by_cached_key(|(layer, section, corners)| {
            let turned = matches!(layer, Layer::Solid | Layer::Cutout);
            (*layer, if turned { facing(corners) } else { 0 }, *section)
        });
        let mut blend = [quads.len() as u32, 0];
        let mut found: Vec<(i32, Section)> = Vec::new();
        for (index, (layer, id, corners)) in quads.iter().enumerate() {
            if *layer == Layer::Blend {
                blend = [blend[0].min(index as u32), blend[1] + 1];
                continue;
            }
            let at = found.binary_search_by_key(id, |(known, _)| *known);
            let at = at.unwrap_or_else(|at| {
                let empty = Section {
                    low: [f32::INFINITY; 3],
                    high: [f32::NEG_INFINITY; 3],
                    hidden_by: hidden_by(*id),
                    ..Section::default()
                };
                found.insert(at, (*id, empty));
                at
            });
            let section = &mut found[at].1;
            for vertex in corners {
                for axis in 0..3 {
                    section.low[axis] = section.low[axis].min(vertex.position[axis]);
                    section.high[axis] = section.high[axis].max(vertex.position[axis]);
                }
            }
            if *layer == Layer::Water {
                if section.water[1] == 0 {
                    section.water[0] = index as u32;
                }
                section.water[1] += 1;
            }
        }
        debug_assert!(found.len() <= MOST_SECTIONS);
        let table = |wanted: Layer| {
            let mut ends = vec![0; FACINGS.len() * found.len() + 1];
            ends[0] = quads.partition_point(|(layer, ..)| *layer < wanted) as u32;
            for (_, id, corners) in quads.iter().filter(|(layer, ..)| *layer == wanted) {
                let section = found.partition_point(|(known, _)| known < id);
                ends[facing(corners) * found.len() + section + 1] += 1;
            }
            for index in 1..ends.len() {
                ends[index] += ends[index - 1];
            }
            ends
        };
        Self {
            solid: table(Layer::Solid),
            cutout: table(Layer::Cutout),
            water_level: widest_level(&quads),
            sections: found.into_iter().map(|(_, section)| section).collect(),
            blocks: quads
                .into_iter()
                .flat_map(|(.., corners)| corners)
                .collect(),
            blend,
            ..Self::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty() && self.mobs.is_empty()
    }

    pub fn triangle_count(&self) -> usize {
        self.blocks.len() / 2
    }

    pub fn byte_size(&self) -> usize {
        std::mem::size_of_val(self.blocks.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voxel::FACES;

    fn square(y: f32, uv: f32, kind: u8) -> [Vertex; 4] {
        [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|[x, z]| Vertex {
            position: [x, y, z],
            uv: [uv; 2],
            kind,
            ..Vertex::default()
        })
    }

    #[test]
    fn quads_know_which_way_they_face() {
        for (direction, face) in FACES.iter().enumerate() {
            let corners = face.corners.map(|position| BlockVertex {
                position,
                ..BlockVertex::default()
            });
            let sign = if direction % 2 == 0 { 1.0 } else { -1.0 };
            assert_eq!(FACINGS[facing(&corners)], (direction / 2, sign));
        }
        let slope = [[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]];
        let slope = slope.map(|position| BlockVertex {
            position,
            ..BlockVertex::default()
        });
        assert_eq!(FACINGS[facing(&slope)].1, 0.0);
    }

    #[test]
    fn quads_are_grouped_by_kind_and_height() {
        let cells = (ATLAS_SIZE / ATLAS_CELL) as f32;
        let (solid_uv, cutout_uv) = (0.5 / cells, 1.5 / cells);
        let mut tiles = vec![false; 300];
        tiles[0] = true;
        let tiles = SolidTiles(tiles);
        let mut mesh = GpuChunkMesh::default();
        mesh.push(false, square(40.0, solid_uv, KIND_PLAIN), true);
        mesh.push(false, square(2.0, cutout_uv, KIND_PLAIN), false);
        mesh.push(false, square(3.0, solid_uv, KIND_PLAIN), false);
        mesh.push(true, square(9.0, solid_uv, KIND_PLAIN), false);
        let mut water = square(8.0, solid_uv, KIND_WATER_TOP);
        for vertex in &mut water {
            vertex.water = [8.0, 1.0, 1.0];
            vertex.flow = [0.0, 1.0];
        }
        mesh.push(true, water, false);
        let packed = PackedMesh::new(&mesh, &tiles);
        assert_eq!(packed.blocks.len(), 20);
        assert_eq!(packed.triangle_count(), 10);
        let [low, high] = packed.sections[..] else {
            panic!("expected two sections");
        };
        let filled = |table: &[u32]| -> Vec<(usize, u32)> {
            let sizes = table.windows(2).map(|pair| pair[1] - pair[0]);
            sizes.enumerate().filter(|(_, size)| *size > 0).collect()
        };
        assert_eq!(high.water[1], 0);
        assert_eq!(filled(&packed.solid), [(2 * 6, 1), (2 * 6 + 1, 1)]);
        assert_eq!(filled(&packed.cutout), [(2 * 6, 1)]);
        assert_eq!((packed.solid[0], packed.cutout[0]), (0, 2));
        assert_eq!((low.low, low.high), ([0.0, 2.0, 0.0], [1.0, 8.0, 1.0]));
        assert_eq!((low.water, packed.blend), ([3, 1], [4, 1]));
        assert_eq!(packed.water_level, [8.0, 1.0]);
        let flipped = &packed.blocks[4..8];
        assert_eq!(flipped[0].position, [1.0, 40.0, 0.0]);
        assert_eq!(flipped[3].position, [0.0, 40.0, 0.0]);
        let surface = packed.blocks[12];
        assert_eq!(surface.light[2], KIND_WATER_TOP);
        assert_eq!(surface.shade[2..], [128, 255]);
        assert_eq!(surface.light[3], 1 + 64);
    }
}
