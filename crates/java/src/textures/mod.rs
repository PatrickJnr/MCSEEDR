use mcseedr_core::{
    AtlasAnimation, AtlasImage, BlockModel, DetailTexture, ENTITY_ATLAS_BASE_Y, ENTITY_ATLAS_SIZE,
    EQUIPMENT_ATLAS_BASE_Y, EQUIPMENT_ATLAS_SIZE, ItemModel, ItemTransform, ModelQuad,
};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::env;
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static NEXT_ATLAS_ID: AtomicU64 = AtomicU64::new(1);
use zip::ZipArchive;

const ATLAS_SIZE: u32 = 4096;
const ATLAS_CELL: u32 = 24;
const ATLAS_PAD: u32 = 4;
const TILE_SIZE: u32 = 16;
const DEFAULT_GRASS_TINT: [u8; 3] = [145, 189, 89];
const DEFAULT_FOLIAGE_TINT: [u8; 3] = [119, 171, 47];
const DEFAULT_DRY_FOLIAGE_TINT: [u8; 3] = [92, 105, 66];

mod assets;
mod builder;
mod entities;
mod legacy;
mod model;
#[cfg(test)]
mod tests;
mod variants;

use assets::*;
use builder::*;
use entities::*;
pub use entities::{entity_texture_path, equipment_texture_path};
pub use legacy::legacy_block_name;
use legacy::legacy_spec;
use model::*;
use variants::*;
pub use variants::{EntityVariantTexture, load_entity_variants};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlockAppearance {
    pub face_tiles: [u16; 6],
    pub plant_tile: u16,
    pub cube: bool,
}

#[derive(Default)]
pub struct StateAppearance {
    pub face_tiles: [u16; 6],
    pub plant_tile: u16,
    pub cube: bool,
    pub model: Option<Arc<BlockModel>>,
}

pub struct BlockTextures {
    pub atlas: AtlasImage,
    appearances: HashMap<String, BlockAppearance>,
    states: HashMap<String, Value>,
    defs: HashMap<String, Option<RawModel>>,
    item_models: HashMap<String, RawModel>,
    item_pull_models: HashMap<String, Vec<(f32, RawModel)>>,
    item_charge_models: HashMap<String, Vec<(u8, RawModel)>>,
    tiles: HashMap<String, u16>,
    state_cache: Mutex<HashMap<String, StateAppearance>>,
    pub source: String,
    pub texture_count: u32,
    pub player_default_wide: Option<Vec<u8>>,
    pub player_default_slim: Option<Vec<u8>>,
    grass_colormap: Option<Vec<[u8; 3]>>,
    foliage_colormap: Option<Vec<[u8; 3]>>,
    dry_foliage_colormap: Option<Vec<[u8; 3]>>,
    legacy: bool,
}

impl BlockTextures {
    pub fn load() -> Option<Arc<Self>> {
        let store = discover_store()?;
        let mut builder = Builder::new(store);
        builder.build()
    }

    pub fn load_from_jars_dir(jars_dir: &Path, version_id: &str) -> Option<Arc<Self>> {
        let path = jars_dir
            .join(version_id)
            .join(format!("client-{version_id}.jar"));
        Self::load_from_client_jar(&path)
    }

    pub fn load_from_client_jar(path: &Path) -> Option<Arc<Self>> {
        let root = Root::open(path)?;
        let has_assets = root
            .read("assets/minecraft/textures/block/grass_block_top.png")
            .is_some()
            || root
                .read("assets/minecraft/textures/blocks/grass_top.png")
                .is_some()
            || root
                .read("assets/minecraft/textures/blocks/stone.png")
                .is_some();
        if !has_assets {
            return None;
        }
        let source = path.display().to_string();
        let store = AssetStore {
            roots: vec![root],
            source,
            model_source: None,
        };
        let mut builder = Builder::new(store);
        builder.build()
    }

    pub fn appearance(&self, block_path: &str) -> BlockAppearance {
        self.appearances
            .get(block_path)
            .copied()
            .unwrap_or_default()
    }

