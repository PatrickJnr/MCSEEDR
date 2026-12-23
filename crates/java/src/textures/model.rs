use super::*;

#[derive(Clone, Debug)]
pub(super) struct ModelRef {
    pub(super) name: String,
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) uvlock: bool,
    pub(super) variant: Option<(u8, u8, u8)>,
}

pub(super) fn pick_model_ref(value: &Value) -> Option<ModelRef> {
    match value {
        Value::Array(items) => items.iter().find_map(pick_model_ref),
        Value::Object(map) => {
            let model = map.get("model").and_then(Value::as_str)?;
            let x = map
                .get("x")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                .rem_euclid(360.0) as i32;
            let y = map
                .get("y")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                .rem_euclid(360.0) as i32;
            let uvlock = map.get("uvlock").and_then(Value::as_bool).unwrap_or(false);
            Some(ModelRef {
                name: model.to_string(),
                x,
                y,
                uvlock,
                variant: None,
            })
        }
        _ => None,
    }
}

pub(super) fn state_model_refs(
    definition: &Value,
    props: &HashMap<&str, &str>,
    expand_variants: bool,
) -> Vec<ModelRef> {
    if let Some(variants) = definition.get("variants").and_then(Value::as_object) {
        let mut best: Option<(usize, ModelRef)> = None;
        let mut fallback: Option<ModelRef> = None;
        for (key, value) in variants {
            let Some(reference) = pick_model_ref(value) else {
                continue;
            };
            if fallback.is_none() {
                fallback = Some(reference.clone());
            }
            if key.is_empty() {
                if best.as_ref().is_none_or(|(score, _)| *score == 0) {
                    best = Some((0, reference));
                }
                continue;
            }
            let mut score = 1usize;
            let mut matched = true;
            for pair in key.split(',') {
                let Some((name, expected)) = pair.split_once('=') else {
                    continue;
                };
                if props.get(name.trim()) != Some(&expected.trim()) {
                    matched = false;
                    break;
                }
                score += 1;
            }
            if matched && best.as_ref().is_none_or(|(top, _)| score > *top) {
                best = Some((score, reference));
            }
        }
        if let Some((_, reference)) = best {
            return vec![reference];
        }
        return fallback.into_iter().collect();
    }
    if let Some(parts) = definition.get("multipart").and_then(Value::as_array) {
        let mut refs = Vec::new();
        for part in parts {
            let applies = match part.get("when") {
                Some(when) => when_matches(when, props),
                None => true,
            };
            if !applies {
                continue;
            }
            if let Some(apply) = part.get("apply") {
                if expand_variants && let Some(items) = apply.as_array() {
                    let options = items.len().min(4) as u8;
                    let part_index = refs.len().min(7) as u8;
                    for (option, item) in items.iter().take(4).enumerate() {
                        if let Some(mut reference) = pick_model_ref(item) {
                            reference.variant = Some((part_index, option as u8, options));
                            refs.push(reference);
                        }
                    }
                } else if let Some(reference) = pick_model_ref(apply) {
                    refs.push(reference);
                }
            }
        }
        return refs;
    }
    Vec::new()
}

pub(super) fn when_matches(when: &Value, props: &HashMap<&str, &str>) -> bool {
    match when {
        Value::Object(map) => {
            if let Some(items) = map.get("OR").and_then(Value::as_array) {
                return items.iter().any(|item| when_matches(item, props));
            }
            if let Some(items) = map.get("AND").and_then(Value::as_array) {
                return items.iter().all(|item| when_matches(item, props));
            }
            map.iter().all(|(name, expected)| {
                let Some(actual) = props.get(name.as_str()) else {
                    return false;
                };
                match expected {
                    Value::String(value) => value
                        .split('|')
                        .any(|candidate| candidate.trim() == *actual),
                    Value::Array(values) => values
                        .iter()
                        .filter_map(Value::as_str)
                        .any(|value| value == *actual),
                    _ => false,
                }
            })
        }
        _ => true,
    }
}

