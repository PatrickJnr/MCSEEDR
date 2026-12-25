use crate::actors::MobSpot;
use crate::camera::Camera;
use crate::raster::{RenderOptions, RgbaRenderResult, render_gpu_meshes_rgba};
use crate::voxel::GpuChunkMesh;
use mcseedr_core::{ActorBox, ActorClip, ActorFinish, ActorLayer, ActorMesh, AtlasImage, Bone};
use std::f32::consts::TAU;
use std::io::Cursor;
use std::sync::Arc;

const SCALE: f32 = 0.9375;
const FEET: f32 = 24.016;
const WALK_SPEED: f32 = 0.8628;
const CAPE_LEAN: f32 = 86.34;
const LOOP_SECONDS: f32 = 14.0;
const LOOP_FRAMES: usize = 840;
const STEPS: f32 = 26.0;
const FLAPS: f32 = 35.0;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerPose {
    pub slim: bool,
    pub idle: bool,
    pub walk: bool,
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

fn bone(turn: Turn, [x, y, z]: [f32; 3]) -> Bone {
    let along = |row: usize, sign: f32, move_by: f32| {
        let [a, b, c] = turn[row].map(|value| value * SCALE * sign);
        [a, b, c, move_by * SCALE / 16.0]
    };
    [
        along(0, 1.0, x),
        along(1, -1.0, FEET - y),
        along(2, -1.0, -z),
    ]
}

fn body_bones(pose: PlayerPose, part: f32) -> [Bone; 6] {
    let cycle = |count: f32| TAU * count * part;
    let breath = if pose.idle { 1.0 } else { 0.0 };
    let speed = if pose.walk { WALK_SPEED } else { 0.0 };
    let swing = cycle(STEPS).cos() * speed;
    let lift = breath * (cycle(4.0).cos() * 0.05 + 0.05);
    let sway = breath * cycle(3.0).sin() * 0.05;
    let look = [cycle(1.0).sin() * 0.08, cycle(2.0).sin() * 0.35, 0.0];
    [
        (look.map(|angle| angle * breath), [0.0; 3]),
        ([0.0; 3], [0.0; 3]),
        ([sway - swing, 0.0, lift], [-5.0, 2.0, 0.0]),
        ([swing - sway, 0.0, -lift], [5.0, 2.0, 0.0]),
        ([swing * 1.4, 0.005, 0.005], [-1.9, 12.0, 0.0]),
        ([-swing * 1.4, -0.005, -0.005], [1.9, 12.0, 0.0]),
    ]
    .map(|(turn, at)| bone(turn_part(turn), at))
}

fn cape_bone(pose: PlayerPose, part: f32) -> Bone {
    let (lean, flap) = if pose.walk {
        (CAPE_LEAN, (TAU * FLAPS * part).sin() * 3.2)
    } else {
        (0.0, 0.0)
    };
    bone(cape_turn(lean, flap, 0.0), [0.0, 0.0, 2.0])
}

fn skin_boxes(legacy: bool, slim: bool) -> [Vec<ActorBox>; 2] {
    let wide = if slim { 3.0 } else { 4.0 };
    let shapes = [
        ([-4.0, -8.0, -4.0], [8.0, 8.0, 8.0]),
        ([-4.0, 0.0, -2.0], [8.0, 12.0, 4.0]),
        ([1.0 - wide, -2.0, -2.0], [wide, 12.0, 4.0]),
        ([-1.0, -2.0, -2.0], [wide, 12.0, 4.0]),
        ([-2.0, 0.0, -2.0], [4.0, 12.0, 4.0]),
        ([-2.0, 0.0, -2.0], [4.0, 12.0, 4.0]),
    ];
    let boxes = |sheet: &[(u16, [f32; 2])], grow: f32| {
        let boxes = sheet.iter().map(|(part, uv)| {
            let (low, size) = shapes[usize::from(*part)];
            ActorBox {
                part: *part,
                uv: *uv,
                low,
                size,
                grow: if *part == 0 { grow * 2.0 } else { grow },
                mirror: legacy && matches!(part, 3 | 5),
            }
        });
        boxes.collect()
    };
    let (head, body) = ((0, [0.0, 0.0]), (1, [16.0, 16.0]));
    let (arm, leg) = ([40.0, 16.0], [0.0, 16.0]);
    if legacy {
        let inner = [head, body, (2, arm), (3, arm), (4, leg), (5, leg)];
        return [boxes(&inner, 0.0), boxes(&[(0, [32.0, 0.0])], 0.25)];
    }
    let inner = [
        head,
        body,
        (2, arm),
        (3, [32.0, 48.0]),
        (4, leg),
        (5, [16.0, 48.0]),
    ];
    let outer = [
        (0, [32.0, 0.0]),
        (1, [16.0, 32.0]),
        (2, [40.0, 32.0]),
        (3, [48.0, 48.0]),
        (4, [0.0, 32.0]),
        (5, [0.0, 48.0]),
    ];
    [boxes(&inner, 0.0), boxes(&outer, 0.25)]
}

pub fn player_clip(legacy: bool, cape: bool, pose: PlayerPose, corner: [u32; 2]) -> ActorClip {
    let frames = if pose.idle || pose.walk {
        LOOP_FRAMES
    } else {
        1
    };
    let parts = (0..frames).map(|frame| frame as f32 / frames as f32);
    let [left, top] = corner;
    let layer = |boxes: &[ActorBox], bones: &Arc<[Bone]>, sheet: [u32; 4], finish| {
        let size = [sheet[2], sheet[3]].map(|side| side as f32);
        let faces = boxes.iter().flat_map(|one| one.faces(size));
        ActorLayer {
            mesh: Arc::new(ActorMesh {
                parts: bones.len() / frames,
                faces: faces.collect(),
            }),
            bones: bones.clone(),
            sheet,
            finish,
            tints: vec![[255; 4]],
            bright: false,
            flat: false,
            scroll: [0.0; 2],
        }
    };
    let bones: Arc<[Bone]> = parts
        .clone()
        .flat_map(|part| body_bones(pose, part))
        .collect();
    let [inner, outer] = skin_boxes(legacy, pose.slim);
    let skin = [left, top, 64, 64];
    let mut layers = vec![
        layer(&inner, &bones, skin, ActorFinish::Cutout),
        layer(&outer, &bones, skin, ActorFinish::Blend),
    ];
    if cape {
        let bones: Arc<[Bone]> = parts.map(|part| cape_bone(pose, part)).collect();
        let cloth = ActorBox {
            part: 0,
            uv: [0.0; 2],
            low: [-5.0, 0.0, -1.0],
            size: [10.0, 16.0, 1.0],
            grow: 0.0,
            mirror: false,
        };
        let sheet = [left, top + 64, 64, 32];
        layers.push(layer(&[cloth], &bones, sheet, ActorFinish::Cutout));
    }
    ActorClip::new(layers, frames, LOOP_SECONDS)
}

pub fn render_player(
    skin: &PlayerSkin,
    cape: Option<&PlayerCape>,
    pose: PlayerPose,
    seconds: f32,
    yaw: f32,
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
    let clip = player_clip(skin.legacy, cape.is_some(), pose, [0; 2]);
    let spot = MobSpot {
        look: "player".into(),
        at: [0.0; 3],
        yaw,
        light: [1.0, 0.0],
    };
    let mut mesh = GpuChunkMesh::default();
    mesh.draw_mob(&clip, seconds, &spot, [64.0, 96.0]);
    let options = RenderOptions {
        background: [0, 0, 0],
        ..RenderOptions::default()
    };
    render_gpu_meshes_rgba(&[mesh], camera, width, height, &options, Some(&atlas), None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Vertex;

    const REST: PlayerPose = PlayerPose {
        slim: false,
        idle: false,
        walk: false,
    };

    fn quads(legacy: bool, cape: bool, pose: PlayerPose, seconds: f32) -> Vec<[Vertex; 4]> {
        let clip = player_clip(legacy, cape, pose, [0; 2]);
        let spot = MobSpot {
            look: "player".into(),
            at: [0.0; 3],
            yaw: 0.0,
            light: [1.0, 0.0],
        };
        let mut mesh = GpuChunkMesh::default();
        mesh.draw_mob(&clip, seconds, &spot, [1.0; 2]);
        let parts = [&mesh.opaque.vertices, &mesh.translucent.vertices];
        let faces = parts.map(|part| part.as_chunks::<4>().0.to_vec());
        faces.concat()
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
        let faces = quads(false, true, REST, 0.0);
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
        let feet = faces.iter().flatten().map(|v| v.position[1]);
        assert!(feet.fold(f32::MAX, f32::min).abs() < 0.02);
    }

    #[test]
    fn slim_and_legacy_skins_have_their_own_boxes() {
        let width = |slim| {
            let faces = quads(false, false, PlayerPose { slim, ..REST }, 0.0);
            let xs = faces.iter().flatten().map(|v| v.position[0]);
            xs.fold(f32::NEG_INFINITY, f32::max)
        };
        assert!((width(false) - width(true) - SCALE / 16.0).abs() < 1.0e-4);
        let legacy = quads(true, false, REST, 0.0);
        assert_eq!(legacy.len(), 7 * 6);
        assert!(legacy.iter().flatten().all(|v| v.uv[1] <= 32.0));
    }

    #[test]
    fn walking_moves_arms_against_legs() {
        let walk = PlayerPose { walk: true, ..REST };
        let faces = quads(false, false, walk, 0.0);
        let hand = with_uv(&faces, [44.0, 20.0], [48.0, 32.0]);
        let foot = with_uv(&faces, [4.0, 20.0], [8.0, 32.0]);
        assert!(hand[2] * foot[2] < 0.0, "{hand:?} {foot:?}");
        let end = quads(false, false, walk, LOOP_SECONDS);
        assert_eq!(faces[0][0].position, end[0][0].position);
    }
}
