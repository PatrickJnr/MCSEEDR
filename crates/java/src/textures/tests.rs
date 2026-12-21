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
    assert_eq!(textures.dry_foliage_color(0.8, 0.4), [163, 117, 70]);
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
            ice.cube
                || ice
                    .model
                    .as_ref()
                    .is_some_and(|model| model.quads.iter().all(|quad| !quad.translucent))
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

#[test]
fn end_portal_and_gateway_use_jar_fx_layers_only() {
    let Some(textures) = BlockTextures::load() else {
        return;
    };
    for name in ["end_portal", "end_gateway"] {
        let state = textures.appearance_state(name, &[]);
        assert!(!state.cube);
        assert_eq!(state.face_tiles, [0; 6]);
        assert!(state.model.is_none());
    }
    let fx = textures.atlas.fx.as_ref().expect("jar end portal texture");
    assert_eq!((fx.width, fx.height), (256, 256));
    let sky = textures
        .atlas
        .end_sky
        .as_ref()
        .expect("jar end sky texture");
    assert_eq!((sky.width, sky.height), (128, 128));
}
