use mcseedr_core::{
    AtlasAnimation, AtlasImage, BlockModel, ENTITY_ATLAS_BASE_Y, ENTITY_ATLAS_SIZE, ModelQuad,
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

const ATLAS_SIZE: u32 = 2048;
const ATLAS_CELL: u32 = 24;
const ATLAS_PAD: u32 = 4;
const TILE_SIZE: u32 = 16;
const DEFAULT_GRASS_TINT: [u8; 3] = [145, 189, 89];
const DEFAULT_FOLIAGE_TINT: [u8; 3] = [119, 171, 47];
const SPECIAL_ENTITY_PATHS: [(u32, &str); 20] = [
    (98, "chest/normal.png"),
    (99, "chest/normal_left.png"),
    (100, "chest/normal_right.png"),
    (101, "chest/trapped.png"),
    (102, "chest/trapped_left.png"),
    (103, "chest/trapped_right.png"),
    (104, "chest/ender.png"),
    (105, "chest/copper.png"),
    (106, "chest/copper_left.png"),
    (107, "chest/copper_right.png"),
    (108, "chest/copper_exposed.png"),
    (109, "chest/copper_exposed_left.png"),
    (110, "chest/copper_exposed_right.png"),
    (111, "chest/copper_weathered.png"),
    (112, "chest/copper_weathered_left.png"),
    (113, "chest/copper_weathered_right.png"),
    (114, "chest/copper_oxidized.png"),
    (115, "chest/copper_oxidized_left.png"),
    (116, "chest/copper_oxidized_right.png"),
    (117, "banner/base.png"),
];

const ENTITY_PATHS: [&[&str]; 98] = [
    &[
        "cow/cow.png",
        "cow/temperate_cow.png",
        "cow/cow_temperate.png",
    ],
    &[
        "pig/pig.png",
        "pig/temperate_pig.png",
        "pig/pig_temperate.png",
    ],
    &["sheep/sheep.png"],
    &[
        "chicken.png",
        "chicken/temperate_chicken.png",
        "chicken/chicken_temperate.png",
    ],
    &["creeper/creeper.png"],
    &["zombie/zombie.png"],
    &["skeleton/skeleton.png"],
    &["villager/villager.png", "villager/profession/none.png"],
    &[
        "player/wide/steve.png",
        "player/slim/steve.png",
        "steve.png",
        "player/wide/alex.png",
        "player/slim/alex.png",
    ],
    &["horse/horse_brown.png", "horse/horse_white.png"],
    &["wolf/wolf.png", "wolf/wolf_tame.png", "wolf/wolf_ashen.png"],
    &[
        "cat/black.png",
        "cat/cat_black.png",
        "cat/calico.png",
        "cat/cat_calico.png",
        "cat/ocelot.png",
    ],
    &["enderman/enderman.png"],
    &["spider/spider.png"],
    &["slime/slime.png"],
    &["slime/magmacube.png"],
    &["squid/squid.png"],
    &["squid/glow_squid.png"],
    &[
        "rabbit/rabbit_white.png",
        "rabbit/white.png",
        "rabbit/brown.png",
        "rabbit/rabbit_brown.png",
    ],
    &["fox/fox.png"],
    &["bear/polarbear.png"],
    &["panda/panda.png"],
    &["iron_golem/iron_golem.png"],
    &["snow_golem/snow_golem.png", "snow_golem.png"],
    &["witch/witch.png", "witch.png"],
    &["guardian/guardian.png", "guardian.png"],
    &["axolotl/axolotl_lucy.png"],
    &["bat/bat.png", "bat.png"],
    &["bee/bee.png"],
    &["parrot/parrot_red_blue.png", "parrot/parrot_green.png"],
    &["dolphin/dolphin.png", "dolphin.png"],
    &["turtle/turtle.png", "turtle/big_sea_turtle.png"],
    &["frog/frog_temperate.png", "frog/temperate_frog.png"],
    &["goat/goat.png"],
    &["camel/camel.png"],
    &["armadillo/armadillo.png", "armadillo.png"],
    &[
        "wandering_trader/wandering_trader.png",
        "wandering_trader.png",
    ],
    &["illager/pillager.png"],
    &["illager/vindicator.png"],
    &["illager/evoker.png"],
    &["illager/ravager.png"],
    &["blaze/blaze.png", "blaze.png"],
    &["ghast/ghast.png"],
    &["skeleton/wither_skeleton.png"],
    &["piglin/piglin.png"],
    &["hoglin/hoglin.png"],
    &["strider/strider.png"],
    &["shulker/shulker_white.png", "shulker/shulker.png"],
    &["phantom/phantom.png", "phantom.png"],
    &["zombie/drowned.png"],
    &["zombie/husk.png"],
    &["skeleton/stray.png"],
    &["silverfish/silverfish.png", "silverfish.png"],
    &["endermite/endermite.png", "endermite.png"],
    &["wither/wither.png"],
    &["fish/cod.png"],
    &["fish/salmon.png"],
    &["fish/tropical_a.png", "fish/tropical_b.png"],
    &["fish/pufferfish.png"],
    &["tadpole/tadpole.png"],
    &["allay/allay.png"],
    &["illager/vex.png", "illager/vex_charging.png"],
    &["warden/warden.png"],
    &[
        "guardian/guardian_elder.png",
        "guardian_elder.png",
        "guardian/elder.png",
    ],
    &["enderdragon/dragon.png", "ender_dragon.png"],
    &[
        "llama/creamy.png",
        "llama/white.png",
        "llama/brown.png",
        "llama/llama_creamy.png",
        "llama/llama_white.png",
        "llama/llama_brown.png",
    ],
    &[
        "equipment/llama_body/trader_llama.png",
        "llama/trader_llama.png",
        "llama/creamy.png",
    ],
    &["horse/donkey.png"],
    &["horse/mule.png"],
    &[
        "cow/red_mooshroom.png",
        "cow/mushroom.png",
        "cow/brown_mooshroom.png",
        "cow/mooshroom_red.png",
        "cow/mooshroom_brown.png",
    ],
    &["cat/ocelot.png"],
    &["sniffer/sniffer.png"],
    &["horse/horse_skeleton.png"],
    &["horse/horse_zombie.png"],
    &[
        "zombie_villager/zombie_villager.png",
        "zombie/zombie_villager.png",
        "zombie_villager.png",
    ],
    &["villager/profession/armorer.png"],
    &["villager/profession/butcher.png"],
    &["villager/profession/cartographer.png"],
    &["villager/profession/cleric.png"],
    &["villager/profession/farmer.png"],
    &["villager/profession/fisherman.png"],
    &["villager/profession/fletcher.png"],
    &["villager/profession/leatherworker.png"],
    &["villager/profession/librarian.png"],
    &["villager/profession/mason.png"],
    &["villager/profession/nitwit.png"],
    &["villager/profession/shepherd.png"],
    &["villager/profession/toolsmith.png"],
    &["villager/profession/weaponsmith.png"],
    &["skeleton/bogged.png"],
    &["skeleton/parched.png"],
    &["breeze/breeze.png"],
    &["creaking/creaking.png"],
    &["ghast/happy_ghast.png"],
    &["copper_golem/copper_golem.png"],
    &["nautilus/nautilus.png"],
    &["camel/camel_husk.png"],
    &["sulfur_cube/sulfur_cube_outer.png"],
];

#[derive(Clone, Debug)]
pub struct EntityVariantTexture {
    pub kind: &'static str,
    pub label: String,
    pub pixels: Vec<u8>,
    pub tall: bool,
}

const RABBIT_VARIANT_PATHS: [(&str, &[&str]); 8] = [
    ("black", &["rabbit/rabbit_black.png", "rabbit/black.png"]),
    ("brown", &["rabbit/rabbit_brown.png", "rabbit/brown.png"]),
    ("gold", &["rabbit/rabbit_gold.png", "rabbit/gold.png"]),
    ("salt", &["rabbit/rabbit_salt.png", "rabbit/salt.png"]),
    ("toast", &["rabbit/rabbit_toast.png", "rabbit/toast.png"]),
    ("white", &["rabbit/rabbit_white.png", "rabbit/white.png"]),
    (
        "white_splotched",
        &[
            "rabbit/rabbit_white_splotched.png",
            "rabbit/white_splotched.png",
        ],
    ),
    (
        "caerbannog",
        &["rabbit/rabbit_caerbannog.png", "rabbit/caerbannog.png"],
    ),
];

const VILLAGER_PROFESSIONS: [&str; 14] = [
    "armorer",
    "butcher",
    "cartographer",
    "cleric",
    "farmer",
    "fisherman",
    "fletcher",
    "leatherworker",
    "librarian",
    "mason",
    "nitwit",
    "shepherd",
    "toolsmith",
    "weaponsmith",
];

const CAREER_LEVELS: [&str; 5] = ["stone", "iron", "gold", "emerald", "diamond"];

fn variant_png(root: &Root, rel: &str, target: usize) -> Option<(Vec<u8>, u32, u32)> {
    let rels = [
        format!("assets/minecraft/textures/entity/{rel}"),
        format!("textures/entity/{rel}"),
        format!("entity/{rel}"),
    ];
    rels.iter()
        .find_map(|path| root.read(path))
        .and_then(|bytes| decode_png_fit(&bytes, target))
}

fn composite_overlay(base: &[u8], overlay: &[u8]) -> Vec<u8> {
    let mut out = base.to_vec();
    for (dst, src) in out
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(overlay.as_chunks::<4>().0)
    {
        let alpha = src[3] as u32;
        if alpha == 0 {
            continue;
        }
        if alpha == 255 {
            *dst = *src;
        } else {
            let inv = 255 - alpha;
            for channel in 0..3 {
                dst[channel] =
                    ((src[channel] as u32 * alpha + dst[channel] as u32 * inv) / 255) as u8;
            }
            dst[3] = 255;
        }
    }
    out
}

fn variant_from_read(
    root: &Root,
    kind: &'static str,
    label: String,
    rels: &[&str],
) -> EntityVariantTexture {
    let loaded = rels.iter().find_map(|rel| variant_png(root, rel, 64));
    match loaded {
        Some((pixels, _, height)) => EntityVariantTexture {
            kind,
            label,
            pixels,
            tall: height > 32,
        },
        None => EntityVariantTexture {
            kind,
            label,
            pixels: Vec::new(),
            tall: false,
        },
    }
}

fn tropical_composite(
    base: &[u8],
    pattern: Option<&[u8]>,
    base_tint: [u8; 3],
    pattern_tint: [u8; 3],
) -> Vec<u8> {
    let mut out = vec![0u8; base.len()];
    for (index, pixel) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let offset = index * 4;
        let shape = &base[offset..offset + 4];
        let pattern_pixel = pattern.and_then(|pixels| pixels.get(offset..offset + 4));
        let (gray, tint) = if let Some(pattern_pixel) = pattern_pixel
            && pattern_pixel[3] > 0
        {
            (pattern_pixel[0] as u32, pattern_tint)
        } else if shape[3] > 0 {
            (shape[0] as u32, base_tint)
        } else {
            continue;
        };
        for channel in 0..3 {
            pixel[channel] = ((gray * tint[channel] as u32) / 255) as u8;
        }
        pixel[3] = 255;
    }
    out
}

