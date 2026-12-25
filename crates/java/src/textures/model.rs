use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ModelRef {
    pub(super) name: String,
    pub(super) angles: [i32; 3],
    pub(super) uvlock: bool,
    pub(super) weight: u32,
}

pub(super) fn model_options(value: &Value) -> Vec<ModelRef> {
    let entries = match value {
        Value::Array(entries) => entries.as_slice(),
        entry => std::slice::from_ref(entry),
    };
    entries
        .iter()
        .filter_map(|entry| {
            let angle = |axis: &str| {
                entry
                    .get(axis)
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
                    .rem_euclid(360.0) as i32
            };
            Some(ModelRef {
                name: entry.get("model")?.as_str()?.to_string(),
                angles: [angle("x"), angle("y"), angle("z")],
                uvlock: entry
                    .get("uvlock")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                weight: entry
                    .get("weight")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .max(1) as u32,
            })
        })
        .collect()
}

pub(super) fn state_model_parts(
    definition: &Value,
    props: &HashMap<&str, &str>,
) -> (bool, Vec<Vec<ModelRef>>) {
    if let Some(variants) = definition.get("variants").and_then(Value::as_object) {
        let matched_pairs = |key: &str| {
            key.split(',')
                .filter_map(|pair| pair.split_once('='))
                .try_fold(0, |count, (name, expected)| {
                    (props.get(name.trim()) == Some(&expected.trim())).then_some(count + 1)
                })
        };
        let chosen = variants
            .iter()
            .filter_map(|(key, value)| Some((matched_pairs(key)?, value)))
            .rev()
            .max_by_key(|(count, _)| *count)
            .map(|(_, value)| value)
            .or_else(|| variants.values().next());
        return (false, chosen.map(model_options).into_iter().collect());
    }
    let parts = definition
        .get("multipart")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|part| {
            part.get("when")
                .is_none_or(|when| when_matches(when, props))
        })
        .filter_map(|part| part.get("apply").map(model_options))
        .collect();
    (true, parts)
}

