use std::sync::Arc;

pub type Bone = [[f32; 4]; 3];

pub const DYE_COLORS: [[u8; 3]; 16] = [
    [249, 255, 254],
    [249, 128, 29],
    [199, 78, 189],
    [58, 179, 218],
    [254, 216, 61],
    [128, 199, 31],
    [243, 139, 170],
    [71, 79, 82],
    [157, 157, 151],
    [22, 156, 156],
    [137, 50, 184],
    [60, 68, 170],
    [131, 84, 50],
    [94, 124, 22],
    [176, 46, 38],
    [29, 29, 33],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActorFinish {
    Cutout,
    Culled,
    Blend,
    Glow,
    Swirl,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActorFace {
    pub part: u16,
    pub corners: [[f32; 3]; 4],
    pub uv: [[f32; 2]; 4],
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActorMesh {
    pub parts: usize,
    pub faces: Vec<ActorFace>,
}

#[derive(Debug, Clone)]
pub struct ActorLayer {
    pub mesh: Arc<ActorMesh>,
    pub bones: Arc<[Bone]>,
    pub sheet: [u32; 4],
    pub finish: ActorFinish,
    pub tints: Vec<[u8; 4]>,
    pub bright: bool,
    pub flat: bool,
    pub scroll: [f32; 2],
}

#[derive(Debug, Clone, Default)]
pub struct ActorClip {
    pub layers: Vec<ActorLayer>,
    pub frames: usize,
    pub seconds: f32,
    pub low: [f32; 3],
    pub high: [f32; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mob {
    pub look: Arc<str>,
    pub at: [f32; 3],
    pub yaw: f32,
}

pub fn place_point(bone: &Bone, [x, y, z]: [f32; 3]) -> [f32; 3] {
    bone.map(|[a, b, c, d]| a * x + b * y + c * z + d)
}

pub struct ActorBox {
    pub part: u16,
    pub uv: [f32; 2],
    pub low: [f32; 3],
    pub size: [f32; 3],
    pub grow: f32,
    pub mirror: bool,
}

impl ActorBox {
    pub fn faces(&self, sheet: [f32; 2]) -> [ActorFace; 6] {
        let [w, h, d] = self.size;
        let [u, v] = self.uv;
        let low = self.low.map(|value| value - self.grow);
        let high: [f32; 3] =
            std::array::from_fn(|axis| self.low[axis] + self.size[axis] + self.grow);
        let (left, right) = if self.mirror {
            (high[0], low[0])
        } else {
            (low[0], high[0])
        };
        let corner = |bits: [u8; 3]| {
            [
                if bits[0] == 1 { right } else { left },
                if bits[1] == 1 { high[1] } else { low[1] },
                if bits[2] == 1 { high[2] } else { low[2] },
            ]
            .map(|value| value / 16.0)
        };
        let (side, front, back) = (u + d, u + d + w, u + d + w + d);
        let face = |corners: [[u8; 3]; 4], [u0, v0, u1, v1]: [f32; 4]| {
            let uv = [[u1, v0], [u0, v0], [u0, v1], [u1, v1]];
            let mut face = ActorFace {
                part: self.part,
                corners: corners.map(corner),
                uv: uv.map(|[u, v]| [u / sheet[0], v / sheet[1]]),
            };
            if self.mirror {
                face.corners.reverse();
                face.uv.reverse();
            }
            face
        };
        [
            face(
                [[1, 0, 1], [0, 0, 1], [0, 0, 0], [1, 0, 0]],
                [side, v, front, v + d],
            ),
            face(
                [[1, 1, 0], [0, 1, 0], [0, 1, 1], [1, 1, 1]],
                [front, v + d, front + w, v],
            ),
            face(
                [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]],
                [u, v + d, side, v + d + h],
            ),
            face(
                [[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]],
                [side, v + d, front, v + d + h],
            ),
            face(
                [[1, 0, 1], [1, 0, 0], [1, 1, 0], [1, 1, 1]],
                [front, v + d, back, v + d + h],
            ),
            face(
                [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
                [back, v + d, back + w, v + d + h],
            ),
        ]
    }
}

impl ActorClip {
    pub fn new(layers: Vec<ActorLayer>, frames: usize, seconds: f32) -> Self {
        let mut clip = Self {
            layers,
            frames,
            seconds,
            low: [f32::MAX; 3],
            high: [f32::MIN; 3],
        };
        for layer in &clip.layers {
            for pose in layer.bones.chunks_exact(layer.mesh.parts).step_by(8) {
                for face in &layer.mesh.faces {
                    let bone = &pose[usize::from(face.part)];
                    if *bone == Bone::default() {
                        continue;
                    }
                    for corner in face.corners {
                        let point = place_point(bone, corner);
                        for (axis, value) in point.into_iter().enumerate() {
                            clip.low[axis] = clip.low[axis].min(value);
                            clip.high[axis] = clip.high[axis].max(value);
                        }
                    }
                }
            }
        }
        if clip.low[0] > clip.high[0] {
            (clip.low, clip.high) = ([0.0; 3], [0.0; 3]);
        }
        clip
    }

    pub fn frame_at(&self, seconds: f32) -> (usize, usize, f32) {
        if self.frames < 2 {
            return (0, 0, 0.0);
        }
        let at = (seconds / self.seconds).rem_euclid(1.0) * self.frames as f32;
        let first = at as usize % self.frames;
        (first, (first + 1) % self.frames, at.fract())
    }
}