    pub fn tile(&self, name: &str) -> Option<u16> {
        self.tiles.get(&normalize_texture_name(name)).copied()
    }

    pub fn grass_color(&self, temperature: f32, downfall: f32) -> [u8; 3] {
        sample_colormap(self.grass_colormap.as_deref(), temperature, downfall)
            .unwrap_or(DEFAULT_GRASS_TINT)
    }

    pub fn foliage_color(&self, temperature: f32, downfall: f32) -> [u8; 3] {
        sample_colormap(self.foliage_colormap.as_deref(), temperature, downfall)
            .unwrap_or(DEFAULT_FOLIAGE_TINT)
    }

    pub fn dry_foliage_color(&self, temperature: f32, downfall: f32) -> [u8; 3] {
        sample_colormap(self.dry_foliage_colormap.as_deref(), temperature, downfall)
            .unwrap_or(DEFAULT_DRY_FOLIAGE_TINT)
    }

    pub fn appearance_state(
        &self,
        block_path: &str,
        properties: &[(&str, &str)],
    ) -> StateAppearance {
        let mut sorted: Vec<(&str, &str)> = properties.to_vec();
        sorted.sort_unstable_by_key(|(name, _)| *name);
        let key = format!(
            "{}|{}",
            block_path,
            sorted
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
                .join(",")
        );
        if let Ok(cache) = self.state_cache.lock()
            && let Some(hit) = cache.get(&key)
        {
            return StateAppearance {
                face_tiles: hit.face_tiles,
                plant_tile: hit.plant_tile,
                cube: hit.cube,
                model: hit.model.clone(),
            };
        }
        let resolved = self.resolve_state(block_path, &sorted);
        if let Ok(mut cache) = self.state_cache.lock() {
            cache.insert(
                key,
                StateAppearance {
                    face_tiles: resolved.face_tiles,
                    plant_tile: resolved.plant_tile,
                    cube: resolved.cube,
                    model: resolved.model.clone(),
                },
            );
        }
        resolved
    }