pub(super) fn when_matches(when: &Value, props: &HashMap<&str, &str>) -> bool {
    let Value::Object(conditions) = when else {
        return true;
    };
    conditions
        .iter()
        .all(|(name, expected)| match (name.as_str(), expected) {
            ("OR", Value::Array(items)) => items.iter().any(|item| when_matches(item, props)),
            ("AND", Value::Array(items)) => items.iter().all(|item| when_matches(item, props)),
            (name, expected) => props.get(name).is_some_and(|actual| {
                let text = match expected {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                let (wanted, list) = match text.strip_prefix('!') {
                    Some(rest) => (false, rest),
                    None => (true, text.as_str()),
                };
                list.split('|').any(|value| value.trim() == *actual) == wanted
            }),
        })
}

pub(super) fn all_model_refs(value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    collect_model_refs(value, &mut out);
    out.sort();
    out.dedup();
    out
}

fn collect_model_refs(value: &Value, out: &mut Vec<String>) {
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

pub(super) const EAST: u8 = 0;
pub(super) const WEST: u8 = 1;
pub(super) const UP: u8 = 2;
pub(super) const DOWN: u8 = 3;
pub(super) const SOUTH: u8 = 4;
pub(super) const NORTH: u8 = 5;
const NEAREST_ORDER: [u8; 6] = [DOWN, UP, NORTH, SOUTH, WEST, EAST];
const FACE_KEYS: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
const FACE_SHADES: [f32; 6] = [0.6, 0.6, 1.0, 0.5, 0.8, 0.8];
const FACE_NORMALS: [[f64; 3]; 6] = [
    [1.0, 0.0, 0.0],
    [-1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, -1.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.0, 0.0, -1.0],
];
const PLAIN_UV: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];

fn face_from_name(name: &str) -> Option<u8> {
    FACE_KEYS
        .iter()
        .position(|key| *key == name)
        .map(|index| index as u8)
}

pub(super) fn box_face_corners(from: [f64; 3], to: [f64; 3], face: u8) -> [[f64; 3]; 4] {
    let [x1, y1, z1] = from;
    let [x2, y2, z2] = to;
    match face {
        EAST => [[x2, y1, z2], [x2, y1, z1], [x2, y2, z1], [x2, y2, z2]],
        WEST => [[x1, y1, z1], [x1, y1, z2], [x1, y2, z2], [x1, y2, z1]],
        UP => [[x1, y2, z2], [x2, y2, z2], [x2, y2, z1], [x1, y2, z1]],
        DOWN => [[x1, y1, z1], [x2, y1, z1], [x2, y1, z2], [x1, y1, z2]],
        SOUTH => [[x1, y1, z2], [x2, y1, z2], [x2, y2, z2], [x1, y2, z2]],
        _ => [[x2, y1, z1], [x1, y1, z1], [x1, y2, z1], [x2, y2, z1]],
    }
}

fn default_uv(from: [f64; 3], to: [f64; 3], face: u8) -> [f64; 4] {
    let [x1, y1, z1] = from;
    let [x2, y2, z2] = to;
    match face {
        EAST => [16.0 - z2, 16.0 - y2, 16.0 - z1, 16.0 - y1],
        WEST => [z1, 16.0 - y2, z2, 16.0 - y1],
        UP => [x1, z1, x2, z2],
        DOWN => [x1, 16.0 - z2, x2, 16.0 - z1],
        SOUTH => [x1, 16.0 - y2, x2, 16.0 - y1],
        _ => [16.0 - x2, 16.0 - y2, 16.0 - x1, 16.0 - y1],
    }
}

pub(super) type Matrix = [[f64; 3]; 3];
pub(super) const IDENTITY: Matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

pub(super) fn multiply(a: Matrix, b: Matrix) -> Matrix {
    a.map(|row| {
        std::array::from_fn(|column| (0..3).map(|index| row[index] * b[index][column]).sum())
    })
}

fn transpose(matrix: Matrix) -> Matrix {
    std::array::from_fn(|row| std::array::from_fn(|column| matrix[column][row]))
}

pub(super) fn transform(matrix: &Matrix, point: [f64; 3]) -> [f64; 3] {
    matrix.map(|row| row[0] * point[0] + row[1] * point[1] + row[2] * point[2])
}

pub(super) fn rotation_matrix([x, y, z]: [f64; 3]) -> Matrix {
    let sin_cos = |degrees: f64| {
        let quarter = (degrees / 90.0).round();
        if (degrees - quarter * 90.0).abs() < 1e-9 {
            [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)][quarter.rem_euclid(4.0) as usize]
        } else {
            degrees.to_radians().sin_cos()
        }
    };
    let (sx, cx) = sin_cos(x);
    let (sy, cy) = sin_cos(y);
    let (sz, cz) = sin_cos(z);
    let around_x = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let around_y = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let around_z = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    multiply(around_z, multiply(around_y, around_x))
}

pub(super) fn nearest_face(direction: [f64; 3]) -> u8 {
    let mut best = (UP, 1e-9);
    for face in NEAREST_ORDER {
        let normal = FACE_NORMALS[face as usize];
        let dot = (0..3)
            .map(|axis| normal[axis] * direction[axis])
            .sum::<f64>();
        if dot > best.1 + 1e-6 {
            best = (face, dot);
        }
    }
    best.0
}

pub(super) fn quad_normal(corners: &[[f64; 3]; 4]) -> [f64; 3] {
    let side = |to: usize| std::array::from_fn(|axis| corners[to][axis] - corners[0][axis]);
    let (a, b): ([f64; 3], [f64; 3]) = (side(1), side(3));
    let normal = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let length = normal.iter().map(|value| value * value).sum::<f64>().sqrt();
    if length < 1e-9 {
        [0.0; 3]
    } else {
        normal.map(|value| value / length)
    }
}

fn uv_frame(face: u8) -> Matrix {
    rotation_matrix(match face {
        EAST => [0.0, 90.0, 0.0],
        WEST => [0.0, -90.0, 0.0],
        UP => [-90.0, 0.0, 0.0],
        DOWN => [90.0, 0.0, 0.0],
        SOUTH => [0.0; 3],
        _ => [0.0, 180.0, 0.0],
    })
}

