use super::*;
use crate::jvm::space::{Grid, UNIT, moved, product, sized};
use crate::zoo::read_look;
use mcseedr_core::{ActorFace, ActorFinish, ActorMesh};

const WHITE: u32 = u32::MAX;
const LEATHER: u32 = 0xffa0_6540;
const WATER_POTION: u32 = 0xff38_5dc6;
const CHARGE: f32 = 25.0;
const PLACES: [&str; 5] = [
    "thirdperson_righthand",
    "thirdperson_lefthand",
    "ground",
    "fixed",
    "head",
];

const USES: [Option<&str>; 6] = [
    None,
    Some("0"),
    Some("14"),
    Some("19"),
    Some("25"),
    Some("loaded"),
];

#[derive(PartialEq)]
pub(crate) struct Prop {
    pub(crate) mesh: Arc<ActorMesh>,
    pub(crate) grid: Grid,
    pub(crate) sheet: [u32; 4],
    pub(crate) finish: ActorFinish,
    pub(crate) tint: u32,
}

fn word<'a>(value: &'a Value, key: &str) -> &'a str {
    let word = value.get(key).and_then(Value::as_str).unwrap_or_default();
    word.strip_prefix("minecraft:").unwrap_or(word)
}

fn list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn least(value: &Value) -> f32 {
    value.as_f64().unwrap_or(0.0) as f32
}

fn shown<'a>(value: &'a Value, place: &str, using: Option<&str>, found: &mut Vec<&'a Value>) {
    let ticks: Option<f32> = using.and_then(|using| using.parse().ok());
    let loaded = using == Some("loaded");
    let property = word(value, "property");
    let next = match word(value, "type") {
        "model" | "special" => {
            found.push(value);
            None
        }
        "composite" => {
            for part in list(value, "models") {
                shown(part, place, using, found);
            }
            None
        }
        "condition" if property == "using_item" && ticks.is_some() => value.get("on_true"),
        "condition" => value.get("on_false"),
        "select" => {
            let state = match property {
                "display_context" => place,
                "charge_type" if loaded => "arrow",
                _ => "",
            };
            let named = |when: &Value| match when {
                Value::Array(names) => names.iter().any(|name| name == state),
                name => name == state,
            };
            let mut cases = list(value, "cases");
            let case = cases.find(|case| case.get("when").is_some_and(named));
            case.and_then(|case| case.get("model"))
                .or_else(|| value.get("fallback"))
        }
        "range_dispatch" => {
            let scale = value.get("scale").map_or(1.0, least);
            let state = match property {
                "use_duration" => ticks.unwrap_or(0.0) * scale,
                "crossbow/pull" => ticks.unwrap_or(0.0) / CHARGE * scale,
                _ => 0.0,
            };
            let start = |entry: &&Value| least(&entry["threshold"]) <= state;
            let entry = list(value, "entries").filter(start).last();
            entry
                .and_then(|entry| entry.get("model"))
                .or_else(|| value.get("fallback"))
        }
        "overrides" => {
            let state = |name: &str| match name {
                "pulling" => f32::from(u8::from(ticks.is_some())),
                "pull" => ticks.unwrap_or(0.0) / value.get("full").map_or(1.0, least),
                "charged" => f32::from(u8::from(loaded)),
                _ => 0.0,
            };
            let fits = |one: &&Value| {
                let asked = one["predicate"].as_object().into_iter().flatten();
                asked
                    .into_iter()
                    .all(|(name, want)| state(name) >= least(want))
            };
            let one = list(value, "overrides").filter(fits).last();
            one.and_then(|one| one.get("model"))
                .or_else(|| value.get("fallback"))
        }
        _ => None,
    };
    if let Some(next) = next {
        shown(next, place, using, found);
    }
}

#[cfg(test)]
pub(super) fn model_shown(tree: &Value, using: Option<&str>) -> String {
    let mut found = Vec::new();
    shown(tree, PLACES[0], using, &mut found);
    normalize_model_ref(word(found[0], "model"))
}

pub(super) fn item_model_names(tree: &Value) -> Vec<String> {
    let mut found = Vec::new();
    for (place, using) in PLACES
        .iter()
        .flat_map(|place| USES.map(|using| (place, using)))
    {
        shown(tree, place, using, &mut found);
    }
    let names = found.into_iter().flat_map(|one| {
        ["model", "base"]
            .into_iter()
            .filter_map(|key| one.get(key)?.as_str().map(normalize_model_ref))
    });
    let mut names: Vec<String> = names.collect();
    names.sort();
    names.dedup();
    names
}