pub fn load_entity_variants(path: &Path) -> Vec<EntityVariantTexture> {
    let Some(root) = Root::open(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (label, rels) in RABBIT_VARIANT_PATHS {
        out.push(variant_from_read(
            &root,
            "rabbit",
            format!("rabbit:{label}"),
            rels,
        ));
    }
    let fish_shapes: [(&str, &str, [u8; 3], [u8; 3]); 2] = [
        ("a", "fish/tropical_a.png", [235, 130, 45], [245, 245, 245]),
        ("b", "fish/tropical_b.png", [60, 125, 220], [245, 215, 70]),
    ];
    for (shape_label, shape_path, base_tint, pattern_tint) in fish_shapes {
        let shape = variant_png(&root, shape_path, 64).map(|(pixels, _, _)| pixels);
        let base_label = format!("tropical_fish:{shape_label}");
        match &shape {
            Some(shape) => out.push(EntityVariantTexture {
                kind: "tropical_fish",
                label: base_label,
                pixels: tropical_composite(shape, None, base_tint, pattern_tint),
                tall: false,
            }),
            None => out.push(EntityVariantTexture {
                kind: "tropical_fish",
                label: base_label,
                pixels: Vec::new(),
                tall: false,
            }),
        }
        for pattern in 1..=6 {
            let rel = format!("fish/tropical_{shape_label}_pattern_{pattern}.png");
            let pattern_pixels = variant_png(&root, &rel, 64).map(|(pixels, _, _)| pixels);
            let label = format!("tropical_fish:{shape_label}_pattern_{pattern}");
            match (&shape, &pattern_pixels) {
                (Some(shape), Some(pattern)) => out.push(EntityVariantTexture {
                    kind: "tropical_fish",
                    label,
                    pixels: tropical_composite(shape, Some(pattern), base_tint, pattern_tint),
                    tall: false,
                }),
                _ => out.push(EntityVariantTexture {
                    kind: "tropical_fish",
                    label,
                    pixels: Vec::new(),
                    tall: false,
                }),
            }
        }
    }
    let base_villager = variant_png(&root, "villager/villager.png", 64)
        .or_else(|| variant_png(&root, "villager/profession/none.png", 64))
        .map(|(pixels, _, _)| pixels);
    for profession in VILLAGER_PROFESSIONS {
        let overlay = variant_png(&root, &format!("villager/profession/{profession}.png"), 64)
            .map(|(pixels, _, _)| pixels);
        let label = format!("villager:{profession}");
        let pixels = match (&base_villager, &overlay) {
            (Some(base), Some(overlay)) => composite_overlay(base, overlay),
            _ => Vec::new(),
        };
        out.push(EntityVariantTexture {
            kind: "villager",
            label,
            pixels,
            tall: false,
        });
    }
    for level in CAREER_LEVELS {
        let overlay = variant_png(&root, &format!("villager/profession_level/{level}.png"), 64)
            .map(|(pixels, _, _)| pixels);
        let label = format!("career:{level}");
        let pixels = match (&base_villager, &overlay) {
            (Some(base), Some(overlay)) => composite_overlay(base, overlay),
            _ => Vec::new(),
        };
        out.push(EntityVariantTexture {
            kind: "villager",
            label,
            pixels,
            tall: false,
        });
    }
    out
}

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
    tiles: HashMap<String, u16>,
    state_cache: Mutex<HashMap<String, StateAppearance>>,
    pub source: String,
    pub texture_count: u32,
    grass_colormap: Option<Vec<[u8; 3]>>,
    foliage_colormap: Option<Vec<[u8; 3]>>,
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
            let refs = state_model_refs(definition, &props);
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
                let translucent = raw.translucent || is_translucent_block(block_path);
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
            for model_ref in state_model_refs(definition, &props) {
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
                        if let Some(model) =
                            special_entity_model(block_path, &props, tile, self.atlas.entity_mask)
                        {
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

    pub fn tile_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.tiles.keys().cloned().collect();
        names.sort();
        names
    }
}

pub fn legacy_block_name(id: u16) -> Option<&'static str> {
    legacy_spec(id, 0).map(|spec| spec.name)
}

struct LegacySpec {
    name: &'static str,
    side: &'static str,
    top: &'static str,
    bottom: &'static str,
    plant: Option<&'static str>,
}

const LEGACY_WOOL: [&str; 16] = [
    "wool_colored_white",
    "wool_colored_orange",
    "wool_colored_magenta",
    "wool_colored_light_blue",
    "wool_colored_yellow",
    "wool_colored_lime",
    "wool_colored_pink",
    "wool_colored_gray",
    "wool_colored_silver",
    "wool_colored_cyan",
    "wool_colored_purple",
    "wool_colored_blue",
    "wool_colored_brown",
    "wool_colored_green",
    "wool_colored_red",
    "wool_colored_black",
];

const LEGACY_GLASS: [&str; 16] = [
    "glass_white",
    "glass_orange",
    "glass_magenta",
    "glass_light_blue",
    "glass_yellow",
    "glass_lime",
    "glass_pink",
    "glass_gray",
    "glass_silver",
    "glass_cyan",
    "glass_purple",
    "glass_blue",
    "glass_brown",
    "glass_green",
    "glass_red",
    "glass_black",
];

const LEGACY_STAINED_CLAY: [&str; 16] = [
    "hardened_clay_stained_white",
    "hardened_clay_stained_orange",
    "hardened_clay_stained_magenta",
    "hardened_clay_stained_light_blue",
    "hardened_clay_stained_yellow",
    "hardened_clay_stained_lime",
    "hardened_clay_stained_pink",
    "hardened_clay_stained_gray",
    "hardened_clay_stained_silver",
    "hardened_clay_stained_cyan",
    "hardened_clay_stained_purple",
    "hardened_clay_stained_blue",
    "hardened_clay_stained_brown",
    "hardened_clay_stained_green",
    "hardened_clay_stained_red",
    "hardened_clay_stained_black",
];

const LEGACY_CONCRETE: [&str; 16] = [
    "concrete_white",
    "concrete_orange",
    "concrete_magenta",
    "concrete_light_blue",
    "concrete_yellow",
    "concrete_lime",
    "concrete_pink",
    "concrete_gray",
    "concrete_silver",
    "concrete_cyan",
    "concrete_purple",
    "concrete_blue",
    "concrete_brown",
    "concrete_green",
    "concrete_red",
    "concrete_black",
];

const LEGACY_CONCRETE_POWDER: [&str; 16] = [
    "concrete_powder_white",
    "concrete_powder_orange",
    "concrete_powder_magenta",
    "concrete_powder_light_blue",
    "concrete_powder_yellow",
    "concrete_powder_lime",
    "concrete_powder_pink",
    "concrete_powder_gray",
    "concrete_powder_silver",
    "concrete_powder_cyan",
    "concrete_powder_purple",
    "concrete_powder_blue",
    "concrete_powder_brown",
    "concrete_powder_green",
    "concrete_powder_red",
    "concrete_powder_black",
];

const LEGACY_SHULKER: [&str; 16] = [
    "shulker_top_white",
    "shulker_top_orange",
    "shulker_top_magenta",
    "shulker_top_light_blue",
    "shulker_top_yellow",
    "shulker_top_lime",
    "shulker_top_pink",
    "shulker_top_gray",
    "shulker_top_silver",
    "shulker_top_cyan",
    "shulker_top_purple",
    "shulker_top_blue",
    "shulker_top_brown",
    "shulker_top_green",
    "shulker_top_red",
    "shulker_top_black",
];

const LEGACY_GLAZED: [&str; 16] = [
    "glazed_terracotta_white",
    "glazed_terracotta_orange",
    "glazed_terracotta_magenta",
    "glazed_terracotta_light_blue",
    "glazed_terracotta_yellow",
    "glazed_terracotta_lime",
    "glazed_terracotta_pink",
    "glazed_terracotta_gray",
    "glazed_terracotta_silver",
    "glazed_terracotta_cyan",
    "glazed_terracotta_purple",
    "glazed_terracotta_blue",
    "glazed_terracotta_brown",
    "glazed_terracotta_green",
    "glazed_terracotta_red",
    "glazed_terracotta_black",
];

const LEGACY_PLANKS: [&str; 6] = [
    "planks_oak",
    "planks_spruce",
    "planks_birch",
    "planks_jungle",
    "planks_acacia",
    "planks_big_oak",
];

const LEGACY_LEAVES: [&str; 4] = [
    "leaves_oak",
    "leaves_spruce",
    "leaves_birch",
    "leaves_jungle",
];

fn legacy_cube(
    name: &'static str,
    side: &'static str,
    top: &'static str,
    bottom: &'static str,
) -> LegacySpec {
    LegacySpec {
        name,
        side,
        top,
        bottom,
        plant: None,
    }
}

fn legacy_plant(name: &'static str, texture: &'static str) -> LegacySpec {
    LegacySpec {
        name,
        side: "",
        top: "",
        bottom: "",
        plant: Some(texture),
    }
}

fn legacy_slab_texture(meta: u8) -> &'static str {
    match meta & 7 {
        1 => "sandstone_normal",
        2 => "planks_oak",
        3 => "cobblestone",
        4 => "brick",
        5 => "stonebrick",
        6 => "nether_brick",
        7 => "quartz_block_side",
        _ => "stone_slab_side",
    }
}

