use std::f32::consts::{PI, TAU};

pub const BANNER_FLAG_SLOT: u16 = 117;
pub const BANNER_PATTERN_SLOT_BASE: u16 = 128;
pub const BANNER_POLE_SLOT: u16 = 170;

pub const BANNER_PATTERNS: [&str; 42] = [
    "border",
    "bricks",
    "circle",
    "creeper",
    "cross",
    "curly_border",
    "diagonal_left",
    "diagonal_right",
    "diagonal_up_left",
    "diagonal_up_right",
    "flow",
    "flower",
    "globe",
    "gradient",
    "gradient_up",
    "guster",
    "half_horizontal",
    "half_horizontal_bottom",
    "half_vertical",
    "half_vertical_right",
    "mojang",
    "piglin",
    "rhombus",
    "skull",
    "small_stripes",
    "square_bottom_left",
    "square_bottom_right",
    "square_top_left",
    "square_top_right",
    "straight_cross",
    "stripe_bottom",
    "stripe_center",
    "stripe_downleft",
    "stripe_downright",
    "stripe_left",
    "stripe_middle",
    "stripe_right",
    "stripe_top",
    "triangle_bottom",
    "triangle_top",
    "triangles_bottom",
    "triangles_top",
];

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

pub fn banner_pattern_index(name: &str) -> Option<u8> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    BANNER_PATTERNS
        .iter()
        .position(|pattern| *pattern == name)
        .map(|index| index as u8)
}