pub(super) fn plain_item_tree(item: &str, file: Option<Value>) -> Value {
    let model =
        |name: &str| serde_json::json!({ "type": "model", "model": format!("item/{name}") });
    let special = |base: &str| {
        serde_json::json!({
            "type": "special",
            "base": format!("item/{base}"),
            "model": { "type": item }
        })
    };
    let overrides = file.and_then(|mut file| file.get_mut("overrides").map(Value::take));
    if let Some(Value::Array(mut overrides)) = overrides {
        for one in &mut overrides {
            let name = one["model"].take();
            one["model"] = serde_json::json!({ "type": "model", "model": name });
        }
        return serde_json::json!({
            "type": "overrides",
            "full": if item == "bow" { 20.0 } else { CHARGE },
            "overrides": overrides,
            "fallback": model(item)
        });
    }
    match item {
        "shield" => special("shield"),
        "trident" => serde_json::json!({
            "type": "select",
            "property": "display_context",
            "cases": [{ "when": ["gui", "ground", "fixed"], "model": model("trident") }],
            "fallback": {
                "type": "condition",
                "property": "using_item",
                "on_false": special("trident_in_hand"),
                "on_true": special("trident_throwing")
            }
        }),
        _ => model(item),
    }
}

fn display(raw: &RawModel, place: &str) -> Grid {
    let left = place.ends_with("lefthand");
    let other = place.replace("left", "right");
    let Some(value) = raw.display.get(place).or_else(|| raw.display.get(&other)) else {
        return moved([-0.5; 3]);
    };
    let side = if left { -1.0 } else { 1.0 };
    let read = |key: &str, usual: f64| vec3(value.get(key)).unwrap_or([usual; 3]);
    let [x, y, z] = read("translation", 0.0).map(|part| part.clamp(-80.0, 80.0) as f32 / 16.0);
    let size = read("scale", 1.0).map(|part| part.clamp(-4.0, 4.0) as f32);
    let [ax, ay, az] = read("rotation", 0.0);
    let back = rotation_matrix([-ax, -ay * side, -az * side]);
    let mut turn = UNIT;
    for (column, cells) in back.iter().enumerate() {
        for (row, cell) in cells.iter().enumerate() {
            turn[column * 4 + row] = *cell as f32;
        }
    }
    let grid = product(&moved([x * side as f32, y, z]), &turn);
    product(&product(&grid, &sized(size)), &moved([-0.5; 3]))
}

impl BlockTextures {
    pub(crate) fn sheet(&self, path: &str) -> Option<[u32; 4]> {
        self.sheets.get(path).copied()
    }

    fn grouped(&self, quads: &[ModelQuad], grid: Grid, tint: impl Fn(i8) -> u32) -> Vec<Prop> {
        let mapping = self.atlas.mapping();
        let mut groups: Vec<((bool, u32), Vec<ActorFace>)> = Vec::new();
        for quad in quads {
            let key = (quad.translucent, tint(quad.tint_index));
            let face = ActorFace {
                part: 0,
                corners: quad.corners,
                uv: quad.uv.map(|[u, v]| mapping.tile_uv_at(quad.tile, u, v)),
            };
            match groups.iter_mut().find(|(known, _)| *known == key) {
                Some((_, faces)) => faces.push(face),
                None => groups.push((key, vec![face])),
            }
        }
        let props = groups.into_iter().map(|((blend, tint), faces)| Prop {
            mesh: Arc::new(ActorMesh { parts: 1, faces }),
            grid,
            sheet: [0, 0, self.atlas.width, self.atlas.height],
            finish: if blend {
                ActorFinish::Blend
            } else {
                ActorFinish::Cutout
            },
            tint,
        });
        props.collect()
    }

    pub(crate) fn block_props(&self, block: &str) -> Vec<Prop> {
        let (name, traits) = read_look(block);
        let Some(model) = self.appearance_state(name, &traits).model else {
            return Vec::new();
        };
        let leafy = name.ends_with("leaves") || name == "vine";
        let [red, green, blue] = if leafy {
            self.foliage_color(0.8, 0.4)
        } else {
            self.grass_color(0.8, 0.4)
        };
        let green = u32::from_be_bytes([255, red, green, blue]);
        let tint = |index: i8| if index < 0 { WHITE } else { green };
        self.grouped(&model.quads, UNIT, tint)
    }

