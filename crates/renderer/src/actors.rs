use crate::mesh::Vertex;
use crate::pack::{KIND_CULLED, KIND_GLOW, KIND_PLAIN};
use crate::voxel::{GpuChunkMesh, quad, unit_byte};
use mcseedr_core::{ActorClip, ActorFinish, ActorLayer, Bone, place_point};
use std::sync::Arc;

const LAMPS: [[f32; 3]; 2] = [
    [0.161_69, 0.808_45, -0.565_92],
    [-0.161_69, 0.808_45, 0.565_92],
];
const INSET: f32 = 0.999;

pub type ClipOf<'a> = &'a dyn Fn(&Arc<str>) -> Option<Arc<ActorClip>>;

#[derive(Clone, Debug, PartialEq)]
pub struct MobSpot {
    pub look: Arc<str>,
    pub at: [f32; 3],
    pub yaw: f32,
    pub light: [f32; 2],
}

pub(crate) fn normal_of([a, b, c, _]: [[f32; 3]; 4]) -> [f32; 3] {
    let side = |to: [f32; 3]| -> [f32; 3] { std::array::from_fn(|axis| to[axis] - a[axis]) };
    let ([ax, ay, az], [bx, by, bz]) = (side(b), side(c));
    let normal = [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx];
    let length = normal.iter().map(|value| value * value).sum::<f32>().sqrt();
    normal.map(|value| value / length.max(1e-9))
}

fn lamp_shade(normal: [f32; 3]) -> f32 {
    let lamps = LAMPS.map(|lamp| (0..3).map(|axis| lamp[axis] * normal[axis]).sum::<f32>());
    let light: f32 = lamps.iter().map(|light| light.max(0.0)).sum();
    (0.4 + 0.6 * light).min(1.0)
}

fn between(from: &Bone, to: &Bone, part: f32) -> Bone {
    let hidden = Bone::default();
    if *from == hidden || *to == hidden {
        return if *from == hidden { *to } else { *from };
    }
    std::array::from_fn(|row| {
        std::array::from_fn(|at| from[row][at] + (to[row][at] - from[row][at]) * part)
    })
}

fn pose(layer: &ActorLayer, frame: usize) -> &[Bone] {
    let parts = layer.mesh.parts;
    let start = if layer.bones.len() > parts {
        frame * parts
    } else {
        0
    };
    &layer.bones[start..start + parts]
}

impl GpuChunkMesh {
    pub fn draw_mob(&mut self, clip: &ActorClip, seconds: f32, spot: &MobSpot, atlas: [f32; 2]) {
        let (first, second, part) = clip.frame_at(seconds);
        let (sin, cos) = (-spot.yaw.to_radians()).sin_cos();
        let stand = |[x, y, z]: [f32; 3]| {
            let [across, up, along] = spot.at;
            [
                across + x * cos + z * sin,
                up + y,
                along - x * sin + z * cos,
            ]
        };
        for layer in &clip.layers {
            let (from, to) = (pose(layer, first), pose(layer, second));
            let glows = matches!(layer.finish, ActorFinish::Glow | ActorFinish::Swirl);
            let [left, top, width, height] = layer.sheet.map(|side| side as f32);
            let base = Vertex {
                color: layer.tints[first.min(layer.tints.len() - 1)],
                light: if layer.bright { 1.0 } else { spot.light[0] },
                glow: if layer.bright { 1.0 } else { spot.light[1] },
                kind: match layer.finish {
                    ActorFinish::Culled => KIND_CULLED,
                    ActorFinish::Glow | ActorFinish::Swirl => KIND_GLOW,
                    _ => KIND_PLAIN,
                },
                ..Vertex::default()
            };
            for face in &layer.mesh.faces {
                let at = usize::from(face.part);
                let bone = between(&from[at], &to[at], part);
                if bone == Bone::default() {
                    continue;
                }
                let corners = face.corners.map(|corner| stand(place_point(&bone, corner)));
                let shade = if glows || layer.flat {
                    1.0
                } else {
                    lamp_shade(normal_of(corners))
                };
                let middle: [f32; 2] = std::array::from_fn(|axis| {
                    face.uv.iter().map(|uv| uv[axis]).sum::<f32>() / 4.0
                });
                let uvs = face.uv.map(|uv| {
                    let [u, v] = std::array::from_fn(|axis| {
                        middle[axis] + (uv[axis] - middle[axis]) * INSET
                    });
                    [(left + u * width) / atlas[0], (top + v * height) / atlas[1]]
                });
                let base = Vertex {
                    shade: [unit_byte(shade), 255, 0, 0],
                    ..base
                };
                let blends = glows || layer.finish == ActorFinish::Blend;
                self.push(blends, quad(corners, uvs, base), false);
            }
        }
    }

