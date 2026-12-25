use crate::camera::Camera;
use crate::mesh::Vertex;
use crate::raster::{RenderOptions, RgbaRenderResult, render_gpu_meshes_rgba};
use crate::voxel::{GpuChunkMesh, quad, unit_byte};
use mcseedr_core::AtlasImage;
use std::f32::consts::{PI, TAU};
use std::io::Cursor;

const PLAYER_SCALE: f32 = 0.9375 / 16.0;
const FEET: f32 = 24.016;
const WALK_SPEED: f32 = 0.8628;
const CAPE_LEAN: f32 = 86.34;
const STEPS: f32 = 15.54;
const LAMPS: [[f32; 3]; 2] = [
    [0.161_69, 0.808_45, -0.565_92],
    [-0.161_69, 0.808_45, 0.565_92],
];

#[derive(Clone, Debug)]
pub struct PlayerSkin {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub legacy: bool,
}

#[derive(Clone, Debug)]
pub struct PlayerCape {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
pub struct PlayerPose {
    pub slim: bool,
    pub idle: bool,
    pub walk: bool,
    pub time: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerSheet {
    Skin,
    Cape,
}

fn decode_png(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|err| format!("Could not read PNG: {err}"))?;
    let info = reader.info();
    if info.width > 4096 || info.height > 4096 {
        return Err(format!(
            "PNG is {}x{}, maximum is 4096x4096",
            info.width, info.height
        ));
    }
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| "PNG is too large to decode".to_string())?;
    let mut buffer = vec![0u8; size];
    let frame = reader
        .next_frame(&mut buffer)
        .map_err(|err| format!("Could not decode PNG: {err}"))?;
    let data = &buffer[..frame.buffer_size()];
    let width = frame.width;
    let height = frame.height;
    let pixels = width as usize * height as usize;
    let rgba = match frame.color_type {
        png::ColorType::Rgba => {
            if data.len() < pixels * 4 {
                return Err("PNG pixel data is incomplete".to_string());
            }
            data[..pixels * 4].to_vec()
        }
        png::ColorType::Rgb => {
            if data.len() < pixels * 3 {
                return Err("PNG pixel data is incomplete".to_string());
            }
            let mut out = Vec::with_capacity(pixels * 4);
            for pixel in data[..pixels * 3].as_chunks::<3>().0 {
                out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            if data.len() < pixels {
                return Err("PNG pixel data is incomplete".to_string());
            }
            let mut out = Vec::with_capacity(pixels * 4);
            for &value in &data[..pixels] {
                out.extend_from_slice(&[value, value, value, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            if data.len() < pixels * 2 {
                return Err("PNG pixel data is incomplete".to_string());
            }
            let mut out = Vec::with_capacity(pixels * 4);
            for pixel in data[..pixels * 2].as_chunks::<2>().0 {
                out.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
            out
        }
        png::ColorType::Indexed => {
            return Err("Indexed PNG could not be expanded".to_string());
        }
    };
    Ok((width, height, rgba))
}

impl PlayerSkin {
    pub fn from_png(bytes: &[u8]) -> Result<Self, String> {
        let (width, height, rgba) = decode_png(bytes)?;
        if !((width == 64 && height == 64) || (width == 64 && height == 32)) {
            return Err(format!(
                "Skin must be a 64x64 modern or 64x32 legacy PNG, got {width}x{height}"
            ));
        }
        let legacy = height == 32;
        let rgba = if legacy {
            let mut padded = vec![0u8; 64 * 64 * 4];
            padded[..64 * 32 * 4].copy_from_slice(&rgba);
            padded
        } else {
            rgba
        };
        Ok(Self {
            width: 64,
            height: 64,
            rgba,
            legacy,
        })
    }
}

impl PlayerCape {
    pub fn from_png(bytes: &[u8]) -> Result<Self, String> {
        let (width, height, rgba) = decode_png(bytes)?;
        if width != 64 || height != 32 {
            return Err(format!("Cape must be a 64x32 PNG, got {width}x{height}"));
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }
}

type Turn = [[f32; 3]; 3];

fn product(a: Turn, b: Turn) -> Turn {
    std::array::from_fn(|row| {
        std::array::from_fn(|col| (0..3).map(|k| a[row][k] * b[k][col]).sum())
    })
}

fn turned(turn: &Turn, point: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|row| (0..3).map(|col| turn[row][col] * point[col]).sum())
}

fn turn_x(angle: f32) -> Turn {
    let (s, c) = angle.sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

fn turn_y(angle: f32) -> Turn {
    let (s, c) = angle.sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

fn turn_z(angle: f32) -> Turn {
    let (s, c) = angle.sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

fn turn_part([x, y, z]: [f32; 3]) -> Turn {
    product(turn_z(z), product(turn_y(y), turn_x(x)))
}

fn cape_turn(lean: f32, flap: f32, side: f32) -> Turn {
    let part = |degrees: f32| degrees.to_radians();
    product(
        product(
            turn_x(part(6.0 + lean * 0.5 + flap)),
            turn_z(part(side * 0.5)),
        ),
        turn_y(part(180.0 - side * 0.5)),
    )
}

fn lamp_shade(normal: [f32; 3]) -> f32 {
    let light: f32 = LAMPS
        .iter()
        .map(|lamp| (0..3).map(|axis| lamp[axis] * normal[axis]).sum::<f32>())
        .map(|light| light.max(0.0))
        .sum();
    (0.4 + 0.6 * light).min(1.0)
}

#[derive(Clone, Copy)]
struct Limb {
    sheet: PlayerSheet,
    uv: [f32; 2],
    low: [f32; 3],
    size: [f32; 3],
    grow: f32,
    mirror: bool,
    at: [f32; 3],
    turn: Turn,
}

impl Limb {
    fn faces(&self) -> [[([f32; 3], [f32; 2]); 4]; 6] {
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
        };
        let (side, front, back) = (u + d, u + d + w, u + d + w + d);
        let face = |corners: [[u8; 3]; 4], [u0, v0, u1, v1]: [f32; 4]| {
            let [a, b, c, e] = corners.map(corner);
            [(a, [u1, v0]), (b, [u0, v0]), (c, [u0, v1]), (e, [u1, v1])]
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

fn limbs(legacy: bool, cape: bool, pose: PlayerPose) -> Vec<Limb> {
    let PlayerPose {
        slim,
        idle,
        walk,
        time,
    } = pose;
    let speed = if walk { WALK_SPEED } else { 0.0 };
    let phase = time * speed * 20.0 * 0.6662;
    let swing = phase.cos() * speed;
    let ticks = time * 20.0;
    let bob = if idle { 1.0 } else { 0.0 };
    let lift = bob * ((ticks * 0.09).cos() * 0.05 + 0.05);
    let sway = bob * (ticks * 0.067).sin() * 0.05;
    let look = [
        bob * (time * 0.55).sin() * 0.08,
        bob * (time * 0.8).sin() * 0.35,
        0.0,
    ];
    let head = turn_part(look);
    let still = turn_part([0.0; 3]);
    let right_arm = turn_part([sway - swing, 0.0, lift]);
    let left_arm = turn_part([swing - sway, 0.0, -lift]);
    let right_leg = turn_part([swing * 1.4, 0.005, 0.005]);
    let left_leg = turn_part([-swing * 1.4, -0.005, -0.005]);
    let wide = if slim { 3.0 } else { 4.0 };
    let base = Limb {
        sheet: PlayerSheet::Skin,
        uv: [0.0; 2],
        low: [0.0; 3],
        size: [0.0; 3],
        grow: 0.0,
        mirror: false,
        at: [0.0; 3],
        turn: still,
    };
    let limb = |uv, low, size, at, turn| Limb {
        uv,
        low,
        size,
        at,
        turn,
        ..base
    };
    let over = |inner: Limb, uv, grow| Limb { uv, grow, ..inner };
    let skull = limb(
        [0.0, 0.0],
        [-4.0, -8.0, -4.0],
        [8.0, 8.0, 8.0],
        [0.0; 3],
        head,
    );
    let body = limb(
        [16.0, 16.0],
        [-4.0, 0.0, -2.0],
        [8.0, 12.0, 4.0],
        [0.0; 3],
        still,
    );
    let arm = [wide, 12.0, 4.0];
    let right = limb(
        [40.0, 16.0],
        [1.0 - wide, -2.0, -2.0],
        arm,
        [-5.0, 2.0, 0.0],
        right_arm,
    );
    let left = limb(
        [32.0, 48.0],
        [-1.0, -2.0, -2.0],
        arm,
        [5.0, 2.0, 0.0],
        left_arm,
    );
    let leg = [4.0, 12.0, 4.0];
    let hip = [-2.0, 0.0, -2.0];
    let right_foot = limb([0.0, 16.0], hip, leg, [-1.9, 12.0, 0.0], right_leg);
    let left_foot = limb([16.0, 48.0], hip, leg, [1.9, 12.0, 0.0], left_leg);
    let mut limbs = vec![skull, body, right, right_foot];
    if legacy {
        let mirrored = |inner: Limb, uv| Limb {
            uv,
            mirror: true,
            ..inner
        };
        limbs.push(mirrored(left, right.uv));
        limbs.push(mirrored(left_foot, right_foot.uv));
    } else {
        limbs.extend([
            left,
            left_foot,
            over(body, [16.0, 32.0], 0.25),
            over(right, [40.0, 32.0], 0.25),
            over(left, [48.0, 48.0], 0.25),
            over(right_foot, [0.0, 32.0], 0.25),
            over(left_foot, [0.0, 48.0], 0.25),
        ]);
    }
    limbs.push(over(skull, [32.0, 0.0], 0.5));
    if cape {
        let (lean, flap) = if walk {
            (CAPE_LEAN, (time * STEPS % TAU).sin() * 3.2)
        } else {
            (0.0, 0.0)
        };
        limbs.push(Limb {
            sheet: PlayerSheet::Cape,
            ..limb(
                [0.0, 0.0],
                [-5.0, 0.0, -1.0],
                [10.0, 16.0, 1.0],
                [0.0, 0.0, 2.0],
                cape_turn(lean, flap, 0.0),
            )
        });
    }
    limbs
}

pub fn player_quads(
    legacy: bool,
    cape: bool,
    pose: PlayerPose,
    yaw_deg: f32,
    uv_of: impl Fn(PlayerSheet, [f32; 2]) -> [f32; 2],
) -> Vec<[Vertex; 4]> {
    let facing = turn_y(PI - yaw_deg.to_radians());
    let stand = |[x, y, z]: [f32; 3]| turned(&facing, [-x, y, z]);
    limbs(legacy, cape, pose)
        .iter()
        .flat_map(|limb| {
            limb.faces().map(|face| {
                let corners = face.map(|(point, _)| {
                    let [x, y, z] = turned(&limb.turn, point);
                    let [dx, dy, dz] = limb.at;
                    stand([x + dx, FEET - y - dy, z + dz]).map(|value| value * PLAYER_SCALE)
                });
                let side = |from: usize, to: usize| -> [f32; 3] {
                    std::array::from_fn(|axis| corners[to][axis] - corners[from][axis])
                };
                let ([ax, ay, az], [bx, by, bz]) = (side(0, 1), side(0, 3));
                let normal = [by * az - ay * bz, bz * ax - az * bx, bx * ay - ax * by];
                let length = normal.iter().map(|value| value * value).sum::<f32>().sqrt();
                let sign = if limb.mirror { -1.0 } else { 1.0 };
                let normal = normal.map(|value| value * sign / length.max(1.0e-9));
                let base = Vertex {
                    shade: [unit_byte(lamp_shade(normal)), 255, 0, 0],
                    ..Vertex::default()
                };
                quad(corners, face.map(|(_, uv)| uv_of(limb.sheet, uv)), base)
            })
        })
        .collect()
}

pub fn render_player(
    skin: &PlayerSkin,
    cape: Option<&PlayerCape>,
    pose: PlayerPose,
    yaw_deg: f32,
    camera: &Camera,
    [width, height]: [usize; 2],
) -> RgbaRenderResult {
    let mut pixels = skin.rgba.clone();
    pixels.extend_from_slice(cape.map_or(&[][..], |cape| &cape.rgba));
    pixels.resize(64 * 96 * 4, 0);
    let atlas = AtlasImage {
        width: 64,
        height: 96,
        mip_levels: vec![pixels],
        ..AtlasImage::default()
    };
    let uv_of = |sheet, [u, v]: [f32; 2]| {
        let down = if sheet == PlayerSheet::Cape {
            64.0
        } else {
            0.0
        };
        [u / 64.0, (v + down) / 96.0]
    };
    let mut mesh = GpuChunkMesh {
        bounds_min: [-1.5, -0.5, -1.5],
        bounds_max: [1.5, 2.5, 1.5],
        has_entities: true,
        ..GpuChunkMesh::default()
    };
    for (index, face) in player_quads(skin.legacy, cape.is_some(), pose, yaw_deg, uv_of)
        .into_iter()
        .enumerate()
    {
        mesh.push(index >= 36, face, false);
    }
    let options = RenderOptions {
        background: [0, 0, 0],
        ..RenderOptions::default()
    };
    render_gpu_meshes_rgba(&[mesh], camera, width, height, &options, Some(&atlas), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: PlayerPose = PlayerPose {
        slim: false,
        idle: false,
        walk: false,
        time: 0.0,
    };

    fn quads(legacy: bool, cape: bool, pose: PlayerPose) -> Vec<[Vertex; 4]> {
        player_quads(legacy, cape, pose, 0.0, |sheet, [u, v]| {
            [
                u,
                v + if sheet == PlayerSheet::Cape {
                    64.0
                } else {
                    0.0
                },
            ]
        })
    }

    fn center(face: &[Vertex; 4]) -> [f32; 3] {
        std::array::from_fn(|axis| face.iter().map(|v| v.position[axis]).sum::<f32>() / 4.0)
    }

    fn with_uv(faces: &[[Vertex; 4]], low: [f32; 2], high: [f32; 2]) -> [f32; 3] {
        let inside = |v: &Vertex| (0..2).all(|i| v.uv[i] >= low[i] && v.uv[i] <= high[i]);
        let found = faces.iter().find(|face| face.iter().all(inside));
        center(found.expect("a face uses this part of the skin"))
    }

    #[test]
    fn the_skin_is_worn_the_right_way_round() {
        let faces = quads(false, true, REST);
        assert_eq!(faces.len(), 13 * 6);
        let face = with_uv(&faces, [8.0, 8.0], [16.0, 16.0]);
        assert!(
            face[2] > 0.2 && face[1] > 1.4,
            "the face looks south: {face:?}"
        );
        let right_arm = with_uv(&faces, [44.0, 20.0], [48.0, 32.0]);
        assert!(
            right_arm[0] < -0.2,
            "the right arm is in the west: {right_arm:?}"
        );
        let left_arm = with_uv(&faces, [36.0, 52.0], [40.0, 64.0]);
        assert!(
            left_arm[0] > 0.2,
            "the left arm is in the east: {left_arm:?}"
        );
        let cape = with_uv(&faces, [0.0, 64.0], [64.0, 96.0]);
        assert!(cape[2] < -0.1, "the cape hangs on the back: {cape:?}");
        let top = with_uv(&faces, [8.0, 0.0], [16.0, 8.0]);
        assert!((top[1] - 1.876).abs() < 0.01, "{top:?}");
        let eye_row: Vec<&Vertex> = faces[3].iter().filter(|v| v.uv[1] == 8.0).collect();
        assert!(eye_row.iter().all(|v| v.position[1] > 1.8));
    }

    #[test]
    fn slim_and_legacy_skins_have_their_own_boxes() {
        let width = |slim| {
            let faces = quads(false, false, PlayerPose { slim, ..REST });
            let xs = faces.iter().flatten().map(|v| v.position[0]);
            xs.fold(f32::NEG_INFINITY, f32::max)
        };
        assert!((width(false) - width(true) - PLAYER_SCALE).abs() < 1.0e-4);
        let legacy = quads(true, false, REST);
        assert_eq!(legacy.len(), 7 * 6);
        assert!(legacy.iter().flatten().all(|v| v.uv[1] <= 32.0));
    }

    #[test]
    fn walking_moves_arms_against_legs() {
        let faces = quads(false, false, PlayerPose { walk: true, ..REST });
        let hand = with_uv(&faces, [44.0, 20.0], [48.0, 32.0]);
        let foot = with_uv(&faces, [4.0, 20.0], [8.0, 32.0]);
        assert!(hand[2] * foot[2] < 0.0, "{hand:?} {foot:?}");
    }
}