pub(super) fn all_model_refs(value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    collect_model_refs(value, &mut out);
    out.sort();
    out.dedup();
    out
}

pub(super) fn collect_model_refs(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(model) = map.get("model").and_then(Value::as_str) {
                out.push(model.to_string());
            }
            for nested in map.values() {
                collect_model_refs(nested, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_model_refs(item, out);
            }
        }
        _ => {}
    }
}

pub(super) fn resolve_texture(model: &RawModel, texture: &str) -> String {
    resolve_ref(model, texture).unwrap_or_else(|| texture.to_string())
}

pub(super) fn vec3(value: Option<&Value>) -> Option<[f64; 3]> {
    let array = value?.as_array()?;
    if array.len() != 3 {
        return None;
    }
    Some([array[0].as_f64()?, array[1].as_f64()?, array[2].as_f64()?])
}

pub(super) const MODEL_FACE_KEYS: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
pub(super) const MODEL_FACE_SHADES: [f32; 6] = [0.91, 0.77, 1.0, 0.54, 0.87, 0.71];

pub(super) fn box_face_corners(from: [f64; 3], to: [f64; 3], dir: &str) -> [[f64; 3]; 4] {
    let [x1, y1, z1] = from;
    let [x2, y2, z2] = to;
    match dir {
        "east" => [[x2, y1, z2], [x2, y1, z1], [x2, y2, z1], [x2, y2, z2]],
        "west" => [[x1, y1, z1], [x1, y1, z2], [x1, y2, z2], [x1, y2, z1]],
        "up" => [[x1, y2, z2], [x2, y2, z2], [x2, y2, z1], [x1, y2, z1]],
        "down" => [[x1, y1, z1], [x2, y1, z1], [x2, y1, z2], [x1, y1, z2]],
        "south" => [[x1, y1, z2], [x2, y1, z2], [x2, y2, z2], [x1, y2, z2]],
        _ => [[x2, y1, z1], [x1, y1, z1], [x1, y2, z1], [x2, y2, z1]],
    }
}

pub(super) fn default_uv(dir: &str, corner: [f64; 3]) -> [f64; 2] {
    let [x, y, z] = corner;
    let (u, v) = match dir {
        "east" => (16.0 - z, 16.0 - y),
        "west" => (z, 16.0 - y),
        "up" => (x, z),
        "down" => (x, 16.0 - z),
        "south" => (x, 16.0 - y),
        _ => (16.0 - x, 16.0 - y),
    };
    [(u / 16.0).clamp(0.0, 1.0), (v / 16.0).clamp(0.0, 1.0)]
}

pub(super) fn rotate_uv(u: f32, v: f32, degrees: i32) -> (f32, f32) {
    match degrees.rem_euclid(360) {
        90 => (v, 1.0 - u),
        180 => (1.0 - u, 1.0 - v),
        270 => (1.0 - v, u),
        _ => (u, v),
    }
}

pub(super) fn rotate_point(
    point: [f64; 3],
    origin: [f64; 3],
    axis: char,
    degrees: f64,
    rescale: bool,
) -> [f64; 3] {
    let radians = degrees.to_radians();
    let (sin, cos) = radians.sin_cos();
    let mut x = point[0] - origin[0];
    let mut y = point[1] - origin[1];
    let mut z = point[2] - origin[2];
    if rescale && cos.abs() > 1e-6 {
        let factor = 1.0 / cos;
        match axis {
            'x' => {
                y *= factor;
                z *= factor;
            }
            'y' => {
                x *= factor;
                z *= factor;
            }
            _ => {
                x *= factor;
                y *= factor;
            }
        }
    }
    match axis {
        'x' => {
            let ny = y * cos - z * sin;
            let nz = y * sin + z * cos;
            y = ny;
            z = nz;
        }
        'y' => {
            let nx = x * cos - z * sin;
            let nz = x * sin + z * cos;
            x = nx;
            z = nz;
        }
        _ => {
            let nx = x * cos - y * sin;
            let ny = x * sin + y * cos;
            x = nx;
            y = ny;
        }
    }
    [x + origin[0], y + origin[1], z + origin[2]]
}