    pub fn draw_mobs(&mut self, seconds: f32, atlas: [f32; 2], clip_of: ClipOf<'_>) {
        for spot in std::mem::take(&mut self.mobs) {
            if let Some(clip) = clip_of(&spot.look) {
                self.draw_mob(&clip, seconds, &spot, atlas);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcseedr_core::{ActorBox, ActorMesh};

    fn clip(mirror: bool, finish: ActorFinish, bones: Vec<Bone>, frames: usize) -> ActorClip {
        let part = ActorBox {
            part: 0,
            uv: [0.0; 2],
            low: [-8.0, 0.0, -4.0],
            size: [16.0, 16.0, 8.0],
            grow: 0.0,
            mirror,
        };
        let layer = ActorLayer {
            mesh: Arc::new(ActorMesh {
                parts: 1,
                faces: part.faces([48.0, 24.0]).to_vec(),
            }),
            bones: bones.into(),
            sheet: [100, 200, 48, 24],
            finish,
            tints: vec![[255; 4]],
            bright: false,
            flat: false,
            scroll: [0.0; 2],
        };
        ActorClip::new(vec![layer], frames, frames as f32 / 20.0)
    }

    const STAND: Bone = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ];

    fn spot(yaw: f32) -> MobSpot {
        MobSpot {
            look: "box".into(),
            at: [10.0, 64.0, 5.0],
            yaw,
            light: [1.0, 0.0],
        }
    }

    #[test]
    fn every_face_points_away_from_the_middle_of_its_box() {
        for mirror in [false, true] {
            let mut mesh = GpuChunkMesh::default();
            let clip = clip(mirror, ActorFinish::Cutout, vec![STAND], 1);
            mesh.draw_mob(&clip, 0.0, &spot(0.0), [4096.0; 2]);
            let faces = mesh.opaque.vertices.as_chunks::<4>().0;
            assert_eq!(faces.len(), 6);
            for face in faces {
                let corners = face.map(|vertex| vertex.position);
                let away: f32 = (0..3)
                    .map(|axis| {
                        let middle = corners.iter().map(|corner| corner[axis]).sum::<f32>() / 4.0;
                        normal_of(corners)[axis] * (middle - [10.0, 64.5, 5.0][axis])
                    })
                    .sum();
                assert!(away > 0.2, "{mirror} {corners:?}");
            }
        }
    }

    #[test]
    fn mobs_turn_clockwise_from_south_like_the_game() {
        let mut slim = STAND;
        slim[2][3] = 1.0;
        let clip = clip(false, ActorFinish::Blend, vec![slim], 1);
        for (yaw, [x, z]) in [(0.0, [10.0, 6.0]), (90.0, [9.0, 5.0]), (180.0, [10.0, 4.0])] {
            let mut mesh = GpuChunkMesh::default();
            mesh.draw_mob(&clip, 0.0, &spot(yaw), [4096.0; 2]);
            assert!(mesh.opaque.is_empty());
            let corners = &mesh.translucent.vertices;
            let middle = [0, 2].map(|axis| {
                corners
                    .iter()
                    .map(|corner| corner.position[axis])
                    .sum::<f32>()
                    / 24.0
            });
            assert!((middle[0] - x).abs() < 1e-4 && (middle[1] - z).abs() < 1e-4);
            let inside = |uv: [f32; 2]| {
                let [u, v] = uv.map(|value| value * 4096.0);
                (100.0..=148.0).contains(&u) && (200.0..=224.0).contains(&v)
            };
            assert!(corners.iter().all(|corner| inside(corner.uv)));
        }
    }

    #[test]
    fn poses_are_mixed_and_hidden_parts_stay_away() {
        let mut high = STAND;
        high[1][3] = 2.0;
        let lowest = |bones: Vec<Bone>, seconds: f32| {
            let mut mesh = GpuChunkMesh::default();
            let clip = clip(false, ActorFinish::Culled, bones, 2);
            mesh.draw_mob(&clip, seconds, &spot(0.0), [4096.0; 2]);
            let heights = mesh.opaque.vertices.iter().map(|vertex| vertex.position[1]);
            heights.reduce(f32::min)
        };
        assert_eq!(lowest(vec![STAND, high], 0.0), Some(64.0));
        assert_eq!(lowest(vec![STAND, high], 0.025), Some(65.0));
        assert_eq!(lowest(vec![Bone::default(), high], 0.025), Some(66.0));
        assert_eq!(lowest(vec![Bone::default(); 2], 0.025), None);
    }
}
