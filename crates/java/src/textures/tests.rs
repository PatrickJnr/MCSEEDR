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
    let dead_bush_state = textures.appearance_state("dead_bush", &[]);
    let dead_bush_model = dead_bush_state.model.expect("dead bush cross model");
    assert_eq!(dead_bush_model.quads.len(), 4);
    for quad in &dead_bush_model.quads {
        assert_eq!(quad.tint_index, -1);
        assert!((quad.shade - 1.0).abs() < 1e-5);
        for corner in quad.corners {
            assert!((corner[0] - 0.05).abs() < 1e-4 || (corner[0] - 0.95).abs() < 1e-4);
            assert!((corner[2] - 0.05).abs() < 1e-4 || (corner[2] - 0.95).abs() < 1e-4);
        }
    }
    let short_grass = textures.appearance_state("short_grass", &[]);
    let short_grass_model = short_grass.model.expect("short grass cross model");
    assert!(
        short_grass_model
            .quads
            .iter()
            .all(|quad| quad.tint_index == 0 && (quad.shade - 1.0).abs() < 1e-5)
    );
    let dandelion = textures.appearance_state("dandelion", &[]);
    let dandelion_model = dandelion.model.expect("dandelion cross model");
    assert!(
        dandelion_model
            .quads
            .iter()
            .all(|quad| quad.tint_index == -1 && (quad.shade - 1.0).abs() < 1e-5)
    );
    let wheat = textures.appearance_state("wheat", &[("age", "7")]);
    let wheat_model = wheat.model.expect("wheat crop model");
    assert_eq!(wheat_model.quads.len(), 8);
    assert!(
        wheat_model
            .quads
            .iter()
            .all(|quad| (quad.shade - 1.0).abs() < 1e-5)
    );
    assert!(
        wheat_model
            .quads
            .iter()
            .flat_map(|quad| quad.corners.iter())
            .any(|corner| corner[1] < 0.0)
    );
    let cactus = textures.appearance("cactus");
    assert!(cactus.cube);
    assert!(textures.atlas.mip_levels.len() > 2);
    assert_eq!(textures.atlas.width, ATLAS_SIZE);
    let kind_mask = textures.atlas.entity_mask[0] & ((1u128 << 98) - 1);
    assert!(kind_mask.count_ones() >= 12);
    assert!(kind_mask.count_ones() <= 98);
    let special_mask = textures.atlas.entity_mask[0] >> 98;
    assert!(special_mask & 1 != 0, "chest texture slot");
    assert!(special_mask & (1u128 << 19) != 0, "banner texture slot");
    let atlas_pixels = &textures.atlas.mip_levels[0];
    let atlas_width = textures.atlas.width as usize;
    let mut pattern_pixels = 0usize;
    for y in 1792..1856 {
        for x in 0..64 {
            let index = (y * atlas_width + x) * 4;
            if atlas_pixels[index + 3] > 0 {
                pattern_pixels += 1;
            }
        }
    }
    assert!(pattern_pixels > 0, "banner pattern sprite pixels");
    let mut pole_pixels = 0usize;
    for y in 1856..1920 {
        for x in 640..704 {
            let index = (y * atlas_width + x) * 4;
            if atlas_pixels[index + 3] > 0 {
                pole_pixels += 1;
            }
        }
    }
    assert!(pole_pixels > 0, "banner base sprite pixels");
    assert!(textures.atlas.equipment_mask.count_ones() >= 8);
    assert!(textures.atlas.has_equipment(0));
    assert!(textures.atlas.has_equipment(8));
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
fn client_jar_animation_frames_match_each_mcmeta() {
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
        eprintln!("skipping mcmeta frame order check: cached 26.3 client jar not found");
        return;
    };
    let Some(textures) = BlockTextures::load_from_client_jar(&path) else {
        return;
    };
    let file = File::open(&path).expect("client jar");
    let mut archive = ZipArchive::new(file).expect("zip archive");
    let mut names: Vec<String> = archive
        .file_names()
        .flatten()
        .filter(|name| {
            name.starts_with("assets/minecraft/textures/block/") && name.ends_with(".png.mcmeta")
        })
        .map(String::from)
        .collect();
    names.sort();
    let expected_animated = [
        "fire_0",
        "fire_1",
        "lava_still",
        "water_still",
        "sea_lantern",
        "magma",
        "prismarine",
        "command_block_side",
        "command_block_front",
        "chain_command_block_side",
        "repeating_command_block_side",
        "campfire_fire",
        "soul_campfire_fire",
        "soul_fire_0",
        "soul_fire_1",
        "sculk",
        "lantern",
        "soul_lantern",
        "copper_lantern",
        "kelp",
        "seagrass",
        "tall_seagrass_top",
        "tall_seagrass_bottom",
    ];
    let mut checked = 0usize;
    let mut checked_names = Vec::new();
    for rel in &names {
        let mut meta_bytes = Vec::new();
        archive
            .by_name(rel)
            .expect("mcmeta entry")
            .read_to_end(&mut meta_bytes)
            .expect("mcmeta read");
        let meta: Value = serde_json::from_slice(&meta_bytes).expect("mcmeta json");
        let Some(animation) = meta.get("animation").and_then(Value::as_object) else {
            continue;
        };
        let stem = rel
            .rsplit('/')
            .next()
            .and_then(|name| name.strip_suffix(".png.mcmeta"))
            .expect("texture name");
        let Some(tile) = textures.tile(stem) else {
            continue;
        };
        let loaded = textures
            .atlas
            .animations
            .iter()
            .find(|animation| animation.tile == tile)
            .unwrap_or_else(|| panic!("missing atlas animation for {stem}"));
        let png_rel = rel.trim_end_matches(".mcmeta");
        let mut png_bytes = Vec::new();
        archive
            .by_name(png_rel)
            .expect("texture png")
            .read_to_end(&mut png_bytes)
            .expect("png read");
        let (width, height, pixels) = decode_png_raw(&png_bytes).expect("decode png");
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
                        .map(|value| value.max(1).saturating_mul(50) as u32)
                        .unwrap_or(frametime);
                    sequence.push((index, time));
                }
            }
        }
        if sequence.is_empty() {
            sequence = (0..frame_count).map(|index| (index, frametime)).collect();
        }
        assert_eq!(
            loaded.frames.len(),
            sequence.len(),
            "frame count for {stem}"
        );
        assert_eq!(loaded.interpolate, interpolate, "interpolate for {stem}");
        let frame_bytes = frame_width * frame_height * 4;
        assert_eq!(
            loaded.size,
            [frame_width as u32, frame_height as u32],
            "frame size for {stem}"
        );
        for (frame_index, (index, duration)) in sequence.iter().enumerate() {
            assert_eq!(
                loaded.frame_ms[frame_index], *duration,
                "frame time for {stem} frame {frame_index}"
            );
            let ox = index % columns * frame_width;
            let oy = index / columns * frame_height;
            let same = loaded.frames[frame_index][..frame_bytes]
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .all(|(texel, actual)| {
                    let x = ox + texel % frame_width;
                    let y = oy + texel / frame_width;
                    let wanted = &pixels[(y * width + x) * 4..][..4];
                    actual == wanted || (actual[3] == 0 && wanted[3] == 0)
                });
            assert!(same, "frame pixels for {stem} frame {frame_index}");
        }
        checked += 1;
        if !checked_names.contains(&stem) {
            checked_names.push(stem);
        }
    }
    for name in expected_animated {
        assert!(
            checked_names.contains(&name),
            "expected animated texture {name} was not checked"
        );
        let tile = textures
            .tile(name)
            .unwrap_or_else(|| panic!("animated texture {name} missing from atlas"));
        assert!(
            textures
                .atlas
                .animations
                .iter()
                .any(|animation| animation.tile == tile),
            "animated texture {name} has no animation data"
        );
    }
    assert!(checked >= expected_animated.len());
}