    fn resolve_state(&self, block_path: &str, properties: &[(&str, &str)]) -> StateAppearance {
        if matches!(block_path, "end_portal" | "end_gateway") || block_path.ends_with("banner") {
            return StateAppearance::default();
        }
        if block_path == "seagrass"
            && let Some(tile) = self.tiles.get("seagrass")
        {
            return StateAppearance {
                plant_tile: *tile,
                ..Default::default()
            };
        }
        if let Some(definition) = self.states.get(block_path) {
            let props: HashMap<&str, &str> = properties.iter().copied().collect();
            let refs = state_model_refs(
                definition,
                &props,
                matches!(block_path, "fire" | "soul_fire"),
            );
            let mut quads: Vec<ModelQuad> = Vec::new();
            let mut plant_tile = 0u16;
            let mut cross_only = false;
            for model_ref in &refs {
                let normalized = normalize_model_ref(&model_ref.name);
                let Some(Some(raw)) = self.defs.get(&normalized) else {
                    continue;
                };
                if raw.cross && raw.elements.as_ref().is_none_or(Vec::is_empty) {
                    let texture = raw.textures.get("cross").cloned().or_else(|| {
                        raw.textures
                            .iter()
                            .min_by(|left, right| left.0.cmp(right.0))
                            .map(|(_, value)| value.clone())
                    });
                    if let Some(texture) = texture
                        && let Some(tile) = self
                            .tiles
                            .get(&normalize_texture(&resolve_texture(raw, &texture)))
                    {
                        plant_tile = *tile;
                        cross_only = true;
                    }
                    continue;
                }
                let Some(elements) = raw.elements.as_ref() else {
                    continue;
                };
                let translucent = (raw.translucent && !matches!(block_path, "ice" | "frosted_ice"))
                    || is_translucent_block(block_path);
                let marker_start = quads.len();
                for element in elements {
                    append_element_quads(
                        raw,
                        element,
                        &self.tiles,
                        model_ref.x,
                        model_ref.y,
                        model_ref.uvlock,
                        translucent,
                        &mut quads,
                    );
                }
                if let Some((part_index, option, options)) = model_ref.variant {
                    let marker = 0x80
                        | ((options.clamp(1, 4) - 1) << 5)
                        | ((part_index & 7) << 2)
                        | (option & 3);
                    for quad in &mut quads[marker_start..] {
                        quad.anim = marker;
                    }
                }
            }
            if plant_tile != 0 && quads.is_empty() && cross_only {
                return StateAppearance {
                    face_tiles: [0; 6],
                    plant_tile,
                    cube: false,
                    model: None,
                };
            }
            if !quads.is_empty() {
                let face_tiles = derive_face_tiles(&quads);
                let single_full_cube = quads.len() == 6
                    && refs.len() == 1
                    && refs[0].y == 0
                    && refs[0].x == 0
                    && face_tiles.iter().all(|tile| *tile != 0)
                    && !is_translucent_block(block_path)
                    && is_full_cube_definition(&self.defs, &refs[0].name);
                if single_full_cube {
                    return StateAppearance {
                        face_tiles,
                        plant_tile: 0,
                        cube: true,
                        model: None,
                    };
                }
                return StateAppearance {
                    face_tiles,
                    plant_tile: 0,
                    cube: false,
                    model: Some(Arc::new(BlockModel { quads })),
                };
            }
        }
        if let Some(definition) = self.states.get(block_path) {
            let props: HashMap<&str, &str> = properties.iter().copied().collect();
            for model_ref in state_model_refs(definition, &props, false) {
                let normalized = normalize_model_ref(&model_ref.name);
                let Some(Some(raw)) = self.defs.get(&normalized) else {
                    continue;
                };
                for key in ["particle", "texture", "side", "all", "top", "front", "base"] {
                    let Some(texture) = raw.textures.get(key) else {
                        continue;
                    };
                    let resolved = normalize_texture(&resolve_texture(raw, texture));
                    if let Some(tile) = self.tiles.get(&resolved).copied()
                        && tile != 0
                    {
                        if let Some(model) = special_entity_model(
                            block_path,
                            &props,
                            tile,
                            self.atlas.entity_mask[0],
                        ) {
                            return StateAppearance {
                                face_tiles: [tile; 6],
                                plant_tile: 0,
                                cube: false,
                                model: Some(model),
                            };
                        }
                        if let Some(boxes) = special_boxes(block_path, tile) {
                            return StateAppearance {
                                face_tiles: [tile; 6],
                                plant_tile: 0,
                                cube: false,
                                model: Some(synthesize_boxes(&boxes)),
                            };
                        }
                        return StateAppearance {
                            face_tiles: [tile; 6],
                            plant_tile: 0,
                            cube: true,
                            model: None,
                        };
                    }
                }
            }
        }
        let fallback = self
            .appearances
            .get(block_path)
            .copied()
            .unwrap_or_default();
        if fallback != BlockAppearance::default() {
            return StateAppearance {
                face_tiles: fallback.face_tiles,
                plant_tile: fallback.plant_tile,
                cube: fallback.cube,
                model: None,
            };
        }
        for key in [
            block_path.to_string(),
            format!("{block_path}_side"),
            format!("{block_path}_planks"),
            format!("{block_path}_top"),
        ] {
            if let Some(tile) = self.tiles.get(&key).copied()
                && tile != 0
            {
                return StateAppearance {
                    face_tiles: [tile; 6],
                    plant_tile: 0,
                    cube: true,
                    model: None,
                };
            }
        }
        StateAppearance {
            face_tiles: [0; 6],
            plant_tile: 0,
            cube: true,
            model: None,
        }
    }

    pub fn block_count(&self) -> usize {
        if self.legacy {
            return (0u16..=255)
                .filter(|id| self.legacy_appearance(*id, 0).is_some())
                .count();
        }
        self.appearances.len()
    }

    pub fn is_legacy(&self) -> bool {
        self.legacy
    }

