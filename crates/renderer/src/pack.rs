use crate::mesh::Vertex;
use crate::voxel::{GpuChunkMesh, GpuMesh, unit_byte};
use bytemuck::{Pod, Zeroable};
use mcseedr_core::{ATLAS_CELL, ATLAS_PAD, ATLAS_SIZE, AtlasImage, EQUIPMENT_ATLAS_BASE_Y};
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
pub(crate) const LEAF_SWAY: u8 = 30;
pub(crate) const WATER_DEPTH_SPAN: f32 = 16.0;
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
    pub solid: [u32; 2],
    pub cutout: [u32; 2],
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
    pub actors: Vec<Vertex>,
    pub sections: Vec<Section>,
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
        let mut solid: Vec<bool> = (0..EQUIPMENT_ATLAS_BASE_Y / ATLAS_CELL * columns)
            .map(opaque)
            .collect();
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

fn is_actor(vertex: &Vertex) -> bool {
    vertex.anim_entity[0] > 0.5 || (vertex.anim > 21.5 && vertex.anim < 44.5)
}

fn kind_of(corners: &[Vertex]) -> u8 {
    match corners[0].anim as i32 {
        2 if corners[0].anim_pivot[2] > 0.5 => KIND_WATER_TOP,
        2 => KIND_WATER_SIDE,
        3 => KIND_LAVA,
        50 => KIND_PORTAL,
        51 => KIND_GATEWAY,
        _ if corners.iter().all(|vertex| vertex.shade[2] == LEAF_SWAY) => KIND_LEAVES,
        _ if corners.iter().any(|vertex| vertex.shade[2] != 0) => KIND_PLANT,
        _ => KIND_PLAIN,
    }
}

fn pack_vertex(vertex: &Vertex, kind: u8) -> BlockVertex {
    let mut shade = vertex.shade;
    let mut flow = 0;
    if kind == KIND_WATER_TOP {
        shade[2] = unit_byte(vertex.anim_pivot[0] / WATER_DEPTH_SPAN);
        shade[3] = unit_byte(vertex.anim_pivot[1]);
        let [x, z, _] = vertex.anim_parent;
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

impl PackedMesh {
    pub fn new(mesh: &GpuChunkMesh, solid: &SolidTiles) -> Self {
        let mut actors = Vec::new();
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
            if is_actor(&corners[0]) {
                actors.extend_from_slice(&corners);
            } else if solid.covers(&corners) {
                add(Some(Layer::Solid), corners);
            } else {
                add(Some(Layer::Cutout), corners);
            }
        }
        quads(&mesh.translucent).for_each(|corners| add(None, corners));
        Self {
            origin: mesh.origin,
            bounds_min: mesh.bounds_min,
            bounds_max: mesh.bounds_max,
            actors,
            ..Self::grouped(found, |_| 0)
        }
    }

    pub(crate) fn grouped(mut quads: Vec<LayeredQuad>, hidden_by: impl Fn(i32) -> u64) -> Self {
        quads.sort_by_key(|(layer, section, _)| (*layer, *section));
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
            let range = match layer {
                Layer::Solid => &mut section.solid,
                Layer::Cutout => &mut section.cutout,
                _ => &mut section.water,
            };
            if range[1] == 0 {
                range[0] = index as u32;
            }
            range[1] += 1;
        }
        Self {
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
        self.blocks.is_empty() && self.actors.is_empty()
    }

    pub fn triangle_count(&self) -> usize {
        (self.blocks.len() + self.actors.len()) / 2
    }

    pub fn byte_size(&self) -> usize {
        std::mem::size_of_val(self.blocks.as_slice())
            + std::mem::size_of_val(self.actors.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(y: f32, uv: f32, anim: f32) -> [Vertex; 4] {
        [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|[x, z]| Vertex {
            position: [x, y, z],
            uv: [uv; 2],
            anim,
            ..Vertex::default()
        })
    }

    #[test]
    fn quads_are_grouped_by_kind_and_height() {
        let cells = (ATLAS_SIZE / ATLAS_CELL) as f32;
        let (solid_uv, cutout_uv) = (0.5 / cells, 1.5 / cells);
        let mut tiles = vec![false; 300];
        tiles[0] = true;
        let tiles = SolidTiles(tiles);
        let mut mesh = GpuChunkMesh::default();
        mesh.push(false, square(40.0, solid_uv, 0.0), true);
        mesh.push(false, square(2.0, cutout_uv, 0.0), false);
        mesh.push(false, square(3.0, solid_uv, 0.0), false);
        let mut actor = square(1.0, 0.9, 0.0);
        actor
            .iter_mut()
            .for_each(|vertex| vertex.anim_entity[0] = 1.0);
        mesh.push(false, actor, false);
        mesh.push(true, square(9.0, solid_uv, 0.0), false);
        let mut water = square(8.0, solid_uv, 2.0);
        for vertex in &mut water {
            vertex.anim_pivot = [8.0, 1.0, 1.0];
            vertex.anim_parent = [0.0, 1.0, 0.0];
        }
        mesh.push(true, water, false);
        let packed = PackedMesh::new(&mesh, &tiles);
        assert_eq!(packed.actors.len(), 4);
        assert_eq!(packed.blocks.len(), 20);
        assert_eq!(packed.triangle_count(), 12);
        let [low, high] = packed.sections[..] else {
            panic!("expected two sections");
        };
        assert_eq!((low.solid, low.cutout), ([0, 1], [2, 1]));
        assert_eq!((low.low, low.high), ([0.0, 2.0, 0.0], [1.0, 8.0, 1.0]));
        assert_eq!((high.solid, high.cutout[1]), ([1, 1], 0));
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
