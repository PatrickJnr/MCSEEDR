use crate::raymarch::{
    RAYMARCH_BRICK, RAYMARCH_BRICK_VOXELS, RAYMARCH_FLAG_BOX, RAYMARCH_FLAG_BOX_TWO,
    RAYMARCH_FLAG_ENTITY, RAYMARCH_FLAG_FULL_CUBE, RAYMARCH_FLAG_LAYER, RAYMARCH_FLAG_MODEL,
    RAYMARCH_FLAG_OPAQUE, RAYMARCH_FLAG_WATER, RAYMARCH_FLAG_WATERLOGGED, RaymarchMaterial,
    RaymarchWorld, unpack_ray_boxes,
};

const FACE_DIRS: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

const FACE_CORNERS: [[[f32; 3]; 4]; 6] = [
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

#[derive(Clone, Debug, Default)]
pub struct RayQueryMesh {
    pub vertices: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    pub faces: Vec<u32>,
    pub model_prims: Vec<[u32; 4]>,
}

impl RayQueryMesh {
    pub fn triangle_count(&self) -> u32 {
        (self.indices.len() / 3) as u32
    }
}

#[derive(Clone, Debug, Default)]
pub struct RayQueryMeshes {
    pub solid: RayQueryMesh,
    pub water: RayQueryMesh,
    pub entity: RayQueryMesh,
}

pub fn unpack_face(packed: u32) -> (u32, u32, u32) {
    (packed & 0xffff, (packed >> 16) & 0xfff, packed >> 29)
}

fn voxel_culls_face(data: u32, materials: &[RaymarchMaterial]) -> bool {
    if data == 0 {
        return false;
    }
    let mat = (data & 0xffff) as usize;
    if mat == 0 || mat >= materials.len() {
        return false;
    }
    let flags = materials[mat].flags;
    if flags & RAYMARCH_FLAG_WATER != 0 {
        return false;
    }
    if flags
        & (RAYMARCH_FLAG_MODEL
            | RAYMARCH_FLAG_BOX
            | RAYMARCH_FLAG_WATERLOGGED
            | RAYMARCH_FLAG_LAYER)
        != 0
    {
        return false;
    }
    if flags & RAYMARCH_FLAG_FULL_CUBE != 0 {
        return flags & RAYMARCH_FLAG_OPAQUE != 0;
    }
    true
}

fn voxel_class(data: u32, materials: &[RaymarchMaterial]) -> u8 {
    if data == 0 {
        return 0;
    }
    let mat = (data & 0xffff) as usize;
    if mat == 0 || mat >= materials.len() {
        return 0;
    }
    if materials[mat].flags & RAYMARCH_FLAG_WATER != 0 {
        2
    } else {
        1
    }
}

fn grid_voxel(world: &RaymarchWorld, x: i32, y: i32, z: i32) -> u32 {
    if x < 0 || y < 0 || z < 0 {
        return 0;
    }
    let (x, y, z) = (x as u32, y as u32, z as u32);
    if x >= world.size[0] || y >= world.size[1] || z >= world.size[2] {
        return 0;
    }
    let bx = x / RAYMARCH_BRICK;
    let by = y / RAYMARCH_BRICK;
    let bz = z / RAYMARCH_BRICK;
    let slot = ((bz * world.brick_dims[1] + by) * world.brick_dims[0] + bx) as usize;
    let Some(&brick) = world.brick_index.get(slot) else {
        return 0;
    };
    if brick == u32::MAX {
        return 0;
    }
    let lx = (x % RAYMARCH_BRICK) as usize;
    let ly = (y % RAYMARCH_BRICK) as usize;
    let lz = (z % RAYMARCH_BRICK) as usize;
    let index = brick as usize * RAYMARCH_BRICK_VOXELS + (ly * 16 + lz) * 16 + lx;
    world.brick_voxels.get(index).copied().unwrap_or(0)
}

pub fn build_ray_query_meshes(world: &RaymarchWorld) -> RayQueryMeshes {
    let mut meshes = RayQueryMeshes::default();
    let dims = world.brick_dims;
    if dims[0] == 0 || dims[1] == 0 || dims[2] == 0 {
        return meshes;
    }
    let slots = dims[0] as usize * dims[1] as usize * dims[2] as usize;
    for slot in 0..slots.min(world.brick_index.len()) {
        let brick = world.brick_index[slot];
        if brick == u32::MAX || brick >= 0x10000 {
            continue;
        }
        let bx = (slot % dims[0] as usize) as u32;
        let by = ((slot / dims[0] as usize) % dims[1] as usize) as u32;
        let bz = (slot / (dims[0] as usize * dims[1] as usize)) as u32;
        let base = brick as usize * RAYMARCH_BRICK_VOXELS;
        let Some(cells) = world.brick_voxels.get(base..base + RAYMARCH_BRICK_VOXELS) else {
            continue;
        };
        for ly in 0..16u32 {
            for lz in 0..16u32 {
                for lx in 0..16u32 {
                    let local = ((ly * 16 + lz) * 16 + lx) as usize;
                    let data = cells[local];
                    let class = voxel_class(data, &world.materials);
                    if class == 0 {
                        continue;
                    }
                    let gx = (bx * RAYMARCH_BRICK + lx) as i32;
                    let gy = (by * RAYMARCH_BRICK + ly) as i32;
                    let gz = (bz * RAYMARCH_BRICK + lz) as i32;
                    if gx as u32 >= world.size[0]
                        || gy as u32 >= world.size[1]
                        || gz as u32 >= world.size[2]
                    {
                        continue;
                    }
                    let mat_id = (data & 0xffff) as usize;
                    let material = world.materials.get(mat_id).copied().unwrap_or_default();
                    if material.flags & RAYMARCH_FLAG_MODEL != 0 {
                        let world_space = material.flags & RAYMARCH_FLAG_ENTITY != 0;
                        let mesh = if world_space {
                            &mut meshes.entity
                        } else if class == 1 {
                            &mut meshes.solid
                        } else {
                            &mut meshes.water
                        };
                        let start = material.geom_offset as usize;
                        let end = start.saturating_add(material.geom_count as usize);
                        for quad_index in start..end {
                            let Some(quad) = world.quads.get(quad_index) else {
                                continue;
                            };
                            if mesh.model_prims.len() >= 0x1fff_ffff {
                                break;
                            }
                            let model_index = mesh.model_prims.len() as u32;
                            let vertex_base = mesh.vertices.len() as u32;
                            for corner in [quad.c0, quad.c1, quad.c2, quad.c3] {
                                if world_space {
                                    mesh.vertices.push([corner[0], corner[1], corner[2]]);
                                } else {
                                    mesh.vertices.push([
                                        gx as f32 + corner[0],
                                        gy as f32 + corner[1],
                                        gz as f32 + corner[2],
                                    ]);
                                }
                            }
                            mesh.indices.extend_from_slice(&[
                                vertex_base,
                                vertex_base + 1,
                                vertex_base + 2,
                                vertex_base,
                                vertex_base + 2,
                                vertex_base + 3,
                            ]);
                            mesh.faces.push((7u32 << 29) | model_index);
                            mesh.model_prims.push(if world_space {
                                [quad_index as u32, data, 0, 0]
                            } else {
                                [
                                    quad_index as u32,
                                    data,
                                    (gx as u32) | ((gy as u32) << 16),
                                    gz as u32,
                                ]
                            });
                        }
                        continue;
                    }
                    if material.flags & RAYMARCH_FLAG_BOX != 0 {
                        let mesh = if class == 1 {
                            &mut meshes.solid
                        } else {
                            &mut meshes.water
                        };
                        let boxes = unpack_ray_boxes(
                            material.pad0,
                            material.pad1,
                            material.pad2,
                            material.flags & RAYMARCH_FLAG_BOX_TWO != 0,
                        );
                        for (box_index, ray_box) in boxes.into_iter().enumerate() {
                            for (face, _) in FACE_DIRS.iter().enumerate() {
                                let vertex_base = mesh.vertices.len() as u32;
                                for corner in FACE_CORNERS[face] {
                                    mesh.vertices.push([
                                        gx as f32
                                            + if corner[0] > 0.5 {
                                                ray_box.max[0]
                                            } else {
                                                ray_box.min[0]
                                            },
                                        gy as f32
                                            + if corner[1] > 0.5 {
                                                ray_box.max[1]
                                            } else {
                                                ray_box.min[1]
                                            },
                                        gz as f32
                                            + if corner[2] > 0.5 {
                                                ray_box.max[2]
                                            } else {
                                                ray_box.min[2]
                                            },
                                    ]);
                                }
                                mesh.indices.extend_from_slice(&[
                                    vertex_base,
                                    vertex_base + 1,
                                    vertex_base + 2,
                                    vertex_base,
                                    vertex_base + 2,
                                    vertex_base + 3,
                                ]);
                                mesh.faces.push(
                                    ((face as u32) << 29)
                                        | ((box_index as u32) << 28)
                                        | ((local as u32) << 16)
                                        | brick,
                                );
                            }
                        }
                        continue;
                    }
                    let mesh = if class == 1 {
                        &mut meshes.solid
                    } else {
                        &mut meshes.water
                    };
                    for (face, dir) in FACE_DIRS.iter().enumerate() {
                        let neighbor = grid_voxel(world, gx + dir[0], gy + dir[1], gz + dir[2]);
                        if class == 2 {
                            if neighbor != 0 {
                                continue;
                            }
                        } else if voxel_culls_face(neighbor, &world.materials) {
                            continue;
                        }
                        let vertex_base = mesh.vertices.len() as u32;
                        for corner in FACE_CORNERS[face] {
                            mesh.vertices.push([
                                gx as f32 + corner[0],
                                gy as f32 + corner[1],
                                gz as f32 + corner[2],
                            ]);
                        }
                        mesh.indices.extend_from_slice(&[
                            vertex_base,
                            vertex_base + 1,
                            vertex_base + 2,
                            vertex_base,
                            vertex_base + 2,
                            vertex_base + 3,
                        ]);
                        mesh.faces
                            .push(((face as u32) << 29) | ((local as u32) << 16) | brick);
                    }
                }
            }
        }
    }
    meshes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raymarch::{
        RAY_QUAD_CUTOUT, RAY_QUAD_SMOKE, RAYMARCH_FLAG_BOX, RAYMARCH_FLAG_LAVA, RayBox, RayQuad,
        RaymarchWorldBuilder, pack_ray_boxes,
    };

    fn material(flags: u32) -> RaymarchMaterial {
        RaymarchMaterial {
            base_color: 0x808080,
            flags,
            ..RaymarchMaterial::default()
        }
    }

    #[test]
    fn single_solid_voxel_emits_six_faces() {
        let mut builder = RaymarchWorldBuilder::new(0, 0, 0, 16, 16, 16);
        let stone = builder.intern_material(material(0));
        builder.put_voxel(5, 5, 5, stone);
        let world = builder.finish();
        let meshes = build_ray_query_meshes(&world);
        assert_eq!(meshes.solid.triangle_count(), 12);
        assert_eq!(meshes.solid.faces.len(), 6);
        assert_eq!(meshes.solid.vertices.len(), 24);
        assert_eq!(meshes.water.triangle_count(), 0);
        let mut faces: Vec<u32> = meshes.solid.faces.iter().map(|p| p >> 29).collect();
        faces.sort_unstable();
        assert_eq!(faces, vec![0, 1, 2, 3, 4, 5]);
        for packed in &meshes.solid.faces {
            let (brick, local, face) = unpack_face(*packed);
            assert_eq!(brick, 0);
            assert_eq!(local, (5 * 16 + 5) * 16 + 5);
            assert!(face < 6);
        }
    }

    #[test]
    fn shared_faces_between_solid_voxels_are_culled() {
        let mut builder = RaymarchWorldBuilder::new(0, 0, 0, 16, 16, 16);
        let stone = builder.intern_material(material(0));
        builder.put_voxel(5, 5, 5, stone);
        builder.put_voxel(6, 5, 5, stone);
        let world = builder.finish();
        let meshes = build_ray_query_meshes(&world);
        assert_eq!(meshes.solid.triangle_count(), 20);
        assert_eq!(meshes.solid.faces.len(), 10);
    }

    #[test]
    fn water_is_separate_and_culls_its_face_against_solid() {
        let mut builder = RaymarchWorldBuilder::new(0, 0, 0, 16, 16, 16);
        let stone = builder.intern_material(material(0));
        let water = builder.intern_material(material(RAYMARCH_FLAG_WATER));
        builder.put_voxel(5, 5, 5, stone);
        builder.put_voxel(6, 5, 5, water);
        let world = builder.finish();
        let meshes = build_ray_query_meshes(&world);
        assert_eq!(meshes.solid.faces.len(), 6);
        assert_eq!(meshes.water.faces.len(), 5);
        let solid_faces: Vec<u32> = meshes.solid.faces.iter().map(|p| p >> 29).collect();
        assert!(solid_faces.contains(&0));
        let water_faces: Vec<u32> = meshes.water.faces.iter().map(|p| p >> 29).collect();
        assert!(!water_faces.contains(&1));
        assert!(water_faces.contains(&0));
    }

    #[test]
    fn lava_and_glowstone_exports_stay_solid_with_air_gaps() {
        let mut builder = RaymarchWorldBuilder::new(0, 0, 0, 32, 16, 16);
        let stone = builder.intern_material(material(0));
        let lava = builder.intern_material(material(RAYMARCH_FLAG_LAVA));
        builder.put_voxel(2, 2, 2, stone);
        builder.put_voxel(20, 2, 2, lava);
        let world = builder.finish();
        let meshes = build_ray_query_meshes(&world);
        assert_eq!(meshes.solid.faces.len(), 12);
        assert_eq!(world.brick_dims, [2, 1, 1]);
        let bricks: Vec<u32> = meshes
            .solid
            .faces
            .iter()
            .map(|p| unpack_face(*p).0)
            .collect();
        assert!(bricks.contains(&0));
        assert!(bricks.contains(&1));
    }

    #[test]
    fn box_material_emits_box_faces_not_full_cube() {
        let mut builder = RaymarchWorldBuilder::new(0, 0, 0, 16, 16, 16);
        let (pad0, pad1, pad2) = pack_ray_boxes(&[RayBox {
            min: [0.25, 0.0, 0.25],
            max: [0.75, 0.5, 0.75],
        }])
        .unwrap();
        let torch = builder.intern_material(RaymarchMaterial {
            base_color: 0xffc060,
            flags: RAYMARCH_FLAG_BOX | (14 << 8),
            pad0,
            pad1,
            pad2,
            ..RaymarchMaterial::default()
        });
        builder.put_voxel(5, 5, 5, torch);
        let world = builder.finish();
        let meshes = build_ray_query_meshes(&world);
        assert_eq!(meshes.solid.faces.len(), 6);
        assert_eq!(meshes.solid.triangle_count(), 12);
        let xs: Vec<f32> = meshes
            .solid
            .vertices
            .iter()
            .map(|vertex| vertex[0])
            .collect();
        let ys: Vec<f32> = meshes
            .solid
            .vertices
            .iter()
            .map(|vertex| vertex[1])
            .collect();
        let min_x = xs.iter().copied().fold(f32::INFINITY, f32::min);
        let max_x = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let min_y = ys.iter().copied().fold(f32::INFINITY, f32::min);
        let max_y = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!((min_x - 5.25098).abs() < 0.002);
        assert!((max_x - 5.74902).abs() < 0.002);
        assert!((min_y - 5.0).abs() < 0.002);
        assert!((max_y - 5.5).abs() < 0.002);
    }

    #[test]
    fn two_box_material_emits_twelve_faces() {
        let mut builder = RaymarchWorldBuilder::new(0, 0, 0, 16, 16, 16);
        let (pad0, pad1, pad2) = pack_ray_boxes(&[
            RayBox {
                min: [0.0, 0.0, 0.45],
                max: [1.0, 1.0, 0.55],
            },
            RayBox {
                min: [0.45, 0.0, 0.0],
                max: [0.55, 1.0, 1.0],
            },
        ])
        .unwrap();
        let fire = builder.intern_material(RaymarchMaterial {
            base_color: 0xffa040,
            flags: RAYMARCH_FLAG_BOX | RAYMARCH_FLAG_BOX_TWO | (15 << 8),
            pad0,
            pad1,
            pad2,
            ..RaymarchMaterial::default()
        });
        builder.put_voxel(5, 5, 5, fire);
        let world = builder.finish();
        let meshes = build_ray_query_meshes(&world);
        assert_eq!(meshes.solid.faces.len(), 12);
        assert_eq!(meshes.solid.triangle_count(), 24);
        for (index, prim) in meshes.solid.faces.iter().enumerate() {
            assert_eq!((prim >> 28) & 1, (index / 6) as u32);
            assert_eq!((prim >> 29) & 7, (index % 6) as u32);
        }
    }

    #[test]
    fn model_material_emits_quad_triangles_and_entries() {
        let mut builder = RaymarchWorldBuilder::new(0, 0, 0, 16, 16, 16);
        let quads = [
            RayQuad {
                c0: [0.0, 0.0, 0.0, 1.0],
                c1: [1.0, 0.0, 0.0, 1.0],
                c2: [1.0, 1.0, 0.0, 1.0],
                c3: [0.0, 1.0, 0.0, 1.0],
                uv0: [0.0, 0.0, 1.0, 0.0],
                uv1: [0.0, 1.0, 1.0, 1.0],
                tile: 486,
                tint: 0x00ff_ffff,
                shade: 1.0,
                qflags: RAY_QUAD_CUTOUT,
            },
            RayQuad {
                c0: [0.2, 1.05, 0.5, 1.0],
                c1: [0.8, 1.05, 0.5, 1.0],
                c2: [0.8, 2.65, 0.5, 1.0],
                c3: [0.2, 2.65, 0.5, 1.0],
                uv0: [0.0, 0.0, 1.0, 0.0],
                uv1: [0.0, 1.0, 1.0, 1.0],
                tile: 0,
                tint: 0x00ff_ffff,
                shade: 1.0,
                qflags: RAY_QUAD_CUTOUT | RAY_QUAD_SMOKE,
            },
        ];
        builder.add_quads(&quads);
        let fire = builder.intern_material(RaymarchMaterial {
            base_color: 0xffa040,
            flags: RAYMARCH_FLAG_MODEL | (15 << 8),
            geom_offset: 0,
            geom_count: 2,
            ..RaymarchMaterial::default()
        });
        builder.put_voxel(5, 5, 5, fire);
        let world = builder.finish();
        let meshes = build_ray_query_meshes(&world);
        assert_eq!(meshes.solid.faces.len(), 2);
        assert_eq!(meshes.solid.triangle_count(), 4);
        assert_eq!(meshes.solid.vertices.len(), 8);
        assert_eq!(meshes.solid.model_prims.len(), 2);
        for (index, packed) in meshes.solid.faces.iter().enumerate() {
            assert_eq!(packed >> 29, 7);
            assert_eq!(packed & 0x1fff_ffff, index as u32);
            let prim = meshes.solid.model_prims[index];
            assert_eq!(prim[0], index as u32);
            assert_eq!(prim[1], fire);
            assert_eq!(prim[2], 5 | (5 << 16));
            assert_eq!(prim[3], 5);
        }
        assert_eq!(meshes.solid.vertices[0], [5.0, 5.0, 5.0]);
        assert_eq!(meshes.solid.vertices[3], [5.0, 6.0, 5.0]);
        assert_eq!(meshes.solid.vertices[7], [5.2, 7.65, 5.5]);
    }

    #[test]
    fn non_cube_model_neighbor_does_not_cull_cube_faces() {
        let mut builder = RaymarchWorldBuilder::new(0, 0, 0, 16, 16, 16);
        let quad = RayQuad {
            c0: [0.3, 0.0, 0.5, 1.0],
            c1: [0.7, 0.0, 0.5, 1.0],
            c2: [0.7, 1.0, 0.5, 1.0],
            c3: [0.3, 1.0, 0.5, 1.0],
            uv0: [0.0, 0.0, 1.0, 0.0],
            uv1: [0.0, 1.0, 1.0, 1.0],
            tile: 0,
            tint: 0x00ff_ffff,
            shade: 1.0,
            qflags: RAY_QUAD_CUTOUT,
        };
        let (geom_offset, geom_count) = builder.add_quads(&[quad]);
        let stone = builder.intern_material(RaymarchMaterial {
            flags: RAYMARCH_FLAG_FULL_CUBE | RAYMARCH_FLAG_OPAQUE,
            ..RaymarchMaterial::default()
        });
        let fence = builder.intern_material(RaymarchMaterial {
            flags: RAYMARCH_FLAG_MODEL,
            geom_offset,
            geom_count,
            ..RaymarchMaterial::default()
        });
        builder.put_voxel(5, 5, 5, stone);
        builder.put_voxel(6, 5, 5, fence);
        let world = builder.finish();
        let meshes = build_ray_query_meshes(&world);
        let cube_faces = meshes
            .solid
            .faces
            .iter()
            .filter(|packed| *packed >> 29 != 7)
            .count();
        assert_eq!(cube_faces, 6);
        assert_eq!(meshes.solid.faces.len(), 7);
    }

    #[test]
    fn empty_world_builds_empty_meshes() {
        let world = RaymarchWorld::empty();
        let meshes = build_ray_query_meshes(&world);
        assert_eq!(meshes.solid.triangle_count(), 0);
        assert_eq!(meshes.water.triangle_count(), 0);
    }
}