    pub fn legacy_appearance(&self, id: u16, meta: u8) -> Option<BlockAppearance> {
        let spec = legacy_spec(id, meta)?;
        if let Some(plant) = spec.plant {
            let tile = self.tile(plant)?;
            return Some(BlockAppearance {
                face_tiles: [0; 6],
                plant_tile: tile,
                cube: false,
            });
        }
        let side = self.tile(spec.side)?;
        let top = if spec.top.is_empty() {
            side
        } else {
            self.tile(spec.top).unwrap_or(side)
        };
        let bottom = if spec.bottom.is_empty() {
            side
        } else {
            self.tile(spec.bottom).unwrap_or(side)
        };
        Some(BlockAppearance {
            face_tiles: [side, side, top, bottom, side, side],
            plant_tile: 0,
            cube: true,
        })
    }

    pub fn item_model(&self, id: &str) -> Option<ItemModel> {
        self.item_model_for_raw(id, None)
    }

    fn item_model_for_raw(&self, id: &str, selected: Option<&RawModel>) -> Option<ItemModel> {
        let item = id.strip_prefix("minecraft:").unwrap_or(id);
        let raw = selected.or_else(|| self.item_models.get(item))?;
        let transform = |key: &str| -> ItemTransform {
            let value = raw.display.get(key);
            let vec = |name: &str, default: [f32; 3]| -> [f32; 3] {
                value
                    .and_then(|entry| entry.get(name))
                    .and_then(|array| array.as_array())
                    .filter(|array| array.len() == 3)
                    .map(|array| {
                        [
                            array[0].as_f64().unwrap_or(default[0] as f64) as f32,
                            array[1].as_f64().unwrap_or(default[1] as f64) as f32,
                            array[2].as_f64().unwrap_or(default[2] as f64) as f32,
                        ]
                    })
                    .unwrap_or(default)
            };
            ItemTransform {
                rotation: vec("rotation", [0.0; 3]),
                translation: vec("translation", [0.0; 3]),
                scale: vec("scale", [1.0; 3]),
            }
        };
        let mut quads = Vec::new();
        if let Some(special) = raw.special.as_deref() {
            append_special_item_quads(raw, special, &self.tiles, &mut quads);
        } else if let Some(elements) = raw.elements.as_ref() {
            for element in elements {
                append_element_quads(raw, element, &self.tiles, 0, 0, false, false, &mut quads);
            }
        }
        let mut bounds_min = [f32::INFINITY; 3];
        let mut bounds_max = [f32::NEG_INFINITY; 3];
        for quad in &quads {
            for corner in quad.corners {
                for axis in 0..3 {
                    bounds_min[axis] = bounds_min[axis].min(corner[axis]);
                    bounds_max[axis] = bounds_max[axis].max(corner[axis]);
                }
            }
        }
        if quads.is_empty() {
            bounds_min = [0.0; 3];
            bounds_max = [1.0; 3];
        }
        let mut fallback_slot = None;
        let mut fallback_tile = None;
        if quads.is_empty() {
            let texture = raw
                .textures
                .get("layer0")
                .map(|value| resolve_texture(raw, value))
                .or_else(|| {
                    raw.textures
                        .values()
                        .next()
                        .map(|value| resolve_texture(raw, value))
                });
            if let Some(texture) = texture {
                let normalized = normalize_texture_name(&texture);
                let bare = normalized
                    .strip_prefix("item/")
                    .unwrap_or(&normalized)
                    .to_string();
                fallback_tile = self
                    .tiles
                    .get(&normalized)
                    .or_else(|| self.tiles.get(&bare))
                    .copied();
                fallback_slot = EQUIPMENT_PATHS
                    .iter()
                    .position(|path| {
                        let path_name = normalize_texture_name(path);
                        path_name.strip_prefix("item/").unwrap_or(&path_name) == bare
                    })
                    .map(|slot| slot as u32);
            }
        }
        Some(ItemModel {
            quads,
            fallback_slot,
            fallback_tile,
            bounds_min,
            bounds_max,
            hand_right: transform("thirdperson_righthand"),
            hand_left: transform("thirdperson_lefthand"),
            ground: transform("ground"),
        })
    }

