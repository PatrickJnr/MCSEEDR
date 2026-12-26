use crate::pack::{
    BlockVertex, KIND_FAR, KIND_LAVA, KIND_LEAVES, KIND_PLAIN, KIND_WATER_TOP, Layer, LayeredQuad,
    PackedMesh, mesh_id,
};
use crate::voxel::{FACES, unit_byte};
use mcseedr_core::{LodBox, LodColumn, LodLayer, LodTile, TRAIT_LEAVES, VoxelBlock, VoxelFluid};

const UP: usize = 2;
const DOWN: usize = 3;
const SIDES: [(i32, i32, usize); 4] = [(1, 0, 0), (-1, 0, 1), (0, 1, 4), (0, -1, 5)];
const CHUNK: i32 = 16;
const SPLIT_SPAN: i32 = 128;
const CLEAR_WATER: f32 = 40.0;
const RAVINE: f32 = 96.0;
const SOIL: f32 = 4.0;
const FULL_TREES: i32 = 4;
const SEAM: f32 = 0.004;

#[derive(Clone, Copy, PartialEq)]
struct Look {
    layer: Layer,
    tiles: [u16; 2],
    color: [u8; 4],
    emission: u8,
    light: [u8; 4],
}

impl Look {
    fn of(block: &VoxelBlock, face: usize) -> Self {
        let leaves = block.traits.flags & TRAIT_LEAVES != 0;
        let glow = block.emission.min(15) * 17;
        let (layer, kind, tile, tint, glow) = match block.fluid {
            VoxelFluid::Water => (
                Layer::Water,
                KIND_WATER_TOP,
                block.fluid_tile,
                block.tint,
                0,
            ),
            VoxelFluid::Lava => (Layer::Solid, KIND_LAVA, block.fluid_tile, [255; 3], 255),
            VoxelFluid::None => (
                Layer::Solid,
                if leaves { KIND_LEAVES } else { KIND_PLAIN },
                block.face_tiles[face],
                block.face_tint(face),
                glow,
            ),
        };
        let [r, g, b] = if tile == 0 { block.color } else { tint };
        Self {
            layer,
            tiles: [tile, 0],
            color: [r, g, b, 255],
            emission: glow,
            light: [255, glow, kind | KIND_FAR, 0],
        }
    }
}

type Flat = Option<(f32, Look)>;

struct Solid {
    block: VoxelBlock,
    core: u16,
    skin: f32,
    bottom: f32,
    top: f32,
}

impl Solid {
    fn new(layer: LodLayer, skin: f32) -> Self {
        Self {
            block: layer.block,
            core: layer.core,
            skin,
            bottom: layer.bottom,
            top: layer.top,
        }
    }

    fn pair(column: &LodColumn, step: i32) -> [Option<Self>; 2] {
        match (column.ground, column.cover) {
            (Some(ground), Some(cover)) if step >= FULL_TREES => {
                let tree = LodLayer {
                    core: ground.core,
                    bottom: ground.bottom,
                    ..cover
                };
                [Some(Self::new(tree, cover.top - ground.top)), None]
            }
            (ground, cover) => [
                ground.map(|ground| Self::new(ground, SOIL)),
                cover.map(|cover| Self::new(cover, 255.0)),
            ],
        }
    }
}

struct Wall {
    run: [i32; 4],
    end: i32,
    span: [f32; 2],
    exposed: u8,
    look: Look,
}

struct Shape {
    step: f32,
    cell: i32,
    walls: Vec<Wall>,
    quads: Vec<LayeredQuad>,
}