fn uv_lock(rotation: Matrix, face: u8) -> Matrix {
    let local = multiply(rotation, uv_frame(face));
    let turned = nearest_face(transform(&local, [0.0, 0.0, 1.0]));
    transpose(multiply(transpose(uv_frame(turned)), local))
}

struct ElementTurn {
    origin: [f64; 3],
    matrix: Matrix,
}

impl ElementTurn {
    fn parse(element: &Value) -> Option<Self> {
        let rotation = element.get("rotation")?;
        let number = |key: &str| rotation.get(key).and_then(Value::as_f64).unwrap_or(0.0);
        let angles = match rotation.get("axis").and_then(Value::as_str) {
            Some("x") => [number("angle"), 0.0, 0.0],
            Some("z") => [0.0, 0.0, number("angle")],
            Some(_) => [0.0, number("angle"), 0.0],
            None => [number("x"), number("y"), number("z")],
        };
        let mut matrix = rotation_matrix(angles);
        if rotation.get("rescale").and_then(Value::as_bool) == Some(true) {
            for axis in 0..3 {
                let widest = matrix.iter().map(|row| row[axis].abs()).fold(0.0, f64::max);
                for row in &mut matrix {
                    row[axis] /= widest;
                }
            }
        }
        Some(Self {
            origin: vec3(rotation.get("origin")).unwrap_or([8.0; 3]),
            matrix,
        })
    }
}

pub(super) struct Baker<'a> {
    pub(super) sprites: &'a HashMap<String, Sprite>,
    pub(super) atlas: &'a AtlasImage,
}