pub(super) fn quad_normal(corners: &[[f32; 3]; 4]) -> [f32; 3] {
    let a = [
        corners[1][0] - corners[0][0],
        corners[1][1] - corners[0][1],
        corners[1][2] - corners[0][2],
    ];
    let b = [
        corners[3][0] - corners[0][0],
        corners[3][1] - corners[0][1],
        corners[3][2] - corners[0][2],
    ];
    let normal = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let len = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2])
        .sqrt()
        .max(1e-6);
    [normal[0] / len, normal[1] / len, normal[2] / len]
}

pub(super) fn direction_from_normal(normal: [f32; 3]) -> usize {
    let axes = [normal[0].abs(), normal[1].abs(), normal[2].abs()];
    let axis = if axes[0] >= axes[1] && axes[0] >= axes[2] {
        0
    } else if axes[1] >= axes[2] {
        1
    } else {
        2
    };
    match axis {
        0 if normal[0] >= 0.0 => 0,
        0 => 1,
        1 if normal[1] >= 0.0 => 2,
        1 => 3,
        2 if normal[2] >= 0.0 => 4,
        _ => 5,
    }
}

pub(super) fn is_translucent_block(block_path: &str) -> bool {
    block_path == "glass"
        || block_path == "tinted_glass"
        || block_path == "glass_pane"
        || block_path == "slime_block"
        || block_path == "honey_block"
        || block_path == "nether_portal"
        || block_path.contains("stained_glass")
}