#[test]
fn jar_fire_models_use_cross_planes_and_cutout_tiles() {
    let Some(textures) = BlockTextures::load() else {
        return;
    };
    let props = [
        ("age", "0"),
        ("east", "false"),
        ("north", "false"),
        ("south", "false"),
        ("up", "false"),
        ("west", "false"),
    ];
    let fire = textures.appearance_state("fire", &props);
    let model = fire.model.as_ref().expect("fire model");
    let fire_tile = textures.tile("fire_0").expect("fire_0 tile");
    let fire_alt = textures.tile("fire_1").expect("fire_1 tile");
    let options = |model: &BlockModel| -> Vec<ModelQuad> {
        model
            .parts
            .iter()
            .flatten()
            .flat_map(|(_, quads)| quads.iter().copied())
            .collect()
    };
    let quads = options(model);
    assert_eq!(quads.len(), 40);
    assert!(model.multipart && !model.ambient_occlusion);
    assert!(quads.iter().any(|quad| quad.tile == fire_tile));
    assert!(quads.iter().any(|quad| quad.tile == fire_alt));
    assert!(
        quads
            .iter()
            .all(|quad| quad.tile == fire_tile || quad.tile == fire_alt)
    );
    assert!(quads.iter().all(|quad| quad.shade == 1.0));
    assert!(quads.iter().all(|quad| {
        quad.uv == [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]
            || quad.uv == [[1.0, 1.0], [0.0, 1.0], [0.0, 0.0], [1.0, 0.0]]
    }));
    let min_y = quads
        .iter()
        .flat_map(|quad| quad.corners.iter().map(|corner| corner[1]))
        .fold(f32::INFINITY, f32::min);
    let max_y = quads
        .iter()
        .flat_map(|quad| quad.corners.iter().map(|corner| corner[1]))
        .fold(f32::NEG_INFINITY, f32::max);
    assert!((min_y + 0.0207).abs() < 0.01);
    assert!((max_y - 1.4207).abs() < 0.01);
    let (ox, oy) = textures.atlas.mapping().tile_origin(fire_tile);
    let (ox, oy, size) = (ox as usize, oy as usize, textures.atlas.width as usize);
    let mut transparent = 0;
    for y in 0..16 {
        for x in 0..16 {
            let idx = ((oy + y) * size + ox + x) * 4;
            if textures.atlas.mip_levels[0][idx + 3] < 128 {
                transparent += 1;
            }
        }
    }
    assert!(transparent > 100 && transparent < 200);
    let fire_1 = textures.tile("fire_1").expect("fire_1 tile");
    assert_ne!(fire_tile, fire_1);
    let soul = textures.appearance_state("soul_fire", &props);
    let soul_model = soul.model.as_ref().expect("soul fire model");
    let soul_quads = options(soul_model);
    assert_eq!(soul_quads.len(), 40);
    let soul_tile = textures.tile("soul_fire_0").expect("soul_fire_0 tile");
    let soul_alt = textures.tile("soul_fire_1").expect("soul_fire_1 tile");
    assert!(soul_quads.iter().any(|quad| quad.tile == soul_tile));
    assert!(soul_quads.iter().any(|quad| quad.tile == soul_alt));
    assert!(
        soul_quads
            .iter()
            .all(|quad| quad.tile == soul_tile || quad.tile == soul_alt)
    );
    let campfire = textures.appearance_state(
        "campfire",
        &[
            ("facing", "north"),
            ("lit", "true"),
            ("signal_fire", "false"),
            ("waterlogged", "false"),
        ],
    );
    let campfire_model = campfire.model.as_ref().expect("campfire model");
    assert_eq!(campfire_model.quads.len(), 32);
    assert!(textures.tile("campfire_fire").is_some());
    let soul_campfire = textures.appearance_state(
        "soul_campfire",
        &[
            ("facing", "north"),
            ("lit", "true"),
            ("signal_fire", "false"),
            ("waterlogged", "false"),
        ],
    );
    assert!(
        soul_campfire
            .model
            .as_ref()
            .is_some_and(|model| model.quads.len() == 32)
    );
    assert!(textures.tile("soul_campfire_fire").is_some());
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
    let chest_tile = textures.tile("entity/chest/normal").expect("chest tile");
    assert!(chest_model.quads.iter().all(|quad| quad.tile == chest_tile));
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
    assert!(banner.model.is_none());
    assert!(!banner.cube);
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
        let banner = textures.appearance_state(
            "white_wall_banner",
            &[("facing", "north"), ("waterlogged", "false")],
        );
        assert!(!banner.cube);
        assert!(banner.model.is_none());
        for (block, translucent) in [
            ("glass", version == "26.3"),
            ("oak_leaves", false),
            ("ice", true),
            ("red_stained_glass", true),
            ("slime_block", true),
        ] {
            let model = textures.appearance_state(block, &[]).model;
            let model = model.unwrap_or_else(|| panic!("{version} {block} model"));
            assert!(
                model
                    .quads
                    .iter()
                    .all(|quad| quad.translucent == translucent),
                "{version} {block}"
            );
        }
        let grass = textures.appearance_state("grass_block", &[("snowy", "false")]);
        let grass = grass.model.expect("grass block model");
        assert_eq!(grass.parts[0].len(), 4, "{version} grass turns");
        assert!(grass.ambient_occlusion);
        assert_eq!(
            grass
                .quads
                .iter()
                .filter(|quad| quad.tint_index == 0)
                .count(),
            5
        );
        for block in ["kelp_plant", "seagrass"] {
            let model = textures.appearance_state(block, &[]).model;
            assert!(
                model.is_some_and(|model| !model.is_empty()),
                "{version} {block}"
            );
        }
        for (block, props) in [
            ("oak_sign", vec![("rotation", "4")]),
            ("oak_wall_sign", vec![("facing", "west")]),
            ("red_bed", vec![("facing", "south"), ("part", "foot")]),
            ("chest", vec![("facing", "west"), ("type", "left")]),
            ("skeleton_skull", vec![("rotation", "0")]),
            ("shulker_box", vec![("facing", "up")]),
        ] {
            let model = textures.appearance_state(block, &props).model;
            assert!(
                model.is_some_and(|model| model.quads.len() >= 6),
                "{version} {block}"
            );
        }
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
        let slots = (textures.atlas.entity_mask[0] & ((1u128 << 98) - 1)).count_ones();
        total_slots += slots as usize;
        eprintln!(
            "COVERAGE version={} blocks={} textures={} entity_slots={} tall_slots={} legacy={}",
            version,
            textures.block_count(),
            textures.texture_count,
            slots,
            textures
                .atlas
                .entity_tall_mask
                .iter()
                .map(|word| word.count_ones())
                .sum::<u32>(),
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
    let fx = textures
        .atlas
        .end_portal
        .as_ref()
        .expect("jar end portal texture");
    assert_eq!((fx.width, fx.height), (256, 256));
    let sky = textures
        .atlas
        .end_sky
        .as_ref()
        .expect("jar end sky texture");
    assert_eq!((sky.width, sky.height), (128, 128));
}

#[test]
fn extra_entity_slots_are_unique() {
    let slots = crate::textures::entities::extra_entity_slots();
    let mut seen = std::collections::HashSet::new();
    for (slot, path) in &slots {
        assert!(seen.insert(*slot), "duplicate slot {slot} for {path}");
    }
}

#[test]
fn extra_entity_slots_are_stable() {
    let first = crate::textures::entities::extra_entity_slots();
    let second = crate::textures::entities::extra_entity_slots();
    assert_eq!(first, second);
}
