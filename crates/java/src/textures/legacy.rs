pub fn legacy_block_name(id: u16) -> Option<&'static str> {
    legacy_spec(id, 0).map(|spec| spec.name)
}

pub(super) struct LegacySpec {
    pub(super) name: &'static str,
    pub(super) side: &'static str,
    pub(super) top: &'static str,
    pub(super) bottom: &'static str,
    pub(super) plant: Option<&'static str>,
}

pub(super) const LEGACY_WOOL: [&str; 16] = [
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

pub(super) const LEGACY_GLASS: [&str; 16] = [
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

pub(super) const LEGACY_STAINED_CLAY: [&str; 16] = [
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

pub(super) const LEGACY_CONCRETE: [&str; 16] = [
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

pub(super) const LEGACY_CONCRETE_POWDER: [&str; 16] = [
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

pub(super) const LEGACY_SHULKER: [&str; 16] = [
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

pub(super) const LEGACY_GLAZED: [&str; 16] = [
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

pub(super) const LEGACY_PLANKS: [&str; 6] = [
    "planks_oak",
    "planks_spruce",
    "planks_birch",
    "planks_jungle",
    "planks_acacia",
    "planks_big_oak",
];

pub(super) const LEGACY_LEAVES: [&str; 4] = [
    "leaves_oak",
    "leaves_spruce",
    "leaves_birch",
    "leaves_jungle",
];

pub(super) fn legacy_cube(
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

pub(super) fn legacy_plant(name: &'static str, texture: &'static str) -> LegacySpec {
    LegacySpec {
        name,
        side: "",
        top: "",
        bottom: "",
        plant: Some(texture),
    }
}

pub(super) fn legacy_slab_texture(meta: u8) -> &'static str {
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

pub(super) fn legacy_spec(id: u16, meta: u8) -> Option<LegacySpec> {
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