#[allow(clippy::too_many_arguments)]
pub(super) fn append_element_quads(
    raw: &RawModel,
    element: &Value,
    tiles: &HashMap<String, u16>,
    variant_x: i32,
    variant_y: i32,
    uvlock: bool,
    translucent: bool,
    quads: &mut Vec<ModelQuad>,
) {
    let Some(from) = vec3(element.get("from")) else {
        return;
    };
    let Some(to) = vec3(element.get("to")) else {
        return;
    };
    let mut axis = 'y';
    let mut angle = 0.0f64;
    let mut origin = [8.0, 8.0, 8.0];
    let mut rescale = false;
    if let Some(rotation) = element.get("rotation") {
        if let Some(name) = rotation.get("axis").and_then(Value::as_str) {
            axis = match name {
                "x" => 'x',
                "z" => 'z',
                _ => 'y',
            };
        }
        angle = rotation.get("angle").and_then(Value::as_f64).unwrap_or(0.0);
        if let Some(value) = vec3(rotation.get("origin")) {
            origin = value;
        }
        rescale = rotation
            .get("rescale")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    }
    let element_shade = element
        .get("shade")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let shade_override = element
        .get("shade_direction_override")
        .and_then(Value::as_str)
        .and_then(|name| match name {
            "east" => Some(0),
            "west" => Some(1),
            "up" => Some(2),
            "down" => Some(3),
            "south" => Some(4),
            "north" => Some(5),
            _ => None,
        });
    let Some(faces) = element.get("faces").and_then(Value::as_object) else {
        return;
    };
    for dir in MODEL_FACE_KEYS {
        let Some(face) = faces.get(dir) else {
            continue;
        };
        let Some(texture) = face.get("texture").and_then(Value::as_str) else {
            continue;
        };
        let Some(resolved) = resolve_ref(raw, texture) else {
            continue;
        };
        let Some(tile) = tiles.get(&normalize_texture(&resolved)).copied() else {
            continue;
        };
        let unrotated = box_face_corners(from, to, dir);
        let explicit_uv = face
            .get("uv")
            .and_then(Value::as_array)
            .filter(|uv| uv.len() == 4);
        let face_rotation = face.get("rotation").and_then(Value::as_f64).unwrap_or(0.0) as i32;
        let tint_index = face
            .get("tintindex")
            .and_then(Value::as_i64)
            .unwrap_or(-1)
            .clamp(-1, 127) as i8;
        let mut final_points = [[0.0f64; 3]; 4];
        let mut final_corners = [[0.0f32; 3]; 4];
        for index in 0..4 {
            let mut point = unrotated[index];
            if angle.abs() > 1e-6 {
                point = rotate_point(point, origin, axis, angle, rescale);
            }
            if variant_x != 0 {
                point = rotate_point(point, [8.0, 8.0, 8.0], 'x', variant_x as f64, false);
            }
            if variant_y != 0 {
                point = rotate_point(point, [8.0, 8.0, 8.0], 'y', variant_y as f64, false);
            }
            final_points[index] = point;
            final_corners[index] = [
                (point[0] / 16.0) as f32,
                (point[1] / 16.0) as f32,
                (point[2] / 16.0) as f32,
            ];
        }
        let normal = quad_normal(&final_corners);
        let dir_index = direction_from_normal(normal);
        let mut uv = [[0.0f32; 2]; 4];
        for index in 0..4 {
            let (mut u, mut v) = if let Some(values) = explicit_uv {
                let bounds = [
                    values[0].as_f64().unwrap_or(0.0) / 16.0,
                    values[1].as_f64().unwrap_or(0.0) / 16.0,
                    values[2].as_f64().unwrap_or(16.0) / 16.0,
                    values[3].as_f64().unwrap_or(16.0) / 16.0,
                ];
                let corner_uv = [
                    [bounds[0], bounds[3]],
                    [bounds[2], bounds[3]],
                    [bounds[2], bounds[1]],
                    [bounds[0], bounds[1]],
                ];
                let pair = corner_uv[index];
                (pair[0] as f32, pair[1] as f32)
            } else if uvlock {
                let pair = default_uv(MODEL_FACE_KEYS[dir_index], final_points[index]);
                (pair[0] as f32, pair[1] as f32)
            } else {
                let pair = default_uv(dir, unrotated[index]);
                (pair[0] as f32, pair[1] as f32)
            };
            (u, v) = rotate_uv(u, v, face_rotation);
            if uvlock && explicit_uv.is_some() {
                if variant_y != 0 {
                    (u, v) = rotate_uv(u, v, -variant_y);
                }
                if variant_x != 0 {
                    (u, v) = rotate_uv(u, v, -variant_x);
                }
            }
            uv[index] = [u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)];
        }
        let shade = if element_shade {
            if let Some(override_index) = shade_override {
                MODEL_FACE_SHADES[override_index]
            } else {
                let face_shade = face.get("shade").and_then(Value::as_bool).unwrap_or(true);
                if face_shade {
                    MODEL_FACE_SHADES[dir_index]
                } else {
                    1.0
                }
            }
        } else {
            1.0
        };
        quads.push(ModelQuad {
            corners: final_corners,
            tile,
            uv,
            shade,
            anim: 0,
            tint_index,
            translucent,
            entity_slot: -1,
        });
    }
}

pub(super) type SynthBox = ([f64; 3], [f64; 3], u16);

