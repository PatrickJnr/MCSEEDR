use mcseedr_core::{
    ATLAS_CELL, ATLAS_MIP_LEVELS, ATLAS_PAD, ATLAS_SIZE, ATLAS_TILE_COLS, AtlasAnimation,
    AtlasImage, BlockModel, DetailTexture, ModelOption, ModelQuad, NO_FACE, SHEET_BOTTOM,
    SHEET_TOP, SPECK_FILES, atlas_source_texel,
};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static NEXT_ATLAS_ID: AtomicU64 = AtomicU64::new(1);
use zip::ZipArchive;

pub(crate) const FONT: &str = "textures/font/ascii.png";
const TILE_SIZE: u32 = 16;
const DEFAULT_GRASS_TINT: [u8; 3] = [145, 189, 89];
const DEFAULT_FOLIAGE_TINT: [u8; 3] = [119, 171, 47];
const DEFAULT_DRY_FOLIAGE_TINT: [u8; 3] = [92, 105, 66];

mod assets;
mod block_entities;
mod builder;
mod mip;
mod model;
mod props;
#[cfg(test)]
mod tests;

use assets::*;
use block_entities::*;
use builder::*;
use mip::*;
use model::*;
pub(crate) use props::Prop;
use props::*;

pub(crate) use assets::decode_png_raw;

use crate::mobs::Mobs;
use crate::signs::{LetterSet, Letters, letter_sets, letters};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlockAppearance {
    pub face_tiles: [u16; 6],
    pub plant_tile: u16,
    pub cube: bool,
}

#[derive(Clone, Default)]
pub struct StateAppearance {
    pub face_tiles: [u16; 6],
    pub tinted: u8,
    pub overlay_tile: u16,
    pub plant_tile: u16,
    pub cube: bool,
    pub model: Option<Arc<BlockModel>>,
}

impl StateAppearance {
    fn cube(face_tiles: [u16; 6]) -> Self {
        Self {
            face_tiles,
            tinted: (0..6).fold(0, |mask, face| {
                mask | u8::from(face_tiles[face] == face_tiles[2]) << face
            }),
            cube: true,
            ..Self::default()
        }
    }
}

pub struct BlockTextures {
    pub atlas: AtlasImage,
    appearances: HashMap<String, BlockAppearance>,
    states: HashMap<String, Value>,
    defs: HashMap<String, Option<RawModel>>,
    items: HashMap<String, Value>,
    sheets: HashMap<String, [u32; 4]>,
    pub(crate) mobs: Mobs,
    pub(crate) letters: Letters,
    sprites: HashMap<String, Sprite>,
    state_cache: Mutex<HashMap<String, StateAppearance>>,
    pub source: String,
    pub texture_count: u32,
    pub player_default_wide: Option<Vec<u8>>,
    pub player_default_slim: Option<Vec<u8>>,
    grass_colormap: Option<Vec<[u8; 3]>>,
    foliage_colormap: Option<Vec<[u8; 3]>>,
    dry_foliage_colormap: Option<Vec<[u8; 3]>>,
}