fn legacy_spec(id: u16, meta: u8) -> Option<LegacySpec> {
    let color = (meta & 15) as usize;
    let spec = match id {
        1 => {
            let texture = match meta & 7 {
                1 => "stone_granite",
                2 => "stone_granite_smooth",
                3 => "stone_diorite",
                4 => "stone_diorite_smooth",
                5 => "stone_andesite",
                6 => "stone_andesite_smooth",
                _ => "stone",
            };
            legacy_cube("stone", texture, texture, texture)
        }
        2 => legacy_cube("grass_block", "grass_side", "grass_top", "dirt"),
        3 => legacy_cube("dirt", "dirt", "dirt", "dirt"),
        4 => legacy_cube("cobblestone", "cobblestone", "cobblestone", "cobblestone"),
        5 => {
            let texture = LEGACY_PLANKS[(meta & 7).min(5) as usize];
            legacy_cube("oak_planks", texture, texture, texture)
        }
        7 => legacy_cube("bedrock", "bedrock", "bedrock", "bedrock"),
        8 | 9 => legacy_cube("water", "water_still", "water_still", "water_still"),
        10 | 11 => legacy_cube("lava", "lava_still", "lava_still", "lava_still"),
        12 => {
            let texture = if meta == 1 { "red_sand" } else { "sand" };
            legacy_cube("sand", texture, texture, texture)
        }
        13 => legacy_cube("gravel", "gravel", "gravel", "gravel"),
        14 => legacy_cube("gold_ore", "gold_ore", "gold_ore", "gold_ore"),
        15 => legacy_cube("iron_ore", "iron_ore", "iron_ore", "iron_ore"),
        16 => legacy_cube("coal_ore", "coal_ore", "coal_ore", "coal_ore"),
        17 => {
            let (texture, top) = match meta & 3 {
                1 => ("log_spruce", "log_spruce_top"),
                2 => ("log_birch", "log_birch_top"),
                3 => ("log_jungle", "log_jungle_top"),
                _ => ("log_oak", "log_oak_top"),
            };
            legacy_cube("oak_log", texture, top, texture)
        }
        18 => {
            let texture = LEGACY_LEAVES[(meta & 3) as usize];
            legacy_cube("oak_leaves", texture, texture, texture)
        }
        20 => legacy_cube("glass", "glass", "glass", "glass"),
        21 => legacy_cube("lapis_ore", "lapis_ore", "lapis_ore", "lapis_ore"),
        22 => legacy_cube("lapis_block", "lapis_block", "lapis_block", "lapis_block"),
        24 => {
            let (side, top) = match meta & 3 {
                1 => ("sandstone_carved", "sandstone_top"),
                2 => ("sandstone_smooth", "sandstone_top"),
                _ => ("sandstone_normal", "sandstone_top"),
            };
            legacy_cube("sandstone", side, top, "sandstone_bottom")
        }
        31 => match meta & 3 {
            0 => legacy_plant("dead_bush", "deadbush"),
            2 => legacy_plant("fern", "fern"),
            _ => legacy_plant("short_grass", "tallgrass"),
        },
        35 => {
            let texture = LEGACY_WOOL[color];
            legacy_cube("white_wool", texture, texture, texture)
        }
        37 => legacy_plant("dandelion", "flower_dandelion"),
        38 => legacy_plant("poppy", "flower_rose"),
        39 => legacy_plant("brown_mushroom", "mushroom_brown"),
        40 => legacy_plant("red_mushroom", "mushroom_red"),
        41 => legacy_cube("gold_block", "gold_block", "gold_block", "gold_block"),
        42 => legacy_cube("iron_block", "iron_block", "iron_block", "iron_block"),
        43 | 44 => {
            let texture = legacy_slab_texture(meta);
            legacy_cube("stone_slab", texture, "stone_slab_top", "stone_slab_top")
        }
        45 => legacy_cube("bricks", "brick", "brick", "brick"),
        46 => legacy_cube("tnt", "tnt_side", "tnt_top", "tnt_bottom"),
        47 => legacy_cube("bookshelf", "bookshelf", "planks_oak", "planks_oak"),
        48 => legacy_cube(
            "mossy_cobblestone",
            "cobblestone_mossy",
            "cobblestone_mossy",
            "cobblestone_mossy",
        ),
        49 => legacy_cube("obsidian", "obsidian", "obsidian", "obsidian"),
        50 => legacy_plant("torch", "torch_on"),
        51 => legacy_plant("fire", "fire_layer_0"),
        52 => legacy_cube("spawner", "mob_spawner", "mob_spawner", "mob_spawner"),
        56 => legacy_cube("diamond_ore", "diamond_ore", "diamond_ore", "diamond_ore"),
        57 => legacy_cube(
            "diamond_block",
            "diamond_block",
            "diamond_block",
            "diamond_block",
        ),
        58 => legacy_cube(
            "crafting_table",
            "crafting_table_side",
            "crafting_table_top",
            "planks_oak",
        ),
        59 => legacy_plant("wheat", "wheat_stage_7"),
        60 => legacy_cube("farmland", "dirt", "farmland_dry", "dirt"),
        61 => legacy_cube("furnace", "furnace_side", "furnace_top", "furnace_top"),
        62 => legacy_cube("furnace", "furnace_side", "furnace_top", "furnace_top"),
        65 => legacy_plant("ladder", "ladder"),
        66 => legacy_plant("rail", "rail_normal"),
        73 => legacy_cube(
            "redstone_ore",
            "redstone_ore",
            "redstone_ore",
            "redstone_ore",
        ),
        78 => legacy_cube("snow", "snow", "snow", "snow"),
        79 => legacy_cube("ice", "ice", "ice", "ice"),
        80 => legacy_cube("snow_block", "snow", "snow", "snow"),
        81 => legacy_cube("cactus", "cactus_side", "cactus_top", "cactus_bottom"),
        82 => legacy_cube("clay", "clay", "clay", "clay"),
        83 => legacy_plant("sugar_cane", "reeds"),
        86 => legacy_cube("pumpkin", "pumpkin_side", "pumpkin_top", "pumpkin_top"),
        87 => legacy_cube("netherrack", "netherrack", "netherrack", "netherrack"),
        88 => legacy_cube("soul_sand", "soul_sand", "soul_sand", "soul_sand"),
        89 => legacy_cube("glowstone", "glowstone", "glowstone", "glowstone"),
        91 => legacy_cube(
            "jack_o_lantern",
            "pumpkin_face_on",
            "pumpkin_top",
            "pumpkin_top",
        ),
        95 => {
            let texture = LEGACY_GLASS[color];
            legacy_cube("white_stained_glass", texture, texture, texture)
        }
        96 => legacy_cube("oak_trapdoor", "trapdoor", "trapdoor", "trapdoor"),
        97 => {
            let texture = match meta & 3 {
                1 => "cobblestone",
                2 => "stonebrick",
                _ => "stone",
            };
            legacy_cube("spawner", texture, texture, texture)
        }
        98 => {
            let texture = match meta & 3 {
                1 => "stonebrick_mossy",
                2 => "stonebrick_cracked",
                3 => "stonebrick_carved",
                _ => "stonebrick",
            };
            legacy_cube("stone_bricks", texture, texture, texture)
        }
        103 => legacy_cube("melon", "melon_side", "melon_top", "melon_top"),
        106 => legacy_plant("vine", "vine"),
        110 => legacy_cube("mycelium", "mycelium_side", "mycelium_top", "dirt"),
        111 => legacy_plant("lily_pad", "waterlily"),
        112 => legacy_cube(
            "nether_bricks",
            "nether_brick",
            "nether_brick",
            "nether_brick",
        ),
        115 => legacy_plant("nether_wart", "nether_wart_stage_2"),
        116 => legacy_cube(
            "enchanting_table",
            "enchanting_table_side",
            "enchanting_table_top",
            "enchanting_table_bottom",
        ),
        120 => legacy_cube(
            "end_portal_frame",
            "endframe_side",
            "endframe_top",
            "end_stone",
        ),
        121 => legacy_cube("end_stone", "end_stone", "end_stone", "end_stone"),
        129 => legacy_cube("emerald_ore", "emerald_ore", "emerald_ore", "emerald_ore"),
        133 => legacy_cube(
            "emerald_block",
            "emerald_block",
            "emerald_block",
            "emerald_block",
        ),
        137 => legacy_cube(
            "command_block",
            "command_block",
            "command_block",
            "command_block",
        ),
        138 => legacy_cube("beacon", "beacon", "beacon", "beacon"),
        145 => legacy_cube("anvil", "anvil_base", "anvil_top_damaged_0", "anvil_base"),
        152 => legacy_cube(
            "redstone_block",
            "redstone_block",
            "redstone_block",
            "redstone_block",
        ),
        155 => legacy_cube(
            "quartz_block",
            "quartz_block_side",
            "quartz_block_top",
            "quartz_block_bottom",
        ),
        159 => {
            let texture = LEGACY_STAINED_CLAY[color];
            legacy_cube("white_terracotta", texture, texture, texture)
        }
        161 => {
            let texture = if meta & 1 == 0 {
                "leaves_acacia"
            } else {
                "leaves_big_oak"
            };
            legacy_cube("acacia_leaves", texture, texture, texture)
        }
        162 => {
            let texture = if meta & 1 == 0 {
                "log_acacia"
            } else {
                "log_big_oak"
            };
            legacy_cube("acacia_log", texture, "log_acacia_top", texture)
        }
        165 => legacy_cube("slime_block", "slime", "slime", "slime"),
        168 => legacy_cube(
            "prismarine",
            "prismarine_rough",
            "prismarine_rough",
            "prismarine_rough",
        ),
        169 => legacy_cube("sea_lantern", "sea_lantern", "sea_lantern", "sea_lantern"),
        170 => legacy_cube(
            "hay_block",
            "hay_block_side",
            "hay_block_top",
            "hay_block_top",
        ),
        171 => {
            let texture = LEGACY_WOOL[color];
            legacy_cube("white_carpet", texture, texture, texture)
        }
        172 => legacy_cube(
            "terracotta",
            "hardened_clay",
            "hardened_clay",
            "hardened_clay",
        ),
        173 => legacy_cube("coal_block", "coal_block", "coal_block", "coal_block"),
        174 => legacy_cube("packed_ice", "ice_packed", "ice_packed", "ice_packed"),
        175 => match meta & 7 {
            0 => legacy_plant("sunflower", "double_plant_sunflower_front"),
            1 => legacy_plant("lilac", "double_plant_syringa_top"),
            2 => legacy_plant("tall_grass", "double_plant_grass_top"),
            3 => legacy_plant("large_fern", "double_plant_fern_top"),
            4 => legacy_plant("rose_bush", "double_plant_rose_top"),
            5 => legacy_plant("peony", "double_plant_paeonia_top"),
            _ => legacy_plant("sunflower", "double_plant_sunflower_front"),
        },
        178 => legacy_cube(
            "daylight_detector",
            "daylight_detector_side",
            "daylight_detector_top",
            "daylight_detector_side",
        ),
        179 => {
            let (side, top) = match meta & 3 {
                1 => ("red_sandstone_carved", "red_sandstone_top"),
                2 => ("red_sandstone_smooth", "red_sandstone_top"),
                _ => ("red_sandstone_normal", "red_sandstone_top"),
            };
            legacy_cube("red_sandstone", side, top, "red_sandstone_bottom")
        }
        199 => legacy_cube(
            "chorus_plant",
            "chorus_plant",
            "chorus_plant",
            "chorus_plant",
        ),
        200 => legacy_cube(
            "chorus_flower",
            "chorus_flower",
            "chorus_flower",
            "chorus_flower",
        ),
        201 => legacy_cube(
            "purpur_block",
            "purpur_block",
            "purpur_block",
            "purpur_block",
        ),
        202 => legacy_cube(
            "purpur_pillar",
            "purpur_pillar",
            "purpur_pillar_top",
            "purpur_pillar_top",
        ),
        206 => legacy_cube("end_stone_bricks", "end_bricks", "end_bricks", "end_bricks"),
        212 => legacy_cube(
            "frosted_ice",
            "frosted_ice_0",
            "frosted_ice_0",
            "frosted_ice_0",
        ),
        213 => legacy_cube("magma_block", "magma", "magma", "magma"),
        214 => legacy_cube(
            "nether_wart_block",
            "nether_wart_block",
            "nether_wart_block",
            "nether_wart_block",
        ),
        215 => legacy_cube(
            "red_nether_bricks",
            "red_nether_brick",
            "red_nether_brick",
            "red_nether_brick",
        ),
        216 => legacy_cube(
            "bone_block",
            "bone_block_side",
            "bone_block_top",
            "bone_block_top",
        ),
        218 => legacy_cube("observer", "observer_side", "observer_top", "observer_back"),
        219..=234 => {
            let texture = LEGACY_SHULKER[(id - 219) as usize];
            legacy_cube("shulker_box", texture, texture, texture)
        }
        235..=250 => {
            let texture = LEGACY_GLAZED[(id - 235) as usize];
            legacy_cube("glazed_terracotta", texture, texture, texture)
        }
        251 => {
            let texture = LEGACY_CONCRETE[color];
            legacy_cube("concrete", texture, texture, texture)
        }
        252 => {
            let texture = LEGACY_CONCRETE_POWDER[color];
            legacy_cube("concrete_powder", texture, texture, texture)
        }
        255 => legacy_cube(
            "structure_block",
            "structure_block",
            "structure_block_data",
            "structure_block_corner",
        ),
        _ => return None,
    };
    Some(spec)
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
                    .filter(|name| name.starts_with(prefix))
                    .map(|name| name.to_string())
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

struct AnimationFrames {
    frames: Vec<Vec<u8>>,
    frame_ms: Vec<u32>,
    interpolate: bool,
    total_ms: u32,
}

#[derive(Clone, Default)]
struct RawModel {
    textures: HashMap<String, String>,
    elements: Option<Vec<Value>>,
    cross: bool,
    tinted_cross: bool,
    leaves: bool,
    translucent: bool,
}

struct Builder {
    asset_root: Root,
    model_root: Option<Root>,
    overrides: Vec<Root>,
    atlas: Vec<u8>,
    next_tile: u32,
    tiles: HashMap<String, u16>,
    appearances: HashMap<String, BlockAppearance>,
    blockstates: HashMap<String, Value>,
    model_cache: HashMap<String, Option<RawModel>>,
    texture_count: u32,
    source: String,
    has_models: bool,
    animations: Vec<AtlasAnimation>,
    grass_colormap: Option<Vec<[u8; 3]>>,
    foliage_colormap: Option<Vec<[u8; 3]>>,
}

impl Builder {
    fn new(store: AssetStore) -> Self {
        let AssetStore {
            mut roots,
            source,
            model_source,
        } = store;
        let asset_root = roots.pop().expect("asset store has a base root");
        Self {
            asset_root,
            model_root: model_source,
            overrides: roots,
            atlas: vec![0u8; (ATLAS_SIZE * ATLAS_SIZE * 4) as usize],
            next_tile: 1,
            tiles: HashMap::new(),
            appearances: HashMap::new(),
            blockstates: HashMap::new(),
            model_cache: HashMap::new(),
            texture_count: 0,
            source,
            has_models: false,
            animations: Vec::new(),
            grass_colormap: None,
            foliage_colormap: None,
        }
    }

    fn read_model(&self, rel: &str) -> Option<Vec<u8>> {
        if let Some(root) = &self.model_root
            && let Some(data) = root.read(rel)
        {
            return Some(data);
        }
        for root in &self.overrides {
            if let Some(data) = root.read(rel) {
                return Some(data);
            }
        }
        let candidates = [
            rel.to_string(),
            rel.strip_prefix("assets/minecraft/")
                .unwrap_or(rel)
                .to_string(),
        ];
        if let Some(data) = self.asset_root.read(&candidates[0]) {
            return Some(data);
        }
        self.asset_root.read(&candidates[1])
    }

    fn list_blockstates(&self) -> Vec<String> {
        let mut names = Vec::new();
        let mut roots: Vec<&Root> = self.overrides.iter().collect();
        roots.push(&self.asset_root);
        if let Some(root) = &self.model_root {
            roots.push(root);
        }
        for root in roots {
            for entry in root.list("assets/minecraft/blockstates/") {
                if let Some(rest) = entry.strip_prefix("assets/minecraft/blockstates/")
                    && let Some(name) = rest.strip_suffix(".json")
                    && !name.contains('/')
                {
                    names.push(name.to_string());
                }
            }
            for entry in root.list("blockstates/") {
                if let Some(rest) = entry.strip_prefix("blockstates/")
                    && let Some(name) = rest.strip_suffix(".json")
                    && !name.contains('/')
                {
                    names.push(name.to_string());
                }
            }
        }
        names.sort();
        names.dedup();
        names
    }

    fn build(&mut self) -> Option<Arc<BlockTextures>> {
        self.grass_colormap = self.load_colormap("grass");
        self.foliage_colormap = self.load_colormap("foliage");
        self.fill_tile(0, &[255u8; TILE_SIZE as usize * TILE_SIZE as usize * 4]);
        let states = self.list_blockstates();
        self.has_models = !states.is_empty();
        if self.has_models {
            for block in &states {
                let rel = format!("assets/minecraft/blockstates/{block}.json");
                let bytes = self
                    .read_model(&rel)
                    .or_else(|| self.read_model(&format!("blockstates/{block}.json")));
                let Some(bytes) = bytes else {
                    continue;
                };
                let Ok(json) = serde_json::from_slice::<Value>(&bytes) else {
                    continue;
                };
                for model_ref in all_model_refs(&json) {
                    let _ = self.model(&model_ref);
                }
                self.blockstates.insert(block.clone(), json);
            }
            let mut model_keys: Vec<String> = self.model_cache.keys().cloned().collect();
            model_keys.sort();
            let loaded: Vec<RawModel> = model_keys
                .iter()
                .filter_map(|key| self.model_cache.get(key).and_then(|entry| entry.clone()))
                .collect();
            for raw in &loaded {
                self.preload_model_tiles(raw);
            }
            for block in &states {
                let appearance = self.resolve_block(block);
                if appearance != BlockAppearance::default() {
                    self.appearances.insert(block.clone(), appearance);
                }
            }
        } else {
            self.load_legacy_tiles();
        }
        for (name, tile) in [
            ("water", "water_still"),
            ("flowing_water", "water_still"),
            ("bubble_column", "water_still"),
            ("lava", "lava_still"),
            ("flowing_lava", "lava_still"),
        ] {
            if let Some(tile) = self.tile_for_texture(tile) {
                self.appearances.insert(
                    name.to_string(),
                    BlockAppearance {
                        face_tiles: [tile; 6],
                        plant_tile: 0,
                        cube: true,
                    },
                );
            }
        }
        if self.next_tile <= 1 {
            return None;
        }
        let (entity_mask, entity_tall_mask) = self.load_entity_textures();
        let mip_levels = build_mip_levels(&self.atlas, ATLAS_SIZE);
        let white_u = (ATLAS_PAD as f32 + TILE_SIZE as f32 * 0.5) / ATLAS_SIZE as f32;
        let white_v = white_u;
        let atlas = AtlasImage {
            id: NEXT_ATLAS_ID.fetch_add(1, Ordering::Relaxed),
            width: ATLAS_SIZE,
            height: ATLAS_SIZE,
            mip_levels,
            tile_size: TILE_SIZE,
            tile_count: self.next_tile,
            white_uv: [white_u, white_v],
            source: self.source.clone(),
            texture_count: self.texture_count,
            entity_mask,
            entity_tall_mask,
            animations: std::mem::take(&mut self.animations),
        };
        Some(Arc::new(BlockTextures {
            atlas,
            appearances: std::mem::take(&mut self.appearances),
            states: std::mem::take(&mut self.blockstates),
            defs: self.model_cache.clone(),
            tiles: self.tiles.clone(),
            state_cache: Mutex::new(HashMap::new()),
            source: self.source.clone(),
            texture_count: self.texture_count,
            grass_colormap: self.grass_colormap.take(),
            foliage_colormap: self.foliage_colormap.take(),
            legacy: !self.has_models,
        }))
    }

    fn load_legacy_tiles(&mut self) {
        let mut names = Vec::new();
        for prefix in [
            "assets/minecraft/textures/blocks/",
            "assets/minecraft/textures/block/",
            "textures/blocks/",
            "textures/block/",
            "blocks/",
            "block/",
        ] {
            for path in self.asset_root.list(prefix) {
                let file = path.rsplit('/').next().unwrap_or(&path);
                if let Some(stem) = file.strip_suffix(".png") {
                    names.push(stem.to_string());
                }
            }
        }
        names.sort();
        names.dedup();
        for name in names {
            let _ = self.tile_for_texture(&name);
        }
    }

    fn preload_model_tiles(&mut self, raw: &RawModel) {
        let mut names: Vec<String> = raw
            .textures
            .values()
            .map(|value| normalize_texture(&resolve_texture(raw, value)))
            .collect();
        if let Some(elements) = raw.elements.as_ref() {
            for element in elements {
                let Some(faces) = element.get("faces").and_then(Value::as_object) else {
                    continue;
                };
                for face in faces.values() {
                    if let Some(texture) = face.get("texture").and_then(Value::as_str) {
                        names.push(normalize_texture(
                            &resolve_ref(raw, texture).unwrap_or_default(),
                        ));
                    }
                }
            }
        }
        names.sort();
        names.dedup();
        for name in names {
            if !name.is_empty() {
                let _ = self.tile_for_texture(&name);
            }
        }
    }

    fn resolve_block(&mut self, block: &str) -> BlockAppearance {
        if block == "seagrass"
            && let Some(tile) = self.tile_for_texture("seagrass")
        {
            return BlockAppearance {
                face_tiles: [0; 6],
                plant_tile: tile,
                cube: false,
            };
        }
        let Some(model_ref) = self.blockstate_model(block) else {
            return self.fallback_block(block);
        };
        if block == "tall_seagrass" {
            let texture = if model_ref.contains("top") {
                "tall_seagrass_top"
            } else {
                "tall_seagrass_bottom"
            };
            if let Some(tile) = self.tile_for_texture(texture) {
                return BlockAppearance {
                    face_tiles: [0; 6],
                    plant_tile: tile,
                    cube: false,
                };
            }
        }
        let Some(model) = self.model(&model_ref) else {
            return self.fallback_block(block);
        };
        if model.cross && !self.has_cube_element(&model) {
            let texture = model.textures.get("cross").cloned().or_else(|| {
                model
                    .textures
                    .iter()
                    .min_by(|left, right| left.0.cmp(right.0))
                    .map(|(_, value)| value.clone())
            });
            let Some(texture) = texture else {
                return self.fallback_block(block);
            };
            let Some(tile) = self.tile_for_texture(&normalize_texture(&texture)) else {
                return self.fallback_block(block);
            };
            return BlockAppearance {
                face_tiles: [0; 6],
                plant_tile: tile,
                cube: false,
            };
        }
        if self.has_cube_element(&model) {
            let order = ["east", "west", "up", "down", "south", "north"];
            let mut face_tiles = [0u16; 6];
            if let Some(elements) = model.elements.as_ref() {
                for element in elements {
                    let Some(faces) = element.get("faces").and_then(Value::as_object) else {
                        continue;
                    };
                    for (index, dir) in order.iter().enumerate() {
                        if face_tiles[index] != 0 {
                            continue;
                        }
                        let Some(texture) = faces
                            .get(*dir)
                            .and_then(|face| face.get("texture"))
                            .and_then(Value::as_str)
                        else {
                            continue;
                        };
                        let Some(resolved) = resolve_ref(&model, texture) else {
                            continue;
                        };
                        if let Some(tile) = self.tile_for_texture(&normalize_texture(&resolved)) {
                            face_tiles[index] = tile;
                        }
                    }
                }
            }
            if face_tiles.iter().all(|tile| *tile != 0) {
                return BlockAppearance {
                    face_tiles,
                    plant_tile: 0,
                    cube: true,
                };
            }
        }
        self.fallback_block(block)
    }

    fn fallback_block(&mut self, block: &str) -> BlockAppearance {
        if self.has_models {
            return BlockAppearance::default();
        }
        if let Some(tile) = self.tile_for_texture(block) {
            return BlockAppearance {
                face_tiles: [tile; 6],
                plant_tile: 0,
                cube: true,
            };
        }
        let side_name = format!("{block}_side");
        if let Some(side) = self.tile_for_texture(&side_name) {
            let top = self
                .tile_for_texture(&format!("{block}_top"))
                .unwrap_or(side);
            let bottom = self
                .tile_for_texture(&format!("{block}_bottom"))
                .unwrap_or(top);
            return BlockAppearance {
                face_tiles: [side, side, top, bottom, side, side],
                plant_tile: 0,
                cube: true,
            };
        }
        if let Some(side) = self.tile_for_texture(&format!("{block}_log")) {
            let top = self
                .tile_for_texture(&format!("{block}_log_top"))
                .unwrap_or(side);
            return BlockAppearance {
                face_tiles: [side, side, top, top, side, side],
                plant_tile: 0,
                cube: true,
            };
        }
        if let Some(tile) = self.tile_for_texture(&format!("{block}_cross")) {
            return BlockAppearance {
                face_tiles: [0; 6],
                plant_tile: tile,
                cube: false,
            };
        }
        BlockAppearance::default()
    }

    fn has_cube_element(&self, model: &RawModel) -> bool {
        self.full_cube_element(model).is_some()
    }

    fn full_cube_element<'a>(&self, model: &'a RawModel) -> Option<&'a Value> {
        let elements = model.elements.as_ref()?;
        elements.iter().find(|element| {
            let from = element.get("from").and_then(Value::as_array);
            let to = element.get("to").and_then(Value::as_array);
            let full = |value: Option<&Vec<Value>>, target: f64| {
                value.is_some_and(|array| {
                    array.len() == 3
                        && array
                            .iter()
                            .all(|v| v.as_f64().is_some_and(|n| (n - target).abs() < 0.01))
                })
            };
            full(from, 0.0) && full(to, 16.0)
        })
    }

    fn blockstate_model(&self, block: &str) -> Option<String> {
        let rel = format!("assets/minecraft/blockstates/{block}.json");
        let bytes = self
            .read_model(&rel)
            .or_else(|| self.read_model(&format!("blockstates/{block}.json")))?;
        let json: Value = serde_json::from_slice(&bytes).ok()?;
        if let Some(variants) = json.get("variants").and_then(Value::as_object) {
            let preferred = [
                "",
                "snowy=false",
                "axis=y",
                "half=bottom",
                "stage=0",
                "age=0",
                "power=0",
                "lit=false",
                "open=false",
                "waterlogged=false",
            ];
            for key in preferred {
                if let Some(value) = variants.get(key)
                    && let Some(model) = pick_model(value)
                {
                    return Some(model);
                }
            }
            for (_, value) in variants {
                if let Some(model) = pick_model(value) {
                    return Some(model);
                }
            }
        }
        if let Some(parts) = json.get("multipart").and_then(Value::as_array) {
            for part in parts {
                if let Some(apply) = part.get("apply")
                    && let Some(model) = pick_model(apply)
                {
                    return Some(model);
                }
            }
        }
        None
    }

    fn model(&mut self, model_ref: &str) -> Option<RawModel> {
        let normalized = normalize_model_ref(model_ref);
        if let Some(cached) = self.model_cache.get(&normalized) {
            return cached.clone();
        }
        let result = self.load_model(&normalized, 0);
        self.model_cache.insert(normalized, result.clone());
        result
    }

    fn load_model(&mut self, normalized: &str, depth: usize) -> Option<RawModel> {
        if depth > 12 {
            return None;
        }
        let rel = format!("assets/minecraft/models/{normalized}.json");
        let bytes = self
            .read_model(&rel)
            .or_else(|| self.read_model(rel.strip_prefix("assets/minecraft/").unwrap_or(&rel)))?;
        let json: Value = serde_json::from_slice(&bytes).ok()?;
        let mut raw = if let Some(parent) = json.get("parent").and_then(Value::as_str) {
            let parent_norm = normalize_model_ref(parent);
            self.model(&parent_norm).unwrap_or_default()
        } else {
            RawModel::default()
        };
        let lower = normalized.to_ascii_lowercase();
        raw.tinted_cross |= lower.contains("tinted_cross");
        raw.cross |= lower.contains("cross");
        raw.leaves |= lower.contains("leaves");
        if let Some(textures) = json.get("textures").and_then(Value::as_object) {
            for (key, value) in textures {
                if value
                    .get("force_translucent")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    raw.translucent = true;
                }
                let text = value.as_str().map(str::to_string).or_else(|| {
                    value
                        .get("sprite")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
                if let Some(text) = text {
                    raw.textures.insert(key.clone(), text);
                }
            }
        }
        if let Some(elements) = json.get("elements").and_then(Value::as_array) {
            raw.elements = Some(elements.clone());
        }
        Some(raw)
    }

    fn read_asset_rel(&self, rels: &[String]) -> Option<Vec<u8>> {
        for root in &self.overrides {
            for rel in rels {
                if let Some(data) = root.read(rel) {
                    return Some(data);
                }
            }
        }
        for rel in rels {
            if let Some(data) = self.asset_root.read(rel) {
                return Some(data);
            }
        }
        None
    }

    fn load_colormap(&self, name: &str) -> Option<Vec<[u8; 3]>> {
        let rels = [
            format!("assets/minecraft/textures/colormap/{name}.png"),
            format!("textures/colormap/{name}.png"),
            format!("minecraft/textures/colormap/{name}.png"),
        ];
        let bytes = self.read_asset_rel(&rels)?;
        let (width, height, pixels) = decode_png_raw(&bytes)?;
        if width == 0 || height == 0 {
            return None;
        }
        let mut map = vec![[0u8; 3]; 65536];
        for y in 0..256usize {
            for x in 0..256usize {
                let sx = (x * width / 256).min(width - 1);
                let sy = (y * height / 256).min(height - 1);
                let index = (sy * width + sx) * 4;
                map[y * 256 + x] = [pixels[index], pixels[index + 1], pixels[index + 2]];
            }
        }
        Some(map)
    }

    fn read_mcmeta(&self, name: &str) -> Option<Value> {
        let rels = [
            format!("assets/minecraft/textures/block/{name}.png.mcmeta"),
            format!("assets/minecraft/textures/blocks/{name}.png.mcmeta"),
            format!("textures/block/{name}.png.mcmeta"),
            format!("textures/blocks/{name}.png.mcmeta"),
            format!("block/{name}.png.mcmeta"),
            format!("blocks/{name}.png.mcmeta"),
        ];
        let bytes = self.read_asset_rel(&rels)?;
        serde_json::from_slice(&bytes).ok()
    }

    fn load_animation_frames(&self, name: &str) -> Option<AnimationFrames> {
        let meta = self.read_mcmeta(name)?;
        let animation = meta.get("animation")?.as_object()?;
        let bytes = self.read_texture_png(name)?;
        let (width, height, pixels) = decode_png_raw(&bytes)?;
        if width == 0 || height == 0 {
            return None;
        }
        let frame_width = animation
            .get("width")
            .and_then(Value::as_u64)
            .map(|value| value as usize)
            .unwrap_or(width)
            .clamp(1, width);
        let frame_height = animation
            .get("height")
            .and_then(Value::as_u64)
            .map(|value| value as usize)
            .unwrap_or(frame_width)
            .clamp(1, height);
        let columns = (width / frame_width).max(1);
        let rows = (height / frame_height).max(1);
        let frame_count = columns * rows;
        if frame_count <= 1 {
            return None;
        }
        let frametime = animation
            .get("frametime")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .max(1)
            .saturating_mul(50) as u32;
        let interpolate = animation
            .get("interpolate")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut sequence: Vec<(usize, u32)> = Vec::new();
        if let Some(frames) = animation.get("frames").and_then(Value::as_array) {
            for entry in frames {
                if let Some(index) = entry.as_u64() {
                    sequence.push(((index as usize) % frame_count, frametime));
                } else if let Some(object) = entry.as_object() {
                    let index = object.get("index").and_then(Value::as_u64).unwrap_or(0) as usize
                        % frame_count;
                    let time = object
                        .get("time")
                        .and_then(Value::as_u64)
                        .unwrap_or(1)
                        .max(1)
                        .saturating_mul(50) as u32;
                    sequence.push((index, time));
                }
            }
        }
        if sequence.is_empty() {
            sequence = (0..frame_count).map(|index| (index, frametime)).collect();
        }
        let fluid_texture = matches!(
            name,
            "water_still" | "water_flow" | "lava_still" | "lava_flow"
        );
        let mut frames = Vec::with_capacity(sequence.len());
        let mut frame_ms = Vec::with_capacity(sequence.len());
        let mut total_ms = 0u32;
        for (index, duration) in sequence {
            let col = index % columns;
            let row = index / columns;
            let ox = col * frame_width;
            let oy = row * frame_height;
            let mut out = vec![0u8; TILE_SIZE as usize * TILE_SIZE as usize * 4];
            for ty in 0..TILE_SIZE as usize {
                for tx in 0..TILE_SIZE as usize {
                    let sx = ox + ((tx * frame_width / TILE_SIZE as usize).min(frame_width - 1));
                    let sy = oy + ((ty * frame_height / TILE_SIZE as usize).min(frame_height - 1));
                    let src = (sy * width + sx) * 4;
                    let dst = (ty * TILE_SIZE as usize + tx) * 4;
                    out[dst..dst + 4].copy_from_slice(&pixels[src..src + 4]);
                }
            }
            normalize_texture_alpha(&mut out, fluid_texture);
            frames.push(out);
            frame_ms.push(duration);
            total_ms = total_ms.saturating_add(duration);
        }
        if total_ms == 0 {
            return None;
        }
        Some(AnimationFrames {
            frames,
            frame_ms,
            interpolate,
            total_ms,
        })
    }

    fn tile_for_texture(&mut self, name: &str) -> Option<u16> {
        let cleaned = normalize_texture_name(name);
        if cleaned.is_empty() {
            return None;
        }
        if let Some(tile) = self.tiles.get(&cleaned) {
            return Some(*tile);
        }
        let animation = self.load_animation_frames(&cleaned);
        let pixels = match &animation {
            Some(animation) => animation.frames[0].clone(),
            None => self.load_texture_pixels(&cleaned)?,
        };
        let tile = self.next_tile;
        let cell = ATLAS_CELL;
        let cols = ATLAS_SIZE / cell;
        let max_tiles = cols * (ENTITY_ATLAS_BASE_Y / cell);
        if tile >= max_tiles {
            return None;
        }
        self.fill_tile(tile, &pixels);
        if let Some(animation) = animation {
            self.animations.push(AtlasAnimation {
                tile: tile as u16,
                frames: animation.frames,
                frame_ms: animation.frame_ms,
                interpolate: animation.interpolate,
                total_ms: animation.total_ms,
            });
        }
        self.tiles.insert(cleaned, tile as u16);
        self.next_tile += 1;
        self.texture_count += 1;
        Some(tile as u16)
    }

    fn read_texture_png(&self, name: &str) -> Option<Vec<u8>> {
        let rels = [
            format!("assets/minecraft/textures/block/{name}.png"),
            format!("assets/minecraft/textures/blocks/{name}.png"),
        ];
        for root in &self.overrides {
            for rel in &rels {
                if let Some(data) = root.read(rel) {
                    return Some(data);
                }
            }
        }
        for rel in &rels {
            if let Some(data) = self.asset_root.read(rel) {
                return Some(data);
            }
        }
        for alt in [
            format!("textures/block/{name}.png"),
            format!("textures/blocks/{name}.png"),
            format!("block/{name}.png"),
            format!("blocks/{name}.png"),
            format!("minecraft/textures/block/{name}.png"),
            format!("minecraft/textures/blocks/{name}.png"),
        ] {
            if let Some(data) = self.asset_root.read(&alt) {
                return Some(data);
            }
        }
        None
    }

    fn load_texture_pixels(&mut self, name: &str) -> Option<Vec<u8>> {
        let mut pixels = if name == "grass_block_side" || name == "grass_side" {
            let base = self.decode_texture(name);
            let overlay = self.decode_texture("grass_side_overlay");
            match (base, overlay) {
                (Some(mut base), Some(overlay)) => {
                    for index in 0..TILE_SIZE as usize * TILE_SIZE as usize {
                        let alpha = overlay[index * 4 + 3] as f32 / 255.0;
                        if alpha <= 0.0 {
                            continue;
                        }
                        for channel in 0..3 {
                            let tinted = overlay[index * 4 + channel] as f32
                                * DEFAULT_GRASS_TINT[channel] as f32
                                / 255.0;
                            base[index * 4 + channel] =
                                (base[index * 4 + channel] as f32 * (1.0 - alpha) + tinted * alpha)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                        }
                    }
                    base
                }
                (Some(base), None) => base,
                (None, _) => self.decode_texture(name)?,
            }
        } else {
            self.decode_texture(name)?
        };
        let fluid_texture = matches!(
            name,
            "water_still" | "water_flow" | "lava_still" | "lava_flow"
        );
        normalize_texture_alpha(&mut pixels, fluid_texture);
        Some(pixels)
    }

    fn decode_texture(&self, name: &str) -> Option<Vec<u8>> {
        let bytes = self.read_texture_png(name)?;
        decode_png(&bytes, TILE_SIZE as usize)
    }

    fn read_entity_png(&self, rel: &str) -> Option<Vec<u8>> {
        let rels = [
            format!("assets/minecraft/textures/entity/{rel}"),
            format!("textures/entity/{rel}"),
            format!("entity/{rel}"),
        ];
        for root in &self.overrides {
            for path in &rels {
                if let Some(data) = root.read(path) {
                    return Some(data);
                }
            }
        }
        for path in &rels {
            if let Some(data) = self.asset_root.read(path) {
                return Some(data);
            }
        }
        None
    }

    fn load_entity_textures(&mut self) -> (u128, u128) {
        let size = ENTITY_ATLAS_SIZE as usize;
        let mut mask = 0u128;
        let mut tall_mask = 0u128;
        let villager_base = ["villager/villager.png", "villager/profession/none.png"]
            .iter()
            .find_map(|path| self.read_entity_png(path))
            .and_then(|bytes| decode_png_fit(&bytes, size))
            .map(|(pixels, _, _)| pixels);
        for (slot, paths) in ENTITY_PATHS.iter().enumerate() {
            let Some(bytes) = paths.iter().find_map(|path| self.read_entity_png(path)) else {
                continue;
            };
            let Some((mut pixels, _, height)) = decode_png_fit(&bytes, size) else {
                continue;
            };
            if (75..=88).contains(&slot)
                && let Some(base) = &villager_base
            {
                for (dst, src) in pixels
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(base.as_chunks::<4>().0)
                {
                    let alpha = dst[3] as u32;
                    if alpha == 0 {
                        *dst = *src;
                    } else if alpha < 255 {
                        let inv = 255 - alpha;
                        for channel in 0..3 {
                            dst[channel] = ((dst[channel] as u32 * alpha
                                + src[channel] as u32 * inv)
                                / 255) as u8;
                        }
                        dst[3] = 255;
                    }
                }
            }
            let origin_x = (slot % 32) * size;
            let origin_y = ENTITY_ATLAS_BASE_Y as usize + (slot / 32) * size;
            for y in 0..size {
                let dst = ((origin_y + y) * ATLAS_SIZE as usize + origin_x) * 4;
                let src = y * size * 4;
                self.atlas[dst..dst + size * 4].copy_from_slice(&pixels[src..src + size * 4]);
            }
            mask |= 1u128 << slot;
            if height > 32 {
                tall_mask |= 1u128 << slot;
            }
        }
        for (slot, path) in SPECIAL_ENTITY_PATHS {
            let Some(bytes) = self.read_entity_png(path) else {
                continue;
            };
            let Some((pixels, _, _)) = decode_png_fit(&bytes, size) else {
                continue;
            };
            let origin_x = (slot as usize % 32) * size;
            let origin_y = ENTITY_ATLAS_BASE_Y as usize + (slot as usize / 32) * size;
            for y in 0..size {
                let dst = ((origin_y + y) * ATLAS_SIZE as usize + origin_x) * 4;
                let src = y * size * 4;
                self.atlas[dst..dst + size * 4].copy_from_slice(&pixels[src..src + size * 4]);
            }
            mask |= 1u128 << slot;
        }
        (mask, tall_mask)
    }

    fn fill_tile(&mut self, tile: u32, pixels: &[u8]) {
        let cell = ATLAS_CELL as usize;
        let pad = ATLAS_PAD as usize;
        let size = TILE_SIZE as usize;
        let cols = (ATLAS_SIZE / ATLAS_CELL) as usize;
        let col = tile as usize % cols;
        let row = tile as usize / cols;
        let origin_x = col * cell;
        let origin_y = row * cell;
        for cy in 0..cell {
            for cx in 0..cell {
                let sx = (cx as i32 - pad as i32).clamp(0, size as i32 - 1) as usize;
                let sy = (cy as i32 - pad as i32).clamp(0, size as i32 - 1) as usize;
                let src = (sy * size + sx) * 4;
                let dst = ((origin_y + cy) * ATLAS_SIZE as usize + origin_x + cx) * 4;
                self.atlas[dst..dst + 4].copy_from_slice(&pixels[src..src + 4]);
            }
        }
    }
}