pub(super) fn special_boxes(block_path: &str, tile: u16) -> Option<Vec<SynthBox>> {
    if block_path.contains("chest") {
        let mut boxes = vec![
            ([1.0, 0.0, 1.0], [15.0, 10.0, 15.0], tile),
            ([1.0, 10.0, 1.0], [15.0, 14.0, 15.0], tile),
        ];
        if !block_path.contains("ender") {
            boxes.push(([6.5, 7.5, 0.5], [9.5, 10.5, 1.0], tile));
        }
        return Some(boxes);
    }
    if block_path.contains("shulker_box") {
        return Some(vec![([1.0, 0.0, 1.0], [15.0, 15.0, 15.0], tile)]);
    }
    if block_path.contains("sign") {
        if block_path.contains("wall_") {
            return Some(vec![([1.0, 4.0, 7.0], [15.0, 12.0, 9.0], tile)]);
        }
        return Some(vec![
            ([7.0, 0.0, 7.0], [9.0, 10.0, 9.0], tile),
            ([1.0, 8.0, 7.0], [15.0, 16.0, 9.0], tile),
        ]);
    }
    if block_path.contains("decorated_pot") {
        return Some(vec![([1.0, 0.0, 1.0], [15.0, 16.0, 15.0], tile)]);
    }
    if (block_path.contains("skull") || block_path.ends_with("_head"))
        && !block_path.contains("piston")
    {
        return Some(vec![([4.0, 0.0, 4.0], [12.0, 8.0, 12.0], tile)]);
    }
    None
}

pub(super) fn synthesize_boxes(boxes: &[SynthBox]) -> Arc<BlockModel> {
    let mut quads = Vec::new();
    for &(from, to, tile) in boxes {
        for dir in MODEL_FACE_KEYS {
            let raw_corners = box_face_corners(from, to, dir);
            let mut corners = [[0.0f32; 3]; 4];
            let mut uv = [[0.0f32; 2]; 4];
            for index in 0..4 {
                let point = raw_corners[index];
                corners[index] = [
                    (point[0] / 16.0) as f32,
                    (point[1] / 16.0) as f32,
                    (point[2] / 16.0) as f32,
                ];
                let pair = default_uv(dir, point);
                uv[index] = [pair[0] as f32, pair[1] as f32];
            }
            let dir_index = direction_from_normal(quad_normal(&corners));
            quads.push(ModelQuad {
                corners,
                tile,
                uv,
                shade: MODEL_FACE_SHADES[dir_index],
                anim: 0,
                tint_index: -1,
                translucent: false,
                entity_slot: -1,
            });
        }
    }
    Arc::new(BlockModel { quads })
}

pub(super) fn rotate_y_point(point: [f64; 3], yaw: f64) -> [f64; 3] {
    if yaw.abs() < 1e-6 {
        return point;
    }
    let angle = yaw.to_radians();
    let (sin, cos) = angle.sin_cos();
    let x = point[0] - 8.0;
    let z = point[2] - 8.0;
    [8.0 + x * cos - z * sin, point[1], 8.0 + x * sin + z * cos]
}

pub(super) fn entity_box_uv(u: f32, v: f32, w: f32, h: f32, d: f32) -> [[f32; 4]; 6] {
    let rect =
        |x: f32, y: f32, rw: f32, rh: f32| [x / 64.0, y / 64.0, (x + rw) / 64.0, (y + rh) / 64.0];
    [
        rect(u, v + d, d, h),
        rect(u + d + w, v + d, d, h),
        rect(u + d, v, w, d),
        rect(u + d + w, v, w, d),
        rect(u + d + w + d, v + d, w, h),
        rect(u + d, v + d, w, h),
    ]
}

pub(super) fn push_entity_box(
    quads: &mut Vec<ModelQuad>,
    from: [f64; 3],
    to: [f64; 3],
    slot: u32,
    uv: (f32, f32),
    yaw: f64,
) {
    let w = (to[0] - from[0]) as f32;
    let h = (to[1] - from[1]) as f32;
    let d = (to[2] - from[2]) as f32;
    let rects = entity_box_uv(uv.0, uv.1, w, h, d);
    for (dir_index, dir) in MODEL_FACE_KEYS.iter().enumerate() {
        let raw = box_face_corners(from, to, dir);
        let mut corners = [[0.0f32; 3]; 4];
        for index in 0..4 {
            let point = rotate_y_point(raw[index], yaw);
            corners[index] = [
                (point[0] / 16.0) as f32,
                (point[1] / 16.0) as f32,
                (point[2] / 16.0) as f32,
            ];
        }
        let [u0, v0, u1, v1] = rects[dir_index];
        let uv = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
        quads.push(ModelQuad {
            corners,
            tile: 0,
            uv,
            shade: MODEL_FACE_SHADES[dir_index],
            anim: 0,
            tint_index: -1,
            translucent: false,
            entity_slot: slot as i16,
        });
    }
}

