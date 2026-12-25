use mcseedr_core::AtlasMapping;
pub(crate) use mcseedr_core::animation_class;

#[derive(Clone, Copy)]
pub(crate) struct TexturedPart {
    pub name: &'static str,
    pub parent: &'static str,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub uv: [[f32; 4]; 6],
    pub translucent: bool,
    pub rot: [f32; 3],
    pub pivot: [f32; 3],
    pub anim: f32,
    pub mirror: bool,
}

impl TexturedPart {
    pub(crate) fn from_java(
        b: &crate::extracted_models::BoxDef,
        tex_w: f32,
        tex_h: f32,
        scale: f32,
    ) -> Self {
        let _part = b.part;
        let g = if b.delta.is_finite() { b.delta } else { 0.0 };
        let tex_w = if tex_w.is_finite() && tex_w > 0.0 {
            tex_w
        } else {
            64.0
        };
        let tex_h = if tex_h.is_finite() && tex_h > 0.0 {
            tex_h
        } else {
            64.0
        };
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let s = scale / 16.0;
        let w = if b.w <= 0.0 { 0.01 } else { b.w };
        let h = if b.h <= 0.0 { 0.01 } else { b.h };
        let d = if b.d <= 0.0 { 0.01 } else { b.d };
        let min = [
            (b.px + b.x - g) * s,
            (24.0 - (b.py + b.y + h + g)) * s,
            (b.pz + b.z - g) * s,
        ];
        let max = [
            (b.px + b.x + w + g) * s,
            (24.0 - (b.py + b.y - g)) * s,
            (b.pz + b.z + d + g) * s,
        ];
        let u = b.u.rem_euclid(tex_w);
        let v = b.v.rem_euclid(tex_h);
        let mut uv = box_uv(u, v, w, h, d, tex_w, tex_h);
        let min_u = 1.0 / tex_w;
        let min_v = 1.0 / tex_h;
        for rect in &mut uv {
            for value in rect.iter_mut() {
                *value = value.clamp(0.0, 1.0);
            }
            if rect[2] <= rect[0] {
                rect[2] = (rect[0] + min_u).min(1.0);
                rect[0] = (rect[2] - min_u).max(0.0);
            }
            if rect[3] <= rect[1] {
                rect[3] = (rect[1] + min_v).min(1.0);
                rect[1] = (rect[3] - min_v).max(0.0);
            }
        }
        TexturedPart {
            name: b.part,
            parent: b.parent,
            min,
            max,
            uv,
            translucent: false,
            rot: [-b.rx, b.ry, -b.rz],
            pivot: [b.px * s, (24.0 - b.py) * s, b.pz * s],
            anim: 0.0,
            mirror: b.mirror,
        }
    }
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

fn part(min: [f32; 3], max: [f32; 3], uv: [f32; 5], tex_w: f32, tex_h: f32) -> TexturedPart {
    TexturedPart {
        name: "",
        parent: "",
        min: [min[0] / 16.0, min[1] / 16.0, min[2] / 16.0],
        max: [max[0] / 16.0, max[1] / 16.0, max[2] / 16.0],
        uv: box_uv(uv[0], uv[1], uv[2], uv[3], uv[4], tex_w, tex_h),
        translucent: false,
        rot: [0.0; 3],
        pivot: [0.0; 3],
        anim: 0.0,
        mirror: false,
    }
}

fn translucent(mut part: TexturedPart) -> TexturedPart {
    part.translucent = true;
    part
}

fn stick(min: [f32; 3], max: [f32; 3], tex_w: f32, tex_h: f32) -> TexturedPart {
    let rect = [32.0 / tex_w, 0.0 / tex_h, 60.0 / tex_w, 4.0 / tex_h];
    TexturedPart {
        name: "",
        parent: "",
        min: [min[0] / 16.0, min[1] / 16.0, min[2] / 16.0],
        max: [max[0] / 16.0, max[1] / 16.0, max[2] / 16.0],
        uv: [rect; 6],
        translucent: false,
        rot: [0.0; 3],
        pivot: [0.0; 3],
        anim: 0.0,
        mirror: false,
    }
}

fn upright(tw: f32, th: f32) -> Vec<TexturedPart> {
    let b = |min: [f32; 3], max: [f32; 3], uv: [f32; 5]| part(min, max, uv, tw, th);
    vec![
        b(
            [-4.0, 24.0, -4.0],
            [4.0, 32.0, 4.0],
            [0.0, 0.0, 8.0, 8.0, 8.0],
        ),
        b(
            [-4.0, 12.0, -2.0],
            [4.0, 24.0, 2.0],
            [16.0, 16.0, 8.0, 12.0, 4.0],
        ),
        b(
            [-8.0, 12.0, -2.0],
            [-4.0, 24.0, 2.0],
            [40.0, 16.0, 4.0, 12.0, 4.0],
        ),
        b(
            [4.0, 12.0, -2.0],
            [8.0, 24.0, 2.0],
            [40.0, 16.0, 4.0, 12.0, 4.0],
        ),
        b(
            [-4.0, 0.0, -2.0],
            [0.0, 12.0, 2.0],
            [0.0, 16.0, 4.0, 12.0, 4.0],
        ),
        b(
            [0.0, 0.0, -2.0],
            [4.0, 12.0, 2.0],
            [0.0, 16.0, 4.0, 12.0, 4.0],
        ),
    ]
}

fn quadruped(
    tw: f32,
    th: f32,
    body_w: f32,
    body_len: f32,
    body_h: f32,
    leg_h: f32,
    head: f32,
) -> Vec<TexturedPart> {
    let b = |min: [f32; 3], max: [f32; 3], uv: [f32; 5]| part(min, max, uv, tw, th);
    let hw = body_w / 2.0;
    let hl = body_len / 2.0;
    let leg_w = (body_w * 0.28).max(2.0);
    vec![
        b(
            [-hw, leg_h, -hl],
            [hw, leg_h + body_h, hl],
            [16.0, 4.0, 10.0, 10.0, 6.0],
        ),
        b(
            [-head / 2.0, leg_h + body_h - head * 0.7, -hl - head * 0.8],
            [head / 2.0, leg_h + body_h + head * 0.3, -hl],
            [0.0, 0.0, head, head, head * 0.75],
        ),
        b(
            [-hw, 0.0, -hl + 1.0],
            [-hw + leg_w, leg_h, -hl + 1.0 + leg_w],
            [0.0, 16.0, leg_w, leg_h.min(8.0), leg_w],
        ),
        b(
            [hw - leg_w, 0.0, -hl + 1.0],
            [hw, leg_h, -hl + 1.0 + leg_w],
            [0.0, 16.0, leg_w, leg_h.min(8.0), leg_w],
        ),
        b(
            [-hw, 0.0, hl - 1.0 - leg_w],
            [-hw + leg_w, leg_h, hl - 1.0],
            [0.0, 16.0, leg_w, leg_h.min(8.0), leg_w],
        ),
        b(
            [hw - leg_w, 0.0, hl - 1.0 - leg_w],
            [hw, leg_h, hl - 1.0],
            [0.0, 16.0, leg_w, leg_h.min(8.0), leg_w],
        ),
    ]
}

fn flying(tw: f32, th: f32, span: f32, head: f32) -> Vec<TexturedPart> {
    let b = |min: [f32; 3], max: [f32; 3], uv: [f32; 5]| part(min, max, uv, tw, th);
    vec![
        b(
            [-3.0, 8.0, -5.0],
            [3.0, 13.0, 5.0],
            [2.0, 4.0, 6.0, 5.0, 5.0],
        ),
        b(
            [-head / 2.0, 9.0, -5.0 - head * 0.8],
            [head / 2.0, 9.0 + head, -5.0],
            [0.0, 0.0, head, head, head * 0.7],
        ),
        b(
            [-span, 9.0, -4.0],
            [-3.0, 12.0, 4.0],
            [8.0, 0.0, 6.0, 3.0, 1.0],
        ),
        b(
            [3.0, 9.0, -4.0],
            [span, 12.0, 4.0],
            [8.0, 0.0, 6.0, 3.0, 1.0],
        ),
    ]
}

fn flying_wings(tw: f32, th: f32, span: f32, head: f32) -> Vec<TexturedPart> {
    let b = |min: [f32; 3], max: [f32; 3], uv: [f32; 5]| part(min, max, uv, tw, th);
    vec![
        b(
            [-3.0, 8.0, -5.0],
            [3.0, 13.0, 5.0],
            [2.0, 4.0, 6.0, 5.0, 5.0],
        ),
        b(
            [-head / 2.0, 9.0, -5.0 - head * 0.8],
            [head / 2.0, 9.0 + head, -5.0],
            [0.0, 0.0, head, head, head * 0.7],
        ),
        translucent(b(
            [-span, 9.0, -4.0],
            [-3.0, 12.0, 4.0],
            [0.0, 18.0, 6.0, 3.0, 2.0],
        )),
        translucent(b(
            [3.0, 9.0, -4.0],
            [span, 12.0, 4.0],
            [0.0, 18.0, 6.0, 3.0, 2.0],
        )),
    ]
}

fn flying_old(tw: f32, th: f32, span: f32) -> Vec<TexturedPart> {
    let mut parts = upright(tw, th);
    let rect = [1.0 / tw, 33.0 / th, 21.0 / tw, 45.0 / th];
    let wing = |min: [f32; 3], max: [f32; 3]| TexturedPart {
        name: "",
        parent: "",
        min: [min[0] / 16.0, min[1] / 16.0, min[2] / 16.0],
        max: [max[0] / 16.0, max[1] / 16.0, max[2] / 16.0],
        uv: [rect; 6],
        translucent: false,
        rot: [0.0; 3],
        pivot: [0.0; 3],
        anim: 0.0,
        mirror: false,
    };
    parts.push(wing([-span, 12.0, -3.0], [-3.0, 20.0, 3.0]));
    parts.push(wing([3.0, 12.0, -3.0], [span, 20.0, 3.0]));
    parts
}

fn fish(tw: f32, th: f32, length: f32, height: f32) -> Vec<TexturedPart> {
    let b = |min: [f32; 3], max: [f32; 3], uv: [f32; 5]| part(min, max, uv, tw, th);
    let half = length / 2.0;
    vec![
        b(
            [-height / 2.0, 6.0, -half],
            [height / 2.0, 6.0 + height, half],
            [4.0, 4.0, 8.0, 6.0, 6.0],
        ),
        b(
            [-height / 4.0, 6.0, -half - 5.0],
            [height / 4.0, 6.0 + height * 0.7, -half],
            [0.0, 0.0, 6.0, 6.0, 4.0],
        ),
        b(
            [-1.0, 6.0 + height, -1.0],
            [1.0, 6.0 + height + 3.0, 3.0],
            [16.0, 0.0, 2.0, 3.0, 4.0],
        ),
    ]
}

fn tadpole(tw: f32, th: f32) -> Vec<TexturedPart> {
    let b = |min: [f32; 3], max: [f32; 3], uv: [f32; 5]| part(min, max, uv, tw, th);
    vec![
        b(
            [-2.0, 2.0, -2.0],
            [2.0, 6.0, 2.0],
            [0.0, 0.0, 4.0, 4.0, 4.0],
        ),
        b([-1.0, 3.0, 2.0], [1.0, 5.0, 6.0], [0.0, 9.0, 2.0, 2.0, 2.0]),
        b(
            [-3.0, 1.0, -1.0],
            [-2.0, 3.0, 0.0],
            [9.0, 9.0, 1.0, 2.0, 1.0],
        ),
        b([2.0, 1.0, -1.0], [3.0, 3.0, 0.0], [9.0, 9.0, 1.0, 2.0, 1.0]),
    ]
}

fn rabbit_tall(tw: f32, th: f32) -> Vec<TexturedPart> {
    let b = |min: [f32; 3], max: [f32; 3], uv: [f32; 5]| part(min, max, uv, tw, th);
    vec![
        b(
            [-4.0, 17.0, -5.0],
            [4.0, 23.0, 5.0],
            [0.0, 0.0, 8.0, 6.0, 10.0],
        ),
        b(
            [-2.5, 15.0, -8.0],
            [2.5, 20.0, -3.0],
            [0.0, 16.0, 5.0, 5.0, 5.0],
        ),
        b(
            [0.5, 20.0, -5.0],
            [2.5, 25.0, -4.0],
            [32.0, 0.0, 2.0, 5.0, 1.0],
        ),
        b(
            [-2.5, 20.0, -5.0],
            [-0.5, 25.0, -4.0],
            [26.0, 0.0, 2.0, 5.0, 1.0],
        ),
        b(
            [-3.0, 13.0, -4.0],
            [-1.0, 17.0, -2.0],
            [36.0, 18.0, 2.0, 4.0, 2.0],
        ),
        b(
            [1.0, 13.0, -4.0],
            [3.0, 17.0, -2.0],
            [44.0, 18.0, 2.0, 4.0, 2.0],
        ),
        b(
            [-4.0, 13.0, 2.0],
            [-2.0, 17.0, 4.0],
            [20.0, 24.0, 2.0, 1.0, 6.0],
        ),
        b(
            [2.0, 13.0, 2.0],
            [4.0, 17.0, 4.0],
            [36.0, 24.0, 2.0, 1.0, 6.0],
        ),
        b(
            [-2.0, 20.0, 5.0],
            [2.0, 24.0, 9.0],
            [20.0, 16.0, 4.0, 4.0, 4.0],
        ),
    ]
}

fn tropical_fish(tw: f32, th: f32) -> Vec<TexturedPart> {
    let b = |min: [f32; 3], max: [f32; 3], uv: [f32; 5]| part(min, max, uv, tw, th);
    vec![
        b(
            [-1.0, 8.0, -3.0],
            [1.0, 11.0, 3.0],
            [0.0, 0.0, 2.0, 3.0, 6.0],
        ),
        b(
            [-0.25, 8.0, 3.0],
            [0.25, 11.0, 7.0],
            [22.0, 0.0, 0.5, 3.0, 4.0],
        ),
        b(
            [-3.0, 9.0, 0.0],
            [-1.0, 11.0, 2.0],
            [2.0, 12.0, 2.0, 2.0, 0.5],
        ),
        b(
            [1.0, 9.0, 0.0],
            [3.0, 11.0, 2.0],
            [2.0, 16.0, 2.0, 2.0, 0.5],
        ),
    ]
}

fn tropical_fish_b(tw: f32, th: f32) -> Vec<TexturedPart> {
    let b = |min: [f32; 3], max: [f32; 3], uv: [f32; 5]| part(min, max, uv, tw, th);
    vec![
        b(
            [-1.0, 8.0, -3.0],
            [1.0, 14.0, 3.0],
            [0.0, 20.0, 2.0, 6.0, 6.0],
        ),
        b(
            [-0.25, 8.0, 3.0],
            [0.25, 14.0, 7.0],
            [20.0, 19.0, 2.0, 6.0, 2.0],
        ),
        b(
            [-3.0, 9.0, 0.0],
            [-1.0, 11.0, 2.0],
            [2.0, 12.0, 2.0, 2.0, 0.5],
        ),
        b(
            [1.0, 9.0, 0.0],
            [3.0, 11.0, 2.0],
            [2.0, 16.0, 2.0, 2.0, 0.5],
        ),
    ]
}

fn historical_version(version: Option<&str>) -> Option<&str> {
    let version = version?;
    if crate::extracted_versions::canonical_version(version) == Some("26.3") {
        return None;
    }
    Some(version)
}

pub(crate) fn overlay_model(kind: &str, version: Option<&str>) -> Option<Vec<TexturedPart>> {
    if let Some(version) = historical_version(version)
        && let Some(parts) = crate::extracted_versions::version_model(version, kind)
    {
        return Some(parts);
    }
    crate::extracted_models::parts(kind)
}

pub(crate) const LAYER_LLAMA_DECOR: u32 = 37;
pub(crate) const LAYER_WOLF_TAME: u32 = 38;
pub(crate) const LAYER_MUSHROOM_RED: u32 = 40;

fn inflate_parts(parts: &[TexturedPart], inflate: f32) -> Vec<TexturedPart> {
    parts
        .iter()
        .map(|part| {
            let mut copy = *part;
            for axis in 0..3 {
                copy.min[axis] -= inflate;
                copy.max[axis] += inflate;
            }
            copy
        })
        .collect()
}

fn cube_part(min: [f32; 3], max: [f32; 3]) -> TexturedPart {
    TexturedPart {
        name: "mushroom_block",
        parent: "",
        min,
        max,
        uv: [[0.0, 0.0, 1.0, 1.0]; 6],
        translucent: false,
        rot: [0.0; 3],
        pivot: [0.0; 3],
        anim: 0.0,
        mirror: false,
    }
}

fn mushroom_blocks(slot: u32) -> Vec<TexturedPart> {
    let (s42, c42) = 42.0f32.to_radians().sin_cos();
    let nested_x = 0.1 * c42 - 0.6 * s42;
    let nested_z = -0.1 * s42 - 0.6 * c42;
    let blocks = [
        ([-0.2, 1.85, 0.5], 48.0f32),
        ([-(0.2 + nested_x), 1.85, 0.5 + nested_z], 6.0),
        ([0.0, 1.95, -0.7], 78.0),
    ];
    let mut parts = Vec::new();
    for (center, deg) in blocks {
        let mut part = cube_part(
            [center[0] - 0.5, center[1] - 0.5, center[2] - 0.5],
            [center[0] + 0.5, center[1] + 0.5, center[2] + 0.5],
        );
        part.pivot = center;
        part.rot = [0.0, deg.to_radians(), 0.0];
        let _ = slot;
        parts.push(part);
    }
    parts
}

pub(crate) const DYE_TINT: [[u8; 3]; 16] = [
    [249, 255, 254],
    [249, 128, 29],
    [199, 78, 189],
    [58, 179, 218],
    [254, 216, 61],
    [112, 185, 25],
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

pub(crate) const SHEEP_WOOL_BABY: u32 = 154;
pub(crate) const CAT_COLLAR_BABY: u32 = 135;
pub(crate) const SHIELD_BASE: u32 = 156;

pub(crate) fn baby_override(kind: &str) -> Option<(&'static str, u32)> {
    Some(match kind {
        "cow" => ("baby_cow", 138),
        "pig" => ("baby_pig", 148),
        "sheep" => ("baby_sheep", 153),
        "chicken" => ("baby_chicken", 137),
        "wolf" => ("baby_wolf", 163),
        "cat" => ("baby_cat", 134),
        "villager" => ("baby_villager", 162),
        "piglin" => ("baby_piglin", 149),
        "zombified_piglin" => ("baby_zombified_piglin", 150),
        "hoglin" => ("baby_hoglin", 142),
        "strider" => ("baby_strider", 160),
        "llama" | "trader_llama" => ("baby_llama", 145),
        "horse" | "skeleton_horse" | "zombie_horse" => ("baby_horse", 144),
        "donkey" | "mule" => ("baby_donkey", 143),
        "panda" => ("baby_panda", 147),
        "polar_bear" => ("baby_polar_bear", 130),
        "rabbit" => ("baby_rabbit", 152),
        "fox" => ("baby_fox", 140),
        "goat" => ("baby_goat", 141),
        "camel" | "camel_husk" => ("baby_camel", 133),
        "armadillo" => ("baby_armadillo", 128),
        "axolotl" => ("baby_axolotl", 129),
        "bee" => ("baby_bee", 131),
        "dolphin" => ("baby_dolphin", 139),
        "ocelot" => ("baby_ocelot", 136),
        "squid" => ("baby_squid", 159),
        "glow_squid" => ("baby_squid", 158),
        "turtle" => ("baby_turtle", 161),
        "zombie" => ("baby_zombie", 166),
        "husk" => ("baby_zombie", 165),
        "drowned" => ("baby_drowned", 164),
        "sniffer" => ("snifflet", 157),
        _ => return None,
    })
}

pub(crate) fn skin_tile(kind: &str, entity: &mcseedr_core::SimpleEntity) -> Option<u32> {
    if entity.baby()
        && let Some((_, slot)) = baby_override(kind)
        && slot != 0
    {
        return Some(slot);
    }
    if kind == "arrow" {
        return Some(149);
    }
    if kind == "minecart" {
        return Some(134);
    }
    if kind == "boat" {
        return Some(132);
    }
    match kind {
        "horse" => match entity.variant {
            0 => Some(43),
            1 => Some(41),
            2 => Some(42),
            4 => Some(46),
            5 => Some(45),
            6 => Some(44),
            _ => None,
        },
        "mooshroom" => (entity.variant == 1).then_some(47),
        "fox" => (entity.variant == 1).then_some(48),
        "rabbit" => match entity.variant {
            1 => Some(49),
            2 => Some(50),
            3 => Some(51),
            4 => Some(52),
            5 => Some(53),
            6 => Some(55),
            _ => None,
        },
        "parrot" => match entity.variant {
            1 => Some(56),
            2 => Some(57),
            3 => Some(58),
            4 => Some(59),
            _ => None,
        },
        "cat" => match entity.variant {
            0 => Some(60),
            2 => Some(61),
            3 => Some(62),
            4 => Some(63),
            5 => Some(64),
            6 => Some(65),
            7 => Some(66),
            8 => Some(67),
            9 => Some(68),
            10 => Some(69),
            _ => None,
        },
        "llama" | "trader_llama" => match entity.variant {
            1 => Some(70),
            2 => Some(71),
            3 => Some(72),
            _ => None,
        },
        "panda" => match entity.variant {
            1 => Some(90),
            2 => Some(91),
            3 => Some(92),
            4 => Some(93),
            5 => Some(94),
            6 => Some(73),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn marking_tile(marking: u8) -> Option<u32> {
    match marking {
        1 => Some(33),
        2 => Some(35),
        3 => Some(34),
        4 => Some(36),
        _ => None,
    }
}

pub(crate) fn horse_armor_tile(code: u8) -> Option<u32> {
    match code {
        80 => Some(109),
        81 => Some(105),
        82 => Some(108),
        83 => Some(107),
        84 => Some(106),
        85 => Some(111),
        _ => None,
    }
}

pub(crate) fn llama_carpet_tile(code: u8) -> Option<u32> {
    if (16..32).contains(&code) {
        Some(74 + u32::from(code - 16))
    } else {
        None
    }
}

pub(crate) fn held_item_codes(entity: &mcseedr_core::SimpleEntity) -> [(usize, u32); 2] {
    let resolve = |index: usize, slot: usize| {
        if entity.held_items[index] != 0 {
            entity.held_items[index]
        } else {
            mcseedr_core::legacy_item_name(entity.equipment[slot])
                .map(mcseedr_core::item_model_code)
                .unwrap_or(0)
        }
    };
    [(4, resolve(0, 4)), (5, resolve(1, 5))]
}

pub(crate) fn shield_parts() -> Vec<TexturedPart> {
    let b = |min: [f32; 3], max: [f32; 3], uv: [f32; 5]| part(min, max, uv, 64.0, 64.0);
    vec![
        b(
            [-6.0, -11.0, -2.0],
            [6.0, 11.0, -1.0],
            [0.0, 0.0, 12.0, 22.0, 1.0],
        ),
        b(
            [-1.0, -3.0, -1.0],
            [1.0, 3.0, 5.0],
            [26.0, 0.0, 2.0, 6.0, 6.0],
        ),
    ]
}

pub(crate) fn without_llama_chest(parts: &[TexturedPart]) -> Vec<TexturedPart> {
    parts
        .iter()
        .copied()
        .filter(|part| part.name != "right_chest" && part.name != "left_chest")
        .collect()
}

pub(crate) fn llama_chest_parts(kind: &str) -> Vec<TexturedPart> {
    crate::extracted_models::parts(kind)
        .map(|parts| {
            parts
                .into_iter()
                .filter(|part| part.name == "right_chest" || part.name == "left_chest")
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn layer_passes(
    kind: &str,
    base: &[TexturedPart],
    _version: Option<&str>,
) -> Vec<(u32, Vec<TexturedPart>, [u8; 3])> {
    let mut passes = Vec::new();
    match kind {
        "horse" => {
            if let Some(slot) = marking_tile(1) {
                passes.push((slot, inflate_parts(base, 0.01), [255, 255, 255]));
            }
        }
        "donkey" | "mule" => {}
        "trader_llama" => passes.push((
            LAYER_LLAMA_DECOR,
            inflate_parts(base, 0.01),
            [255, 255, 255],
        )),
        "wolf" => passes.push((LAYER_WOLF_TAME, inflate_parts(base, 0.008), [255, 255, 255])),
        "mooshroom" => passes.push((
            LAYER_MUSHROOM_RED,
            mushroom_blocks(LAYER_MUSHROOM_RED),
            [255, 255, 255],
        )),
        _ => {}
    }
    passes
}

pub(crate) fn layer_passes_entity(
    kind: &str,
    base: &[TexturedPart],
    entity: &mcseedr_core::SimpleEntity,
    version: Option<&str>,
) -> Vec<(u32, Vec<TexturedPart>, [u8; 3])> {
    match kind {
        "horse" => marking_tile(entity.marking)
            .map(|slot| vec![(slot, inflate_parts(base, 0.01), [255, 255, 255])])
            .unwrap_or_default(),
        "llama" => llama_carpet_tile(entity.equipment[6])
            .map(|slot| vec![(slot, inflate_parts(base, 0.01), [255, 255, 255])])
            .unwrap_or_default(),
        "trader_llama" => {
            if entity.flags & mcseedr_core::ENTITY_FLAG_HIDE_DECOR == 0 {
                layer_passes(kind, base, version)
            } else {
                Vec::new()
            }
        }
        "donkey" | "mule" => Vec::new(),
        "wolf" => {
            if entity.tame() {
                layer_passes(kind, base, version)
            } else {
                Vec::new()
            }
        }
        "mooshroom" => {
            let slot = if entity.variant == 1 {
                39
            } else {
                LAYER_MUSHROOM_RED
            };
            vec![(slot, mushroom_blocks(slot), [255, 255, 255])]
        }
        _ => Vec::new(),
    }
}

pub(crate) fn strider_hair(parts: &[TexturedPart]) -> (Vec<TexturedPart>, Vec<TexturedPart>) {
    let mut base = Vec::new();
    let mut hair = Vec::new();
    for part in parts {
        if part.name.contains("bristle") {
            hair.push(*part);
        } else {
            base.push(*part);
        }
    }
    (base, inflate_parts(&hair, 0.01))
}

pub(crate) fn variant_model(
    slot: u32,
    tall: bool,
    variant: u8,
    version: Option<&str>,
) -> Option<Vec<TexturedPart>> {
    if slot == 57 && variant == 1 {
        if let Some(parts) = crate::extracted_models::parts("tropical_fish_b") {
            return Some(parts);
        }
        let tw = 32.0;
        let th = 32.0;
        return Some(tropical_fish_b(tw, th));
    }
    model(slot, tall, version)
}

fn magma_cube(tw: f32, th: f32, tall: bool) -> Vec<TexturedPart> {
    let b = |min: [f32; 3], max: [f32; 3], uv: [f32; 5]| part(min, max, uv, tw, th);
    let mut parts = Vec::new();
    for i in 0..8 {
        let (u, v) = if tall {
            ((i % 2) as f32 * 32.0, (i / 2) as f32 * 9.0)
        } else {
            match i {
                2 => (24.0, 10.0),
                3 => (24.0, 19.0),
                _ => (0.0, i as f32),
            }
        };
        parts.push(b(
            [-4.0, i as f32, -4.0],
            [4.0, i as f32 + 1.0, 4.0],
            [u, v, 8.0, 1.0, 8.0],
        ));
    }
    let (cu, cv) = if tall { (24.0, 40.0) } else { (0.0, 16.0) };
    parts.push(b(
        [-2.0, 2.0, -2.0],
        [2.0, 6.0, 2.0],
        [cu, cv, 4.0, 4.0, 4.0],
    ));
    parts
}

fn blob(tw: f32, th: f32, scale: f32) -> Vec<TexturedPart> {
    let b = |min: [f32; 3], max: [f32; 3], uv: [f32; 5]| part(min, max, uv, tw, th);
    let s = scale;
    vec![
        b(
            [-4.0 * s, 2.0, -8.0 * s],
            [4.0 * s, 2.0 + 6.0 * s, 4.0 * s],
            [0.0, 0.0, 8.0, 6.0, 8.0],
        ),
        b(
            [-3.0 * s, 3.0, -10.0 * s],
            [3.0 * s, 3.0 + 5.0 * s, -8.0 * s],
            [0.0, 16.0, 6.0, 5.0, 4.0],
        ),
        b(
            [-5.0 * s, 2.0, -2.0],
            [-4.0 * s, 4.0, 2.0],
            [16.0, 0.0, 1.0, 2.0, 4.0],
        ),
        b(
            [4.0 * s, 2.0, -2.0],
            [5.0 * s, 4.0, 2.0],
            [16.0, 0.0, 1.0, 2.0, 4.0],
        ),
    ]
}

pub(crate) fn model_entity(
    slot: u32,
    tall: bool,
    entity: &mcseedr_core::SimpleEntity,
    version: Option<&str>,
) -> Option<Vec<TexturedPart>> {
    if entity.baby()
        && let Some(kind) = mcseedr_core::ENTITY_KINDS.get(slot as usize)
        && let Some((baby, _)) = baby_override(kind)
        && let Some(parts) = crate::extracted_models::parts(baby)
    {
        return Some(parts);
    }
    model(slot, tall, version)
}

pub(crate) fn model(slot: u32, tall: bool, version: Option<&str>) -> Option<Vec<TexturedPart>> {
    if let Some(kind) = mcseedr_core::ENTITY_KINDS.get(slot as usize)
        && matches!(*kind, "item" | "falling_block")
    {
        return None;
    }
    if let Some(kind) = mcseedr_core::ENTITY_KINDS.get(slot as usize) {
        let finish = |kind: &str, mut parts: Vec<TexturedPart>| {
            if matches!(kind, "ghast" | "happy_ghast") {
                for part in &mut parts {
                    if let Some(index) = part.name.strip_prefix("tentacle")
                        && let Ok(index) = index.parse::<u32>()
                    {
                        part.anim = 27.0 + index as f32;
                    }
                }
            }
            if kind == "phantom" {
                for part in &mut parts {
                    part.anim = match part.name {
                        "tail_base" => 26.4,
                        "tail_tip" => 26.5,
                        "left_wing_base" => 26.0,
                        "left_wing_tip" => 26.1,
                        "right_wing_base" => 26.2,
                        "right_wing_tip" => 26.3,
                        _ => 0.0,
                    };
                }
            }
            if matches!(kind, "squid" | "glow_squid") {
                for part in &mut parts {
                    if let Some(index) = part.name.strip_prefix("tentacle")
                        && let Ok(index) = index.parse::<u32>()
                    {
                        part.anim = 36.0 + index as f32;
                    }
                }
            }
            if matches!(kind, "slime" | "allay" | "vex" | "sulfur_cube") {
                for part in &mut parts {
                    part.translucent = true;
                }
            }
            parts
        };
        if let Some(version) = historical_version(version)
            && let Some(parts) = crate::extracted_versions::version_model(version, kind)
        {
            return Some(finish(kind, parts));
        }
        if let Some(parts) = crate::extracted_models::parts(kind) {
            return Some(finish(kind, parts));
        }
    }
    let mut th = match slot {
        22 | 24 | 34 | 40 | 46 => 128.0,
        27 | 29 | 41 | 42 | 43 | 51 | 52 | 53 => 32.0,
        32 => 48.0,
        5 | 7 | 8 | 9 | 20 | 21 | 23 | 25 | 26 | 28 | 30 | 31 | 33 | 35 | 36 | 37 | 38 | 39
        | 44 | 45 | 47 | 48 | 49 | 50 | 54 => 64.0,
        55 | 56 | 57 | 58 | 60 | 61 | 69 | 70 => 32.0,
        59 => 16.0,
        62 => 128.0,
        64 => 256.0,
        63 | 65 | 66 | 67 | 68 | 72 | 73 | 74 | 75 | 76 | 77 | 78 | 79 | 80 | 81 | 82 | 83 | 84
        | 85 | 86 | 87 | 88 => 64.0,
        71 => 192.0,
        90 | 92 | 94 => 64.0,
        93 | 95 | 96 | 97 => 128.0,
        _ => 32.0,
    };
    let mut tw = match slot {
        19 | 32 => 48.0,
        20 | 22 | 31 | 34 | 40 | 45 => 128.0,
        27 | 29 | 55 | 56 | 57 | 58 | 60 | 61 => 32.0,
        59 => 16.0,
        35 => 64.0,
        62 | 65 | 66 => 128.0,
        64 => 256.0,
        63 | 67 | 68 | 72 | 73 | 74 | 75 | 76 | 77 | 78 | 79 | 80 | 81 | 82 | 83 | 84 | 85 | 86
        | 87 | 88 => 64.0,
        71 => 192.0,
        91 => 32.0,
        93 | 95 | 96 | 97 => 128.0,
        _ => 64.0,
    };
    if tall {
        match slot {
            0 | 1 | 15 | 18 | 69 => th = 64.0,
            42 => {
                tw = 128.0;
                th = 64.0;
            }
            60 | 61 => {
                tw = 64.0;
                th = 64.0;
            }
            _ => {}
        }
    }
    let uv_scale = if slot == 42 && tall { 2.0 } else { 1.0 };
    let b = |min: [f32; 3], max: [f32; 3], uv: [f32; 5]| {
        part(
            min,
            max,
            [
                uv[0] * uv_scale,
                uv[1] * uv_scale,
                uv[2] * uv_scale,
                uv[3] * uv_scale,
                uv[4] * uv_scale,
            ],
            tw,
            th,
        )
    };
    let parts = match slot {
        0 => vec![
            b(
                [-6.0, 10.0, -9.0],
                [6.0, 22.0, 9.0],
                [18.0, 4.0, 12.0, 18.0, 10.0],
            ),
            b(
                [-4.0, 17.0, -16.0],
                [4.0, 25.0, -8.0],
                [0.0, 0.0, 8.0, 8.0, 6.0],
            ),
            b(
                [-6.0, 0.0, -9.0],
                [-2.0, 12.0, -5.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [2.0, 0.0, -9.0],
                [6.0, 12.0, -5.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [-6.0, 0.0, 5.0],
                [-2.0, 12.0, 9.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [2.0, 0.0, 5.0],
                [6.0, 12.0, 9.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
        ],
        1 => vec![
            b(
                [-5.0, 6.0, -8.0],
                [5.0, 14.0, 8.0],
                [28.0, 8.0, 10.0, 16.0, 8.0],
            ),
            b(
                [-4.0, 8.0, -14.0],
                [4.0, 16.0, -6.0],
                [0.0, 0.0, 8.0, 8.0, 8.0],
            ),
            b(
                [-5.0, 0.0, -7.0],
                [-1.0, 6.0, -3.0],
                [0.0, 16.0, 4.0, 6.0, 4.0],
            ),
            b(
                [1.0, 0.0, -7.0],
                [5.0, 6.0, -3.0],
                [0.0, 16.0, 4.0, 6.0, 4.0],
            ),
            b(
                [-5.0, 0.0, 3.0],
                [-1.0, 6.0, 7.0],
                [0.0, 16.0, 4.0, 6.0, 4.0],
            ),
            b([1.0, 0.0, 3.0], [5.0, 6.0, 7.0], [0.0, 16.0, 4.0, 6.0, 4.0]),
        ],
        2 => vec![
            b(
                [-4.0, 11.0, -8.0],
                [4.0, 17.0, 8.0],
                [28.0, 8.0, 8.0, 16.0, 6.0],
            ),
            b(
                [-3.0, 14.0, -14.0],
                [3.0, 20.0, -6.0],
                [0.0, 0.0, 6.0, 6.0, 8.0],
            ),
            b(
                [-4.0, 0.0, -7.0],
                [-1.0, 10.0, -4.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [1.0, 0.0, -7.0],
                [4.0, 10.0, -4.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [-4.0, 0.0, 4.0],
                [-1.0, 10.0, 7.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [1.0, 0.0, 4.0],
                [4.0, 10.0, 7.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
        ],
        3 => vec![
            b(
                [-3.0, 6.0, -3.0],
                [3.0, 14.0, 3.0],
                [0.0, 9.0, 6.0, 8.0, 6.0],
            ),
            b(
                [-2.0, 13.0, -9.0],
                [2.0, 19.0, -5.0],
                [0.0, 0.0, 4.0, 6.0, 3.0],
            ),
            b(
                [-4.0, 7.0, -2.0],
                [-3.0, 13.0, 3.0],
                [24.0, 13.0, 1.0, 4.0, 6.0],
            ),
            b(
                [3.0, 7.0, -2.0],
                [4.0, 13.0, 3.0],
                [24.0, 13.0, 1.0, 4.0, 6.0],
            ),
            b(
                [-2.0, 0.0, -1.0],
                [-1.0, 5.0, 1.0],
                [26.0, 0.0, 3.0, 5.0, 3.0],
            ),
            b(
                [1.0, 0.0, -1.0],
                [2.0, 5.0, 1.0],
                [26.0, 0.0, 3.0, 5.0, 3.0],
            ),
        ],
        4 => vec![
            b(
                [-4.0, 18.0, -4.0],
                [4.0, 26.0, 4.0],
                [0.0, 0.0, 8.0, 8.0, 8.0],
            ),
            b(
                [-4.0, 6.0, -2.0],
                [4.0, 18.0, 2.0],
                [16.0, 16.0, 8.0, 12.0, 4.0],
            ),
            b(
                [-4.0, 0.0, -4.0],
                [0.0, 6.0, -2.0],
                [0.0, 16.0, 4.0, 6.0, 4.0],
            ),
            b(
                [0.0, 0.0, -4.0],
                [4.0, 6.0, -2.0],
                [0.0, 16.0, 4.0, 6.0, 4.0],
            ),
            b(
                [-4.0, 0.0, 2.0],
                [0.0, 6.0, 4.0],
                [0.0, 16.0, 4.0, 6.0, 4.0],
            ),
            b([0.0, 0.0, 2.0], [4.0, 6.0, 4.0], [0.0, 16.0, 4.0, 6.0, 4.0]),
        ],
        5 => vec![
            b(
                [-4.0, 24.0, -4.0],
                [4.0, 32.0, 4.0],
                [0.0, 0.0, 8.0, 8.0, 8.0],
            ),
            b(
                [-4.0, 12.0, -2.0],
                [4.0, 24.0, 2.0],
                [16.0, 16.0, 8.0, 12.0, 4.0],
            ),
            b(
                [-8.0, 12.0, -2.0],
                [-4.0, 24.0, 2.0],
                [40.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [4.0, 12.0, -2.0],
                [8.0, 24.0, 2.0],
                [40.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [-4.0, 0.0, -2.0],
                [0.0, 12.0, 2.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [0.0, 0.0, -2.0],
                [4.0, 12.0, 2.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
        ],
        6 => vec![
            b(
                [-4.0, 24.0, -4.0],
                [4.0, 32.0, 4.0],
                [0.0, 0.0, 8.0, 8.0, 8.0],
            ),
            b(
                [-4.0, 12.0, -2.0],
                [4.0, 24.0, 2.0],
                [16.0, 16.0, 8.0, 12.0, 4.0],
            ),
            b(
                [-6.0, 12.0, -1.0],
                [-4.0, 24.0, 1.0],
                [40.0, 16.0, 2.0, 12.0, 2.0],
            ),
            b(
                [4.0, 12.0, -1.0],
                [6.0, 24.0, 1.0],
                [40.0, 16.0, 2.0, 12.0, 2.0],
            ),
            b(
                [-3.0, 0.0, -1.0],
                [-1.0, 12.0, 1.0],
                [0.0, 16.0, 2.0, 12.0, 2.0],
            ),
            b(
                [1.0, 0.0, -1.0],
                [3.0, 12.0, 1.0],
                [0.0, 16.0, 2.0, 12.0, 2.0],
            ),
        ],
        7 => vec![
            b(
                [-4.0, 24.0, -4.0],
                [4.0, 34.0, 4.0],
                [0.0, 0.0, 8.0, 10.0, 8.0],
            ),
            b(
                [-4.51, 23.49, -4.51],
                [4.51, 34.51, 4.51],
                [32.0, 0.0, 8.0, 10.0, 8.0],
            ),
            b(
                [-8.0, 29.0, -8.0],
                [8.0, 30.0, 8.0],
                [30.0, 47.0, 16.0, 16.0, 1.0],
            ),
            b(
                [-4.0, 12.0, -3.0],
                [4.0, 24.0, 3.0],
                [16.0, 20.0, 8.0, 12.0, 6.0],
            ),
            b(
                [-4.5, 3.5, -3.5],
                [4.5, 24.5, 3.5],
                [0.0, 38.0, 8.0, 20.0, 6.0],
            ),
            b(
                [-8.0, 12.0, -2.0],
                [-4.0, 20.0, 2.0],
                [44.0, 22.0, 4.0, 8.0, 4.0],
            ),
            b(
                [4.0, 12.0, -2.0],
                [8.0, 20.0, 2.0],
                [44.0, 22.0, 4.0, 8.0, 4.0],
            ),
            b(
                [-4.0, 0.0, -2.0],
                [0.0, 12.0, 2.0],
                [0.0, 22.0, 4.0, 12.0, 4.0],
            ),
            b(
                [0.0, 0.0, -2.0],
                [4.0, 12.0, 2.0],
                [0.0, 22.0, 4.0, 12.0, 4.0],
            ),
        ],
        8 => vec![
            b(
                [-4.0, 24.0, -4.0],
                [4.0, 32.0, 4.0],
                [0.0, 0.0, 8.0, 8.0, 8.0],
            ),
            b(
                [-4.0, 12.0, -2.0],
                [4.0, 24.0, 2.0],
                [16.0, 16.0, 8.0, 12.0, 4.0],
            ),
            b(
                [-8.0, 12.0, -2.0],
                [-4.0, 24.0, 2.0],
                [40.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [4.0, 12.0, -2.0],
                [8.0, 24.0, 2.0],
                [40.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [-4.0, 0.0, -2.0],
                [0.0, 12.0, 2.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [0.0, 0.0, -2.0],
                [4.0, 12.0, 2.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
        ],
        9 => vec![
            b(
                [-5.0, 12.0, -10.0],
                [5.0, 22.0, 10.0],
                [0.0, 22.0, 12.0, 16.0, 10.0],
            ),
            b(
                [-3.0, 24.0, -24.0],
                [3.0, 32.0, -18.0],
                [0.0, 0.0, 4.0, 6.0, 6.0],
            ),
            b(
                [-3.0, 20.0, -16.0],
                [3.0, 28.0, -10.0],
                [0.0, 12.0, 4.0, 12.0, 4.0],
            ),
            b(
                [-5.0, 0.0, -8.0],
                [-1.0, 12.0, -4.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [1.0, 0.0, -8.0],
                [5.0, 12.0, -4.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [-5.0, 0.0, 4.0],
                [-1.0, 12.0, 8.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [1.0, 0.0, 4.0],
                [5.0, 12.0, 8.0],
                [0.0, 16.0, 4.0, 12.0, 4.0],
            ),
            b(
                [-1.0, 16.0, 10.0],
                [1.0, 26.0, 14.0],
                [22.0, 0.0, 2.0, 8.0, 2.0],
            ),
        ],
        10 => vec![
            b(
                [-3.0, 10.0, -11.0],
                [3.0, 16.0, -5.0],
                [0.0, 0.0, 4.0, 6.0, 4.0],
            ),
            b(
                [-3.0, 7.0, -4.0],
                [3.0, 15.0, 8.0],
                [18.0, 14.0, 6.0, 9.0, 6.0],
            ),
            b(
                [-3.0, 0.0, -3.0],
                [-1.0, 7.0, -1.0],
                [0.0, 18.0, 2.0, 8.0, 2.0],
            ),
            b(
                [1.0, 0.0, -3.0],
                [3.0, 7.0, -1.0],
                [0.0, 18.0, 2.0, 8.0, 2.0],
            ),
            b(
                [-3.0, 0.0, 5.0],
                [-1.0, 7.0, 7.0],
                [0.0, 18.0, 2.0, 8.0, 2.0],
            ),
            b([1.0, 0.0, 5.0], [3.0, 7.0, 7.0], [0.0, 18.0, 2.0, 8.0, 2.0]),
            b(
                [-1.0, 9.0, 8.0],
                [1.0, 17.0, 12.0],
                [22.0, 3.0, 2.0, 8.0, 2.0],
            ),
        ],
        11 => vec![
            b(
                [-3.0, 10.0, -9.0],
                [3.0, 16.0, -4.0],
                [0.0, 0.0, 6.0, 6.0, 4.0],
            ),
            b(
                [-2.0, 8.0, -4.0],
                [2.0, 14.0, 8.0],
                [20.0, 14.0, 4.0, 12.0, 5.0],
            ),
            b(
                [-2.0, 0.0, -3.0],
                [-1.0, 8.0, -1.0],
                [0.0, 18.0, 2.0, 6.0, 2.0],
            ),
            b(
                [1.0, 0.0, -3.0],
                [2.0, 8.0, -1.0],
                [0.0, 18.0, 2.0, 6.0, 2.0],
            ),
            b(
                [-2.0, 0.0, 4.0],
                [-1.0, 8.0, 6.0],
                [0.0, 18.0, 2.0, 6.0, 2.0],
            ),
            b([1.0, 0.0, 4.0], [2.0, 8.0, 6.0], [0.0, 18.0, 2.0, 6.0, 2.0]),
            b(
                [-1.0, 11.0, 8.0],
                [1.0, 19.0, 11.0],
                [0.0, 22.0, 2.0, 8.0, 2.0],
            ),
        ],
        12 => vec![
            b(
                [-4.0, 38.0, -4.0],
                [4.0, 46.0, 4.0],
                [0.0, 0.0, 8.0, 8.0, 8.0],
            ),
            b(
                [-4.0, 26.0, -2.0],
                [4.0, 38.0, 2.0],
                [32.0, 16.0, 8.0, 12.0, 4.0],
            ),
            b(
                [-10.0, 12.0, -1.0],
                [-8.0, 42.0, 1.0],
                [56.0, 0.0, 2.0, 30.0, 2.0],
            ),
            b(
                [8.0, 12.0, -1.0],
                [10.0, 42.0, 1.0],
                [56.0, 0.0, 2.0, 30.0, 2.0],
            ),
            b(
                [-3.0, 0.0, -1.0],
                [-1.0, 30.0, 1.0],
                [56.0, 0.0, 2.0, 30.0, 2.0],
            ),
            b(
                [1.0, 0.0, -1.0],
                [3.0, 30.0, 1.0],
                [56.0, 0.0, 2.0, 30.0, 2.0],
            ),
        ],
        13 => vec![
            b(
                [-4.0, 4.0, -11.0],
                [4.0, 12.0, -3.0],
                [32.0, 4.0, 8.0, 8.0, 8.0],
            ),
            b(
                [-3.0, 5.0, -3.0],
                [3.0, 11.0, 3.0],
                [0.0, 0.0, 6.0, 6.0, 6.0],
            ),
            b(
                [-3.0, 5.0, 3.0],
                [3.0, 11.0, 9.0],
                [0.0, 12.0, 6.0, 6.0, 6.0],
            ),
            b(
                [-15.0, 7.0, -8.0],
                [-3.0, 9.0, -6.0],
                [18.0, 0.0, 12.0, 2.0, 2.0],
            ),
            b(
                [-15.0, 7.0, -4.0],
                [-3.0, 9.0, -2.0],
                [18.0, 0.0, 12.0, 2.0, 2.0],
            ),
            b(
                [-15.0, 7.0, 0.0],
                [-3.0, 9.0, 2.0],
                [18.0, 0.0, 12.0, 2.0, 2.0],
            ),
            b(
                [-15.0, 7.0, 4.0],
                [-3.0, 9.0, 6.0],
                [18.0, 0.0, 12.0, 2.0, 2.0],
            ),
            b(
                [3.0, 7.0, -8.0],
                [15.0, 9.0, -6.0],
                [18.0, 0.0, 12.0, 2.0, 2.0],
            ),
            b(
                [3.0, 7.0, -4.0],
                [15.0, 9.0, -2.0],
                [18.0, 0.0, 12.0, 2.0, 2.0],
            ),
            b(
                [3.0, 7.0, 0.0],
                [15.0, 9.0, 2.0],
                [18.0, 0.0, 12.0, 2.0, 2.0],
            ),
            b(
                [3.0, 7.0, 4.0],
                [15.0, 9.0, 6.0],
                [18.0, 0.0, 12.0, 2.0, 2.0],
            ),
        ],
        14 => vec![
            part(
                [-6.0, 0.0, -6.0],
                [6.0, 12.0, 6.0],
                [0.0, 16.0, 6.0, 6.0, 6.0],
                tw,
                th,
            ),
            translucent(part(
                [-8.0, 0.0, -8.0],
                [8.0, 16.0, 8.0],
                [0.0, 0.0, 8.0, 8.0, 8.0],
                tw,
                th,
            )),
        ],
        15 => magma_cube(tw, th, tall),
        16 | 17 => vec![
            b(
                [-6.0, 8.0, -6.0],
                [6.0, 24.0, 6.0],
                [0.0, 0.0, 12.0, 16.0, 12.0],
            ),
            b(
                [-5.0, 0.0, -5.0],
                [-3.0, 8.0, -3.0],
                [48.0, 0.0, 2.0, 8.0, 2.0],
            ),
            b(
                [3.0, 0.0, -5.0],
                [5.0, 8.0, -3.0],
                [48.0, 0.0, 2.0, 8.0, 2.0],
            ),
            b(
                [-5.0, 0.0, 3.0],
                [-3.0, 8.0, 5.0],
                [48.0, 0.0, 2.0, 8.0, 2.0],
            ),
            b([3.0, 0.0, 3.0], [5.0, 8.0, 5.0], [48.0, 0.0, 2.0, 8.0, 2.0]),
        ],
        18 => {
            if tall {
                rabbit_tall(tw, th)
            } else {
                vec![
                    b(
                        [-3.0, 5.0, -5.0],
                        [3.0, 10.0, 5.0],
                        [0.0, 0.0, 6.0, 5.0, 10.0],
                    ),
                    b(
                        [-2.5, 9.0, -10.0],
                        [2.5, 14.0, -5.0],
                        [32.0, 0.0, 5.0, 5.0, 5.0],
                    ),
                    b(
                        [-2.0, 14.0, -8.0],
                        [-1.0, 21.0, -7.0],
                        [52.0, 0.0, 1.0, 7.0, 1.0],
                    ),
                    b(
                        [1.0, 14.0, -8.0],
                        [2.0, 21.0, -7.0],
                        [58.0, 0.0, 1.0, 7.0, 1.0],
                    ),
                    b(
                        [-2.0, 0.0, -5.0],
                        [2.0, 2.0, 0.0],
                        [8.0, 15.0, 4.0, 2.0, 5.0],
                    ),
                    b(
                        [-2.0, 0.0, 2.0],
                        [2.0, 2.0, 5.0],
                        [8.0, 15.0, 4.0, 2.0, 3.0],
                    ),
                    b(
                        [-1.0, 6.0, 5.0],
                        [1.0, 8.0, 8.0],
                        [0.0, 15.0, 2.0, 2.0, 3.0],
                    ),
                ]
            }
        }
        19 => vec![
            b(
                [-4.0, 6.0, -10.0],
                [4.0, 14.0, -4.0],
                [0.0, 0.0, 8.0, 8.0, 6.0],
            ),
            b(
                [-3.0, 4.0, -4.0],
                [3.0, 10.0, 8.0],
                [24.0, 0.0, 6.0, 6.0, 6.0],
            ),
            b(
                [-2.0, 5.0, 8.0],
                [2.0, 8.0, 15.0],
                [22.0, 18.0, 4.0, 3.0, 7.0],
            ),
            b(
                [-3.0, 0.0, -3.0],
                [-1.0, 4.0, -1.0],
                [0.0, 16.0, 2.0, 4.0, 2.0],
            ),
            b(
                [1.0, 0.0, -3.0],
                [3.0, 4.0, -1.0],
                [0.0, 16.0, 2.0, 4.0, 2.0],
            ),
            b(
                [-3.0, 0.0, 5.0],
                [-1.0, 4.0, 7.0],
                [0.0, 16.0, 2.0, 4.0, 2.0],
            ),
            b([1.0, 0.0, 5.0], [3.0, 4.0, 7.0], [0.0, 16.0, 2.0, 4.0, 2.0]),
        ],
        20 => vec![
            b(
                [-7.0, 8.0, -10.0],
                [7.0, 22.0, 10.0],
                [0.0, 0.0, 14.0, 14.0, 20.0],
            ),
            b(
                [-4.0, 14.0, -18.0],
                [4.0, 24.0, -10.0],
                [0.0, 32.0, 8.0, 10.0, 8.0],
            ),
            b(
                [-7.0, 0.0, -10.0],
                [-2.0, 8.0, -5.0],
                [32.0, 32.0, 5.0, 8.0, 5.0],
            ),
            b(
                [2.0, 0.0, -10.0],
                [7.0, 8.0, -5.0],
                [32.0, 32.0, 5.0, 8.0, 5.0],
            ),
            b(
                [-7.0, 0.0, 5.0],
                [-2.0, 8.0, 10.0],
                [32.0, 32.0, 5.0, 8.0, 5.0],
            ),
            b(
                [2.0, 0.0, 5.0],
                [7.0, 8.0, 10.0],
                [32.0, 32.0, 5.0, 8.0, 5.0],
            ),
        ],
        21 => vec![
            b(
                [-6.0, 6.0, -9.0],
                [6.0, 16.0, 9.0],
                [0.0, 0.0, 12.0, 10.0, 18.0],
            ),
            b(
                [-5.0, 10.0, -16.0],
                [5.0, 20.0, -9.0],
                [0.0, 32.0, 10.0, 10.0, 7.0],
            ),
            b(
                [-6.0, 0.0, -9.0],
                [-2.0, 6.0, -2.0],
                [40.0, 32.0, 4.0, 6.0, 7.0],
            ),
            b(
                [2.0, 0.0, -9.0],
                [6.0, 6.0, -2.0],
                [40.0, 32.0, 4.0, 6.0, 7.0],
            ),
            b(
                [-6.0, 0.0, 2.0],
                [-2.0, 6.0, 9.0],
                [40.0, 32.0, 4.0, 6.0, 7.0],
            ),
            b(
                [2.0, 0.0, 2.0],
                [6.0, 6.0, 9.0],
                [40.0, 32.0, 4.0, 6.0, 7.0],
            ),
        ],
        22 => vec![
            b(
                [-4.0, 33.0, -7.5],
                [4.0, 43.0, 0.5],
                [0.0, 0.0, 8.0, 10.0, 8.0],
            ),
            b(
                [-1.0, 32.0, -9.5],
                [1.0, 36.0, -7.5],
                [24.0, 0.0, 2.0, 4.0, 2.0],
            ),
            b(
                [-9.0, 21.0, -6.0],
                [9.0, 33.0, 5.0],
                [0.0, 40.0, 18.0, 12.0, 11.0],
            ),
            b(
                [-5.0, 15.5, -3.5],
                [5.0, 21.5, 3.5],
                [0.0, 70.0, 9.0, 5.0, 6.0],
            ),
            b(
                [-13.0, 3.5, -3.0],
                [-9.0, 33.5, 3.0],
                [60.0, 21.0, 4.0, 30.0, 6.0],
            ),
            b(
                [9.0, 3.5, -3.0],
                [13.0, 33.5, 3.0],
                [60.0, 58.0, 4.0, 30.0, 6.0],
            ),
            b(
                [-7.5, 0.0, -3.0],
                [-1.5, 16.0, 2.0],
                [37.0, 0.0, 6.0, 16.0, 5.0],
            ),
            b(
                [1.5, 0.0, -3.0],
                [7.5, 16.0, 2.0],
                [60.0, 0.0, 6.0, 16.0, 5.0],
            ),
        ],
        23 => vec![
            b(
                [-4.0, 22.0, -4.0],
                [4.0, 30.0, 4.0],
                [0.0, 0.0, 8.0, 8.0, 8.0],
            ),
            b(
                [-5.0, 12.0, -5.0],
                [5.0, 22.0, 5.0],
                [0.0, 16.0, 10.0, 10.0, 10.0],
            ),
            b(
                [-6.0, 0.0, -6.0],
                [6.0, 12.0, 6.0],
                [0.0, 36.0, 12.0, 12.0, 12.0],
            ),
            stick([-8.0, 12.0, -1.0], [-6.0, 24.0, 1.0], tw, th),
            stick([6.0, 12.0, -1.0], [8.0, 24.0, 1.0], tw, th),
        ],
        24 => vec![
            b(
                [-4.0, 24.0, -4.0],
                [4.0, 32.0, 4.0],
                [0.0, 0.0, 8.0, 8.0, 8.0],
            ),
            b(
                [-6.0, 32.0, -6.0],
                [6.0, 34.0, 6.0],
                [0.0, 64.0, 12.0, 2.0, 12.0],
            ),
            b(
                [-3.0, 34.0, -3.0],
                [3.0, 40.0, 3.0],
                [0.0, 80.0, 6.0, 6.0, 6.0],
            ),
            b(
                [-4.0, 12.0, -3.0],
                [4.0, 24.0, 3.0],
                [16.0, 16.0, 8.0, 12.0, 4.0],
            ),
            b(
                [-7.0, 12.0, -2.0],
                [-4.0, 24.0, 2.0],
                [40.0, 16.0, 3.0, 12.0, 4.0],
            ),
            b(
                [4.0, 12.0, -2.0],
                [7.0, 24.0, 2.0],
                [40.0, 16.0, 3.0, 12.0, 4.0],
            ),
            b(
                [-3.0, 0.0, -2.0],
                [-1.0, 12.0, 2.0],
                [0.0, 16.0, 2.0, 12.0, 4.0],
            ),
            b(
                [1.0, 0.0, -2.0],
                [3.0, 12.0, 2.0],
                [0.0, 16.0, 2.0, 12.0, 4.0],
            ),
        ],
        25 => vec![
            b(
                [-6.0, 6.0, -6.0],
                [6.0, 18.0, 6.0],
                [0.0, 0.0, 12.0, 12.0, 12.0],
            ),
            b(
                [-2.0, 9.0, -8.0],
                [2.0, 13.0, -6.0],
                [0.0, 28.0, 4.0, 4.0, 2.0],
            ),
            b(
                [-4.0, 12.0, 6.0],
                [4.0, 18.0, 12.0],
                [0.0, 36.0, 8.0, 6.0, 6.0],
            ),
        ],
        26 => vec![
            b(
                [-4.0, 4.0, -8.0],
                [4.0, 10.0, -2.0],
                [0.0, 0.0, 8.0, 6.0, 6.0],
            ),
            b(
                [-3.0, 4.0, -2.0],
                [3.0, 8.0, 8.0],
                [20.0, 0.0, 6.0, 4.0, 10.0],
            ),
            b(
                [-2.0, 4.0, 8.0],
                [2.0, 8.0, 18.0],
                [20.0, 16.0, 4.0, 4.0, 10.0],
            ),
            b(
                [-5.0, 4.0, -6.0],
                [-3.0, 6.0, -2.0],
                [0.0, 16.0, 2.0, 2.0, 4.0],
            ),
            b(
                [3.0, 4.0, -6.0],
                [5.0, 6.0, -2.0],
                [0.0, 16.0, 2.0, 2.0, 4.0],
            ),
            b(
                [-5.0, 4.0, 2.0],
                [-3.0, 6.0, 6.0],
                [0.0, 16.0, 2.0, 2.0, 4.0],
            ),
            b([3.0, 4.0, 2.0], [5.0, 6.0, 6.0], [0.0, 16.0, 2.0, 2.0, 4.0]),
        ],
        27 => flying(tw, th, 10.0, 4.0),
        28 => vec![
            part(
                [-3.0, 8.0, -4.0],
                [3.0, 14.0, 2.0],
                [4.0, 4.0, 6.0, 6.0, 5.0],
                tw,
                th,
            ),
            part(
                [-3.0, 10.0, -8.0],
                [3.0, 15.0, -4.0],
                [0.0, 0.0, 6.0, 5.0, 4.0],
                tw,
                th,
            ),
            part(
                [-8.0, 13.0, -1.0],
                [-3.0, 15.0, 3.0],
                [16.0, 0.0, 5.0, 2.0, 4.0],
                tw,
                th,
            ),
            part(
                [3.0, 13.0, -1.0],
                [8.0, 15.0, 3.0],
                [16.0, 0.0, 5.0, 2.0, 4.0],
                tw,
                th,
            ),
        ],
        29 => flying(tw, th, 9.0, 4.0),
        30 => fish(tw, th, 18.0, 7.0),
        31 => quadruped(tw, th, 12.0, 18.0, 7.0, 4.0, 6.0),
        32 => quadruped(tw, th, 7.0, 9.0, 4.0, 3.0, 5.0),
        33 => quadruped(tw, th, 8.0, 12.0, 8.0, 9.0, 6.0),
        34 => quadruped(tw, th, 11.0, 22.0, 10.0, 14.0, 8.0),
        35 => quadruped(tw, th, 9.0, 13.0, 5.0, 3.0, 6.0),
        36 | 37 | 38 | 39 | 43 | 44 | 49 | 50 | 51 => upright(tw, th),
        40 => quadruped(tw, th, 18.0, 26.0, 16.0, 14.0, 12.0),
        41 => vec![
            part(
                [-3.0, 12.0, -3.0],
                [3.0, 18.0, 3.0],
                [0.0, 0.0, 6.0, 6.0, 6.0],
                tw,
                th,
            ),
            part(
                [-5.0, 12.0, -1.0],
                [-4.0, 22.0, 1.0],
                [16.0, 0.0, 1.0, 10.0, 2.0],
                tw,
                th,
            ),
            part(
                [4.0, 12.0, -1.0],
                [5.0, 22.0, 1.0],
                [16.0, 0.0, 1.0, 10.0, 2.0],
                tw,
                th,
            ),
            part(
                [-1.0, 12.0, -5.0],
                [1.0, 22.0, -4.0],
                [16.0, 0.0, 2.0, 10.0, 1.0],
                tw,
                th,
            ),
            part(
                [-1.0, 6.0, 4.0],
                [1.0, 20.0, 5.0],
                [16.0, 0.0, 2.0, 14.0, 1.0],
                tw,
                th,
            ),
        ],
        42 => vec![
            part(
                [-8.0, 10.0, -8.0],
                [8.0, 26.0, 8.0],
                [0.0, 0.0, 16.0, 16.0, 16.0],
                tw,
                th,
            ),
            part(
                [-4.0, 2.0, -8.0],
                [-2.0, 10.0, -6.0],
                [0.0, 0.0, 2.0, 8.0, 2.0],
                tw,
                th,
            ),
            part(
                [2.0, 2.0, -8.0],
                [4.0, 10.0, -6.0],
                [0.0, 0.0, 2.0, 8.0, 2.0],
                tw,
                th,
            ),
            part(
                [-4.0, 2.0, 6.0],
                [-2.0, 10.0, 8.0],
                [0.0, 0.0, 2.0, 8.0, 2.0],
                tw,
                th,
            ),
            part(
                [2.0, 2.0, 6.0],
                [4.0, 10.0, 8.0],
                [0.0, 0.0, 2.0, 8.0, 2.0],
                tw,
                th,
            ),
        ],
        45 => quadruped(tw, th, 16.0, 24.0, 12.0, 10.0, 10.0),
        46 => quadruped(tw, th, 9.0, 16.0, 9.0, 14.0, 7.0),
        47 => blob(tw, th, 1.8),
        48 => flying(tw, th, 20.0, 7.0),
        52 => blob(tw, th, 0.8),
        53 => blob(tw, th, 0.7),
        55 => fish(tw, th, 12.0, 5.0),
        56 => fish(tw, th, 14.0, 5.0),
        57 => tropical_fish(tw, th),
        58 => blob(tw, th, 0.9),
        59 => tadpole(tw, th),
        60 => {
            if tall {
                flying_old(tw, th, 13.0)
            } else {
                flying_wings(tw, th, 10.0, 4.0)
            }
        }
        61 => {
            if tall {
                flying_old(tw, th, 12.0)
            } else {
                flying_wings(tw, th, 9.0, 4.0)
            }
        }
        62 => quadruped(tw, th, 14.0, 20.0, 18.0, 14.0, 12.0),
        63 => blob(tw, th, 1.9),
        64 => flying(tw, th, 32.0, 12.0),
        65 | 66 => quadruped(tw, th, 10.0, 18.0, 10.0, 13.0, 7.0),
        67 | 68 => quadruped(tw, th, 10.0, 20.0, 9.0, 12.0, 7.0),
        69 => quadruped(tw, th, 12.0, 18.0, 10.0, 12.0, 8.0),
        70 => quadruped(tw, th, 6.0, 10.0, 5.0, 5.0, 6.0),
        71 => quadruped(tw, th, 18.0, 28.0, 14.0, 12.0, 12.0),
        72 | 73 => quadruped(tw, th, 10.0, 22.0, 10.0, 14.0, 8.0),
        74..=88 => upright(tw, th),
        89 => upright(tw, th),
        90 => upright(tw, th),
        91 => flying(tw, th, 10.0, 4.0),
        92 => upright(tw, th),
        93 => flying(tw, th, 32.0, 12.0),
        94 => upright(tw, th),
        95 => fish(tw, th, 18.0, 10.0),
        96 => quadruped(tw, th, 18.0, 26.0, 16.0, 14.0, 12.0),
        97 => blob(tw, th, 1.8).into_iter().map(translucent).collect(),
        54 => vec![
            part(
                [-4.0, 12.0, -3.0],
                [4.0, 26.0, 3.0],
                [16.0, 16.0, 8.0, 12.0, 6.0],
                tw,
                th,
            ),
            part(
                [-6.0, 24.0, -4.0],
                [-1.0, 30.0, 2.0],
                [0.0, 0.0, 5.0, 6.0, 5.0],
                tw,
                th,
            ),
            part(
                [-2.5, 27.0, -5.0],
                [2.5, 33.0, 0.0],
                [0.0, 16.0, 5.0, 6.0, 5.0],
                tw,
                th,
            ),
            part(
                [1.0, 24.0, -4.0],
                [6.0, 30.0, 2.0],
                [32.0, 0.0, 5.0, 6.0, 5.0],
                tw,
                th,
            ),
            part(
                [-9.0, 18.0, -2.0],
                [-5.0, 24.0, 2.0],
                [40.0, 16.0, 4.0, 6.0, 4.0],
                tw,
                th,
            ),
            part(
                [5.0, 18.0, -2.0],
                [9.0, 24.0, 2.0],
                [40.0, 16.0, 4.0, 6.0, 4.0],
                tw,
                th,
            ),
        ],
        _ => return None,
    };
    Some(parts)
}

pub(crate) fn face_uvs(
    mapping: &AtlasMapping,
    slot: u32,
    rect: [f32; 4],
    face_index: usize,
    mirror: bool,
    equipment: bool,
) -> [[f32; 2]; 4] {
    let [u0, v0, u1, v1] = rect;
    let sheet = match face_index {
        0 | 5 => [[u1, v1], [u0, v1], [u0, v0], [u1, v0]],
        1 | 2 | 4 => [[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
        _ => [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
    };
    sheet.map(|[u, v]| {
        let u = if mirror { u0 + u1 - u } else { u };
        if equipment {
            mapping.equipment_uv(slot, u, v)
        } else {
            mapping.entity_uv(slot, u, v)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcseedr_core::AnimationClass;

    #[test]
    fn mooshroom_model_uses_extracted_boxes_with_bounded_uvs() {
        let old = model(69, false, None).expect("mooshroom model");
        let tall = model(69, true, None).expect("mooshroom model");
        assert_eq!(old.len(), tall.len());
        assert_eq!(old.len(), 10);
        let max_y = old
            .iter()
            .flat_map(|part| part.uv.iter())
            .map(|rect| rect[3])
            .fold(0.0_f32, f32::max);
        assert!(max_y <= 1.0);
        assert!(old.iter().all(|part| part.min[1] < part.max[1]));
    }

    #[test]
    fn animation_classes_follow_jar_assignments() {
        for kind in mcseedr_core::ENTITY_KINDS {
            let class = animation_class(kind);
            assert!(!class.name().is_empty());
            assert!(!class.jar_source().is_empty());
        }
        assert_eq!(animation_class("cow"), AnimationClass::Walk);
        assert_eq!(animation_class("zombie"), AnimationClass::Humanoid);
        assert_eq!(animation_class("frog"), AnimationClass::Swim);
        assert_eq!(animation_class("bat"), AnimationClass::Fly);
        assert_eq!(animation_class("wolf"), AnimationClass::Sit);
        assert_eq!(animation_class("rabbit"), AnimationClass::Hop);
        assert_eq!(animation_class("spider"), AnimationClass::Crawl);
        assert_eq!(animation_class("elder_guardian"), AnimationClass::Float);
        assert_eq!(animation_class("armor_stand"), AnimationClass::Idle);
    }

    #[test]
    fn jar_models_keep_part_tree_and_layers() {
        let ghast = model(42, false, Some("26.3")).expect("ghast model");
        let body = ghast.iter().find(|part| part.name == "body").expect("body");
        assert!((body.max[0] - body.min[0] - 4.5).abs() < 0.01);
        let tentacles: Vec<f32> = ghast
            .iter()
            .filter(|part| part.name.starts_with("tentacle"))
            .map(|part| part.anim)
            .collect();
        assert_eq!(tentacles.len(), 9);
        assert!(tentacles.iter().all(|anim| *anim >= 27.0 && *anim < 36.0));
        let phantom = model(48, false, Some("26.3")).expect("phantom model");
        assert!(
            phantom
                .iter()
                .any(|part| part.name == "left_wing_tip" && part.anim > 26.0)
        );
        assert!(
            phantom
                .iter()
                .any(|part| part.name == "tail_tip" && part.parent == "tail_base")
        );
        let squid = model(16, false, Some("26.3")).expect("squid model");
        assert!(
            squid
                .iter()
                .filter(|part| part.name.starts_with("tentacle"))
                .count()
                >= 8
        );
        assert!(
            squid
                .iter()
                .any(|part| part.name.starts_with("tentacle") && part.anim >= 36.0)
        );
        let base = model(49, false, None).expect("drowned model");
        let outer = overlay_model("drowned_outer", Some("26.3")).expect("drowned outer");
        assert!(!outer.is_empty());
        let base_width = base[0].max[0] - base[0].min[0];
        let outer_width = outer[0].max[0] - outer[0].min[0];
        assert!(outer_width > base_width);
        assert!(outer[0].max[0] - outer[0].min[0] - (base_width + 0.5) < 0.11);
    }

    #[test]
    fn tall_models_stay_in_bounds() {
        for slot in 0..mcseedr_core::ENTITY_KINDS.len() as u32 {
            if matches!(
                mcseedr_core::ENTITY_KINDS.get(slot as usize),
                Some(&"item") | Some(&"falling_block")
            ) {
                continue;
            }
            for tall in [false, true] {
                let parts = model(slot, tall, None).expect("entity model");
                for part in parts {
                    for rect in part.uv {
                        assert!(
                            rect.iter()
                                .all(|value| value.is_finite() && (0.0..=1.0).contains(value)),
                            "slot {slot} tall {tall} rect {rect:?}"
                        );
                    }
                }
            }
        }
    }
}