    pub(crate) fn item_props(&self, item: &str, place: &str) -> (Vec<Prop>, Vec<(String, Grid)>) {
        let place = place.to_lowercase().replace("_person_", "person_");
        let place = place.replace("_hand", "hand");
        let (item, using) = match item.split_once('@') {
            Some((item, using)) => (item, Some(using)),
            None => (item, None),
        };
        let (mut props, mut tools) = (Vec::new(), Vec::new());
        let mut found = Vec::new();
        if let Some(tree) = self.items.get(item) {
            shown(tree, &place, using, &mut found);
        }
        for one in found {
            let special = one.get("base").and_then(Value::as_str);
            let name = special.unwrap_or_else(|| word(one, "model"));
            let raw = self.defs.get(&normalize_model_ref(name));
            let Some(raw) = raw.and_then(Option::as_ref) else {
                continue;
            };
            let grid = display(raw, &place);
            if special.is_some() {
                tools.push((word(&one["model"], "type").to_string(), grid));
                continue;
            }
            let whole = ModelRef {
                name: String::new(),
                angles: [0; 3],
                uvlock: false,
                weight: 1,
            };
            let quads = match &raw.elements {
                Some(_) => self.baker().model(raw, &whole),
                None => self.flat_quads(raw),
            };
            let tints: Vec<u32> = list(one, "tints")
                .map(|tint| self.item_tint(tint))
                .collect();
            let old = match item {
                _ if item.starts_with("leather_") => LEATHER,
                _ if item.ends_with("potion") || item == "tipped_arrow" => WATER_POTION,
                _ => WHITE,
            };
            let tint = |index: i8| match (usize::try_from(index), tints.is_empty()) {
                (Ok(0), true) => old,
                (Ok(index), _) => tints.get(index).copied().unwrap_or(WHITE),
                _ => WHITE,
            };
            props.extend(self.grouped(&quads, grid, tint));
        }
        (props, tools)
    }

    fn item_tint(&self, tint: &Value) -> u32 {
        if word(tint, "type") == "grass" {
            let read = |key: &str| tint.get(key).and_then(Value::as_f64).unwrap_or(0.5) as f32;
            let [red, green, blue] = self.grass_color(read("temperature"), read("downfall"));
            return u32::from_be_bytes([255, red, green, blue]);
        }
        let fixed = tint.get("value").or_else(|| tint.get("default"));
        fixed.and_then(Value::as_i64).unwrap_or(-1) as u32 | 0xff00_0000
    }

    fn flat_quads(&self, raw: &RawModel) -> Vec<ModelQuad> {
        const FRONT: f64 = 8.5;
        const BACK: f64 = 7.5;
        let mut quads = Vec::new();
        for layer in 0..5i8 {
            let Some(sprite) = raw
                .textures
                .get(&format!("layer{layer}"))
                .and_then(|texture| {
                    self.sprites
                        .get(&normalize_texture(&resolve_texture(raw, texture)))
                })
            else {
                break;
            };
            let [wide, tall] = sprite.size.map(|side| side as usize);
            let (left, top) = self.atlas.mapping().tile_origin(sprite.tile);
            let full = |x: isize, y: isize| {
                if x < 0 || y < 0 || x >= wide as isize || y >= tall as isize {
                    return false;
                }
                let at = (top as usize + y as usize) * self.atlas.width as usize;
                self.atlas.mip_levels[0][(at + left as usize + x as usize) * 4 + 3] > 0
            };
            let mut push =
                |dir: u8, [x0, y0, x1, y1]: [f64; 4], [z0, z1]: [f64; 2], uv: [f64; 4]| {
                    let (across, down) = (16.0 / wide as f64, 16.0 / tall as f64);
                    let from = [x0 * across, 16.0 - y1 * down, z0];
                    let to = [x1 * across, 16.0 - y0 * down, z1];
                    let [u0, v0, u1, v1] = uv.map(|part| (part / 16.0) as f32);
                    quads.push(ModelQuad {
                        corners: box_face_corners(from, to, dir)
                            .map(|corner| corner.map(|part| (part / 16.0) as f32)),
                        tile: sprite.tile,
                        uv: [[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
                        dir,
                        tint_index: layer,
                        translucent: false,
                        ..ModelQuad::default()
                    });
                };
            let (w, h) = (wide as f64, tall as f64);
            push(SOUTH, [0.0, 0.0, w, h], [BACK, FRONT], [0.0, 0.0, w, h]);
            push(NORTH, [0.0, 0.0, w, h], [BACK, FRONT], [w, 0.0, 0.0, h]);
            for (dir, [dx, dy]) in [
                (UP, [0, -1]),
                (DOWN, [0, 1]),
                (WEST, [-1, 0]),
                (EAST, [1, 0]),
            ] {
                let (lines, cells) = if dx == 0 { (tall, wide) } else { (wide, tall) };
                for line in 0..lines as isize {
                    let at = |cell: isize| if dx == 0 { [cell, line] } else { [line, cell] };
                    let bare = |cell: isize| {
                        let [x, y] = at(cell);
                        full(x, y) && !full(x + dx, y + dy)
                    };
                    let mut start = None;
                    for cell in 0..=cells as isize {
                        match (cell < cells as isize && bare(cell), start) {
                            (true, None) => start = Some(cell),
                            (false, Some(first)) => {
                                let ([x0, y0], [x1, y1]) = (at(first), at(cell - 1));
                                let area = [x0, y0, x1 + 1, y1 + 1].map(|part| part as f64);
                                push(dir, area, [BACK, FRONT], area);
                                start = None;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        quads
    }
}
