use crate::mesh::Vertex;
use crate::pack::WATER_DEPTH_SPAN;
use crate::terrain::WATER_SWELL;
use crate::voxel::{FACES, GpuChunkMesh, WHITE_QUAD, quad, unit_byte};
use mcseedr_core::{AtlasMapping, LodColumn, LodTile, VoxelBlock, VoxelFluid};

const TOP: usize = 2;
const SKIRT: f32 = 24.0;
const SIDES: [(i32, i32, usize); 4] = [(1, 0, 0), (-1, 0, 1), (0, 1, 4), (0, -1, 5)];

fn column_at<'a>(
    center: &'a LodTile,
    neighbors: &'a [Option<&'a LodTile>; 9],
    x: i32,
    z: i32,
) -> Option<&'a LodColumn> {
    let side = center.cells as i32;
    let (dx, dz) = (x.div_euclid(side), z.div_euclid(side));
    if (dx, dz) == (0, 0) {
        return center.column(x, z);
    }
    let tile = neighbors[((dz + 1) * 3 + dx + 1) as usize]?;
    if tile.cells != center.cells || tile.cell_size != center.cell_size {
        return None;
    }
    tile.column(x.rem_euclid(side), z.rem_euclid(side))
}

fn push_column(
    mesh: &mut GpuChunkMesh,
    mapping: Option<&AtlasMapping>,
    block: &VoxelBlock,
    [x, z, size]: [f32; 3],
    lows: [f32; 4],
    top: f32,
) {
    let water = block.fluid == VoxelFluid::Water;
    let glow = if block.fluid == VoxelFluid::Lava {
        1.0
    } else {
        f32::from(block.emission) / 15.0
    };
    let mut push = |face: usize, low: f32| {
        let corners = FACES[face].corners.map(|[cx, cy, cz]| {
            let y = if cy > 0.5 { top } else { low };
            [x + cx * size, y, z + cz * size]
        });
        let tile = if block.fluid == VoxelFluid::None {
            block.face_tiles[face]
        } else {
            block.fluid_tile
        };
        let (uvs, [r, g, b]) = match mapping {
            Some(map) if tile != 0 && water => (map.tile_uv(tile), block.tint),
            Some(map) if tile != 0 => (map.tile_uv(tile), block.face_tint(face)),
            Some(map) => (map.white_quad(), block.color),
            None => (WHITE_QUAD, block.color),
        };
        let base = Vertex {
            color: [r, g, b, 255],
            glow,
            anim: if water { 2.0 } else { 0.0 },
            shade: [
                unit_byte(FACES[face].shade),
                255,
                0,
                block.emission.min(15) * 17,
            ],
            anim_pivot: if water && face == TOP {
                [WATER_DEPTH_SPAN, 0.0, 1.0]
            } else {
                [0.0; 3]
            },
            ..Vertex::default()
        };
        mesh.push(water, quad(corners, uvs, base), false);
    };
    push(TOP, top);
    for ((_, _, face), low) in SIDES.into_iter().zip(lows) {
        if low < top {
            push(face, low);
        }
    }
    if water {
        mesh.include_height(top - WATER_SWELL);
        mesh.include_height(top + WATER_SWELL);
    }
}

pub fn mesh_gpu_lod_tile(
    center: &LodTile,
    neighbors: &[Option<&LodTile>; 9],
    mapping: Option<AtlasMapping>,
    max_y: Option<i32>,
) -> GpuChunkMesh {
    let size = center.cell_size;
    let side = center.cells as i32;
    let floor = center.min_y as f32;
    let limit = max_y.map_or(f32::INFINITY, |limit| limit as f32 + 1.0);
    let extent = center.cells as f32 * size;
    let mut mesh = GpuChunkMesh::covering([center.origin_x, center.origin_z], extent);
    for (index, column) in center.columns.iter().enumerate() {
        let (ix, iz) = (index as i32 % side, index as i32 / side);
        let height = column.height;
        if !height.is_finite() || column.block.air || height > limit {
            continue;
        }
        let foot = [ix as f32 * size, iz as f32 * size, size];
        let around = SIDES.map(|(dx, dz, _)| column_at(center, neighbors, ix + dx, iz + dz));
        let edge = if column.block.fluid == VoxelFluid::Water {
            height
        } else {
            (height - SKIRT).max(floor)
        };
        let lows = around.map(|next| next.map_or(edge, |next| next.height));
        push_column(
            &mut mesh,
            mapping.as_ref(),
            &column.block,
            foot,
            lows,
            height,
        );
        if column.has_cover() {
            let base = column.cover_base.max(floor);
            let lows = around.map(|next| match next {
                Some(next) if next.has_cover() => next.cover_top.max(base),
                _ => base,
            });
            let top = column.cover_top;
            push_column(&mut mesh, mapping.as_ref(), &column.cover, foot, lows, top);
        }
    }
    mesh.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_only_draw_the_sides_above_their_neighbors() {
        let stone = VoxelBlock::untextured([128; 3], true, true, VoxelFluid::None);
        let column = |height: f32| LodColumn {
            height,
            block: stone,
            ..LodColumn::empty()
        };
        let tile = LodTile {
            origin_x: 0,
            origin_z: 0,
            cell_size: 2.0,
            cells: 2,
            min_y: 0,
            columns: vec![column(10.0), column(10.0), column(10.0), column(14.0)],
        };
        let mesh = mesh_gpu_lod_tile(&tile, &[None; 9], None, None);
        let inner_sides = 2;
        let border_sides = 8;
        assert_eq!(mesh.triangle_count(), 2 * (4 + inner_sides + border_sides));
        assert_eq!(mesh.bounds_max, [4.0, 14.0, 4.0]);
        assert_eq!(mesh.bounds_min[1], 0.0);
        let cut = mesh_gpu_lod_tile(&tile, &[None; 9], None, Some(11));
        assert_eq!(cut.bounds_max[1], 10.0);
    }
}
