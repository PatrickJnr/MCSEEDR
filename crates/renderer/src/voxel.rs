use crate::actors::MobSpot;
use crate::light::LightVolume;
use crate::mesh::Vertex;
use crate::terrain::Terrain;
use mcseedr_core::{AtlasMapping, Spray, VoxelSource};

#[derive(Clone, Debug, Default)]
pub struct GpuMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl GpuMesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty() || self.vertices.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct GpuChunkMesh {
    pub origin: [f64; 3],
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub opaque: GpuMesh,
    pub translucent: GpuMesh,
    pub mobs: Vec<MobSpot>,
    pub sprays: Vec<SpraySpot>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpraySpot {
    pub at: [f32; 3],
    pub kind: Spray,
    pub way: u8,
    pub drop: u8,
    pub light: [f32; 2],
    pub tint: [u8; 3],
}

impl GpuChunkMesh {
    pub(crate) fn covering(origin: [i64; 2], extent: f32) -> Self {
        Self {
            origin: [origin[0] as f64, 0.0, origin[1] as f64],
            bounds_min: [0.0, f32::INFINITY, 0.0],
            bounds_max: [extent, f32::NEG_INFINITY, extent],
            ..Self::default()
        }
    }

    pub(crate) fn finish(mut self) -> Self {
        if !self.bounds_min[1].is_finite() {
            self.bounds_min[1] = 0.0;
            self.bounds_max[1] = 0.0;
        }
        self
    }

    pub(crate) fn include_height(&mut self, y: f32) {
        self.bounds_min[1] = self.bounds_min[1].min(y);
        self.bounds_max[1] = self.bounds_max[1].max(y);
    }

    pub(crate) fn push(&mut self, translucent: bool, vertices: [Vertex; 4], flip: bool) {
        for vertex in &vertices {
            self.include_height(vertex.position[1]);
        }
        let target = if translucent {
            &mut self.translucent
        } else {
            &mut self.opaque
        };
        let base = target.vertices.len() as u32;
        target.vertices.extend_from_slice(&vertices);
        let order = if flip {
            [1, 2, 3, 1, 3, 0]
        } else {
            [0, 1, 2, 0, 2, 3]
        };
        target.indices.extend(order.map(|index| base + index));
    }

    pub fn triangle_count(&self) -> usize {
        self.opaque.triangle_count() + self.translucent.triangle_count()
    }