impl Baker<'_> {
    pub(super) fn model(&self, raw: &RawModel, reference: &ModelRef) -> Vec<ModelQuad> {
        let mut quads = Vec::new();
        for element in raw.elements.iter().flatten() {
            self.element(raw, element, reference, &mut quads);
        }
        if quads.iter().all(|quad| quad.dull) {
            quads.iter_mut().for_each(|quad| quad.dull = false);
        }
        quads
    }

    fn shines(&self, texture: &str, tile: u16, model: &str) -> bool {
        const LIT: [&str; 4] = ["_on", "_lit", "_active", "_emissive"];
        let last = |path: &str| path.rsplit('/').next().map(str::to_owned);
        LIT.iter().any(|end| texture.ends_with(end))
            || last(texture) == last(model)
            || self
                .atlas
                .animations
                .iter()
                .any(|animation| animation.tile == tile)
    }

    fn element(
        &self,
        raw: &RawModel,
        element: &Value,
        reference: &ModelRef,
        quads: &mut Vec<ModelQuad>,
    ) {
        let rotation = rotation_matrix(reference.angles.map(|angle| -f64::from(angle)));
        let uvlock = reference.uvlock;
        let (Some(from), Some(to)) = (vec3(element.get("from")), vec3(element.get("to"))) else {
            return;
        };
        let turn = ElementTurn::parse(element);
        let shade_face = if element.get("shade").and_then(Value::as_bool) == Some(false) {
            Some(UP)
        } else {
            element
                .get("shade_direction_override")
                .and_then(Value::as_str)
                .and_then(face_from_name)
        };
        let emission = element
            .get("light_emission")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(15) as u8;
        for (name, face) in FACE_KEYS.iter().zip(0u8..) {
            let Some(definition) = element.get("faces").and_then(|faces| faces.get(name)) else {
                continue;
            };
            let Some((texture, forced)) = definition
                .get("texture")
                .and_then(Value::as_str)
                .and_then(|texture| resolve_entry(raw, texture))
            else {
                continue;
            };
            let Some(sprite) = self.sprites.get(&normalize_texture(&texture)) else {
                continue;
            };
            let points = box_face_corners(from, to, face).map(|point| {
                let mut point = match &turn {
                    Some(turn) => {
                        let local = std::array::from_fn(|axis| point[axis] - turn.origin[axis]);
                        let turned = transform(&turn.matrix, local);
                        std::array::from_fn(|axis| turned[axis] + turn.origin[axis])
                    }
                    None => point,
                };
                point = transform(&rotation, point.map(|value| value - 8.0));
                point.map(|value| (value + 8.0) / 16.0)
            });
            let normal = quad_normal(&points);
            if normal == [0.0; 3] {
                continue;
            }
            let bounds = definition
                .get("uv")
                .and_then(Value::as_array)
                .filter(|uv| uv.len() == 4)
                .map(|uv| std::array::from_fn(|index| uv[index].as_f64().unwrap_or(0.0)))
                .unwrap_or_else(|| default_uv(from, to, face));
            let quarter_turns = definition
                .get("rotation")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                .rem_euclid(360.0) as usize
                / 90;
            let [u1, v1, u2, v2] = bounds.map(|value| value / 16.0);
            let corner_uv = [[u1, v1], [u1, v2], [u2, v2], [u2, v1]];
            let mut uv: [[f64; 2]; 4] =
                std::array::from_fn(|index| corner_uv[(index + 1 + quarter_turns) % 4]);
            if uvlock && rotation != IDENTITY {
                let lock = uv_lock(rotation, face);
                uv = uv.map(|[u, v]| {
                    let [u, v, _] = transform(&lock, [u - 0.5, v - 0.5, 0.0]);
                    [u + 0.5, v + 0.5]
                });
            }
            let dir = nearest_face(normal);
            let quad = ModelQuad {
                corners: points.map(|point| point.map(|value| value as f32)),
                tile: sprite.tile,
                uv: uv.map(|[u, v]| {
                    [
                        (u * f64::from(sprite.size[0]) / 16.0) as f32,
                        (v * f64::from(sprite.size[1]) / 16.0) as f32,
                    ]
                }),
                shade: FACE_SHADES[shade_face.unwrap_or(dir) as usize],
                dir,
                cull: definition
                    .get("cullface")
                    .and_then(Value::as_str)
                    .and_then(face_from_name)
                    .map_or(NO_FACE, |cull| {
                        nearest_face(transform(&rotation, FACE_NORMALS[cull as usize]))
                    }),
                emission,
                dull: !self.shines(&texture, sprite.tile, &reference.name),
                tint_index: definition
                    .get("tintindex")
                    .and_then(Value::as_i64)
                    .unwrap_or(-1)
                    .clamp(-1, 127) as i8,
                translucent: false,
            };
            quads.push(ModelQuad {
                translucent: forced || self.alphas(&quad).any(|alpha| alpha != 0 && alpha != 255),
                ..quad
            });
        }
    }

    fn alphas(&self, quad: &ModelQuad) -> impl Iterator<Item = u8> {
        let (width, height) = (self.atlas.width as usize, self.atlas.height as usize);
        let (left, top) = self.atlas.mapping().tile_origin(quad.tile);
        let range = |axis: usize, origin: u32, limit: usize| {
            let ends = quad.uv.map(|uv| uv[axis] * 16.0);
            let low = ends.into_iter().fold(f32::MAX, f32::min);
            let high = ends.into_iter().fold(f32::MIN, f32::max);
            let start = origin as usize + (low + 1e-3).max(0.0) as usize;
            let end = origin as usize + (high - 1e-3).ceil().max(0.0) as usize;
            start..end.clamp(start + 1, limit.max(start + 1))
        };
        let columns = range(0, left, width);
        let pixels = &self.atlas.mip_levels[0];
        range(1, top, height)
            .flat_map(move |y| columns.clone().map(move |x| (y * width + x) * 4 + 3))
            .filter_map(|index| pixels.get(index).copied())
    }

    pub(super) fn covers_top(&self, quads: &[ModelQuad]) -> bool {
        let edge = |value: f32| !(1e-3..=0.999).contains(&value);
        quads.iter().any(|quad| {
            quad.dir == UP
                && quad.corners.iter().all(|[x, _, z]| edge(*x) && edge(*z))
                && self.alphas(quad).all(|alpha| alpha == 255)
        })
    }
}

