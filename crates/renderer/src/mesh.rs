use bytemuck::{Pod, Zeroable};
use mcseedr_core::{VoxelBlock, VoxelFluid, VoxelSource};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub color: [u8; 4],
    pub uv: [f32; 2],
    pub anim: f32,
    pub light: f32,
    pub glow: f32,
    pub anim_pivot: [f32; 3],
    pub anim_parent: [f32; 3],
    pub anim_entity: [f32; 4],
    pub anim_params: [f32; 4],
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub opaque: Vec<Vertex>,
    pub translucent: Vec<Vertex>,
}

impl Mesh {
    pub fn vertex_count(&self) -> usize {
        self.opaque.len() + self.translucent.len()
    }

    pub fn triangle_count(&self) -> usize {
        (self.opaque.len() + self.translucent.len()) / 3
    }

    pub fn is_empty(&self) -> bool {
        self.opaque.is_empty() && self.translucent.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct ChunkMesh {
    pub origin: [f64; 3],
    pub mesh: Mesh,
}

struct Face {
    delta: [i32; 3],
    corners: [[f32; 3]; 4],
    shade: f32,
}

const FACES: [Face; 6] = [
    Face {
        delta: [1, 0, 0],
        corners: [
            [1.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 1.0, 1.0],
        ],
        shade: 0.82,
    },
    Face {
        delta: [-1, 0, 0],
        corners: [
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 1.0, 0.0],
        ],
        shade: 0.72,
    },
    Face {
        delta: [0, 1, 0],
        corners: [
            [0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
        shade: 1.0,
    },
    Face {
        delta: [0, -1, 0],
        corners: [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
        ],
        shade: 0.5,
    },
    Face {
        delta: [0, 0, 1],
        corners: [
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ],
        shade: 0.78,
    },
    Face {
        delta: [0, 0, -1],
        corners: [
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ],
        shade: 0.66,
    },
];

fn shade_color(color: [u8; 3], shade: f32, alpha: u8) -> [u8; 4] {
    [
        (color[0] as f32 * shade).round().clamp(0.0, 255.0) as u8,
        (color[1] as f32 * shade).round().clamp(0.0, 255.0) as u8,
        (color[2] as f32 * shade).round().clamp(0.0, 255.0) as u8,
        alpha,
    ]
}

fn emit_face(
    target: &mut Vec<Vertex>,
    x: i32,
    y: i32,
    z: i32,
    face: &Face,
    color: [u8; 3],
    alpha: u8,
) {
    let shaded = shade_color(color, face.shade, alpha);
    let point = |corner: &[f32; 3]| Vertex {
        position: [
            x as f32 + corner[0],
            y as f32 + corner[1],
            z as f32 + corner[2],
        ],
        color: shaded,
        uv: [0.5, 0.5],
        anim: 0.0,
        light: 1.0,
        glow: 0.0,
        anim_pivot: [0.0; 3],
        anim_parent: [0.0; 3],

        anim_entity: [0.0; 4],

        anim_params: [0.0; 4],
    };
    let a = point(&face.corners[0]);
    let b = point(&face.corners[1]);
    let c = point(&face.corners[2]);
    let d = point(&face.corners[3]);
    target.extend_from_slice(&[a, b, c, a, c, d]);
}

fn neighbor(source: &dyn VoxelSource, x: i32, y: i32, z: i32) -> Option<VoxelBlock> {
    if !(0..16).contains(&x) || !(0..16).contains(&z) {
        return None;
    }
    if y < source.min_y() || y >= source.min_y() + source.height() {
        return None;
    }
    source.voxel(x, y, z)
}

pub struct CroppedSource<'a> {
    inner: &'a dyn VoxelSource,
    max_y: i32,
}

impl VoxelSource for CroppedSource<'_> {
    fn chunk_origin(&self) -> (i64, i64) {
        self.inner.chunk_origin()
    }

    fn min_y(&self) -> i32 {
        self.inner.min_y()
    }

    fn height(&self) -> i32 {
        self.inner.height()
    }

    fn voxel(&self, local_x: i32, y: i32, local_z: i32) -> Option<VoxelBlock> {
        if y > self.max_y {
            return None;
        }
        self.inner.voxel(local_x, y, local_z)
    }

    fn banner(&self, local_x: i32, y: i32, local_z: i32) -> Option<mcseedr_core::BannerInfo> {
        if y > self.max_y {
            return None;
        }
        self.inner.banner(local_x, y, local_z)
    }
}

pub fn mesh_chunk_cropped(source: &dyn VoxelSource, max_y: Option<i32>) -> ChunkMesh {
    match max_y {
        Some(limit) => mesh_chunk(&CroppedSource {
            inner: source,
            max_y: limit,
        }),
        None => mesh_chunk(source),
    }
}

pub fn mesh_chunk(source: &dyn VoxelSource) -> ChunkMesh {
    let (origin_x, origin_z) = source.chunk_origin();
    let min_y = source.min_y();
    let max_y = min_y + source.height();
    let mut mesh = Mesh::default();
    for y in min_y..max_y {
        for z in 0..16 {
            for x in 0..16 {
                let Some(block) = source.voxel(x, y, z) else {
                    continue;
                };
                if block.air {
                    continue;
                }
                match block.fluid {
                    VoxelFluid::None => {
                        if !block.full_cube {
                            continue;
                        }
                        for face in &FACES {
                            let next = neighbor(
                                source,
                                x + face.delta[0],
                                y + face.delta[1],
                                z + face.delta[2],
                            );
                            if next.map(|entry| entry.opaque).unwrap_or(false) {
                                continue;
                            }
                            emit_face(&mut mesh.opaque, x, y, z, face, block.color, 255);
                        }
                    }
                    fluid => {
                        let alpha = if fluid == VoxelFluid::Water { 176 } else { 255 };
                        let target = if alpha < 255 {
                            &mut mesh.translucent
                        } else {
                            &mut mesh.opaque
                        };
                        for face in &FACES {
                            let next = neighbor(
                                source,
                                x + face.delta[0],
                                y + face.delta[1],
                                z + face.delta[2],
                            );
                            if next
                                .map(|entry| entry.opaque || entry.fluid == fluid)
                                .unwrap_or(false)
                            {
                                continue;
                            }
                            emit_face(target, x, y, z, face, block.color, alpha);
                        }
                    }
                }
            }
        }
    }
    ChunkMesh {
        origin: [origin_x as f64, 0.0, origin_z as f64],
        mesh,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcseedr_core::{VoxelBlock, VoxelFluid, VoxelSource};
    use std::collections::HashMap;

    struct TestSource {
        blocks: HashMap<(i32, i32, i32), VoxelBlock>,
    }

    impl TestSource {
        fn new() -> Self {
            Self {
                blocks: HashMap::new(),
            }
        }

        fn stone(&mut self, x: i32, y: i32, z: i32) {
            self.blocks.insert(
                (x, y, z),
                VoxelBlock::untextured([125, 125, 125], true, true, VoxelFluid::None),
            );
        }

        fn water(&mut self, x: i32, y: i32, z: i32) {
            self.blocks.insert(
                (x, y, z),
                VoxelBlock::untextured([52, 104, 220], false, false, VoxelFluid::Water),
            );
        }
    }

    impl VoxelSource for TestSource {
        fn chunk_origin(&self) -> (i64, i64) {
            (32, -16)
        }

        fn min_y(&self) -> i32 {
            0
        }

        fn height(&self) -> i32 {
            8
        }

        fn voxel(&self, local_x: i32, y: i32, local_z: i32) -> Option<VoxelBlock> {
            self.blocks.get(&(local_x, y, local_z)).copied()
        }
    }

    #[test]
    fn one_cube_emits_six_faces() {
        let mut source = TestSource::new();
        source.stone(8, 1, 8);
        let mesh = mesh_chunk(&source);
        assert_eq!(mesh.origin, [32.0, 0.0, -16.0]);
        assert_eq!(mesh.mesh.opaque.len(), 36);
        assert_eq!(mesh.mesh.triangle_count(), 12);
        assert!(mesh.mesh.translucent.is_empty());
    }

    #[test]
    fn adjacent_opaque_blocks_hide_shared_faces() {
        let mut source = TestSource::new();
        source.stone(8, 1, 8);
        source.stone(9, 1, 8);
        let mesh = mesh_chunk(&source);
        assert_eq!(mesh.mesh.opaque.len(), 60);
        assert_eq!(mesh.mesh.triangle_count(), 20);
    }

    #[test]
    fn cropping_hides_blocks_above_the_limit() {
        let mut source = TestSource::new();
        source.stone(8, 1, 8);
        source.stone(8, 5, 8);
        let mesh = mesh_chunk_cropped(&source, Some(3));
        assert_eq!(mesh.mesh.opaque.len(), 36);
        assert_eq!(mesh_chunk_cropped(&source, None).mesh.opaque.len(), 72);
    }

    #[test]
    fn water_uses_translucent_pass_and_keeps_floor_under_water() {
        let mut source = TestSource::new();
        source.stone(8, 1, 8);
        source.water(8, 2, 8);
        let mesh = mesh_chunk(&source);
        assert_eq!(mesh.mesh.opaque.len(), 36);
        assert_eq!(mesh.mesh.translucent.len(), 30);
        assert!(
            mesh.mesh
                .translucent
                .iter()
                .all(|vertex| vertex.color[3] == 176)
        );
        assert!(mesh.mesh.opaque.iter().all(|vertex| vertex.color[3] == 255));
    }
}
