use crate::camera::Camera;
use crate::mesh::Vertex;
use crate::raster::{RenderOptions, RgbaRenderResult, render_gpu_meshes_rgba};
use crate::voxel::GpuChunkMesh;
use mcseedr_core::AtlasImage;
use std::io::Cursor;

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
    pub yaw_deg: f64,
}

struct FaceDef {
    corners: [[f32; 3]; 4],
    shade: f32,
}

const FACES: [FaceDef; 6] = [
    FaceDef {
        corners: [
            [1.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 1.0, 1.0],
        ],
        shade: 0.91,
    },
    FaceDef {
        corners: [
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 1.0, 0.0],
        ],
        shade: 0.77,
    },
    FaceDef {
        corners: [
            [0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
        shade: 1.0,
    },
    FaceDef {
        corners: [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
        ],
        shade: 0.54,
    },
    FaceDef {
        corners: [
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ],
        shade: 0.87,
    },
    FaceDef {
        corners: [
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ],
        shade: 0.71,
    },
];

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

struct Part {
    min: [f32; 3],
    max: [f32; 3],
    uv_origin: [f32; 2],
    size: [f32; 3],
    pivot: [f32; 3],
    rot: [f32; 3],
    mirror: bool,
    overlay: bool,
    cape: bool,
}

fn rotate_part_point(point: [f32; 3], pivot: [f32; 3], rot: [f32; 3]) -> [f32; 3] {
    let mut p = [
        point[0] - pivot[0],
        point[1] - pivot[1],
        point[2] - pivot[2],
    ];
    let x = rot[0];
    if x != 0.0 {
        let (s, c) = x.sin_cos();
        let y = p[1] * c - p[2] * s;
        let z = p[1] * s + p[2] * c;
        p[1] = y;
        p[2] = z;
    }
    let y = rot[1];
    if y != 0.0 {
        let (s, c) = y.sin_cos();
        let x = p[0] * c + p[2] * s;
        let z = -p[0] * s + p[2] * c;
        p[0] = x;
        p[2] = z;
    }
    let z = rot[2];
    if z != 0.0 {
        let (s, c) = z.sin_cos();
        let x = p[0] * c - p[1] * s;
        let y = p[0] * s + p[1] * c;
        p[0] = x;
        p[1] = y;
    }
    [p[0] + pivot[0], p[1] + pivot[1], p[2] + pivot[2]]
}

fn mat_mul(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut out = [[0.0f32; 3]; 3];
    for row in 0..3 {
        for col in 0..3 {
            out[row][col] = (0..3).map(|k| a[row][k] * b[k][col]).sum();
        }
    }
    out
}

fn mat_rx(angle: f32) -> [[f32; 3]; 3] {
    let (s, c) = angle.sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

fn mat_ry(angle: f32) -> [[f32; 3]; 3] {
    let (s, c) = angle.sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

fn mat_rz(angle: f32) -> [[f32; 3]; 3] {
    let (s, c) = angle.sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

fn cape_rotation(lean: f32, flap: f32, lean2: f32) -> [f32; 3] {
    let deg = std::f32::consts::PI / 180.0;
    let a = (6.0 + lean * 0.5 + flap) * deg;
    let b = (lean2 * 0.5) * deg;
    let c = (180.0 - lean2 * 0.5) * deg;
    let matrix = mat_mul(mat_mul(mat_rx(-a), mat_rz(-b)), mat_ry(c));
    let x = matrix[2][1].atan2(matrix[2][2]);
    let y = (-matrix[2][0]).asin();
    let z = matrix[1][0].atan2(matrix[0][0]);
    [x, y, z]
}

fn box_uv(u: f32, v: f32, w: f32, h: f32, d: f32, tex_w: f32, tex_h: f32) -> [[f32; 4]; 6] {
    let r = |x: f32, y: f32, rw: f32, rh: f32| {
        [x / tex_w, y / tex_h, (x + rw) / tex_w, (y + rh) / tex_h]
    };
    [
        r(u, v + d, d, h),
        r(u + d + w, v + d, d, h),
        r(u + d, v, w, d),
        r(u + d + w, v, w, d),
        r(u + d + w + d, v + d, w, h),
        r(u + d, v + d, w, h),
    ]
}

fn push_part(mesh: &mut GpuChunkMesh, part: &Part, atlas_height: f32, yaw_cos: f32, yaw_sin: f32) {
    let uv = box_uv(
        part.uv_origin[0],
        part.uv_origin[1],
        part.size[0],
        part.size[1],
        part.size[2],
        64.0,
        if part.cape { 32.0 } else { 64.0 },
    );
    for (face_index, face) in FACES.iter().enumerate() {
        let [u0, v0, u1, v1] = uv[face_index];
        let sheet = match face_index {
            0 | 5 => [[u1, v1], [u0, v1], [u0, v0], [u1, v0]],
            1 | 2 | 4 => [[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
            _ => [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
        };
        let mut corners = [[0.0f32; 3]; 4];
        for index in 0..4 {
            let corner = face.corners[index];
            let lx = if corner[0] > 0.5 {
                part.max[0]
            } else {
                part.min[0]
            };
            let ly = if corner[1] > 0.5 {
                part.max[1]
            } else {
                part.min[1]
            };
            let lz = if corner[2] > 0.5 {
                part.max[2]
            } else {
                part.min[2]
            };
            let local = rotate_part_point([lx, ly, lz], part.pivot, part.rot);
            corners[index] = [
                (local[0] * yaw_cos - local[2] * yaw_sin) / 16.0,
                local[1] / 16.0,
                (local[0] * yaw_sin + local[2] * yaw_cos) / 16.0,
            ];
        }
        let mut uvs = [[0.0f32; 2]; 4];
        for (index, entry) in sheet.iter().enumerate() {
            let u = if part.mirror {
                u0 + u1 - entry[0]
            } else {
                entry[0]
            };
            let v = entry[1];
            let atlas_v = if part.cape {
                (64.0 + v * 32.0) / atlas_height
            } else {
                (v * 64.0) / atlas_height
            };
            uvs[index] = [u, atlas_v];
        }
        let shade = (face.shade * 255.0).round().clamp(0.0, 255.0) as u8;
        let target = if part.overlay || part.cape {
            &mut mesh.translucent
        } else {
            &mut mesh.opaque
        };
        let base = target.vertices.len() as u32;
        for index in 0..4 {
            target.vertices.push(Vertex {
                position: corners[index],
                color: [shade, shade, shade, 255],
                uv: uvs[index],
                anim: 0.0,
                light: 1.0,
                glow: 0.0,
                anim_pivot: [0.0; 3],
                anim_parent: [0.0; 3],

                anim_entity: [0.0; 4],

                anim_params: [0.0; 4],
            });
        }
        target
            .indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

fn grow(min: [f32; 3], max: [f32; 3], delta: f32) -> ([f32; 3], [f32; 3]) {
    (
        [min[0] - delta, min[1] - delta, min[2] - delta],
        [max[0] + delta, max[1] + delta, max[2] + delta],
    )
}

pub fn render_player(
    skin: &PlayerSkin,
    cape: Option<&PlayerCape>,
    pose: PlayerPose,
    camera: &Camera,
    width: usize,
    height: usize,
) -> RgbaRenderResult {
    let atlas_height = if cape.is_some() { 96u32 } else { 64u32 };
    let mut pixels = vec![0u8; 64 * atlas_height as usize * 4];
    pixels[..64 * 64 * 4].copy_from_slice(&skin.rgba);
    if let Some(cape) = cape {
        let start = 64 * 64 * 4;
        let len = 64 * 32 * 4;
        pixels[start..start + len].copy_from_slice(&cape.rgba[..len]);
    }
    let atlas = AtlasImage {
        id: 0,
        width: 64,
        height: atlas_height,
        mip_levels: vec![pixels],
        tile_size: 64,
        cell_size: 64,
        tile_cols: 64,
        pad: 0,
        tile_count: 1,
        white_uv: [0.5, 0.5],
        source: "player".to_string(),
        texture_count: 1,
        entity_mask: [0; 4],
        entity_tall_mask: [0; 4],
        equipment_mask: 0,
        animations: Vec::new(),
        layer_tiles: [0; 4],
        end_sky: None,
        fx: None,
        clouds: None,
        celestial: None,
    };
    let time = pose.time;
    let idle = pose.idle;
    let walk = pose.walk;
    let walk_speed = if walk { 0.8628f32 } else { 0.0 };
    let walk_pos = if walk { time * walk_speed * 20.0 } else { 0.0 };
    let phase = walk_pos * 0.6662;
    let swing = phase.cos();
    let arm_right = swing * walk_speed;
    let arm_left = -swing * walk_speed;
    let leg_right = -swing * 1.4 * walk_speed;
    let leg_left = swing * 1.4 * walk_speed;
    let head_rot = if idle {
        let look_yaw = (time * 0.8).sin() * 0.35;
        let look_pitch = (time * 0.55).sin() * 0.08;
        [-look_pitch, look_yaw, 0.0]
    } else {
        [0.0, 0.0, 0.0]
    };
    let cape_lean = (0.8634 * (walk_speed / 0.8628) * 100.0).clamp(0.0, 150.0);
    let lateral_speed = if walk { 0.028 * phase.sin() } else { 0.0 };
    let cape_lean2 = (-lateral_speed * 4.0 * 100.0).clamp(-20.0, 20.0);
    let cape_flap = 0.0;
    let cape_rot = cape_rotation(cape_lean, cape_flap, cape_lean2);
    let arm_width = if pose.slim { 3.0 } else { 4.0 };
    let right_arm_min = -4.0 - arm_width;
    let left_arm_max = 4.0 + arm_width;
    let mut parts = Vec::new();
    let head_min = [-4.0, 24.0, -4.0];
    let head_max = [4.0, 32.0, 4.0];
    let (hat_min, hat_max) = grow(head_min, head_max, 0.5);
    parts.push(Part {
        min: head_min,
        max: head_max,
        uv_origin: [0.0, 0.0],
        size: [8.0, 8.0, 8.0],
        pivot: [0.0, 24.0, 0.0],
        rot: head_rot,
        mirror: false,
        overlay: false,
        cape: false,
    });
    parts.push(Part {
        min: hat_min,
        max: hat_max,
        uv_origin: [32.0, 0.0],
        size: [8.0, 8.0, 8.0],
        pivot: [0.0, 24.0, 0.0],
        rot: head_rot,
        mirror: false,
        overlay: true,
        cape: false,
    });
    let body_min = [-4.0, 12.0, -2.0];
    let body_max = [4.0, 24.0, 2.0];
    let (jacket_min, jacket_max) = grow(body_min, body_max, 0.5);
    parts.push(Part {
        min: body_min,
        max: body_max,
        uv_origin: [16.0, 16.0],
        size: [8.0, 12.0, 4.0],
        pivot: [0.0, 24.0, 0.0],
        rot: [0.0; 3],
        mirror: false,
        overlay: false,
        cape: false,
    });
    if !skin.legacy {
        parts.push(Part {
            min: jacket_min,
            max: jacket_max,
            uv_origin: [16.0, 32.0],
            size: [8.0, 12.0, 4.0],
            pivot: [0.0, 24.0, 0.0],
            rot: [0.0; 3],
            mirror: false,
            overlay: true,
            cape: false,
        });
    }
    let right_leg_min = [-4.1, 0.0, -2.0];
    let right_leg_max = [-0.1, 12.0, 2.0];
    let left_leg_min = [0.1, 0.0, -2.0];
    let left_leg_max = [4.1, 12.0, 2.0];
    let right_leg_pivot = [-1.9, 12.0, 0.0];
    let left_leg_pivot = [1.9, 12.0, 0.0];
    parts.push(Part {
        min: right_leg_min,
        max: right_leg_max,
        uv_origin: [0.0, 16.0],
        size: [4.0, 12.0, 4.0],
        pivot: right_leg_pivot,
        rot: [leg_right, 0.0, 0.0],
        mirror: false,
        overlay: false,
        cape: false,
    });
    parts.push(Part {
        min: left_leg_min,
        max: left_leg_max,
        uv_origin: if skin.legacy {
            [0.0, 16.0]
        } else {
            [16.0, 48.0]
        },
        size: [4.0, 12.0, 4.0],
        pivot: left_leg_pivot,
        rot: [leg_left, 0.0, 0.0],
        mirror: skin.legacy,
        overlay: false,
        cape: false,
    });
    if !skin.legacy {
        let (pants_min, pants_max) = grow(right_leg_min, right_leg_max, 0.5);
        parts.push(Part {
            min: pants_min,
            max: pants_max,
            uv_origin: [0.0, 32.0],
            size: [4.0, 12.0, 4.0],
            pivot: right_leg_pivot,
            rot: [leg_right, 0.0, 0.0],
            mirror: false,
            overlay: true,
            cape: false,
        });
        let (pants_min, pants_max) = grow(left_leg_min, left_leg_max, 0.5);
        parts.push(Part {
            min: pants_min,
            max: pants_max,
            uv_origin: [0.0, 48.0],
            size: [4.0, 12.0, 4.0],
            pivot: left_leg_pivot,
            rot: [leg_left, 0.0, 0.0],
            mirror: false,
            overlay: true,
            cape: false,
        });
    }
    let right_arm_min = [right_arm_min, 12.0, -2.0];
    let right_arm_max = [-4.0, 24.0, 2.0];
    let left_arm_min = [4.0, 12.0, -2.0];
    let left_arm_max = [left_arm_max, 24.0, 2.0];
    parts.push(Part {
        min: right_arm_min,
        max: right_arm_max,
        uv_origin: [40.0, 16.0],
        size: [arm_width, 12.0, 4.0],
        pivot: [-5.0, 22.0, 0.0],
        rot: [arm_right, 0.0, 0.0],
        mirror: false,
        overlay: false,
        cape: false,
    });
    parts.push(Part {
        min: left_arm_min,
        max: left_arm_max,
        uv_origin: if skin.legacy {
            [40.0, 16.0]
        } else {
            [32.0, 48.0]
        },
        size: [arm_width, 12.0, 4.0],
        pivot: [5.0, 22.0, 0.0],
        rot: [arm_left, 0.0, 0.0],
        mirror: skin.legacy,
        overlay: false,
        cape: false,
    });
    if !skin.legacy {
        let (sleeve_min, sleeve_max) = grow(right_arm_min, right_arm_max, 0.5);
        parts.push(Part {
            min: sleeve_min,
            max: sleeve_max,
            uv_origin: [40.0, 32.0],
            size: [arm_width, 12.0, 4.0],
            pivot: [-5.0, 22.0, 0.0],
            rot: [arm_right, 0.0, 0.0],
            mirror: false,
            overlay: true,
            cape: false,
        });
        let (sleeve_min, sleeve_max) = grow(left_arm_min, left_arm_max, 0.5);
        parts.push(Part {
            min: sleeve_min,
            max: sleeve_max,
            uv_origin: [48.0, 48.0],
            size: [arm_width, 12.0, 4.0],
            pivot: [5.0, 22.0, 0.0],
            rot: [arm_left, 0.0, 0.0],
            mirror: false,
            overlay: true,
            cape: false,
        });
    }
    if cape.is_some() {
        parts.push(Part {
            min: [-5.0, 8.0, 2.0],
            max: [5.0, 24.0, 3.0],
            uv_origin: [0.0, 0.0],
            size: [10.0, 16.0, 1.0],
            pivot: [0.0, 24.0, 2.0],
            rot: cape_rot,
            mirror: false,
            overlay: false,
            cape: true,
        });
    }
    let yaw = pose.yaw_deg.to_radians() as f32;
    let (yaw_sin, yaw_cos) = yaw.sin_cos();
    let mut mesh = GpuChunkMesh {
        origin: [0.0, 0.0, 0.0],
        bounds_min: [-0.5, 0.0, -0.5],
        bounds_max: [0.5, 2.0, 0.5],
        has_entities: true,
        ..GpuChunkMesh::default()
    };
    for part in &parts {
        push_part(&mut mesh, part, atlas_height as f32, yaw_cos, yaw_sin);
    }
    let options = RenderOptions {
        background: [0, 0, 0],
        fog_start: 0.0,
        fog_end: 0.0,
        near: 0.05,
        exposure: 1.0,
        ..RenderOptions::default()
    };
    render_gpu_meshes_rgba(&[mesh], camera, width, height, &options, Some(&atlas))
}
