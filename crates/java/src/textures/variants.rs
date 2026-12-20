use super::*;

#[derive(Clone, Debug)]
pub struct EntityVariantTexture {
    pub kind: &'static str,
    pub label: String,
    pub pixels: Vec<u8>,
    pub tall: bool,
    pub model: Option<&'static str>,
    pub overlays: Vec<(u32, Vec<u8>)>,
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

const VILLAGER_TYPES: [&str; 7] = [
    "desert", "jungle", "plains", "savanna", "snow", "swamp", "taiga",
];

const CAREER_LEVELS: [&str; 5] = ["stone", "iron", "gold", "emerald", "diamond"];

const CAT_VARIANTS: [(&str, &str); 11] = [
    ("all_black", "cat/cat_all_black.png"),
    ("black", "cat/cat_black.png"),
    ("british_shorthair", "cat/cat_british_shorthair.png"),
    ("calico", "cat/cat_calico.png"),
    ("jellie", "cat/cat_jellie.png"),
    ("persian", "cat/cat_persian.png"),
    ("ragdoll", "cat/cat_ragdoll.png"),
    ("red", "cat/cat_red.png"),
    ("siamese", "cat/cat_siamese.png"),
    ("tabby", "cat/cat_tabby.png"),
    ("white", "cat/cat_white.png"),
];

const WOLF_VARIANTS: [(&str, &str); 8] = [
    ("ashen", "wolf/wolf_ashen.png"),
    ("black", "wolf/wolf_black.png"),
    ("chestnut", "wolf/wolf_chestnut.png"),
    ("rusty", "wolf/wolf_rusty.png"),
    ("snowy", "wolf/wolf_snowy.png"),
    ("spotted", "wolf/wolf_spotted.png"),
    ("striped", "wolf/wolf_striped.png"),
    ("woods", "wolf/wolf_woods.png"),
];

const HORSE_VARIANTS: [(&str, &str); 6] = [
    ("black", "horse/horse_black.png"),
    ("chestnut", "horse/horse_chestnut.png"),
    ("creamy", "horse/horse_creamy.png"),
    ("darkbrown", "horse/horse_darkbrown.png"),
    ("gray", "horse/horse_gray.png"),
    ("white", "horse/horse_white.png"),
];

const HORSE_MARKINGS: [(&str, &str); 4] = [
    ("white", "horse/horse_markings_white.png"),
    ("whitedots", "horse/horse_markings_whitedots.png"),
    ("whitefield", "horse/horse_markings_whitefield.png"),
    ("blackdots", "horse/horse_markings_blackdots.png"),
];

const LLAMA_VARIANTS: [(&str, &str); 3] = [
    ("brown", "llama/llama_brown.png"),
    ("gray", "llama/llama_gray.png"),
    ("white", "llama/llama_white.png"),
];

const PARROT_VARIANTS: [(&str, &str); 4] = [
    ("blue", "parrot/parrot_blue.png"),
    ("green", "parrot/parrot_green.png"),
    ("yellow_blue", "parrot/parrot_yellow_blue.png"),
    ("grey", "parrot/parrot_grey.png"),
];

const AXOLOTL_VARIANTS: [(&str, &str); 4] = [
    ("wild", "axolotl/axolotl_wild.png"),
    ("gold", "axolotl/axolotl_gold.png"),
    ("cyan", "axolotl/axolotl_cyan.png"),
    ("blue", "axolotl/axolotl_blue.png"),
];

const FROG_VARIANTS: [(&str, &str); 2] = [
    ("warm", "frog/frog_warm.png"),
    ("cold", "frog/frog_cold.png"),
];

const DYE_COLORS: [(&str, [u8; 3]); 16] = [
    ("white", [249, 255, 255]),
    ("orange", [249, 128, 29]),
    ("magenta", [199, 78, 189]),
    ("light_blue", [58, 175, 217]),
    ("yellow", [249, 198, 39]),
    ("lime", [112, 185, 25]),
    ("pink", [237, 141, 172]),
    ("gray", [62, 68, 71]),
    ("light_gray", [142, 142, 134]),
    ("cyan", [21, 137, 145]),
    ("purple", [121, 42, 172]),
    ("blue", [53, 57, 157]),
    ("brown", [114, 71, 40]),
    ("green", [84, 109, 27]),
    ("red", [161, 39, 34]),
    ("black", [20, 21, 25]),
];

const EXTRA_TEXTS: [(&str, &str, &str, &[&str]); 10] = [
    (
        "cave_spider",
        "cave_spider",
        "cave_spider",
        &["spider/cave_spider.png"],
    ),
    (
        "illusioner",
        "illusioner",
        "illusioner",
        &["illager/illusioner.png"],
    ),
    (
        "armor_stand",
        "armor_stand",
        "armor_stand",
        &["armorstand/armorstand.png"],
    ),
    (
        "zombified_piglin",
        "zombified_piglin",
        "zombified_piglin",
        &["piglin/zombified_piglin.png"],
    ),
    (
        "piglin_brute",
        "piglin_brute",
        "piglin_brute",
        &["piglin/piglin_brute.png"],
    ),
    ("zoglin", "zoglin", "zoglin", &["hoglin/zoglin.png"]),
    ("giant", "giant", "giant", &["zombie/zombie.png"]),
    (
        "zombie_nautilus",
        "zombie_nautilus",
        "zombie_nautilus",
        &["nautilus/zombie_nautilus.png"],
    ),
    (
        "zombie_nautilus_coral",
        "zombie_nautilus_coral",
        "zombie_nautilus_coral",
        &["nautilus/zombie_nautilus_coral.png"],
    ),
    (
        "sniffer",
        "sniffer:baby",
        "snifflet",
        &["sniffer/snifflet.png"],
    ),
];

const BABY_TEXTS: [(&str, &str, &str, &[&str]); 29] = [
    (
        "armadillo",
        "armadillo:baby",
        "baby_armadillo",
        &["armadillo/armadillo_baby.png"],
    ),
    (
        "axolotl",
        "axolotl:baby_lucy",
        "baby_axolotl",
        &["axolotl/axolotl_lucy_baby.png"],
    ),
    ("bee", "bee:baby", "baby_bee", &["bee/bee_baby.png"]),
    (
        "camel",
        "camel:baby",
        "baby_camel",
        &["camel/camel_baby.png"],
    ),
    (
        "chicken",
        "chicken:baby",
        "baby_chicken",
        &["chicken/chicken_temperate_baby.png"],
    ),
    (
        "cow",
        "cow:baby",
        "baby_cow",
        &["cow/cow_temperate_baby.png"],
    ),
    (
        "dolphin",
        "dolphin:baby",
        "baby_dolphin",
        &["dolphin/dolphin_baby.png"],
    ),
    (
        "donkey",
        "donkey:baby",
        "baby_donkey",
        &["horse/donkey_baby.png"],
    ),
    (
        "horse",
        "horse:baby",
        "baby_horse",
        &["horse/horse_brown_baby.png"],
    ),
    ("cat", "cat:baby", "baby_cat", &["cat/cat_black_baby.png"]),
    (
        "ocelot",
        "ocelot:baby",
        "baby_ocelot",
        &["cat/ocelot_baby.png"],
    ),
    ("fox", "fox:baby", "baby_fox", &["fox/fox_baby.png"]),
    ("goat", "goat:baby", "baby_goat", &["goat/goat_baby.png"]),
    (
        "llama",
        "llama:baby",
        "baby_llama",
        &["llama/llama_creamy_baby.png"],
    ),
    (
        "panda",
        "panda:baby",
        "baby_panda",
        &["panda/panda_baby.png"],
    ),
    (
        "pig",
        "pig:baby",
        "baby_pig",
        &["pig/pig_temperate_baby.png"],
    ),
    (
        "polar_bear",
        "polar_bear:baby",
        "baby_polar_bear",
        &["bear/polarbear_baby.png"],
    ),
    (
        "rabbit",
        "rabbit:baby",
        "baby_rabbit",
        &["rabbit/rabbit_white_baby.png"],
    ),
    (
        "sheep",
        "sheep:baby",
        "baby_sheep",
        &["sheep/sheep_baby.png"],
    ),
    (
        "squid",
        "squid:baby",
        "baby_squid",
        &["squid/squid_baby.png"],
    ),
    (
        "glow_squid",
        "glow_squid:baby",
        "baby_squid",
        &["squid/glow_squid_baby.png"],
    ),
    (
        "turtle",
        "turtle:baby",
        "baby_turtle",
        &["turtle/turtle_baby.png"],
    ),
    ("wolf", "wolf:baby", "baby_wolf", &["wolf/wolf_baby.png"]),
    (
        "hoglin",
        "hoglin:baby",
        "baby_hoglin",
        &["hoglin/hoglin_baby.png"],
    ),
    (
        "piglin",
        "piglin:baby",
        "baby_piglin",
        &["piglin/piglin_baby.png"],
    ),
    (
        "zombified_piglin",
        "zombified_piglin:baby",
        "baby_zombified_piglin",
        &["piglin/zombified_piglin_baby.png"],
    ),
    (
        "strider",
        "strider:baby",
        "baby_strider",
        &["strider/strider_baby.png"],
    ),
    (
        "zombie",
        "zombie:baby",
        "baby_zombie",
        &["zombie/zombie_baby.png"],
    ),
    (
        "husk",
        "husk:baby",
        "baby_zombie",
        &["zombie/husk_baby.png"],
    ),
];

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

fn variant_pixels(root: &Root, rel: &str) -> Option<Vec<u8>> {
    variant_png(root, rel, 64).map(|(pixels, _, _)| pixels)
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

fn tint_pixels(pixels: &[u8], tint: [u8; 3]) -> Vec<u8> {
    let mut out = pixels.to_vec();
    for pixel in out.as_chunks_mut::<4>().0 {
        for channel in 0..3 {
            pixel[channel] = ((pixel[channel] as u32 * tint[channel] as u32) / 255) as u8;
        }
    }
    out
}

fn composite_layers(base: Vec<u8>, overlays: &[Vec<u8>]) -> Vec<u8> {
    let mut out = base;
    for overlay in overlays {
        out = composite_overlay(&out, overlay);
    }
    out
}

fn push_variant(
    out: &mut Vec<EntityVariantTexture>,
    kind: &'static str,
    label: String,
    model: Option<&'static str>,
    pixels: Option<(Vec<u8>, u32)>,
    overlays: Vec<(u32, Vec<u8>)>,
) {
    let (pixels, tall) = match pixels {
        Some((pixels, height)) => (pixels, height > 32),
        None => (Vec::new(), false),
    };
    out.push(EntityVariantTexture {
        kind,
        label,
        pixels,
        tall,
        model,
        overlays,
    });
}

fn push_file(
    root: &Root,
    out: &mut Vec<EntityVariantTexture>,
    kind: &'static str,
    label: &str,
    model: Option<&'static str>,
    rel: &str,
) {
    let loaded = variant_png(root, rel, 64).map(|(pixels, _, height)| (pixels, height));
    push_variant(out, kind, label.to_string(), model, loaded, Vec::new());
}

fn push_composite(
    root: &Root,
    out: &mut Vec<EntityVariantTexture>,
    kind: &'static str,
    label: &str,
    model: Option<&'static str>,
    base_rel: &str,
    overlay_rels: &[&str],
) {
    let base = variant_png(root, base_rel, 64);
    let pixels = base.and_then(|(base_pixels, _, height)| {
        let mut overlays = Vec::new();
        for rel in overlay_rels {
            let overlay = variant_png(root, rel, 64)?.0;
            overlays.push(overlay);
        }
        Some((composite_layers(base_pixels, &overlays), height))
    });
    push_variant(out, kind, label.to_string(), model, pixels, Vec::new());
}

fn push_sheep_color(
    out: &mut Vec<EntityVariantTexture>,
    base: &[u8],
    wool: &[u8],
    name: &str,
    tint: [u8; 3],
) {
    push_variant(
        out,
        "sheep",
        format!("sheep:{name}"),
        None,
        Some((base.to_vec(), 32)),
        vec![(118, tint_pixels(wool, tint))],
    );
}

pub fn load_entity_variants(path: &Path) -> Vec<EntityVariantTexture> {
    let Some(root) = Root::open(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (label, rels) in RABBIT_VARIANT_PATHS {
        let loaded = rels
            .iter()
            .find_map(|rel| variant_png(&root, rel, 64))
            .map(|(pixels, _, height)| (pixels, height));
        push_variant(
            &mut out,
            "rabbit",
            format!("rabbit:{label}"),
            None,
            loaded,
            Vec::new(),
        );
    }
    let fish_shapes: [(&str, &str, [u8; 3], [u8; 3]); 2] = [
        ("a", "fish/tropical_a.png", [235, 130, 45], [245, 245, 245]),
        ("b", "fish/tropical_b.png", [60, 125, 220], [245, 215, 70]),
    ];
    for (shape_label, shape_path, base_tint, pattern_tint) in fish_shapes {
        let shape = variant_pixels(&root, shape_path);
        let model = if shape_label == "b" {
            Some("tropical_fish_b")
        } else {
            None
        };
        let base_label = format!("tropical_fish:{shape_label}");
        let pixels = shape
            .as_ref()
            .map(|shape| tropical_composite(shape, None, base_tint, pattern_tint));
        push_variant(
            &mut out,
            "tropical_fish",
            base_label,
            model,
            pixels.map(|pixels| (pixels, 32)),
            Vec::new(),
        );
        for pattern in 1..=6 {
            let rel = format!("fish/tropical_{shape_label}_pattern_{pattern}.png");
            let pattern_pixels = variant_pixels(&root, &rel);
            let label = format!("tropical_fish:{shape_label}_pattern_{pattern}");
            let pixels = shape.as_ref().and_then(|shape| {
                pattern_pixels.as_ref().map(|pattern| {
                    tropical_composite(shape, Some(pattern), base_tint, pattern_tint)
                })
            });
            push_variant(
                &mut out,
                "tropical_fish",
                label,
                model,
                pixels.map(|pixels| (pixels, 32)),
                Vec::new(),
            );
        }
    }
    push_file(
        &root,
        &mut out,
        "pufferfish",
        "pufferfish:mid",
        Some("pufferfish_mid"),
        "fish/pufferfish.png",
    );
    push_file(
        &root,
        &mut out,
        "pufferfish",
        "pufferfish:small",
        Some("pufferfish_small"),
        "fish/pufferfish.png",
    );
    let base_villager = variant_pixels(&root, "villager/villager.png")
        .or_else(|| variant_pixels(&root, "villager/profession/none.png"));
    if let Some(base) = &base_villager {
        for kind in VILLAGER_TYPES {
            if let Some(overlay) = variant_pixels(&root, &format!("villager/type/{kind}.png")) {
                let label = format!("villager:type_{kind}");
                let pixels = composite_layers(base.clone(), &[overlay]);
                push_variant(
                    &mut out,
                    "villager",
                    label,
                    None,
                    Some((pixels, 64)),
                    Vec::new(),
                );
            }
        }
        for level in CAREER_LEVELS {
            let mut overlays = Vec::new();
            if let Some(profession) = variant_pixels(&root, "villager/profession/farmer.png") {
                overlays.push(profession);
            }
            if let Some(badge) =
                variant_pixels(&root, &format!("villager/profession_level/{level}.png"))
            {
                overlays.push(badge);
            }
            let label = format!("villager:career_{level}");
            let pixels = composite_layers(base.clone(), &overlays);
            push_variant(
                &mut out,
                "villager",
                label,
                None,
                Some((pixels, 64)),
                Vec::new(),
            );
        }
        if let Some(overlay) = variant_pixels(&root, "villager/baby/plains.png")
            && let Some(baby) = variant_pixels(&root, "villager/villager_baby.png")
        {
            let pixels = composite_layers(baby, &[overlay]);
            push_variant(
                &mut out,
                "villager",
                "villager:baby".to_string(),
                Some("baby_villager"),
                Some((pixels, 64)),
                Vec::new(),
            );
        }
    }
    let base_zombie_villager = variant_pixels(&root, "zombie_villager/zombie_villager.png");
    if let Some(base) = &base_zombie_villager {
        for kind in VILLAGER_TYPES {
            if kind == "plains" {
                continue;
            }
            if let Some(overlay) =
                variant_pixels(&root, &format!("zombie_villager/type/{kind}.png"))
            {
                let label = format!("zombie_villager:type_{kind}");
                let pixels = composite_layers(base.clone(), &[overlay]);
                push_variant(
                    &mut out,
                    "zombie_villager",
                    label,
                    None,
                    Some((pixels, 64)),
                    Vec::new(),
                );
            }
        }
        let plains = variant_pixels(&root, "zombie_villager/type/plains.png");
        for profession in VILLAGER_PROFESSIONS {
            let overlay = variant_pixels(
                &root,
                &format!("zombie_villager/profession/{profession}.png"),
            );
            if let Some(overlay) = overlay {
                let mut layers = Vec::new();
                if let Some(plains) = &plains {
                    layers.push(plains.clone());
                }
                layers.push(overlay);
                let label = format!("zombie_villager:{profession}");
                let pixels = composite_layers(base.clone(), &layers);
                push_variant(
                    &mut out,
                    "zombie_villager",
                    label,
                    None,
                    Some((pixels, 64)),
                    Vec::new(),
                );
            }
        }
        if let Some(overlay) = variant_pixels(&root, "zombie_villager/baby/plains.png")
            && let Some(baby) = variant_pixels(&root, "zombie_villager/zombie_villager_baby.png")
        {
            let pixels = composite_layers(baby, &[overlay]);
            push_variant(
                &mut out,
                "zombie_villager",
                "zombie_villager:baby".to_string(),
                Some("baby_zombie_villager"),
                Some((pixels, 64)),
                Vec::new(),
            );
        }
    }
    for (kind, label, model, rels) in EXTRA_TEXTS {
        let loaded = rels
            .iter()
            .find_map(|rel| variant_png(&root, rel, 64))
            .map(|(pixels, _, height)| (pixels, height));
        push_variant(
            &mut out,
            kind,
            label.to_string(),
            Some(model),
            loaded,
            Vec::new(),
        );
    }
    for (kind, label, model, rels) in BABY_TEXTS {
        let loaded = rels
            .iter()
            .find_map(|rel| variant_png(&root, rel, 64))
            .map(|(pixels, _, height)| (pixels, height));
        push_variant(
            &mut out,
            kind,
            label.to_string(),
            Some(model),
            loaded,
            Vec::new(),
        );
    }
    if let Some((base, _, _)) = variant_png(&root, "zombie/drowned_baby.png", 64) {
        let pixels = variant_pixels(&root, "zombie/drowned_outer_layer_baby.png")
            .map(|overlay| composite_layers(base.clone(), &[overlay]))
            .unwrap_or(base);
        push_variant(
            &mut out,
            "drowned",
            "drowned:baby".to_string(),
            Some("baby_drowned"),
            Some((pixels, 64)),
            Vec::new(),
        );
    }
    for (kind, label, model, rel) in [
        ("cow", "cow:cold", None, "cow/cow_cold.png"),
        ("cow", "cow:warm", None, "cow/cow_warm.png"),
        ("pig", "pig:cold", None, "pig/pig_cold.png"),
        ("pig", "pig:warm", None, "pig/pig_warm.png"),
        ("chicken", "chicken:cold", None, "chicken/chicken_cold.png"),
        ("chicken", "chicken:warm", None, "chicken/chicken_warm.png"),
        (
            "mooshroom",
            "mooshroom:brown",
            None,
            "cow/mooshroom_brown.png",
        ),
        ("fox", "fox:snow", None, "fox/fox_snow.png"),
        ("panda", "panda:brown", None, "panda/panda_brown.png"),
    ] {
        push_file(&root, &mut out, kind, label, model, rel);
    }
    if let (Some(base), Some(wool)) = (
        variant_pixels(&root, "sheep/sheep.png"),
        variant_pixels(&root, "sheep/sheep_wool.png"),
    ) {
        for (name, tint) in DYE_COLORS {
            push_sheep_color(&mut out, &base, &wool, name, tint);
        }
    }
    for (name, rel) in CAT_VARIANTS {
        if name == "black" {
            continue;
        }
        push_file(&root, &mut out, "cat", &format!("cat:{name}"), None, rel);
    }
    if let Some((base, _, _)) = variant_png(&root, "wolf/wolf.png", 64) {
        for (name, rel) in WOLF_VARIANTS {
            push_file(&root, &mut out, "wolf", &format!("wolf:{name}"), None, rel);
        }
        if let Some(collar) = variant_pixels(&root, "wolf/wolf_collar.png") {
            let tinted = tint_pixels(&collar, DYE_COLORS[14].1);
            let pixels = composite_overlay(&base, &tinted);
            push_variant(
                &mut out,
                "wolf",
                "wolf:pale_tamed".to_string(),
                None,
                Some((pixels, 32)),
                Vec::new(),
            );
        }
    }
    for (name, rel) in HORSE_VARIANTS {
        push_file(
            &root,
            &mut out,
            "horse",
            &format!("horse:{name}"),
            None,
            rel,
        );
    }
    for (name, rel) in HORSE_MARKINGS {
        push_composite(
            &root,
            &mut out,
            "horse",
            &format!("horse:brown_{name}"),
            None,
            "horse/horse_brown.png",
            &[rel],
        );
    }
    for (name, rel) in LLAMA_VARIANTS {
        push_file(
            &root,
            &mut out,
            "llama",
            &format!("llama:{name}"),
            None,
            rel,
        );
    }
    for (name, rel) in PARROT_VARIANTS {
        push_file(
            &root,
            &mut out,
            "parrot",
            &format!("parrot:{name}"),
            None,
            rel,
        );
    }
    for (name, rel) in AXOLOTL_VARIANTS {
        push_file(
            &root,
            &mut out,
            "axolotl",
            &format!("axolotl:{name}"),
            None,
            rel,
        );
    }
    for (name, rel) in FROG_VARIANTS {
        push_file(&root, &mut out, "frog", &format!("frog:{name}"), None, rel);
    }
    for (name, _) in DYE_COLORS {
        if name == "white" {
            continue;
        }
        let rel = format!("shulker/shulker_{name}.png");
        push_file(
            &root,
            &mut out,
            "shulker",
            &format!("shulker:{name}"),
            None,
            &rel,
        );
    }
    for (name, rel) in [
        ("wild", "axolotl/axolotl_wild_baby.png"),
        ("gold", "axolotl/axolotl_gold_baby.png"),
        ("cyan", "axolotl/axolotl_cyan_baby.png"),
        ("blue", "axolotl/axolotl_blue_baby.png"),
    ] {
        push_file(
            &root,
            &mut out,
            "axolotl",
            &format!("axolotl:baby_{name}"),
            Some("baby_axolotl"),
            rel,
        );
    }
    for (name, rel) in CAT_VARIANTS {
        let rel = rel.replace(".png", "_baby.png");
        push_file(
            &root,
            &mut out,
            "cat",
            &format!("cat:baby_{name}"),
            Some("baby_cat"),
            &rel,
        );
    }
    if let Some((base, _, _)) = variant_png(&root, "cat/cat_black_baby.png", 64)
        && let Some(collar) = variant_pixels(&root, "cat/cat_collar_baby.png")
    {
        let tinted = tint_pixels(&collar, DYE_COLORS[14].1);
        let pixels = composite_overlay(&base, &tinted);
        push_variant(
            &mut out,
            "cat",
            "cat:baby_black_tamed".to_string(),
            Some("baby_cat"),
            Some((pixels, 64)),
            Vec::new(),
        );
    }
    if let Some((base, _, _)) = variant_png(&root, "cat/cat_black.png", 64)
        && let Some(collar) = variant_pixels(&root, "cat/cat_collar.png")
    {
        let tinted = tint_pixels(&collar, DYE_COLORS[14].1);
        let pixels = composite_overlay(&base, &tinted);
        push_variant(
            &mut out,
            "cat",
            "cat:black_tamed".to_string(),
            None,
            Some((pixels, 32)),
            Vec::new(),
        );
    }
    for (name, _) in WOLF_VARIANTS {
        push_file(
            &root,
            &mut out,
            "wolf",
            &format!("wolf:baby_{name}"),
            Some("baby_wolf"),
            &format!("wolf/wolf_{name}_baby.png"),
        );
    }
    if let Some((base, _, _)) = variant_png(&root, "wolf/wolf_baby.png", 64)
        && let Some(collar) = variant_pixels(&root, "wolf/wolf_collar_baby.png")
    {
        let tinted = tint_pixels(&collar, DYE_COLORS[14].1);
        let pixels = composite_overlay(&base, &tinted);
        push_variant(
            &mut out,
            "wolf",
            "wolf:baby_tamed".to_string(),
            Some("baby_wolf"),
            Some((pixels, 32)),
            Vec::new(),
        );
    }
    for (name, _) in HORSE_VARIANTS {
        push_file(
            &root,
            &mut out,
            "horse",
            &format!("horse:baby_{name}"),
            Some("baby_horse"),
            &format!("horse/horse_{name}_baby.png"),
        );
    }
    for (name, _) in HORSE_MARKINGS {
        push_composite(
            &root,
            &mut out,
            "horse",
            &format!("horse:baby_brown_{name}"),
            Some("baby_horse"),
            "horse/horse_brown_baby.png",
            &[&format!("horse/horse_markings_{name}_baby.png")],
        );
    }
    push_file(
        &root,
        &mut out,
        "skeleton_horse",
        "skeleton_horse:baby",
        Some("baby_horse"),
        "horse/horse_skeleton_baby.png",
    );
    push_file(
        &root,
        &mut out,
        "zombie_horse",
        "zombie_horse:baby",
        Some("baby_horse"),
        "horse/horse_zombie_baby.png",
    );
    push_file(
        &root,
        &mut out,
        "mule",
        "mule:baby",
        Some("baby_donkey"),
        "horse/mule_baby.png",
    );
    for (label, _) in RABBIT_VARIANT_PATHS {
        if label == "white" {
            continue;
        }
        push_file(
            &root,
            &mut out,
            "rabbit",
            &format!("rabbit:baby_{label}"),
            Some("baby_rabbit"),
            &format!("rabbit/rabbit_{label}_baby.png"),
        );
    }
    for (name, _) in LLAMA_VARIANTS {
        push_file(
            &root,
            &mut out,
            "llama",
            &format!("llama:baby_{name}"),
            Some("baby_llama"),
            &format!("llama/llama_{name}_baby.png"),
        );
    }
    push_composite(
        &root,
        &mut out,
        "trader_llama",
        "trader_llama:baby",
        Some("baby_llama"),
        "llama/llama_creamy_baby.png",
        &["equipment/llama_body/trader_llama_baby.png"],
    );
    for (kind, label, model, rel) in [
        ("cow", "cow:baby_cold", "baby_cow", "cow/cow_cold_baby.png"),
        ("cow", "cow:baby_warm", "baby_cow", "cow/cow_warm_baby.png"),
        ("pig", "pig:baby_cold", "baby_pig", "pig/pig_cold_baby.png"),
        ("pig", "pig:baby_warm", "baby_pig", "pig/pig_warm_baby.png"),
        (
            "chicken",
            "chicken:baby_cold",
            "baby_chicken",
            "chicken/chicken_cold_baby.png",
        ),
        (
            "chicken",
            "chicken:baby_warm",
            "baby_chicken",
            "chicken/chicken_warm_baby.png",
        ),
        (
            "mooshroom",
            "mooshroom:baby_brown",
            "baby_cow",
            "cow/mooshroom_brown_baby.png",
        ),
        (
            "mooshroom",
            "mooshroom:baby_red",
            "baby_cow",
            "cow/mooshroom_red_baby.png",
        ),
        ("fox", "fox:baby_snow", "baby_fox", "fox/fox_snow_baby.png"),
        (
            "panda",
            "panda:baby_brown",
            "baby_panda",
            "panda/brown_panda_baby.png",
        ),
        (
            "strider",
            "strider:baby_cold",
            "baby_strider",
            "strider/strider_cold_baby.png",
        ),
        (
            "zoglin",
            "zoglin:baby",
            "baby_hoglin",
            "hoglin/zoglin_baby.png",
        ),
    ] {
        push_file(&root, &mut out, kind, label, Some(model), rel);
    }
    out
}