pub(super) fn cube_overlay(quads: &[ModelQuad]) -> Option<u16> {
    let (cube, overlay) = quads.split_at_checked(6)?;
    let flush = |quad: &ModelQuad| {
        let corners = box_face_corners([0.0; 3], [1.0; 3], quad.dir);
        !quad.translucent
            && quad.uv == PLAIN_UV
            && quad.corners == corners.map(|corner| corner.map(|value| value as f32))
    };
    let tile = overlay.first().map_or(0, |quad| quad.tile);
    let plain = (0u8..6).all(|face| cube.iter().any(|quad| quad.dir == face && flush(quad)));
    let wrapped = overlay.iter().all(|quad| {
        flush(quad) && quad.tile == tile && quad.tint_index >= 0 && !matches!(quad.dir, UP | DOWN)
    });
    (plain && wrapped && matches!(overlay.len(), 0 | 4)).then_some(tile)
}

pub(super) fn derive_faces(quads: &[ModelQuad]) -> ([u16; 6], u8) {
    let mut tiles = [0u16; 6];
    let mut tinted = 0;
    let mut top_y = f32::NEG_INFINITY;
    for quad in quads {
        let face = quad.dir as usize;
        if quad.dir == UP {
            let center_y = quad.corners.iter().map(|corner| corner[1]).sum::<f32>();
            if center_y < top_y {
                continue;
            }
            top_y = center_y;
        } else if tiles[face] != 0 {
            continue;
        }
        tiles[face] = quad.tile;
        tinted = tinted & !(1 << face) | u8::from(quad.tint_index >= 0) << face;
    }
    (tiles, tinted)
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
    resolve_entry(model, texture).map(|(name, _)| name)
}