pub fn dye_color(index: u8) -> [u8; 3] {
    DYE_COLORS
        .get(index as usize)
        .copied()
        .unwrap_or([255, 255, 255])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BannerPattern {
    pub pattern: u8,
    pub color: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BannerInfo {
    pub base: u8,
    pub wall: bool,
    pub facing: u8,
    pub rotation: u8,
    pub patterns: Vec<BannerPattern>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BannerQuad {
    pub corners: [[f32; 3]; 4],
    pub uv: [[f32; 2]; 4],
    pub shade: f32,
    pub entity_slot: u16,
    pub tint: [u8; 3],
    pub layer: u8,
}

const FACE_KEYS: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
const FACE_SHADES: [f32; 6] = [0.91, 0.77, 1.0, 0.54, 0.87, 0.71];
const MODEL_SCALE: f32 = 0.6666667 / 16.0;

fn box_face_corners(from: [f32; 3], to: [f32; 3], dir: &str) -> [[f32; 3]; 4] {
    let [x1, y1, z1] = from;
    let [x2, y2, z2] = to;
    match dir {
        "east" => [[x2, y1, z2], [x2, y1, z1], [x2, y2, z1], [x2, y2, z2]],
        "west" => [[x1, y1, z1], [x1, y1, z2], [x1, y2, z2], [x1, y2, z1]],
        "up" => [[x2, y2, z1], [x1, y2, z1], [x1, y2, z2], [x2, y2, z2]],
        "down" => [[x2, y1, z2], [x1, y1, z2], [x1, y1, z1], [x2, y1, z1]],
        "south" => [[x1, y1, z2], [x2, y1, z2], [x2, y2, z2], [x1, y2, z2]],
        _ => [[x2, y1, z1], [x1, y1, z1], [x1, y2, z1], [x2, y2, z1]],
    }
}

fn entity_box_uv(u: f32, v: f32, w: f32, h: f32, d: f32) -> [[[f32; 2]; 4]; 6] {
    let uv = |x: f32, y: f32| [x / 64.0, y / 64.0];
    [
        [
            uv(u + d + w + d, v + d),
            uv(u + d + w, v + d),
            uv(u + d + w, v + d + h),
            uv(u + d + w + d, v + d + h),
        ],
        [
            uv(u + d, v + d),
            uv(u, v + d),
            uv(u, v + d + h),
            uv(u + d, v + d + h),
        ],
        [
            uv(u + d + w + w, v + d),
            uv(u + d + w, v + d),
            uv(u + d + w, v),
            uv(u + d + w + w, v),
        ],
        [
            uv(u + d + w, v),
            uv(u + d, v),
            uv(u + d, v + d),
            uv(u + d + w, v + d),
        ],
        [
            uv(u + d + w + d + w, v + d),
            uv(u + d + w + d, v + d),
            uv(u + d + w + d, v + d + h),
            uv(u + d + w + d + w, v + d + h),
        ],
        [
            uv(u + d + w, v + d),
            uv(u + d, v + d),
            uv(u + d, v + d + h),
            uv(u + d + w, v + d + h),
        ],
    ]
}

fn rotate_x(point: [f32; 3], angle: f32) -> [f32; 3] {
    let (sin, cos) = angle.sin_cos();
    [
        point[0],
        point[1] * cos - point[2] * sin,
        point[1] * sin + point[2] * cos,
    ]
}

fn model_point(point: [f32; 3], angle: f32) -> [f32; 3] {
    let x = point[0] * MODEL_SCALE;
    let y = -point[1] * MODEL_SCALE;
    let z = -point[2] * MODEL_SCALE;
    let (sin, cos) = (-angle.to_radians()).sin_cos();
    let rx = x * cos + z * sin;
    let rz = -x * sin + z * cos;
    [0.5 + rx, y, 0.5 + rz]
}

#[allow(clippy::too_many_arguments)]
fn push_box(
    quads: &mut Vec<BannerQuad>,
    from: [f32; 3],
    to: [f32; 3],
    uv: (f32, f32),
    slot: u16,
    tint: [u8; 3],
    layer: u8,
    angle: f32,
    sway: Option<([f32; 3], f32)>,
) {
    let w = to[0] - from[0];
    let h = to[1] - from[1];
    let d = to[2] - from[2];
    let rects = entity_box_uv(uv.0, uv.1, w, h, d);
    for (dir_index, dir) in FACE_KEYS.iter().enumerate() {
        let raw = box_face_corners(from, to, dir);
        let mut corners = [[0.0f32; 3]; 4];
        for index in 0..4 {
            let mut point = raw[index];
            if let Some((offset, x_rot)) = sway {
                let rotated = rotate_x(point, x_rot);
                point = [
                    offset[0] + rotated[0],
                    offset[1] + rotated[1],
                    offset[2] + rotated[2],
                ];
            }
            corners[index] = model_point(point, angle);
        }
        quads.push(BannerQuad {
            corners,
            uv: rects[dir_index],
            shade: FACE_SHADES[dir_index],
            entity_slot: slot,
            tint,
            layer,
        });
    }
}

pub fn banner_quads(info: &BannerInfo, world_pos: [i32; 3]) -> Vec<BannerQuad> {
    let angle = if info.wall {
        match info.facing {
            1 => 270.0,
            2 => 0.0,
            3 => 90.0,
            _ => 180.0,
        }
    } else {
        info.rotation as f32 * 22.5
    };
    let phase = (world_pos[0]
        .wrapping_mul(7)
        .wrapping_add(world_pos[1].wrapping_mul(9))
        .wrapping_add(world_pos[2].wrapping_mul(13)))
    .rem_euclid(100) as f32
        / 100.0;
    let x_rot = (-0.0125 + 0.01 * (TAU * phase).cos()) * PI;
    let white = [255u8, 255, 255];
    let mut quads = Vec::new();
    if info.wall {
        push_box(
            &mut quads,
            [-10.0, -20.5, 9.5],
            [10.0, -18.5, 11.5],
            (0.0, 42.0),
            BANNER_POLE_SLOT,
            white,
            0,
            angle,
            None,
        );
    } else {
        push_box(
            &mut quads,
            [-1.0, -42.0, -1.0],
            [1.0, 0.0, 1.0],
            (44.0, 0.0),
            BANNER_POLE_SLOT,
            white,
            0,
            angle,
            None,
        );
        push_box(
            &mut quads,
            [-10.0, -44.0, -1.0],
            [10.0, -42.0, 1.0],
            (0.0, 42.0),
            BANNER_POLE_SLOT,
            white,
            0,
            angle,
            None,
        );
    }
    let flag_offset = if info.wall {
        [0.0, -20.5, 10.5]
    } else {
        [0.0, -44.0, 0.0]
    };
    push_box(
        &mut quads,
        [-10.0, 0.0, -2.0],
        [10.0, 40.0, -1.0],
        (0.0, 0.0),
        BANNER_FLAG_SLOT,
        dye_color(info.base),
        0,
        angle,
        Some((flag_offset, x_rot)),
    );
    for (index, pattern) in info.patterns.iter().take(16).enumerate() {
        let Some(slot) = BANNER_PATTERNS
            .get(pattern.pattern as usize)
            .map(|_| BANNER_PATTERN_SLOT_BASE + u16::from(pattern.pattern))
        else {
            continue;
        };
        push_box(
            &mut quads,
            [-10.0, 0.0, -2.0],
            [10.0, 40.0, -1.0],
            (0.0, 0.0),
            slot,
            dye_color(pattern.color),
            (index + 1) as u8,
            angle,
            Some((flag_offset, x_rot)),
        );
    }
    quads
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wall_banner_matches_jar_model_layers() {
        let info = BannerInfo {
            base: 0,
            wall: true,
            facing: 0,
            rotation: 0,
            patterns: vec![
                BannerPattern {
                    pattern: banner_pattern_index("rhombus").unwrap(),
                    color: 9,
                },
                BannerPattern {
                    pattern: banner_pattern_index("border").unwrap(),
                    color: 15,
                },
            ],
        };
        let quads = banner_quads(&info, [-1035, 76, -238]);
        assert_eq!(quads.len(), 6 * 4);
        let flag: Vec<_> = quads
            .iter()
            .filter(|quad| quad.entity_slot == BANNER_FLAG_SLOT)
            .collect();
        assert_eq!(flag.len(), 6);
        let min_y = flag
            .iter()
            .flat_map(|quad| quad.corners.iter().map(|corner| corner[1]))
            .fold(f32::INFINITY, f32::min);
        let max_y = flag
            .iter()
            .flat_map(|quad| quad.corners.iter().map(|corner| corner[1]))
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((min_y - (-0.8125)).abs() < 0.05);
        assert!((max_y - 0.8542).abs() < 0.05);
        let front = flag
            .iter()
            .max_by(|left, right| {
                let area = |quad: &BannerQuad| {
                    let width = (quad.corners[1][0] - quad.corners[0][0]).abs()
                        + (quad.corners[1][2] - quad.corners[0][2]).abs();
                    let height = (quad.corners[3][1] - quad.corners[0][1]).abs()
                        + (quad.corners[2][1] - quad.corners[1][1]).abs();
                    width * height
                };
                area(left).total_cmp(&area(right))
            })
            .unwrap();
        let mut top = (f32::NEG_INFINITY, 0.0f32);
        let mut bottom = (f32::INFINITY, 0.0f32);
        for index in 0..4 {
            let y = front.corners[index][1];
            let v = front.uv[index][1];
            if y > top.0 {
                top = (y, v);
            }
            if y < bottom.0 {
                bottom = (y, v);
            }
        }
        assert!(top.1 < bottom.1);
        assert!((top.1 - 1.0 / 64.0).abs() < 0.001);
        assert!((bottom.1 - 41.0 / 64.0).abs() < 0.001);
        let zs: Vec<f32> = flag
            .iter()
            .flat_map(|quad| quad.corners.iter().map(|corner| corner[2]))
            .collect();
        assert!(zs.iter().all(|z| (0.70..1.0).contains(z)));
        assert!(flag.iter().all(|quad| quad.tint == DYE_COLORS[0]));
        assert!(quads.iter().any(|quad| {
            quad.entity_slot
                == BANNER_PATTERN_SLOT_BASE + u16::from(banner_pattern_index("rhombus").unwrap())
                && quad.tint == DYE_COLORS[9]
                && quad.layer == 1
        }));
        assert!(quads.iter().any(|quad| {
            quad.entity_slot
                == BANNER_PATTERN_SLOT_BASE + u16::from(banner_pattern_index("border").unwrap())
                && quad.tint == DYE_COLORS[15]
                && quad.layer == 2
        }));
    }

    #[test]
    fn floor_banner_adds_pole_and_uses_rotation_segment() {
        let info = BannerInfo {
            base: 14,
            wall: false,
            facing: 0,
            rotation: 4,
            patterns: Vec::new(),
        };
        let quads = banner_quads(&info, [0, 64, 0]);
        assert_eq!(quads.len(), 18);
        let pole: Vec<_> = quads
            .iter()
            .filter(|quad| quad.entity_slot == BANNER_POLE_SLOT)
            .collect();
        assert_eq!(pole.len(), 12);
        let min_y = pole
            .iter()
            .flat_map(|quad| quad.corners.iter().map(|corner| corner[1]))
            .fold(f32::INFINITY, f32::min);
        let max_y = pole
            .iter()
            .flat_map(|quad| quad.corners.iter().map(|corner| corner[1]))
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(min_y.abs() < 0.05);
        assert!((max_y - 1.8333).abs() < 0.05);
        assert!(
            quads
                .iter()
                .filter(|quad| quad.entity_slot == BANNER_FLAG_SLOT)
                .all(|quad| quad.tint == DYE_COLORS[14])
        );
    }
}