pub(super) fn facing_yaw(props: &HashMap<&str, &str>) -> f64 {
    match props.get("facing").copied().unwrap_or("north") {
        "east" => 90.0,
        "south" => 180.0,
        "west" => 270.0,
        _ => 0.0,
    }
}

pub(super) fn special_entity_model(
    block_path: &str,
    props: &HashMap<&str, &str>,
    _tile: u16,
    mask: u128,
) -> Option<Arc<BlockModel>> {
    if block_path.contains("chest") {
        let base = if block_path.contains("ender_chest") {
            104u32
        } else if block_path.contains("trapped_chest") {
            101u32
        } else if block_path.contains("copper_chest") {
            if block_path.contains("exposed") {
                108u32
            } else if block_path.contains("weathered") {
                111u32
            } else if block_path.contains("oxidized") {
                114u32
            } else {
                105u32
            }
        } else {
            98u32
        };
        let type_offset = if base == 104 {
            0u32
        } else {
            match props.get("type").copied().unwrap_or("single") {
                "left" => 1u32,
                "right" => 2u32,
                _ => 0u32,
            }
        };
        let slot = if mask & (1u128 << (base + type_offset)) != 0 {
            base + type_offset
        } else if mask & (1u128 << base) != 0 {
            base
        } else {
            return None;
        };
        let yaw = facing_yaw(props);
        let mut quads = Vec::new();
        push_entity_box(
            &mut quads,
            [1.0, 0.0, 1.0],
            [15.0, 10.0, 15.0],
            slot,
            (0.0, 19.0),
            yaw,
        );
        push_entity_box(
            &mut quads,
            [1.0, 10.0, 1.0],
            [15.0, 15.0, 15.0],
            slot,
            (0.0, 0.0),
            yaw,
        );
        if !block_path.contains("ender_chest") {
            push_entity_box(
                &mut quads,
                [7.0, 7.0, 0.0],
                [9.0, 11.0, 1.0],
                slot,
                (0.0, 0.0),
                yaw,
            );
        }
        return Some(Arc::new(BlockModel { quads }));
    }
    None
}

pub(super) fn derive_face_tiles(quads: &[ModelQuad]) -> [u16; 6] {
    let mut tiles = [0u16; 6];
    let mut top_y = f32::NEG_INFINITY;
    for quad in quads {
        let dir_index = direction_from_normal(quad_normal(&quad.corners));
        if dir_index == 2 {
            let center_y =
                (quad.corners[0][1] + quad.corners[1][1] + quad.corners[2][1] + quad.corners[3][1])
                    / 4.0;
            if center_y >= top_y {
                top_y = center_y;
                tiles[2] = quad.tile;
            }
        } else if tiles[dir_index] == 0 {
            tiles[dir_index] = quad.tile;
        }
    }
    tiles
}