    pub fn is_empty(&self) -> bool {
        self.opaque.is_empty() && self.translucent.is_empty() && self.mobs.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GpuMeshOptions {
    pub max_y: Option<i32>,
    pub mapping: Option<AtlasMapping>,
    pub smooth_lighting: bool,
}

pub(crate) struct Face {
    pub corners: [[f32; 3]; 4],
    pub shade: f32,
}

pub(crate) const FACES: [Face; 6] = [
    Face {
        corners: [
            [1.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 1.0, 1.0],
        ],
        shade: 0.6,
    },
    Face {
        corners: [
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 1.0, 0.0],
        ],
        shade: 0.6,
    },
    Face {
        corners: [
            [0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
        shade: 1.0,
    },
    Face {
        corners: [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
        ],
        shade: 0.5,
    },
    Face {
        corners: [
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ],
        shade: 0.8,
    },
    Face {
        corners: [
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ],
        shade: 0.8,
    },
];

const EYES: f32 = 0.6;

pub(crate) const WHITE_QUAD: [[f32; 2]; 4] = [[0.5; 2]; 4];

pub(crate) fn unit_byte(value: f32) -> u8 {
    (value * 255.0).round().clamp(0.0, 255.0) as u8
}

pub(crate) fn quad(corners: [[f32; 3]; 4], uvs: [[f32; 2]; 4], base: Vertex) -> [Vertex; 4] {
    std::array::from_fn(|index| Vertex {
        position: corners[index],
        uv: uvs[index],
        ..base
    })
}

pub fn mesh_gpu_chunk(
    sources: &[Option<&dyn VoxelSource>; 9],
    options: &GpuMeshOptions,
) -> GpuChunkMesh {
    let Some(center) = sources[4] else {
        return GpuChunkMesh::default();
    };
    let (origin_x, origin_z) = center.chunk_origin();
    let mut mesh = GpuChunkMesh::covering([origin_x, origin_z], 16.0);
    let min_y = center.min_y();
    let max_y = min_y.saturating_add(center.height().max(0));
    let light = LightVolume::build(sources, min_y, max_y, options.max_y);
    Terrain::new(
        sources,
        center,
        &light,
        options.mapping,
        options.smooth_lighting,
    )
    .mesh(&mut mesh);
    mesh.sprays.sort_by_key(|spot| (spot.kind as u8, spot.way));
    let seen = |height: f32| options.max_y.is_none_or(|top| height < (top + 1) as f32);
    let mobs = center.mobs().iter().filter(|mob| seen(mob.at[1]));
    mesh.mobs = mobs
        .map(|mob| {
            let [x, y, z] = mob.at;
            let (sky, glow) = light.levels([x, y + EYES, z].map(|value| value.floor() as i32));
            MobSpot {
                look: mob.look.clone(),
                at: mob.at,
                yaw: mob.yaw,
                light: [sky, glow].map(|level| f32::from(level) / 15.0),
            }
        })
        .collect();
    mesh.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{KIND_PORTAL, KIND_WATER_TOP};
    use mcseedr_core::{
        AtlasMapping, BlockModel, BlockTraits, FLUID_FALLING, Mob, ModelQuad, VoxelBlock,
        VoxelFluid,
    };

    #[derive(Default)]
    struct Scene {
        origin: (i64, i64),
        blocks: Vec<(i32, i32, i32, VoxelBlock)>,
        model: BlockModel,
        tint: Option<[u8; 3]>,
        mobs: Vec<Mob>,
    }

    impl VoxelSource for Scene {
        fn chunk_origin(&self) -> (i64, i64) {
            self.origin
        }

        fn min_y(&self) -> i32 {
            0
        }

        fn height(&self) -> i32 {
            8
        }

        fn voxel(&self, local_x: i32, y: i32, local_z: i32) -> Option<VoxelBlock> {
            self.blocks
                .iter()
                .find(|(x, by, z, _)| *x == local_x && *by == y && *z == local_z)
                .map(|(_, _, _, block)| *block)
        }

        fn biome_tint(&self, _: i32, _: i32, _: i32, kind: u8) -> Option<[u8; 3]> {
            self.tint.filter(|_| kind == 1)
        }

        fn model(&self, id: u16) -> Option<&BlockModel> {
            (id == 1).then_some(&self.model)
        }

        fn mobs(&self) -> &[Mob] {
            &self.mobs
        }
    }

    fn scene(blocks: Vec<(i32, i32, i32, VoxelBlock)>) -> Scene {
        Scene {
            blocks,
            ..Scene::default()
        }
    }

    fn around<'a>(
        west: Option<&'a Scene>,
        center: &'a Scene,
        east: Option<&'a Scene>,
    ) -> [Option<&'a dyn VoxelSource>; 9] {
        let mut sources: [Option<&dyn VoxelSource>; 9] = [None; 9];
        sources[3] = west.map(|source| source as _);
        sources[4] = Some(center);
        sources[5] = east.map(|source| source as _);
        sources
    }

    fn meshed(center: &Scene) -> GpuChunkMesh {
        mesh_gpu_chunk(&around(None, center, None), &GpuMeshOptions::default())
    }

    fn mapping() -> AtlasMapping {
        AtlasMapping {
            width: 4096,
            height: 4096,
            tile_size: 16,
            cell_size: 32,
            tile_cols: 128,
            pad: 8,
            white_uv: [16.0 / 4096.0; 2],
            ..AtlasMapping::default()
        }
    }

    fn stone() -> VoxelBlock {
        VoxelBlock::untextured([125, 125, 125], true, true, VoxelFluid::None)
    }

    fn water() -> VoxelBlock {
        VoxelBlock::untextured([52, 104, 220], false, false, VoxelFluid::Water)
    }

    fn plant() -> VoxelBlock {
        VoxelBlock {
            plant_tile: 12,
            ..VoxelBlock::untextured([0, 124, 0], false, false, VoxelFluid::None)
        }
    }

    fn water_tops(mesh: &GpuChunkMesh) -> Vec<&Vertex> {
        mesh.translucent
            .vertices
            .iter()
            .filter(|vertex| vertex.kind == KIND_WATER_TOP)
            .collect()
    }

    #[test]
    fn single_water_block_slopes_to_the_jar_corner_height() {
        let mesh = meshed(&scene(vec![(8, 1, 8, water())]));
        assert_eq!(mesh.translucent.triangle_count(), 12);
        let tops = water_tops(&mesh);
        assert_eq!(tops.len(), 4);
        for vertex in tops {
            let height = 8.0 / 9.0 * 10.0 / 12.0;
            assert!((vertex.position[1] - (1.0 + height - 0.001)).abs() < 1e-5);
            assert!((vertex.water[0] - 0.25).abs() < 1e-5);
            assert_eq!(vertex.color, [52, 104, 220, 176]);
        }
        assert!(water_tops(&meshed(&scene(vec![(8, 1, 8, stone())]))).is_empty());
    }

    #[test]
    fn waterlogged_plants_sit_inside_a_full_water_block() {
        let logged = VoxelBlock {
            waterlogged: true,
            traits: BlockTraits::source_fluid(),
            ..plant()
        };
        let mesh = meshed(&scene(vec![(8, 1, 8, logged)]));
        assert_eq!(water_tops(&mesh).len(), 4);
        assert_eq!(mesh.translucent.triangle_count(), 12);
        assert_eq!(mesh.opaque.triangle_count(), 8);
    }

    #[test]
    fn water_plants_do_not_open_the_surface() {
        let pool = |middle: VoxelBlock| {
            let blocks = (7..=9)
                .flat_map(|z| (7..=9).map(move |x| (x, 1, z)))
                .map(|(x, y, z)| (x, y, z, if (x, z) == (8, 8) { middle } else { water() }))
                .collect();
            meshed(&scene(blocks))
        };
        let plain = pool(water());
        let planted = pool(VoxelBlock {
            plant_tile: 12,
            ..water()
        });
        assert!(plain.opaque.is_empty());
        assert!(!planted.opaque.is_empty());
        assert_eq!(planted.translucent.indices, plain.translucent.indices);
        assert_eq!(water_tops(&planted).len(), 9 * 4);
    }

    #[test]
    fn water_over_stone_drops_the_shared_face() {
        let mesh = meshed(&scene(vec![(2, 1, 2, stone()), (2, 2, 2, water())]));
        assert_eq!(mesh.opaque.triangle_count(), 12);
        assert_eq!(mesh.translucent.triangle_count(), 10);
    }

    #[test]
    fn water_meets_across_chunk_borders() {
        let strip = |origin, columns: [i32; 2]| Scene {
            origin,
            blocks: (0..16)
                .flat_map(|z| columns.map(|x| (x, 2, z, water())))
                .collect(),
            ..Scene::default()
        };
        let west = strip((0, 0), [14, 15]);
        let east = strip((16, 0), [0, 1]);
        let options = GpuMeshOptions {
            smooth_lighting: true,
            ..GpuMeshOptions::default()
        };
        let west_mesh = mesh_gpu_chunk(&around(None, &west, Some(&east)), &options);
        let east_mesh = mesh_gpu_chunk(&around(Some(&west), &east, None), &options);
        let border = |mesh: &GpuChunkMesh, x: f32| -> Vec<([f32; 3], f32, f32, [f32; 3])> {
            let mut found: Vec<_> = water_tops(mesh)
                .into_iter()
                .filter(|vertex| vertex.position[0] == x)
                .map(|vertex| {
                    let [_, y, z] = vertex.position;
                    ([0.0, y, z], vertex.light, vertex.glow, vertex.water)
                })
                .collect();
            found.sort_by(|a, b| a.partial_cmp(b).unwrap());
            found
        };
        let (left, right) = (border(&west_mesh, 16.0), border(&east_mesh, 0.0));
        assert_eq!(left.len(), 32);
        assert_eq!(left, right);
        assert!(
            left.iter()
                .all(|(_, light, glow, _)| (*light, *glow) == (1.0, 0.0))
        );
    }

    #[test]
    fn only_wide_water_counts_as_open() {
        let openness = |low: i32, high: i32| {
            let banks = (0..16).flat_map(|x| (0..16).map(move |z| (x, z)));
            let mesh = meshed(&scene(
                banks
                    .map(|(x, z)| {
                        (
                            x,
                            2,
                            z,
                            if (low..high).contains(&x) {
                                water()
                            } else {
                                stone()
                            },
                        )
                    })
                    .collect(),
            ));
            let tops = water_tops(&mesh).into_iter();
            let middle = tops.filter(|vertex| vertex.position[2] == 8.0);
            middle.map(|vertex| vertex.water[2]).fold(0.0, f32::max)
        };
        assert_eq!(openness(7, 8), 0.0);
        assert_eq!(openness(0, 16), 1.0);
    }

    #[test]
    fn a_fall_churns_the_pool_it_lands_in() {
        let mut falling = water();
        falling.traits.fluid_level |= FLUID_FALLING;
        let ditch = (0..16).map(|z| (7, 2, z, water()));
        let fall = (3..6).map(|y| (7, y, 12, falling));
        let mesh = meshed(&scene(ditch.chain(fall).collect()));
        let foam = |z: f32| {
            let tops = water_tops(&mesh).into_iter();
            let edge = tops.filter(|vertex| vertex.position[2] == z);
            edge.map(|vertex| vertex.water[2]).fold(0.0, f32::max)
        };
        assert_eq!([foam(12.0), foam(11.0), foam(8.0)], [1.0, 0.5, 0.0]);
        let splashes: Vec<_> = mesh
            .sprays
            .iter()
            .map(|spot| (spot.kind, spot.way))
            .collect();
        assert_eq!(splashes, [(Spray::Waterfall, 2)]);
    }

    #[test]
    fn water_skips_sides_against_an_unloaded_chunk() {
        let mesh = meshed(&scene(vec![(15, 2, 8, water())]));
        assert_eq!(mesh.translucent.triangle_count(), 10);
    }

    #[test]
    fn neighbor_chunks_hide_boundary_faces() {
        let center = scene(vec![(15, 1, 8, stone())]);
        let east = Scene {
            origin: (16, 0),
            ..scene(vec![(0, 1, 8, stone())])
        };
        let alone = meshed(&center);
        assert_eq!(alone.opaque.vertices.len(), 24);
        assert_eq!(alone.opaque.triangle_count(), 12);
        assert!(alone.translucent.is_empty());
        let joined = mesh_gpu_chunk(
            &around(None, &center, Some(&east)),
            &GpuMeshOptions::default(),
        );
        let rim = 2;
        assert_eq!(joined.opaque.triangle_count(), 10 + rim);
    }

    #[test]
    fn cut_limit_closes_the_top_at_the_limit() {
        let center = scene(vec![(4, 1, 4, stone()), (4, 2, 4, stone())]);
        assert_eq!(meshed(&center).opaque.triangle_count(), 20);
        let cut = mesh_gpu_chunk(
            &around(None, &center, None),
            &GpuMeshOptions {
                max_y: Some(1),
                ..GpuMeshOptions::default()
            },
        );
        assert_eq!(cut.opaque.triangle_count(), 12);
        assert_eq!(cut.bounds_max[1], 2.0);
    }

    #[test]
    fn end_portals_are_drawn_as_portal_layers() {
        let portal = VoxelBlock {
            emission: 15,
            layer: 1,
            ..VoxelBlock::untextured([20, 5, 35], false, false, VoxelFluid::None)
        };
        let mesh = meshed(&scene(vec![(4, 3, 4, portal)]));
        assert!(mesh.opaque.is_empty());
        assert!(!mesh.translucent.is_empty());
        for vertex in &mesh.translucent.vertices {
            assert_eq!(vertex.kind, KIND_PORTAL);
            assert!((vertex.position[1] - 3.75).abs() < 0.376);
        }
    }

    #[test]
    fn lava_is_opaque_flat_and_glowing() {
        let lava = VoxelBlock::untextured([255, 120, 40], false, false, VoxelFluid::Lava);
        let blocks = (4..7)
            .flat_map(|x| (4..7).map(move |z| (x, 1, z, lava)))
            .collect();
        let mesh = meshed(&scene(blocks));
        assert!(mesh.translucent.is_empty());
        assert_eq!(mesh.opaque.triangle_count(), 2 * (9 + 9 + 12));
        let top = 1.0 + 8.0 / 9.0 - 0.001;
        assert!((mesh.bounds_max[1] - top).abs() < 1e-5);
        assert!(mesh.opaque.vertices.iter().all(|vertex| vertex.glow == 1.0));
    }

    #[test]
    fn cross_plant_emits_two_double_sided_planes() {
        let mesh = meshed(&scene(vec![(5, 1, 5, plant())]));
        assert_eq!(mesh.opaque.triangle_count(), 8);
        assert_eq!(mesh.opaque.vertices.len(), 16);
        assert!(mesh.translucent.is_empty());
    }

    #[test]
    fn grass_tint_blends_five_by_five_over_the_border() {
        let grass = VoxelBlock {
            face_tiles: [3; 6],
            tint_kind: 1,
            tinted: 1 << 2,
            ..stone()
        };
        let field = |origin, tint, blocks| Scene {
            origin,
            blocks,
            tint: Some(tint),
            ..Scene::default()
        };
        let west = field((-16, 0), [10, 20, 30], Vec::new());
        let east = field((16, 0), [50, 200, 100], Vec::new());
        let blocks = [0, 8, 15].map(|x| (x, 2, 8, grass)).to_vec();
        let center = field((0, 0), [200, 100, 50], blocks);
        let mesh = mesh_gpu_chunk(
            &around(Some(&west), &center, Some(&east)),
            &GpuMeshOptions {
                mapping: Some(mapping()),
                ..GpuMeshOptions::default()
            },
        );
        let color = |x: f32, y: f32| {
            let inside = |vertex: &&Vertex| {
                (x..=x + 1.0).contains(&vertex.position[0]) && vertex.position[1] == y
            };
            let mut colors: Vec<[u8; 4]> = mesh
                .opaque
                .vertices
                .iter()
                .filter(inside)
                .map(|vertex| vertex.color)
                .collect();
            colors.sort();
            colors[0]
        };
        assert_eq!(color(8.0, 3.0), [200, 100, 50, 255]);
        assert_eq!(color(15.0, 3.0), [140, 140, 70, 255]);
        assert_eq!(color(0.0, 3.0), [124, 68, 42, 255]);
        assert_eq!(color(8.0, 2.0), [255; 4]);
    }

    #[test]
    fn inset_model_faces_survive_solid_neighbours() {
        let [lo, hi] = [1.0 / 16.0, 15.0 / 16.0];
        let quads = FACES
            .iter()
            .enumerate()
            .map(|(dir, face)| ModelQuad {
                corners: face.corners.map(|[x, y, z]| {
                    let inset = |value: f32| value.clamp(lo, hi);
                    [inset(x), y, inset(z)]
                }),
                tile: 1,
                dir: dir as u8,
                cull: if dir / 2 == 1 { dir as u8 } else { 6 },
                ..ModelQuad::default()
            })
            .collect();
        let cactus = VoxelBlock {
            model_id: 1,
            ..VoxelBlock::untextured([89, 130, 45], false, false, VoxelFluid::None)
        };
        let mesh = meshed(&Scene {
            model: BlockModel {
                quads,
                ..BlockModel::default()
            },
            ..scene(vec![
                (5, 1, 5, cactus),
                (6, 1, 5, stone()),
                (5, 0, 5, stone()),
            ])
        });
        let green: Vec<_> = mesh
            .opaque
            .vertices
            .iter()
            .filter(|vertex| vertex.color == [89, 130, 45, 255])
            .collect();
        assert_eq!(green.len(), 5 * 4);
        assert!(green.iter().all(|vertex| {
            (5.0 + lo..=5.0 + hi).contains(&vertex.position[0])
                && (5.0 + lo..=5.0 + hi).contains(&vertex.position[2])
        }));
    }

    #[test]
    fn textured_cube_uses_its_atlas_cell_and_face_shades() {
        let mesh = mesh_gpu_chunk(
            &around(
                None,
                &scene(vec![(
                    1,
                    1,
                    1,
                    VoxelBlock {
                        face_tiles: [3; 6],
                        ..stone()
                    },
                )]),
                None,
            ),
            &GpuMeshOptions {
                mapping: Some(mapping()),
                smooth_lighting: true,
                ..GpuMeshOptions::default()
            },
        );
        let expected = mapping().tile_uv(3);
        assert_eq!(mesh.opaque.vertices.len(), 24);
        let mut shades = Vec::new();
        for vertex in &mesh.opaque.vertices {
            assert!(expected.contains(&vertex.uv));
            assert_eq!(vertex.color, [255; 4]);
            assert_eq!(vertex.shade[1], 255);
            shades.push(vertex.shade[0]);
        }
        shades.sort();
        shades.dedup();
        assert_eq!(shades, [128, 153, 204, 255]);
    }

    #[test]
    fn smooth_lighting_darkens_inner_corners() {
        let options = GpuMeshOptions {
            smooth_lighting: true,
            ..GpuMeshOptions::default()
        };
        let mut blocks: Vec<_> = (0..16)
            .flat_map(|x| (0..16).map(move |z| (x, 1, z, stone())))
            .collect();
        blocks.push((8, 2, 8, stone()));
        let center = scene(blocks);
        let mesh = mesh_gpu_chunk(&around(None, &center, None), &options);
        let ao = |x: f32, z: f32| {
            mesh.opaque
                .vertices
                .iter()
                .filter(|vertex| vertex.position == [x, 2.0, z] && vertex.shade[0] == 255)
                .map(|vertex| vertex.shade[1])
                .min()
                .unwrap()
        };
        assert_eq!(ao(3.0, 3.0), 255);
        assert_eq!(ao(8.0, 8.0), 204);
        let flat = meshed(&center);
        assert!(
            flat.opaque
                .vertices
                .iter()
                .all(|vertex| vertex.shade[1] == 255)
        );
    }

    #[test]
    fn sky_and_lamp_light_reach_vertices() {
        let lamp = VoxelBlock {
            emission: 15,
            ..stone()
        };
        let mut blocks = vec![
            (8, 1, 8, stone()),
            (5, 1, 5, lamp),
            (7, 1, 5, stone()),
            (5, 1, 10, stone()),
        ];
        blocks.extend((0..16).flat_map(|x| (0..16).map(move |z| (x, 6, z, stone()))));
        let mesh = meshed(&scene(blocks));
        let brightest = |[x, y, z]: [f32; 3], pick: fn(&Vertex) -> f32| {
            mesh.opaque
                .vertices
                .iter()
                .filter(|vertex| {
                    let near =
                        |axis: usize, low: f32| (low..=low + 1.0).contains(&vertex.position[axis]);
                    near(0, x) && near(1, y) && near(2, z)
                })
                .map(pick)
                .fold(0.0, f32::max)
        };
        assert!(brightest([8.0, 1.0, 8.0], |vertex| vertex.light) < 0.75);
        assert_eq!(brightest([8.0, 6.0, 8.0], |vertex| vertex.light), 1.0);
        assert_eq!(brightest([5.0, 1.0, 5.0], |vertex| vertex.glow), 1.0);
        let near = brightest([7.0, 1.0, 5.0], |vertex| vertex.glow);
        let far = brightest([5.0, 1.0, 10.0], |vertex| vertex.glow);
        assert!((near - 14.0 / 15.0).abs() < 1e-5, "{near}");
        assert!((far - 11.0 / 15.0).abs() < 1e-5, "{far}");
    }

    #[test]
    fn mobs_carry_the_light_around_them() {
        let mob = |look: &str, at: [f32; 3]| Mob {
            look: look.into(),
            at,
            yaw: 45.0,
        };
        let roof = (0..16).flat_map(|x| (0..16).map(move |z| (x, 6, z, stone())));
        let mut blocks: Vec<_> = roof.collect();
        let lamp = VoxelBlock {
            emission: 15,
            ..stone()
        };
        blocks.push((8, 1, 8, lamp));
        let center = Scene {
            mobs: vec![mob("cow", [8.5, 7.0, 8.5]), mob("bat", [8.5, 2.0, 10.5])],
            ..scene(blocks)
        };
        let mesh = meshed(&center);
        assert_eq!(mesh.mobs.len(), 2);
        let [cow, bat] = [&mesh.mobs[0], &mesh.mobs[1]];
        assert_eq!((&*cow.look, cow.yaw, cow.light[0]), ("cow", 45.0, 1.0));
        assert!(bat.light[0] < 0.7 && bat.light[1] > 0.7, "{:?}", bat.light);
        let options = GpuMeshOptions {
            max_y: Some(5),
            ..GpuMeshOptions::default()
        };
        let cut = mesh_gpu_chunk(&around(None, &center, None), &options);
        assert_eq!(cut.mobs.len(), 1);
    }
}