#[derive(Clone, Debug)]
struct ModelRef {
    name: String,
    x: i32,
    y: u8,
    uvlock: bool,
}

fn pick_model_ref(value: &Value) -> Option<ModelRef> {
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
                .rem_euclid(360.0) as u8;
            let uvlock = map.get("uvlock").and_then(Value::as_bool).unwrap_or(false);
            Some(ModelRef {
                name: model.to_string(),
                x,
                y,
                uvlock,
            })
        }
        _ => None,
    }
}

fn state_model_refs(definition: &Value, props: &HashMap<&str, &str>) -> Vec<ModelRef> {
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
            if let Some(apply) = part.get("apply")
                && let Some(reference) = pick_model_ref(apply)
            {
                refs.push(reference);
            }
        }
        return refs;
    }
    Vec::new()
}

fn when_matches(when: &Value, props: &HashMap<&str, &str>) -> bool {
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

fn all_model_refs(value: &Value) -> Vec<String> {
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

fn resolve_texture(model: &RawModel, texture: &str) -> String {
    resolve_ref(model, texture).unwrap_or_else(|| texture.to_string())
}

fn vec3(value: Option<&Value>) -> Option<[f64; 3]> {
    let array = value?.as_array()?;
    if array.len() != 3 {
        return None;
    }
    Some([array[0].as_f64()?, array[1].as_f64()?, array[2].as_f64()?])
}

const MODEL_FACE_KEYS: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
const MODEL_FACE_SHADES: [f32; 6] = [0.91, 0.77, 1.0, 0.54, 0.87, 0.71];

fn box_face_corners(from: [f64; 3], to: [f64; 3], dir: &str) -> [[f64; 3]; 4] {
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

fn default_uv(dir: &str, corner: [f64; 3]) -> [f64; 2] {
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

fn rotate_uv(u: f32, v: f32, degrees: i32) -> (f32, f32) {
    match degrees.rem_euclid(360) {
        90 => (v, 1.0 - u),
        180 => (1.0 - u, 1.0 - v),
        270 => (1.0 - v, u),
        _ => (u, v),
    }
}

fn rotate_point(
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

fn quad_normal(corners: &[[f32; 3]; 4]) -> [f32; 3] {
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

fn direction_from_normal(normal: [f32; 3]) -> usize {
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

fn is_translucent_block(block_path: &str) -> bool {
    block_path == "ice"
        || block_path == "frosted_ice"
        || block_path == "glass"
        || block_path == "tinted_glass"
        || block_path == "glass_pane"
        || block_path == "slime_block"
        || block_path == "honey_block"
        || block_path.contains("stained_glass")
}

#[allow(clippy::too_many_arguments)]
fn append_element_quads(
    raw: &RawModel,
    element: &Value,
    tiles: &HashMap<String, u16>,
    variant_x: i32,
    variant_y: u8,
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
                    (u, v) = rotate_uv(u, v, -(variant_y as i32));
                }
                if variant_x != 0 {
                    (u, v) = rotate_uv(u, v, -variant_x);
                }
            }
            uv[index] = [u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)];
        }
        let shade = if element_shade {
            let face_shade = face.get("shade").and_then(Value::as_bool).unwrap_or(true);
            if face_shade {
                MODEL_FACE_SHADES[dir_index]
            } else {
                1.0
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

type SynthBox = ([f64; 3], [f64; 3], u16);

fn special_boxes(block_path: &str, tile: u16) -> Option<Vec<SynthBox>> {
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
    if block_path.contains("banner") {
        return Some(vec![
            ([7.0, 0.0, 7.0], [9.0, 2.0, 9.0], tile),
            ([7.5, 0.0, 7.5], [8.5, 15.0, 8.5], tile),
            ([1.0, 14.0, 7.5], [15.0, 15.0, 8.5], tile),
            ([1.0, 1.0, 7.75], [15.0, 14.0, 8.25], tile),
        ]);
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

fn synthesize_boxes(boxes: &[SynthBox]) -> Arc<BlockModel> {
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

fn rotate_y_point(point: [f64; 3], yaw: f64) -> [f64; 3] {
    if yaw.abs() < 1e-6 {
        return point;
    }
    let angle = yaw.to_radians();
    let (sin, cos) = angle.sin_cos();
    let x = point[0] - 8.0;
    let z = point[2] - 8.0;
    [8.0 + x * cos - z * sin, point[1], 8.0 + x * sin + z * cos]
}

fn entity_box_uv(u: f32, v: f32, w: f32, h: f32, d: f32) -> [[f32; 4]; 6] {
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

fn push_entity_box(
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

fn push_tile_box(quads: &mut Vec<ModelQuad>, from: [f64; 3], to: [f64; 3], tile: u16, yaw: f64) {
    for (dir_index, dir) in MODEL_FACE_KEYS.iter().enumerate() {
        let raw = box_face_corners(from, to, dir);
        let mut corners = [[0.0f32; 3]; 4];
        let mut uv = [[0.0f32; 2]; 4];
        for index in 0..4 {
            let point = rotate_y_point(raw[index], yaw);
            corners[index] = [
                (point[0] / 16.0) as f32,
                (point[1] / 16.0) as f32,
                (point[2] / 16.0) as f32,
            ];
            let pair = default_uv(dir, raw[index]);
            uv[index] = [pair[0] as f32, pair[1] as f32];
        }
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

fn push_entity_face(
    quads: &mut Vec<ModelQuad>,
    from: [f64; 3],
    to: [f64; 3],
    dir: &str,
    slot: u32,
    rect: [f32; 4],
    yaw: f64,
) {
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
    let [u0, v0, u1, v1] = rect;
    let uv = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
    let dir_index = MODEL_FACE_KEYS
        .iter()
        .position(|key| *key == dir)
        .unwrap_or(0);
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

fn facing_yaw(props: &HashMap<&str, &str>) -> f64 {
    match props.get("facing").copied().unwrap_or("north") {
        "east" => 90.0,
        "south" => 180.0,
        "west" => 270.0,
        _ => 0.0,
    }
}

fn special_entity_model(
    block_path: &str,
    props: &HashMap<&str, &str>,
    tile: u16,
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
    if block_path.contains("banner") && mask & (1u128 << 117) != 0 {
        let yaw = if block_path.contains("wall_banner") {
            facing_yaw(props)
        } else {
            let rotation = props
                .get("rotation")
                .and_then(|value| value.parse::<f64>().ok())
                .unwrap_or(0.0);
            180.0 - rotation * 22.5
        };
        let mut quads = Vec::new();
        push_tile_box(&mut quads, [7.5, 0.0, 7.5], [8.5, 2.25, 8.5], tile, yaw);
        push_tile_box(&mut quads, [5.5, 2.15, 7.5], [10.5, 2.25, 8.5], tile, yaw);
        let rect = [1.0 / 64.0, 1.0 / 64.0, 21.0 / 64.0, 41.0 / 64.0];
        let from = [5.5, 0.25, 7.75];
        let to = [10.5, 2.15, 8.25];
        push_entity_face(&mut quads, from, to, "north", 117, rect, yaw);
        push_entity_face(&mut quads, from, to, "south", 117, rect, yaw);
        return Some(Arc::new(BlockModel { quads }));
    }
    None
}

fn derive_face_tiles(quads: &[ModelQuad]) -> [u16; 6] {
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

fn is_full_cube_definition(defs: &HashMap<String, Option<RawModel>>, model_ref: &str) -> bool {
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

fn pick_model(value: &Value) -> Option<String> {
    match value {
        Value::Array(items) => items.iter().find_map(pick_model),
        Value::Object(map) => map
            .get("model")
            .and_then(Value::as_str)
            .map(|model| model.to_string()),
        _ => None,
    }
}

fn normalize_model_ref(model_ref: &str) -> String {
    let stripped = model_ref.strip_prefix("minecraft:").unwrap_or(model_ref);
    if stripped.starts_with("block/") || stripped.starts_with("builtin/") {
        stripped.to_string()
    } else {
        format!("block/{stripped}")
    }
}

fn normalize_texture(texture: &str) -> String {
    let stripped = texture.strip_prefix('#').unwrap_or(texture);
    normalize_texture_name(stripped)
}

fn normalize_texture_name(name: &str) -> String {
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

fn resolve_ref(model: &RawModel, texture: &str) -> Option<String> {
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

fn normalize_texture_alpha(pixels: &mut [u8], fluid: bool) {
    let has_cutout = pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] < 16);
    if fluid || !has_cutout {
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
    }
}

fn sample_colormap(map: Option<&[[u8; 3]]>, temperature: f32, downfall: f32) -> Option<[u8; 3]> {
    let map = map?;
    let temperature = temperature.clamp(0.0, 1.0);
    let humidity = (downfall.clamp(0.0, 1.0) * temperature).clamp(0.0, 1.0);
    let x = ((1.0 - temperature) * 255.0) as usize;
    let y = ((1.0 - humidity) * 255.0) as usize;
    let index = (y << 8) | x;
    map.get(index).copied()
}

fn decode_png_raw(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).ok()?;
    buffer.truncate(info.buffer_size());
    let width = info.width as usize;
    let height = info.height as usize;
    if width == 0 || height == 0 {
        return None;
    }
    let mut out = vec![0u8; width * height * 4];
    for index in 0..width * height {
        let pixel = match info.color_type {
            png::ColorType::Rgba => {
                let base = index * 4;
                if base + 3 < buffer.len() {
                    [
                        buffer[base],
                        buffer[base + 1],
                        buffer[base + 2],
                        buffer[base + 3],
                    ]
                } else {
                    [0, 0, 0, 0]
                }
            }
            png::ColorType::Rgb => {
                let base = index * 3;
                if base + 2 < buffer.len() {
                    [buffer[base], buffer[base + 1], buffer[base + 2], 255]
                } else {
                    [0, 0, 0, 255]
                }
            }
            png::ColorType::Grayscale => {
                let value = *buffer.get(index).unwrap_or(&0);
                [value, value, value, 255]
            }
            png::ColorType::GrayscaleAlpha => {
                let base = index * 2;
                if base + 1 < buffer.len() {
                    let value = buffer[base];
                    [value, value, value, buffer[base + 1]]
                } else {
                    [0, 0, 0, 0]
                }
            }
            png::ColorType::Indexed => [0, 0, 0, 0],
        };
        let dst = index * 4;
        out[dst..dst + 4].copy_from_slice(&pixel);
    }
    Some((width, height, out))
}

fn decode_png(bytes: &[u8], target: usize) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).ok()?;
    buffer.truncate(info.buffer_size());
    let width = info.width as usize;
    let height = info.height as usize;
    if width == 0 || height == 0 {
        return None;
    }
    let rgba_at = |x: usize, y: usize| -> [u8; 4] {
        let index = y * width + x;
        match info.color_type {
            png::ColorType::Rgba => {
                let base = index * 4;
                if base + 3 < buffer.len() {
                    [
                        buffer[base],
                        buffer[base + 1],
                        buffer[base + 2],
                        buffer[base + 3],
                    ]
                } else {
                    [0, 0, 0, 0]
                }
            }
            png::ColorType::Rgb => {
                let base = index * 3;
                if base + 2 < buffer.len() {
                    [buffer[base], buffer[base + 1], buffer[base + 2], 255]
                } else {
                    [0, 0, 0, 255]
                }
            }
            png::ColorType::Grayscale => {
                let value = *buffer.get(index).unwrap_or(&0);
                [value, value, value, 255]
            }
            png::ColorType::GrayscaleAlpha => {
                let base = index * 2;
                if base + 1 < buffer.len() {
                    let value = buffer[base];
                    [value, value, value, buffer[base + 1]]
                } else {
                    [0, 0, 0, 0]
                }
            }
            png::ColorType::Indexed => [0, 0, 0, 0],
        }
    };
    let crop_w = width.min(target);
    let crop_h = height.min(target);
    let mut out = vec![0u8; target * target * 4];
    for y in 0..target {
        for x in 0..target {
            let sx = (x * crop_w / target).min(width - 1);
            let sy = (y * crop_h / target).min(height - 1);
            let pixel = rgba_at(sx, sy);
            let dst = (y * target + x) * 4;
            out[dst..dst + 4].copy_from_slice(&pixel);
        }
    }
    Some(out)
}

fn decode_png_fit(bytes: &[u8], target: usize) -> Option<(Vec<u8>, u32, u32)> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).ok()?;
    buffer.truncate(info.buffer_size());
    let width = info.width as usize;
    let height = info.height as usize;
    if width == 0 || height == 0 {
        return None;
    }
    let rgba_at = |x: usize, y: usize| -> [u8; 4] {
        let index = y * width + x;
        match info.color_type {
            png::ColorType::Rgba => {
                let base = index * 4;
                if base + 3 < buffer.len() {
                    [
                        buffer[base],
                        buffer[base + 1],
                        buffer[base + 2],
                        buffer[base + 3],
                    ]
                } else {
                    [0, 0, 0, 0]
                }
            }
            png::ColorType::Rgb => {
                let base = index * 3;
                if base + 2 < buffer.len() {
                    [buffer[base], buffer[base + 1], buffer[base + 2], 255]
                } else {
                    [0, 0, 0, 255]
                }
            }
            png::ColorType::Grayscale => {
                let value = *buffer.get(index).unwrap_or(&0);
                [value, value, value, 255]
            }
            png::ColorType::GrayscaleAlpha => {
                let base = index * 2;
                if base + 1 < buffer.len() {
                    let value = buffer[base];
                    [value, value, value, buffer[base + 1]]
                } else {
                    [0, 0, 0, 0]
                }
            }
            png::ColorType::Indexed => [0, 0, 0, 0],
        }
    };
    let mut out = vec![0u8; target * target * 4];
    for y in 0..target {
        let sy = (y * height / target).min(height - 1);
        for x in 0..target {
            let sx = (x * width / target).min(width - 1);
            let pixel = rgba_at(sx, sy);
            let dst = (y * target + x) * 4;
            out[dst..dst + 4].copy_from_slice(&pixel);
        }
    }
    Some((out, width as u32, height as u32))
}

fn build_mip_levels(base: &[u8], size: u32) -> Vec<Vec<u8>> {
    let mut levels = Vec::new();
    let mut current = base.to_vec();
    let mut current_size = size as usize;
    levels.push(current.clone());
    while current_size > 1 {
        let next_size = (current_size / 2).max(1);
        let mut next = vec![0u8; next_size * next_size * 4];
        for y in 0..next_size {
            for x in 0..next_size {
                let mut sum = [0u32; 4];
                let mut count = 0u32;
                for dy in 0..2 {
                    for dx in 0..2 {
                        let sx = (x * 2 + dx).min(current_size - 1);
                        let sy = (y * 2 + dy).min(current_size - 1);
                        let src = (sy * current_size + sx) * 4;
                        for channel in 0..4 {
                            sum[channel] += current[src + channel] as u32;
                        }
                        count += 1;
                    }
                }
                let dst = (y * next_size + x) * 4;
                for channel in 0..4 {
                    next[dst + channel] = (sum[channel] / count) as u8;
                }
            }
        }
        current = next;
        current_size = next_size;
        levels.push(current.clone());
    }
    levels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_client_assets_when_available() {
        let Some(textures) = BlockTextures::load() else {
            eprintln!("skipping texture asset check: no Minecraft client assets found");
            return;
        };
        let grass = textures.appearance("grass_block");
        assert!(grass.cube);
        assert!(grass.face_tiles.iter().all(|tile| *tile > 0));
        let dead_bush = textures.appearance("dead_bush");
        assert!(dead_bush.plant_tile > 0);
        let cactus = textures.appearance("cactus");
        assert!(cactus.cube);
        assert!(textures.atlas.mip_levels.len() > 2);
        assert_eq!(textures.atlas.width, ATLAS_SIZE);
        let kind_mask = textures.atlas.entity_mask & ((1u128 << 98) - 1);
        assert!(kind_mask.count_ones() >= 12);
        assert!(kind_mask.count_ones() <= 98);
        let special_mask = textures.atlas.entity_mask >> 98;
        assert!(special_mask & 1 != 0, "chest texture slot");
        assert!(special_mask & (1u128 << 19) != 0, "banner texture slot");
    }

    #[test]
    fn client_jar_atlas_is_deterministic_and_gets_a_new_id() {
        let Some(path) = std::env::var_os("LOCALAPPDATA")
            .map(|base| {
                std::path::PathBuf::from(base)
                    .join("MCSEEDR")
                    .join("jars")
                    .join("26.3")
                    .join("client-26.3.jar")
            })
            .filter(|path| path.exists())
        else {
            eprintln!("skipping client jar atlas check: cached 26.3 client jar not found");
            return;
        };
        let Some(first) = BlockTextures::load_from_client_jar(&path) else {
            eprintln!("skipping client jar atlas check: client jar has no assets");
            return;
        };
        let Some(second) = BlockTextures::load_from_client_jar(&path) else {
            eprintln!("skipping client jar atlas check: second load failed");
            return;
        };
        assert_ne!(first.atlas.id, second.atlas.id);
        assert_eq!(first.atlas.mip_levels[0], second.atlas.mip_levels[0]);
        for block in ["grass_block", "sand", "stone", "cactus", "water"] {
            assert_eq!(first.appearance(block), second.appearance(block));
        }
    }

    #[test]
    fn client_jar_mcmeta_animations_and_colormaps() {
        let Some(path) = std::env::var_os("LOCALAPPDATA")
            .map(|base| {
                std::path::PathBuf::from(base)
                    .join("MCSEEDR")
                    .join("jars")
                    .join("26.3")
                    .join("client-26.3.jar")
            })
            .filter(|path| path.exists())
        else {
            eprintln!("skipping mcmeta animation check: cached 26.3 client jar not found");
            return;
        };
        let Some(textures) = BlockTextures::load_from_client_jar(&path) else {
            return;
        };
        assert_eq!(textures.grass_color(0.8, 0.4), [145, 189, 89]);
        assert_eq!(textures.foliage_color(0.8, 0.4), [119, 171, 47]);
        let water_tile = textures.tile("water_still").expect("water tile");
        let water = textures
            .atlas
            .animations
            .iter()
            .find(|animation| animation.tile == water_tile)
            .expect("water_still animation");
        assert!(water.frames.len() >= 16);
        assert_eq!(water.frame_ms[0], 100);
        assert!(!water.interpolate);
        let lava_tile = textures.tile("lava_still").expect("lava tile");
        let lava = textures
            .atlas
            .animations
            .iter()
            .find(|animation| animation.tile == lava_tile)
            .expect("lava_still animation");
        assert!(lava.frames.len() > 20);
        assert_eq!(lava.frame_ms[0], 100);
        let portal_tile = textures.tile("nether_portal").expect("portal tile");
        let portal = textures
            .atlas
            .animations
            .iter()
            .find(|animation| animation.tile == portal_tile)
            .expect("nether_portal animation");
        assert!(portal.frames.len() > 1);
        let fire_tile = textures.tile("fire_0").expect("fire tile");
        let fire = textures
            .atlas
            .animations
            .iter()
            .find(|animation| animation.tile == fire_tile)
            .expect("fire_0 animation");
        assert!(fire.frames.len() > 16);
        let magma_tile = textures.tile("magma").expect("magma tile");
        let magma = textures
            .atlas
            .animations
            .iter()
            .find(|animation| animation.tile == magma_tile)
            .expect("magma animation");
        assert!(magma.interpolate);
        assert_eq!(magma.frame_ms[0], 400);
    }

    #[test]
    fn jar_blockstates_resolve_non_cube_models() {
        let Some(textures) = BlockTextures::load() else {
            eprintln!("skipping model asset check: no Minecraft client assets found");
            return;
        };
        let slab = textures.appearance_state("oak_slab", &[("type", "bottom")]);
        let slab_model = slab.model.expect("bottom slab model");
        assert!(!slab_model.quads.is_empty());
        assert!(slab_model.quads.iter().all(|quad| quad.tile != 0));
        assert!(slab.face_tiles[2] != 0);
        let slab_top = textures.appearance_state("oak_slab", &[("type", "top")]);
        assert!(slab_top.model.is_some());
        let double = textures.appearance_state("oak_slab", &[("type", "double")]);
        assert!(double.cube);
        let stairs_bottom = textures.appearance_state(
            "oak_stairs",
            &[
                ("facing", "east"),
                ("half", "bottom"),
                ("shape", "straight"),
            ],
        );
        let stairs_top = textures.appearance_state(
            "oak_stairs",
            &[("facing", "east"), ("half", "top"), ("shape", "straight")],
        );
        assert!(stairs_bottom.model.is_some());
        assert!(stairs_top.model.is_some());
        assert_ne!(stairs_bottom.model, stairs_top.model);
        let fence = textures.appearance_state(
            "oak_fence",
            &[
                ("north", "true"),
                ("east", "true"),
                ("south", "false"),
                ("west", "false"),
                ("waterlogged", "false"),
            ],
        );
        assert!(fence.model.is_some());
        let pane = textures.appearance_state(
            "glass_pane",
            &[
                ("north", "true"),
                ("east", "false"),
                ("south", "false"),
                ("west", "false"),
                ("waterlogged", "false"),
            ],
        );
        assert!(pane.model.is_some());
        let torch = textures.appearance_state("torch", &[("waterlogged", "false")]);
        assert!(torch.model.is_some());
        let wall_torch = textures.appearance_state(
            "wall_torch",
            &[("facing", "north"), ("waterlogged", "false")],
        );
        assert!(wall_torch.model.is_some());
        let lantern =
            textures.appearance_state("lantern", &[("hanging", "false"), ("waterlogged", "false")]);
        assert!(lantern.model.is_some());
        let snow = textures.appearance_state("snow", &[("layers", "3")]);
        assert!(snow.model.is_some());
        let farmland = textures.appearance_state("farmland", &[("moisture", "7")]);
        assert!(farmland.model.is_some());
        let wheat = textures.appearance_state("wheat", &[("age", "7")]);
        assert!(wheat.model.is_some());
        let vine = textures.appearance_state(
            "vine",
            &[
                ("north", "true"),
                ("east", "false"),
                ("south", "false"),
                ("west", "false"),
                ("up", "false"),
            ],
        );
        assert!(vine.model.is_some());
        let door = textures.appearance_state(
            "oak_door",
            &[
                ("facing", "east"),
                ("half", "lower"),
                ("hinge", "left"),
                ("open", "false"),
                ("powered", "false"),
            ],
        );
        assert!(door.model.is_some());
        let trapdoor = textures.appearance_state(
            "oak_trapdoor",
            &[
                ("facing", "north"),
                ("half", "bottom"),
                ("open", "false"),
                ("powered", "false"),
                ("waterlogged", "false"),
            ],
        );
        assert!(trapdoor.model.is_some());
        let ladder =
            textures.appearance_state("ladder", &[("facing", "north"), ("waterlogged", "false")]);
        assert!(ladder.model.is_some());
        let rail = textures.appearance_state(
            "rail",
            &[("shape", "north_south"), ("waterlogged", "false")],
        );
        assert!(rail.model.is_some());
        let button = textures.appearance_state(
            "oak_button",
            &[("face", "floor"), ("facing", "north"), ("powered", "false")],
        );
        assert!(button.model.is_some());
        let plate = textures.appearance_state("stone_pressure_plate", &[("powered", "false")]);
        assert!(plate.model.is_some());
        let chest = textures.appearance_state(
            "chest",
            &[
                ("facing", "north"),
                ("type", "single"),
                ("waterlogged", "false"),
            ],
        );
        let chest_model = chest.model.as_ref().expect("chest model");
        assert_eq!(chest_model.quads.len(), 18);
        assert!(chest_model.quads.iter().all(|quad| quad.entity_slot >= 98));
        let sign =
            textures.appearance_state("oak_sign", &[("rotation", "0"), ("waterlogged", "false")]);
        assert!(sign.model.as_ref().is_some_and(|model| !model.is_empty()));
        let wall_sign = textures.appearance_state(
            "oak_wall_sign",
            &[("facing", "north"), ("waterlogged", "false")],
        );
        assert!(
            wall_sign
                .model
                .as_ref()
                .is_some_and(|model| !model.is_empty())
        );
        let banner = textures.appearance_state(
            "white_banner",
            &[("rotation", "0"), ("waterlogged", "false")],
        );
        let banner_model = banner.model.as_ref().expect("banner model");
        assert!(
            banner_model
                .quads
                .iter()
                .any(|quad| quad.entity_slot == 117)
        );
        assert_eq!(special_boxes("chest", 1).unwrap().len(), 3);
        assert_eq!(special_boxes("white_banner", 1).unwrap().len(), 4);
        assert_eq!(special_boxes("oak_wall_sign", 1).unwrap().len(), 1);
        let mystery = textures.appearance_state("unregistered_test_block", &[]);
        assert!(mystery.cube);
    }

    fn cached_client_jar(version: &str) -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")?;
        let path = PathBuf::from(base)
            .join("MCSEEDR")
            .join("jars")
            .join(version)
            .join(format!("client-{version}.jar"));
        path.exists().then_some(path)
    }

    #[test]
    fn real_jar_required_block_models_cover_versions() {
        let required: &[(&str, &[(&str, &str)])] = &[
            (
                "oak_stairs",
                &[
                    ("facing", "east"),
                    ("half", "bottom"),
                    ("shape", "straight"),
                ],
            ),
            ("oak_slab", &[("type", "bottom")]),
            (
                "oak_fence",
                &[
                    ("north", "true"),
                    ("east", "false"),
                    ("south", "false"),
                    ("west", "false"),
                    ("waterlogged", "false"),
                ],
            ),
            (
                "oak_fence_gate",
                &[
                    ("facing", "north"),
                    ("in_wall", "false"),
                    ("open", "false"),
                    ("powered", "false"),
                ],
            ),
            (
                "cobblestone_wall",
                &[
                    ("north", "true"),
                    ("east", "false"),
                    ("south", "false"),
                    ("west", "false"),
                    ("up", "true"),
                    ("waterlogged", "false"),
                ],
            ),
            (
                "oak_door",
                &[
                    ("facing", "east"),
                    ("half", "lower"),
                    ("hinge", "left"),
                    ("open", "false"),
                    ("powered", "false"),
                ],
            ),
            (
                "oak_trapdoor",
                &[
                    ("facing", "north"),
                    ("half", "bottom"),
                    ("open", "false"),
                    ("powered", "false"),
                    ("waterlogged", "false"),
                ],
            ),
            ("torch", &[("waterlogged", "false")]),
            (
                "wall_torch",
                &[("facing", "north"), ("waterlogged", "false")],
            ),
            ("oak_sign", &[("rotation", "0"), ("waterlogged", "false")]),
            (
                "oak_wall_sign",
                &[("facing", "north"), ("waterlogged", "false")],
            ),
            (
                "white_banner",
                &[("rotation", "0"), ("waterlogged", "false")],
            ),
            (
                "red_bed",
                &[("facing", "north"), ("part", "head"), ("occupied", "false")],
            ),
            (
                "chest",
                &[
                    ("facing", "north"),
                    ("type", "single"),
                    ("waterlogged", "false"),
                ],
            ),
            ("ladder", &[("facing", "north"), ("waterlogged", "false")]),
            (
                "rail",
                &[("shape", "north_south"), ("waterlogged", "false")],
            ),
            (
                "redstone_wire",
                &[
                    ("north", "none"),
                    ("east", "none"),
                    ("south", "none"),
                    ("west", "none"),
                    ("power", "0"),
                ],
            ),
            (
                "repeater",
                &[
                    ("facing", "north"),
                    ("delay", "1"),
                    ("locked", "false"),
                    ("powered", "false"),
                ],
            ),
            (
                "comparator",
                &[
                    ("facing", "north"),
                    ("mode", "compare"),
                    ("powered", "false"),
                ],
            ),
            (
                "lever",
                &[("face", "floor"), ("facing", "north"), ("powered", "false")],
            ),
            (
                "oak_button",
                &[("face", "floor"), ("facing", "north"), ("powered", "false")],
            ),
            ("stone_pressure_plate", &[("powered", "false")]),
            ("poppy", &[]),
            ("wheat", &[("age", "7")]),
            ("oak_sapling", &[("stage", "0")]),
            ("short_grass", &[]),
            ("fern", &[]),
            ("dead_bush", &[]),
            ("cactus", &[("age", "0")]),
            ("sugar_cane", &[("age", "0")]),
            (
                "glass_pane",
                &[
                    ("north", "true"),
                    ("east", "false"),
                    ("south", "false"),
                    ("west", "false"),
                    ("waterlogged", "false"),
                ],
            ),
            (
                "iron_bars",
                &[
                    ("north", "true"),
                    ("east", "false"),
                    ("south", "false"),
                    ("west", "false"),
                    ("waterlogged", "false"),
                ],
            ),
            ("chain", &[("axis", "y"), ("waterlogged", "false")]),
            ("lantern", &[("hanging", "false"), ("waterlogged", "false")]),
        ];
        let mut checked_versions = 0usize;
        for version in ["26.3", "1.20.4", "1.18"] {
            let Some(path) = cached_client_jar(version) else {
                continue;
            };
            let Some(textures) = BlockTextures::load_from_client_jar(&path) else {
                continue;
            };
            checked_versions += 1;
            let mut resolved = 0usize;
            let mut missing = Vec::new();
            for (block, props) in required {
                let mut state = textures.appearance_state(block, props);
                if state.model.is_none()
                    && state.plant_tile == 0
                    && !state.cube
                    && *block == "short_grass"
                {
                    state = textures.appearance_state("grass", props);
                }
                let ok = state.model.as_ref().is_some_and(|model| !model.is_empty())
                    || state.plant_tile != 0
                    || state.cube;
                if ok {
                    resolved += 1;
                } else {
                    missing.push(*block);
                }
            }
            eprintln!(
                "BLOCK MODEL COVERAGE version={} required={} resolved={} missing={:?}",
                version,
                required.len(),
                resolved,
                missing
            );
            assert!(missing.is_empty(), "{version} missing {missing:?}");
            assert_eq!(resolved, required.len());
            let glass = textures.appearance_state("glass", &[]);
            assert!(
                glass
                    .model
                    .as_ref()
                    .is_some_and(|model| model.quads.iter().all(|quad| quad.translucent))
            );
            let ice = textures.appearance_state("ice", &[]);
            assert!(
                ice.model
                    .as_ref()
                    .is_some_and(|model| model.quads.iter().all(|quad| quad.translucent))
            );
            let stairs = textures.appearance_state(
                "oak_stairs",
                &[
                    ("facing", "east"),
                    ("half", "bottom"),
                    ("shape", "straight"),
                ],
            );
            assert!(stairs.model.is_some());
            let tinted = textures.appearance_state("short_grass", &[]);
            let tinted = if tinted.model.is_none() {
                textures.appearance_state("grass", &[])
            } else {
                tinted
            };
            if let Some(model) = &tinted.model {
                assert!(model.quads.iter().any(|quad| quad.tint_index >= 0));
            }
        }
        if checked_versions == 0 {
            eprintln!("skipping real jar block model coverage: no cached client jars");
        }
    }

    #[test]
    #[ignore]
    fn entity_and_block_coverage_across_cached_jars() {
        let Some(base) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let jars_dir = PathBuf::from(base).join("MCSEEDR").join("jars");
        let Ok(entries) = fs::read_dir(&jars_dir) else {
            return;
        };
        let mut versions: Vec<String> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        versions.sort();
        let mut loaded = 0usize;
        let mut total_slots = 0usize;
        for version in versions {
            let path = jars_dir
                .join(&version)
                .join(format!("client-{version}.jar"));
            if !path.is_file() {
                continue;
            }
            let Some(textures) = BlockTextures::load_from_client_jar(&path) else {
                continue;
            };
            loaded += 1;
            let slots = (textures.atlas.entity_mask & ((1u128 << 98) - 1)).count_ones();
            total_slots += slots as usize;
            eprintln!(
                "COVERAGE version={} blocks={} textures={} entity_slots={} tall_slots={} legacy={}",
                version,
                textures.block_count(),
                textures.texture_count,
                slots,
                textures.atlas.entity_tall_mask.count_ones(),
                textures.is_legacy()
            );
        }
        eprintln!(
            "COVERAGE total jars={} average_entity_slots={:.1}",
            loaded,
            if loaded > 0 {
                total_slots as f64 / loaded as f64
            } else {
                0.0
            }
        );
    }
}
