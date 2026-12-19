use super::*;

pub(super) const SPECIAL_ENTITY_PATHS: [(u32, &str); 30] = [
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
    (118, "sheep/sheep_wool.png"),
    (119, "villager/type/desert.png"),
    (120, "villager/type/jungle.png"),
    (121, "villager/type/plains.png"),
    (122, "villager/type/savanna.png"),
    (123, "villager/type/snow.png"),
    (124, "villager/type/swamp.png"),
    (125, "villager/type/taiga.png"),
    (126, "cat/cat_collar.png"),
    (127, "wolf/wolf_collar.png"),
];

pub(super) const ENTITY_PATHS: [&[&str]; 98] = [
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

pub(super) const RABBIT_VARIANT_PATHS: [(&str, &[&str]); 8] = [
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

pub(super) const VILLAGER_PROFESSIONS: [&str; 14] = [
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

pub(super) const CAREER_LEVELS: [&str; 5] = ["stone", "iron", "gold", "emerald", "diamond"];

pub(super) fn variant_png(root: &Root, rel: &str, target: usize) -> Option<(Vec<u8>, u32, u32)> {
    let rels = [
        format!("assets/minecraft/textures/entity/{rel}"),
        format!("textures/entity/{rel}"),
        format!("entity/{rel}"),
    ];
    rels.iter()
        .find_map(|path| root.read(path))
        .and_then(|bytes| decode_png_fit(&bytes, target))
}

pub(super) fn composite_overlay(base: &[u8], overlay: &[u8]) -> Vec<u8> {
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

pub(super) fn variant_from_read(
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

pub(super) fn tropical_composite(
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