fn resolve_entry(model: &RawModel, texture: &str) -> Option<(String, bool)> {
    let mut current = texture;
    let mut forced = false;
    for _ in 0..10 {
        let Some(key) = current.strip_prefix('#') else {
            return Some((current.to_string(), forced));
        };
        forced |= model.forced_translucent.contains(key);
        current = model.textures.get(key)?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atlas() -> AtlasImage {
        AtlasImage {
            id: 0,
            width: 128,
            height: 128,
            mip_levels: vec![vec![255; 128 * 128 * 4]],
            tile_size: 16,
            cell_size: 32,
            tile_cols: 4,
            pad: 8,
            tile_count: 1,
            white_uv: [0.0; 2],
            source: String::new(),
            texture_count: 0,
            animations: Vec::new(),
            ..AtlasImage::default()
        }
    }

    fn bake(element: Value, angles: [i32; 3], uvlock: bool) -> Vec<ModelQuad> {
        let mut raw = RawModel::default();
        let sprites = HashMap::from([("stone", 7), ("oven_front_on", 9)].map(|(name, tile)| {
            let size = [16, 16];
            (name.to_string(), Sprite { tile, size })
        }));
        for (key, name) in [("all", "stone"), ("front", "oven_front_on")] {
            raw.textures
                .insert(key.to_string(), format!("block/{name}"));
        }
        raw.elements = Some(vec![element]);
        Baker {
            sprites: &sprites,
            atlas: &atlas(),
        }
        .model(
            &raw,
            &ModelRef {
                name: String::new(),
                angles,
                uvlock,
                weight: 1,
            },
        )
    }

    fn block(from: [f64; 3], to: [f64; 3]) -> Value {
        let faces: serde_json::Map<String, Value> = FACE_KEYS
            .iter()
            .map(|key| {
                (
                    key.to_string(),
                    serde_json::json!({ "texture": "#all", "cullface": key }),
                )
            })
            .collect();
        serde_json::json!({ "from": from, "to": to, "faces": faces })
    }

    #[test]
    fn plain_cube_is_recognised_and_uses_vanilla_shades() {
        let quads = bake(block([0.0; 3], [16.0; 3]), [0; 3], false);
        assert_eq!(cube_overlay(&quads), Some(0));
        let turned = bake(block([0.0; 3], [16.0; 3]), [90, 90, 0], false);
        assert_eq!(cube_overlay(&turned), None);
        for quad in quads {
            assert_eq!(quad.dir, quad.cull);
            assert_eq!(quad.shade, FACE_SHADES[quad.dir as usize]);
        }
    }

    #[test]
    fn only_the_lit_texture_of_a_block_shines() {
        let plain = block([0.0; 3], [16.0; 3]);
        let mut oven = plain.clone();
        oven["faces"]["north"]["texture"] = "#front".into();
        let shining = |element: Value| {
            let quads = bake(element, [0; 3], false).into_iter();
            quads.filter(|quad| !quad.dull).count()
        };
        assert_eq!([shining(plain), shining(oven)], [6, 1]);
    }

    #[test]
    fn variant_rotation_turns_faces_like_vanilla() {
        let marked = |face: &str| {
            serde_json::json!({
                "from": [0, 0, 0], "to": [16, 16, 16],
                "faces": { face: { "texture": "#all", "cullface": face } }
            })
        };
        let turned = |face: &str, angles| bake(marked(face), angles, false)[0].cull;
        assert_eq!(turned("north", [90, 0, 0]), DOWN);
        assert_eq!(turned("up", [90, 0, 0]), NORTH);
        assert_eq!(turned("north", [0, 90, 0]), EAST);
        assert_eq!(turned("up", [90, 90, 0]), EAST);
        assert_eq!(turned("up", [0, 0, 90]), EAST);
    }

    #[test]
    fn locked_uv_matches_the_uv_of_the_turned_position() {
        let (from, to) = ([2.0, 0.0, 5.0], [11.0, 7.0, 16.0]);
        for x in [0, 90, 180, 270] {
            for y in [0, 90, 180, 270] {
                for quad in bake(block(from, to), [x, y, 0], true) {
                    let low = |axis: usize| {
                        let values = quad.corners.map(|corner| f64::from(corner[axis]) * 16.0);
                        (
                            values.into_iter().fold(f64::MAX, f64::min),
                            values.into_iter().fold(f64::MIN, f64::max),
                        )
                    };
                    let bounds = [low(0), low(1), low(2)];
                    let from = bounds.map(|(low, _)| low);
                    let to = bounds.map(|(_, high)| high);
                    let [u1, v1, u2, v2] =
                        default_uv(from, to, quad.dir).map(|value| (value / 16.0) as f32);
                    let corners = box_face_corners(from, to, quad.dir)
                        .map(|corner| corner.map(|value| (value / 16.0) as f32));
                    let wanted = [[u1, v2], [u2, v2], [u2, v1], [u1, v1]];
                    for (corner, uv) in quad.corners.iter().zip(quad.uv) {
                        let index = corners
                            .iter()
                            .position(|other| {
                                (0..3).all(|axis| (other[axis] - corner[axis]).abs() < 1e-4)
                            })
                            .expect("corner of the turned box");
                        assert!(
                            (uv[0] - wanted[index][0]).abs() < 1e-4
                                && (uv[1] - wanted[index][1]).abs() < 1e-4,
                            "x={x} y={y} face={} {uv:?} {:?}",
                            quad.dir,
                            wanted[index]
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn cross_element_uses_jar_rotation_uv_shade_and_tint() {
        let quads = bake(
            serde_json::json!({
                "from": [0.8, 0, 8],
                "to": [15.2, 16, 8],
                "rotation": { "origin": [8, 8, 8], "axis": "y", "angle": 45, "rescale": true },
                "shade_direction_override": "up",
                "faces": {
                    "north": { "uv": [0, 0, 16, 16], "texture": "#all" },
                    "south": { "uv": [0, 0, 16, 16], "texture": "#all", "tintindex": 0 }
                }
            }),
            [0; 3],
            false,
        );
        assert_eq!(quads.len(), 2);
        let south = [
            [0.05, 0.0, 0.95],
            [0.95, 0.0, 0.05],
            [0.95, 1.0, 0.05],
            [0.05, 1.0, 0.95],
        ];
        let north = [south[1], south[0], south[3], south[2]];
        for (quad, target) in quads.iter().zip([south, north]) {
            for (corner, target) in quad.corners.iter().zip(target) {
                for axis in 0..3 {
                    assert!((corner[axis] - target[axis]).abs() < 1e-4);
                }
            }
            assert_eq!(quad.tile, 7);
            assert_eq!(quad.shade, 1.0);
            assert_eq!(quad.cull, NO_FACE);
            assert_eq!(quad.uv, PLAIN_UV);
        }
        assert_eq!(quads[0].tint_index, 0);
        assert_eq!(quads[1].tint_index, -1);
    }
}