pub(super) fn is_full_cube_definition(
    defs: &HashMap<String, Option<RawModel>>,
    model_ref: &str,
) -> bool {
    let normalized = normalize_model_ref(model_ref);
    let Some(Some(raw)) = defs.get(&normalized) else {
        return false;
    };
    let Some(elements) = raw.elements.as_ref() else {
        return false;
    };
    if elements.len() != 1 {
        return false;
    }
    let element = &elements[0];
    if element.get("rotation").is_some() {
        return false;
    }
    let Some(from) = vec3(element.get("from")) else {
        return false;
    };
    let Some(to) = vec3(element.get("to")) else {
        return false;
    };
    let close = |a: [f64; 3], b: [f64; 3]| {
        (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01 && (a[2] - b[2]).abs() < 0.01
    };
    close(from, [0.0, 0.0, 0.0]) && close(to, [16.0, 16.0, 16.0])
}

pub(super) fn pick_model(value: &Value) -> Option<String> {
    match value {
        Value::Array(items) => items.iter().find_map(pick_model),
        Value::Object(map) => map
            .get("model")
            .and_then(Value::as_str)
            .map(|model| model.to_string()),
        _ => None,
    }
}

pub(super) fn normalize_model_ref(model_ref: &str) -> String {
    let stripped = model_ref.strip_prefix("minecraft:").unwrap_or(model_ref);
    if stripped.starts_with("block/")
        || stripped.starts_with("builtin/")
        || stripped.starts_with("item/")
    {
        stripped.to_string()
    } else {
        format!("block/{stripped}")
    }
}

pub(super) fn normalize_texture(texture: &str) -> String {
    let stripped = texture.strip_prefix('#').unwrap_or(texture);
    normalize_texture_name(stripped)
}

pub(super) fn normalize_texture_name(name: &str) -> String {
    let stripped = name.strip_prefix("minecraft:").unwrap_or(name);
    let stripped = stripped.strip_prefix("textures/").unwrap_or(stripped);
    let stripped = stripped
        .strip_prefix("block/")
        .or_else(|| stripped.strip_prefix("blocks/"))
        .unwrap_or(stripped);
    stripped
        .strip_suffix(".png")
        .unwrap_or(stripped)
        .to_string()
}

pub(super) fn resolve_ref(model: &RawModel, texture: &str) -> Option<String> {
    let mut current = texture.to_string();
    for _ in 0..10 {
        if let Some(key) = current.strip_prefix('#') {
            current = model.textures.get(key)?.clone();
        } else {
            return Some(current);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_element_uses_jar_rotation_uv_shade_and_tint() {
        let mut raw = RawModel::default();
        raw.textures
            .insert("cross".to_string(), "block/dead_bush".to_string());
        assert!(!raw.cross);
        let mut tiles = HashMap::new();
        tiles.insert("dead_bush".to_string(), 7u16);
        let element = serde_json::json!({
            "from": [0.8, 0, 8],
            "to": [15.2, 16, 8],
            "rotation": { "origin": [8, 8, 8], "axis": "y", "angle": 45, "rescale": true },
            "shade_direction_override": "up",
            "faces": {
                "north": { "uv": [0, 0, 16, 16], "texture": "#cross" },
                "south": { "uv": [0, 0, 16, 16], "texture": "#cross", "tintindex": 0 }
            }
        });
        let mut quads = Vec::new();
        append_element_quads(&raw, &element, &tiles, 0, 0, false, false, &mut quads);
        assert_eq!(quads.len(), 2);
        let expected = [
            [
                [0.05, 0.0, 0.05],
                [0.95, 0.0, 0.95],
                [0.95, 1.0, 0.95],
                [0.05, 1.0, 0.05],
            ],
            [
                [0.95, 0.0, 0.95],
                [0.05, 0.0, 0.05],
                [0.05, 1.0, 0.05],
                [0.95, 1.0, 0.95],
            ],
        ];
        for (quad, target) in quads.iter().zip(expected.iter()) {
            for (corner, target_corner) in quad.corners.iter().zip(target.iter()) {
                for axis in 0..3 {
                    assert!((corner[axis] - target_corner[axis]).abs() < 1e-4);
                }
            }
            assert_eq!(quad.tile, 7);
            assert_eq!(quad.shade, 1.0);
            assert_eq!(quad.uv, [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
        }
        assert_eq!(quads[0].tint_index, 0);
        assert_eq!(quads[1].tint_index, -1);
    }
}