    pub fn block_models_by_code(&self) -> HashMap<String, BlockModel> {
        let mut names: Vec<&String> = self.states.keys().collect();
        names.sort();
        let props = HashMap::new();
        let mut out = HashMap::new();
        for name in names {
            let Some(definition) = self.states.get(name) else {
                continue;
            };
            let refs = state_model_refs(definition, &props, false);
            let mut quads = Vec::new();
            for model_ref in &refs {
                let normalized = normalize_model_ref(&model_ref.name);
                let Some(Some(raw)) = self.defs.get(&normalized) else {
                    continue;
                };
                let Some(elements) = raw.elements.as_ref() else {
                    continue;
                };
                let translucent = (raw.translucent
                    && !matches!(name.as_str(), "ice" | "frosted_ice"))
                    || is_translucent_block(name);
                for element in elements {
                    append_element_quads(
                        raw,
                        element,
                        &self.tiles,
                        model_ref.x,
                        model_ref.y,
                        model_ref.uvlock,
                        translucent,
                        &mut quads,
                    );
                }
            }
            if !quads.is_empty() {
                out.insert(name.clone(), BlockModel { quads });
            }
        }
        out
    }

    pub fn item_models_by_code(&self) -> HashMap<String, ItemModel> {
        let mut out = HashMap::new();
        for id in self.item_models.keys() {
            if let Some(model) = self.item_model(id) {
                out.insert(id.clone(), model);
            }
        }
        out
    }

    pub fn item_pull_models_by_code(&self) -> HashMap<String, Vec<(f32, ItemModel)>> {
        let mut out = HashMap::new();
        for (id, states) in &self.item_pull_models {
            let models: Vec<(f32, ItemModel)> = states
                .iter()
                .filter_map(|(progress, raw)| {
                    self.item_model_for_raw(id, Some(raw))
                        .map(|model| (*progress, model))
                })
                .collect();
            if !models.is_empty() {
                out.insert(id.clone(), models);
            }
        }
        out
    }

    pub fn item_charge_models_by_code(&self) -> HashMap<String, Vec<(u8, ItemModel)>> {
        let mut out = HashMap::new();
        for (id, states) in &self.item_charge_models {
            let models: Vec<(u8, ItemModel)> = states
                .iter()
                .filter_map(|(kind, raw)| {
                    self.item_model_for_raw(id, Some(raw))
                        .map(|model| (*kind, model))
                })
                .collect();
            if !models.is_empty() {
                out.insert(id.clone(), models);
            }
        }
        out
    }

    pub fn tile_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.tiles.keys().cloned().collect();
        names.sort();
        names
    }
}

fn append_special_item_quads(
    raw: &RawModel,
    special: &str,
    tiles: &HashMap<String, u16>,
    quads: &mut Vec<ModelQuad>,
) {
    let boxes: &[([f64; 3], [f64; 3], [f64; 2])] = match special {
        "shield" => &[
            ([-6.0, -11.0, -2.0], [6.0, 11.0, -1.0], [0.0, 0.0]),
            ([-1.0, -3.0, -1.0], [1.0, 3.0, 5.0], [26.0, 0.0]),
        ],
        "trident" => &[
            ([-0.5, 2.0, -0.5], [0.5, 27.0, 0.5], [0.0, 6.0]),
            ([-1.5, 0.0, -0.5], [1.5, 2.0, 0.5], [4.0, 0.0]),
            ([-2.5, -3.0, -0.5], [-1.5, 1.0, 0.5], [4.0, 3.0]),
            ([-0.5, -4.0, -0.5], [0.5, 0.0, 0.5], [0.0, 0.0]),
            ([1.5, -3.0, -0.5], [2.5, 1.0, 0.5], [4.0, 3.0]),
        ],
        _ => &[],
    };
    let texture_size = 64.0f64;
    let scale = 16.0 / texture_size;
    for (min, max, offset) in boxes {
        let dx = max[0] - min[0];
        let dy = max[1] - min[1];
        let dz = max[2] - min[2];
        let u = offset[0];
        let v = offset[1];
        let face = |x: f64, y: f64, w: f64, h: f64| {
            serde_json::json!({
                "texture": "#tex",
                "uv": [x * scale, y * scale, (x + w) * scale, (y + h) * scale]
            })
        };
        let element = serde_json::json!({
            "from": min,
            "to": max,
            "faces": {
                "up": face(u + dz, v, dx, dz),
                "down": face(u + dz + dx, v, dx, dz),
                "east": face(u, v + dz, dz, dy),
                "north": face(u + dz, v + dz, dx, dy),
                "west": face(u + dz + dx, v + dz, dz, dy),
                "south": face(u + dz + dx + dz, v + dz, dx, dy)
            }
        });
        append_element_quads(raw, &element, tiles, 0, 0, false, false, quads);
    }
}