fn whole_byte(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

impl Shape {
    fn push(&mut self, look: &Look, face: usize, low: [f32; 3], high: [f32; 3], shade: [u8; 2]) {
        let [shade_y, shade_z] = shade;
        let wall = face / 2 != UP / 2;
        let vertices = FACES[face].corners.map(|corner| BlockVertex {
            position: std::array::from_fn(|axis| {
                if corner[axis] > 0.5 {
                    high[axis]
                } else {
                    low[axis]
                }
            }),
            uv: look.tiles,
            color: look.color,
            shade: [
                unit_byte(FACES[face].shade),
                shade_y,
                if wall && corner[1] > 0.5 { 0 } else { shade_z },
                look.emission,
            ],
            light: look.light,
        });
        self.quads.push((look.layer, self.cell, vertices));
    }

    fn flats(&mut self, face: usize, side: i32, [x0, z0, x1, z1]: [i32; 4], cells: &[Flat]) {
        let mut open: Vec<bool> = cells.iter().map(Option::is_some).collect();
        let at = |x: i32, z: i32| (z * side + x) as usize;
        for (x, z) in (z0..z1).flat_map(|z| (x0..x1).map(move |x| (x, z))) {
            let Some((y, look)) = cells[at(x, z)].filter(|_| open[at(x, z)]) else {
                continue;
            };
            let same = |x: i32, z: i32| open[at(x, z)] && cells[at(x, z)] == Some((y, look));
            let end_x = (x + 1..x1).find(|x| !same(*x, z)).unwrap_or(x1);
            let end_z = (z + 1..z1)
                .find(|z| !(x..end_x).all(|x| same(x, *z)))
                .unwrap_or(z1);
            for z in z..end_z {
                open[at(x, z)..at(end_x, z)].fill(false);
            }
            let low = [x, z].map(|edge| (edge as f32 - SEAM) * self.step);
            let high = [end_x, end_z].map(|edge| (edge as f32 + SEAM) * self.step);
            let depth = if look.layer == Layer::Water { 255 } else { 0 };
            self.push(
                &look,
                face,
                [low[0], y, low[1]],
                [high[0], y, high[1]],
                [255, depth],
            );
        }
    }

    fn wall(&mut self, solid: &Solid, part: i32, face: usize, [x, z]: [i32; 2], span: [f32; 3]) {
        let [low, seen, high] = span;
        if low >= high {
            return;
        }
        let (line, start) = if face < UP { (x, z) } else { (z, x) };
        let mut look = Look::of(&solid.block, face);
        look.tiles[1] = solid.core;
        look.light[3] = whole_byte(solid.skin.clamp(1.0, 254.0));
        self.walls.push(Wall {
            run: [part, face as i32, line, start],
            end: start + 1,
            span: [low, high],
            exposed: whole_byte((high - seen).max(1.0)),
            look,
        });
    }

    fn build_walls(&mut self) {
        let mut walls = std::mem::take(&mut self.walls);
        walls.sort_unstable_by_key(|wall| wall.run);
        walls.dedup_by(|next, last| {
            let joined = next.run[..3] == last.run[..3]
                && next.run[3] == last.end
                && next.span == last.span
                && next.exposed == last.exposed
                && next.look == last.look;
            if joined {
                last.end = next.end;
            }
            joined
        });
        for wall in &walls {
            let [_, face, line, start] = wall.run;
            let [low, high] = wall.span;
            let (near, far) = (line as f32 * self.step, (line + 1) as f32 * self.step);
            let (from, to) = (
                (start as f32 - SEAM) * self.step,
                (wall.end as f32 + SEAM) * self.step,
            );
            let base = low - SEAM * self.step;
            let (from, to) = if (face as usize) < UP {
                ([near, base, from], [far, high, to])
            } else {
                ([from, base, near], [to, high, far])
            };
            let shade = [wall.exposed, whole_byte(high - low)];
            self.push(&wall.look, face as usize, from, to, shade);
        }
        walls.clear();
        self.walls = walls;
    }

    fn solid_box(&mut self, solid: &LodBox) {
        let height = whole_byte((solid.high[1] - solid.low[1]).max(1.0));
        for face in (0..FACES.len()).filter(|face| solid.faces >> face & 1 != 0) {
            let mut look = Look::of(&solid.block, face);
            let shade = if face / 2 == UP / 2 {
                [255, 0]
            } else {
                look.light[3] = 254;
                [height; 2]
            };
            self.push(&look, face, solid.low, solid.high, shade);
        }
    }
}

pub fn mesh_lod_tile(tile: &LodTile) -> PackedMesh {
    let (side, step) = (tile.cells as i32, tile.step);
    let extent = side * step;
    let split = extent <= SPLIT_SPAN && CHUNK % step == 0 && extent % CHUNK == 0;
    let group = if split { CHUNK / step } else { side };
    let mut shape = Shape {
        step: step as f32,
        cell: 0,
        walls: Vec::new(),
        quads: Vec::with_capacity(tile.cells * tile.cells * 2),
    };
    let mut flats = [(); 4].map(|()| vec![None; tile.cells * tile.cells]);
    for index in 0..side * side {
        let column = tile.column(index % side, index / side);
        let [ground, cover] = Solid::pair(column, step);
        let clear = |ground: &&Solid| {
            let water = column.water;
            water.is_none_or(|water| water.top - ground.top < CLEAR_WATER)
        };
        let flat = |solid: &Solid| (solid.top, Look::of(&solid.block, UP));
        let under = ground.as_ref().filter(|solid| solid.bottom.is_finite());
        let found = [
            ground.as_ref().filter(clear).map(flat),
            column
                .water
                .map(|water| (water.top, Look::of(&water.block, UP))),
            cover.as_ref().map(flat),
            under.map(|solid| (solid.bottom, Look::of(&solid.block, DOWN))),
        ];
        for (cells, flat) in flats.iter_mut().zip(found) {
            cells[index as usize] = flat;
        }
    }
    let across = side / group;
    for cell in 0..across * across {
        let [left, back] = [cell % across, cell / across].map(|at| at * group);
        shape.cell = cell;
        for (face, cells) in [UP, UP, UP, DOWN].into_iter().zip(&flats) {
            shape.flats(face, side, [left, back, left + group, back + group], cells);
        }
        for index in 0..group * group {
            let at = [left + index % group, back + index / group];
            let [x, z] = at;
            let [ground, cover] = Solid::pair(tile.column(x, z), step);
            let shown = [0, 3].map(|part: usize| flats[part][(z * side + x) as usize]);
            let ground = ground.filter(|_| shown.iter().any(Option::is_some));
            for (dx, dz, face) in SIDES {
                let (to_x, to_z) = (x + dx, z + dz);
                let within = |low: i32, span: i32| {
                    (low..low + span).contains(&to_x) && (low..low + span).contains(&to_z)
                };
                let same_cell =
                    (left..left + group).contains(&to_x) && (back..back + group).contains(&to_z);
                let rim = if within(0, side) {
                    0.0
                } else {
                    shape.step * 2.0 + SOIL
                };
                let apron = if split && !same_cell {
                    rim.max(RAVINE)
                } else {
                    rim
                };
                let [next_ground, next_cover] = Solid::pair(tile.column(to_x, to_z), step);
                if let Some(solid) = &ground {
                    let (low, seen) = match &next_ground {
                        Some(next) => (
                            solid.bottom.max(next.top.min(solid.top) - apron),
                            next.top.min(solid.top),
                        ),
                        None => (solid.bottom, solid.bottom),
                    };
                    shape.wall(solid, 0, face, at, [low, seen, solid.top]);
                    if let Some(next) = &next_ground {
                        let high = (next.bottom + apron).min(low);
                        shape.wall(solid, 1, face, at, [solid.bottom, solid.bottom, high]);
                    }
                }
                if let Some(cover) = &cover {
                    let blocked = next_cover.filter(|next| next.bottom < cover.top);
                    let floor = blocked.or(next_ground);
                    let floor = floor.map_or(cover.bottom, |next| next.top.min(cover.top));
                    let seen = floor.max(cover.bottom);
                    let low = (floor - apron).max(cover.bottom);
                    shape.wall(cover, 2, face, at, [low, seen, cover.top]);
                }
            }
        }
        shape.build_walls();
    }
    for solid in &tile.boxes {
        if split {
            let [x, z] = [solid.low[0], solid.low[2]].map(|at| at as i32 / CHUNK);
            shape.cell = z * across + x;
        }
        shape.solid_box(solid);
    }
    let origin = [tile.origin_x, tile.origin_z];
    let mesh = PackedMesh::grouped(shape.quads, |cell| {
        if !split {
            return 0;
        }
        let [x, z] = origin.map(|edge| edge.div_euclid(i64::from(CHUNK)));
        mesh_id(
            0,
            x + i64::from(cell % across),
            z + i64::from(cell / across),
        )
    });
    let heights = mesh.sections.iter();
    let (low, high) = heights.fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), part| {
        (low.min(part.low[1]), high.max(part.high[1]))
    });
    let (low, high) = if low <= high { (low, high) } else { (0.0, 0.0) };
    PackedMesh {
        origin: [origin[0] as f64, 0.0, origin[1] as f64],
        bounds_min: [0.0, low, 0.0],
        bounds_max: [extent as f32, high, extent as f32],
        ..mesh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(bottom: f32, top: f32, fluid: VoxelFluid) -> Option<LodLayer> {
        Some(LodLayer {
            block: VoxelBlock::untextured([128; 3], true, true, fluid),
            core: 9,
            bottom,
            top,
        })
    }

    fn tile(cells: usize, step: i32, column: impl Fn(i32, i32) -> LodColumn) -> LodTile {
        let side = cells as i32;
        LodTile {
            origin_x: -32,
            origin_z: 16,
            step,
            cells,
            columns: (-1..=side)
                .flat_map(|z| (-1..=side).map(move |x| (x, z)))
                .map(|(x, z)| column(x, z))
                .collect(),
            boxes: Vec::new(),
            biomes: Vec::new(),
        }
    }

    fn quads(mesh: &PackedMesh) -> usize {
        mesh.triangle_count() / 2
    }

    #[test]
    fn equal_faces_merge_and_the_rim_gets_an_apron() {
        let hill = |x: i32, z: i32| LodColumn {
            ground: layer(
                f32::NEG_INFINITY,
                if (1..=2).contains(&x) && z == 1 {
                    14.0
                } else {
                    10.0
                },
                VoxelFluid::None,
            ),
            ..LodColumn::default()
        };
        let mesh = mesh_lod_tile(&tile(4, 256, hill));
        let (hilltop, plain, steps, rim) = (1, 4, 4, 4);
        assert_eq!(quads(&mesh), hilltop + plain + steps + rim);
        assert_eq!(mesh.bounds_max, [1024.0, 14.0, 1024.0]);
        assert!((mesh.bounds_min[1] - (10.0 - 516.0)).abs() < 2.0);
        assert_eq!(mesh.sections.len(), 1);
        assert_eq!(mesh.sections[0].hidden_by, 0);
        let slope = mesh.blocks.iter().find(|corner| {
            corner.position[1] < 10.0 && corner.position[1] > 8.0 && corner.shade[1] == 4
        });
        let slope = slope.expect("the hill has a wall of four blocks");
        assert_eq!((slope.shade[2], slope.light[3], slope.uv), (4, 4, [0, 9]));
    }

    #[test]
    fn small_tiles_are_split_into_chunks_that_real_chunks_can_hide() {
        let sea = |x: i32, _: i32| LodColumn {
            ground: layer(
                f32::NEG_INFINITY,
                if x < 8 { 50.0 } else { 10.0 },
                VoxelFluid::None,
            ),
            water: layer(10.0, 62.0, VoxelFluid::Water),
            ..LodColumn::default()
        };
        let mesh = mesh_lod_tile(&tile(16, 2, sea));
        let ids: Vec<u64> = mesh.sections.iter().map(|part| part.hidden_by).collect();
        let real = [(-2, 1), (-1, 1), (-2, 2), (-1, 2)].map(|(x, z)| mesh_id(0, x, z));
        assert_eq!(ids, real);
        assert!(mesh.sections.iter().all(|part| part.water[1] == 1));
        let solid = |section: usize| -> u32 {
            let rows = mesh.solid.windows(2).skip(section).step_by(4);
            rows.map(|pair| pair[1] - pair[0]).sum()
        };
        assert_eq!([solid(0), solid(1)], [1 + 4, 0]);
        assert!((mesh.water_level[1] - 1024.0).abs() < 4.0);
        assert_eq!(mesh.water_level[0], 62.0);
        assert_eq!(mesh.sections[1].low[1], 62.0);
    }

    #[test]
    fn islands_have_an_underside_and_full_walls() {
        let island = |x: i32, z: i32| LodColumn {
            ground: match (x, z) {
                (0, 0) => layer(40.0, 60.0, VoxelFluid::None),
                (1, 0) => layer(50.0, 56.0, VoxelFluid::None),
                _ => None,
            },
            ..LodColumn::default()
        };
        let mesh = mesh_lod_tile(&tile(2, 128, island));
        let (first, second) = (2 + 3 + 2, 2 + 3);
        assert_eq!(quads(&mesh), first + second);
        assert!((mesh.bounds_min[1] - 40.0).abs() < 1.0);
        assert_eq!(mesh.bounds_max[1], 60.0);
    }

    #[test]
    fn boxes_belong_to_the_chunk_they_stand_in() {
        let mut empty = tile(16, 2, |_, _| LodColumn::default());
        let block = VoxelBlock::untextured([90; 3], true, true, VoxelFluid::None);
        let part = |x: f32, faces: u8| LodBox {
            block,
            low: [x, 64.0, 20.0],
            high: [x + 3.0, 70.0, 21.0],
            faces,
        };
        empty.boxes = vec![part(2.0, 0b11_1111), part(17.0, 0b100)];
        let mesh = mesh_lod_tile(&empty);
        assert_eq!(quads(&mesh), 6 + 1);
        let ids: Vec<u64> = mesh.sections.iter().map(|part| part.hidden_by).collect();
        assert_eq!(ids, [mesh_id(0, -2, 2), mesh_id(0, -1, 2)]);
        assert_eq!((mesh.bounds_min[1], mesh.bounds_max[1]), (64.0, 70.0));
    }

    #[test]
    fn distant_trees_stand_on_the_ground() {
        let grove = |x: i32, z: i32| LodColumn {
            ground: layer(f32::NEG_INFINITY, 70.0, VoxelFluid::None),
            cover: if (x, z) == (1, 1) {
                layer(75.0, 80.0, VoxelFluid::None)
            } else {
                None
            },
            ..LodColumn::default()
        };
        let lowest = |step: i32| {
            let mesh = mesh_lod_tile(&tile(4, step, grove));
            let tree = mesh.blocks.as_chunks::<4>().0.iter();
            tree.filter(|corners| corners.iter().any(|corner| corner.position[1] == 80.0))
                .flatten()
                .map(|corner| corner.position[1])
                .fold(f32::INFINITY, f32::min)
                .round()
        };
        assert_eq!((lowest(2), lowest(FULL_TREES)), (75.0, 70.0));
    }
}