pub(crate) fn is_invisible(block_path: &str) -> bool {
    matches!(
        block_path,
        "barrier" | "light" | "structure_void" | "moving_piston"
    )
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

    pub fn fingerprint(&self) -> u64 {
        let mut sprites: Vec<(&str, u16)> = self
            .sprites
            .iter()
            .map(|(name, sprite)| (name.as_str(), sprite.tile))
            .collect();
        sprites.sort_unstable();
        let mut hasher = DefaultHasher::new();
        sprites.hash(&mut hasher);
        crate::jar_fingerprint(Path::new(&self.source)).hash(&mut hasher);
        hasher.finish()
    }

    pub fn appearance(&self, block_path: &str) -> BlockAppearance {
        self.appearances
            .get(block_path)
            .copied()
            .unwrap_or_default()
    }

    pub fn tile(&self, name: &str) -> Option<u16> {
        self.sprites
            .get(&normalize_texture_name(name))
            .map(|sprite| sprite.tile)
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
            return hit.clone();
        }
        let resolved = self.resolve_state(block_path, &sorted);
        if let Ok(mut cache) = self.state_cache.lock() {
            cache.insert(key, resolved.clone());
        }
        resolved
    }

    fn baker(&self) -> Baker<'_> {
        Baker {
            sprites: &self.sprites,
            atlas: &self.atlas,
        }
    }

    fn bake_state(&self, definition: &Value, properties: &HashMap<&str, &str>) -> BlockModel {
        let baker = self.baker();
        let definition_of = |reference: &ModelRef| {
            self.defs
                .get(&normalize_model_ref(&reference.name))
                .and_then(Option::as_ref)
        };
        let (multipart, references) = state_model_parts(definition, properties);
        let ambient_occlusion = references
            .iter()
            .flatten()
            .find_map(definition_of)
            .is_none_or(|raw| raw.ambient_occlusion != Some(false));
        let parts: Vec<Vec<ModelOption>> = references
            .iter()
            .map(|options| {
                options
                    .iter()
                    .filter_map(|reference| {
                        let raw = definition_of(reference)?;
                        Some((reference.weight, baker.model(raw, reference)))
                    })
                    .collect::<Vec<_>>()
            })
            .filter(|options| !options.is_empty())
            .collect();
        BlockModel {
            quads: parts
                .iter()
                .flat_map(|options| options[0].1.iter().copied())
                .collect(),
            parts: if parts.iter().any(|options| options.len() > 1) {
                parts
            } else {
                Vec::new()
            },
            multipart,
            ambient_occlusion,
        }
    }

    fn resolve_state(&self, block_path: &str, properties: &[(&str, &str)]) -> StateAppearance {
        if matches!(block_path, "end_portal" | "end_gateway")
            || block_path.ends_with("banner")
            || is_invisible(block_path)
        {
            return StateAppearance::default();
        }
        let props: HashMap<&str, &str> = properties.iter().copied().collect();
        if let Some(definition) = self.states.get(block_path) {
            let mut model = self.bake_state(definition, &props);
            append_block_entity(block_path, &props, &self.sprites, &mut model);
            if matches!(block_path, "pink_petals" | "wildflowers") {
                let options = model.parts.iter_mut().flatten();
                let quads = options.flat_map(|(_, quads)| quads).chain(&mut model.quads);
                for quad in quads.filter(|quad| quad.tint_index == 0) {
                    quad.tint_index = -1;
                }
            }
            if let Some(first) = model.quads.first() {
                let (face_tiles, tinted) = derive_faces(&model.quads);
                let overlay = cube_overlay(&model.quads);
                return StateAppearance {
                    face_tiles,
                    tinted,
                    overlay_tile: overlay.unwrap_or(0),
                    plant_tile: if self.baker().covers_top(&model.quads) {
                        0
                    } else {
                        first.tile
                    },
                    cube: overlay.is_some(),
                    model: Some(Arc::new(model)),
                };
            }
            let particle = state_model_parts(definition, &props)
                .1
                .iter()
                .flatten()
                .find_map(|reference| {
                    let raw = self
                        .defs
                        .get(&normalize_model_ref(&reference.name))?
                        .as_ref()?;
                    let texture = resolve_ref(raw, raw.textures.get("particle")?)?;
                    self.tile(&texture)
                });
            if let Some(tile) = particle {
                return StateAppearance::cube([tile; 6]);
            }
        }
        let fallback = self
            .appearances
            .get(block_path)
            .copied()
            .unwrap_or_default();
        if fallback != BlockAppearance::default() {
            return StateAppearance {
                plant_tile: fallback.plant_tile,
                cube: fallback.cube,
                ..StateAppearance::cube(fallback.face_tiles)
            };
        }
        for key in [
            block_path.to_string(),
            format!("{block_path}_side"),
            format!("{block_path}_planks"),
            format!("{block_path}_top"),
        ] {
            if let Some(tile) = self.tile(&key)
                && tile != 0
            {
                return StateAppearance::cube([tile; 6]);
            }
        }
        StateAppearance::cube([0; 6])
    }

    pub fn block_count(&self) -> usize {
        self.appearances.len()
    }

    pub fn tile_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.sprites.keys().cloned().collect();
        names.sort();
        names
    }
}

pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub fn jar_pictures(jar: &Path, wanted: &[&[&str]]) -> Vec<Option<Picture>> {
    let root = Root::open(jar);
    let first = |paths: &&[&str]| {
        let root = root.as_ref()?;
        paths.iter().find_map(|path| {
            let bytes = root.read(&format!("assets/minecraft/textures/{path}.png"))?;
            let (width, height, mut rgba) = decode_png_raw(&bytes)?;
            let height = height.min(width);
            rgba.truncate(width * height * 4);
            Some(Picture {
                width,
                height,
                rgba,
            })
        })
    };
    wanted.iter().map(first).collect()
}

pub fn jar_words(jar: &Path) -> HashMap<String, String> {
    let words = Root::open(jar).and_then(|root| root.read("assets/minecraft/lang/en_us.json"));
    let words = words.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    words.unwrap_or_default()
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