enum Root {
    Zip(RefCell<ZipArchive<File>>),
    Dir(PathBuf),
}

impl Root {
    fn open(path: &Path) -> Option<Self> {
        if path.is_file() {
            let file = File::open(path).ok()?;
            let archive = ZipArchive::new(file).ok()?;
            Some(Root::Zip(RefCell::new(archive)))
        } else if path.is_dir() {
            Some(Root::Dir(path.to_path_buf()))
        } else {
            None
        }
    }

    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        match self {
            Root::Zip(cell) => {
                let mut archive = cell.borrow_mut();
                let mut file = archive.by_name(rel).ok()?;
                let mut data = Vec::new();
                file.read_to_end(&mut data).ok()?;
                Some(data)
            }
            Root::Dir(dir) => {
                let mut candidates = vec![rel.to_string()];
                if let Some(stripped) = rel.strip_prefix("assets/") {
                    candidates.push(stripped.to_string());
                }
                if let Some(stripped) = rel.strip_prefix("assets/minecraft/") {
                    candidates.push(stripped.to_string());
                }
                for candidate in candidates {
                    let path = dir.join(candidate.replace('/', std::path::MAIN_SEPARATOR_STR));
                    if path.is_file() {
                        return fs::read(path).ok();
                    }
                }
                None
            }
        }
    }

    fn list(&self, prefix: &str) -> Vec<String> {
        match self {
            Root::Zip(cell) => {
                let archive = cell.borrow();
                archive
                    .file_names()
                    .flatten()
                    .filter(|name| name.starts_with(prefix))
                    .map(String::from)
                    .collect()
            }
            Root::Dir(dir) => {
                let mut out = Vec::new();
                let mut bases = vec![(dir.clone(), prefix.to_string())];
                if let Some(stripped) = prefix.strip_prefix("assets/") {
                    bases.push((dir.clone(), stripped.to_string()));
                }
                if let Some(stripped) = prefix.strip_prefix("assets/minecraft/") {
                    bases.push((dir.clone(), stripped.to_string()));
                }
                for (base, sub) in bases {
                    let start = base.join(sub.replace('/', std::path::MAIN_SEPARATOR_STR));
                    collect_files(&start, prefix, &mut out);
                }
                out
            }
        }
    }
}

fn collect_files(path: &Path, prefix: &str, out: &mut Vec<String>) {
    if path.is_file() {
        if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
            out.push(format!("{prefix}{name}"));
        }
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let child = entry.path();
        if child.is_dir() {
            let sub_prefix = format!("{prefix}{}/", entry.file_name().to_string_lossy());
            collect_files(&child, &sub_prefix, out);
        } else if let Some(name) = child.file_name().and_then(|name| name.to_str()) {
            out.push(format!("{prefix}{name}"));
        }
    }
}

impl std::fmt::Debug for BlockTextures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlockTextures")
            .field("source", &self.source)
            .field("tile_count", &self.atlas.tile_count)
            .field("blocks", &self.appearances.len())
            .finish()
    }
}

struct AssetStore {
    roots: Vec<Root>,
    source: String,
    model_source: Option<Root>,
}

fn env_paths(name: &str) -> Vec<PathBuf> {
    let Ok(value) = env::var(name) else {
        return Vec::new();
    };
    value
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn minecraft_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(appdata) = env::var("APPDATA") {
        dirs.push(PathBuf::from(appdata).join(".minecraft"));
    }
    if let Ok(home) = env::var("USERPROFILE") {
        dirs.push(PathBuf::from(home).join(".minecraft"));
    }
    if let Ok(home) = env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".minecraft"));
    }
    dirs
}

fn version_jars(mc_dir: &Path) -> Vec<PathBuf> {
    let mut jars = Vec::new();
    let versions = mc_dir.join("versions");
    let Ok(entries) = fs::read_dir(versions) else {
        return jars;
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort_by(|a, b| {
        let a_name = a.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let b_name = b.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let a_rank = version_rank(a_name);
        let b_rank = version_rank(b_name);
        b_rank.cmp(&a_rank).then_with(|| b_name.cmp(a_name))
    });
    for dir in dirs {
        let Ok(files) = fs::read_dir(&dir) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("jar") {
                jars.push(path);
            }
        }
    }
    jars
}

fn version_rank(name: &str) -> (u8, Vec<u32>) {
    let preferred = if name == "26.3" { 2 } else { 0 };
    let numbers: Vec<u32> = name
        .split(|ch: char| !ch.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u32>().ok())
        .collect();
    (preferred, numbers)
}

fn discover_store() -> Option<AssetStore> {
    let mut overrides: Vec<Root> = Vec::new();
    let mut base: Option<(Root, String)> = None;
    for path in env_paths("MCSEEDR_RESOURCE_PACK") {
        if let Some(root) = Root::open(&path) {
            overrides.push(root);
        }
    }
    for path in env_paths("MCSEEDR_CLIENT_JAR") {
        if let Some(root) = Root::open(&path)
            && root
                .read("assets/minecraft/textures/block/grass_block_top.png")
                .is_some()
        {
            base = Some((root, path.display().to_string()));
            break;
        }
    }
    if base.is_none() {
        for path in env_paths("MCSEEDR_ASSETS") {
            if let Some(root) = Root::open(&path) {
                let has = |name: &str| {
                    root.read(&format!("assets/minecraft/textures/block/{name}.png"))
                        .is_some()
                        || root.read(&format!("textures/block/{name}.png")).is_some()
                        || root.read(&format!("block/{name}.png")).is_some()
                        || root
                            .read(&format!("minecraft/textures/block/{name}.png"))
                            .is_some()
                };
                if has("grass_block_top") {
                    if base.is_none() {
                        base = Some((root, path.display().to_string()));
                    }
                } else {
                    overrides.push(root);
                }
            }
        }
    }
    if base.is_none() {
        for mc_dir in minecraft_dirs() {
            for jar in version_jars(&mc_dir) {
                let Some(root) = Root::open(&jar) else {
                    continue;
                };
                if root
                    .read("assets/minecraft/textures/block/grass_block_top.png")
                    .is_some()
                {
                    base = Some((root, jar.display().to_string()));
                    break;
                }
            }
            if base.is_some() {
                break;
            }
        }
    }
    let (base_root, source) = base?;
    let model_source =
        model_root(&overrides).or_else(|| model_root(std::slice::from_ref(&base_root)));
    let mut roots = overrides;
    roots.push(base_root);
    Some(AssetStore {
        roots,
        source,
        model_source,
    })
}

fn model_root(roots: &[Root]) -> Option<Root> {
    for root in roots {
        if root
            .read("assets/minecraft/blockstates/grass_block.json")
            .is_some()
            || root.read("blockstates/grass_block.json").is_some()
        {
            return Root::open(&match root {
                Root::Dir(dir) => dir.clone(),
                Root::Zip(_) => return None,
            });
        }
    }
    None
}
