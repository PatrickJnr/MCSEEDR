use super::Moment;
use crate::jvm::{Value, Vm};
use std::sync::Arc;

pub const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

const SLOTS: [&str; 8] = [
    "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
];

const FISH: [&str; 12] = [
    "kob",
    "sunstreak",
    "snooper",
    "dasher",
    "brinely",
    "spotty",
    "flopper",
    "stripey",
    "glitter",
    "blockfish",
    "betty",
    "clayfish",
];

const LEVELS: [&str; 5] = ["1", "2", "3", "4", "5"];

const CARRIED: [&str; 10] = [
    "grass_block",
    "dirt",
    "sand",
    "clay",
    "cactus",
    "pumpkin",
    "melon",
    "tnt",
    "red_mushroom",
    "poppy",
];

const FALLING: [&str; 8] = [
    "sand",
    "red_sand",
    "gravel",
    "anvil",
    "pointed_dripstone",
    "white_concrete_powder",
    "scaffolding",
    "dragon_egg",
];

const TEXTS: [&str; 4] = ["Hello", "Home", "Shop", "Keep out"];

const SAMPLED: [&str; 5] = [
    "ItemEntity.DATA_ITEM",
    "OminousItemSpawner.DATA_ITEM",
    "Display$ItemDisplay.DATA_ITEM_STACK_ID",
    "Display$BlockDisplay.DATA_BLOCK_STATE_ID",
    "Display$TextDisplay.DATA_TEXT_ID",
];

const FRAMED: [&str; 8] = [
    "diamond",
    "compass",
    "clock",
    "spyglass",
    "golden_apple",
    "iron_sword",
    "elytra",
    "book",
];

#[derive(Clone, Copy)]
enum Pick {
    Flag,
    Of(&'static [&'static str]),
    Kind(&'static str),
    Enum(&'static str),
}

#[derive(Clone, Copy)]
enum Way {
    Bool(bool),
    Bits(i32),
    Number { shift: u32, mask: i32, first: i32 },
    Held,
    Item,
    Own(fn(&mut Vm, Value, usize, &str)),
}

struct Trait {
    key: &'static str,
    name: &'static str,
    pick: Pick,
    way: Way,
}

const fn flag(key: &'static str, name: &'static str) -> Trait {
    Trait {
        key,
        name,
        pick: Pick::Flag,
        way: Way::Bool(true),
    }
}

const fn bits(key: &'static str, name: &'static str, bits: i32) -> Trait {
    Trait {
        key,
        name,
        pick: Pick::Flag,
        way: Way::Bits(bits),
    }
}

const fn number(
    key: &'static str,
    name: &'static str,
    choices: &'static [&'static str],
    shift: u32,
    mask: i32,
) -> Trait {
    let way = Way::Number {
        shift,
        mask,
        first: 0,
    };
    Trait {
        key,
        name,
        pick: Pick::Of(choices),
        way,
    }
}

const fn held(key: &'static str, name: &'static str, kind: &'static str) -> Trait {
    Trait {
        key,
        name,
        pick: Pick::Kind(kind),
        way: Way::Held,
    }
}

const fn item(key: &'static str) -> Trait {
    Trait {
        key,
        name: "item",
        pick: Pick::Of(&FRAMED),
        way: Way::Item,
    }
}

const fn own(
    key: &'static str,
    name: &'static str,
    pick: Pick,
    way: fn(&mut Vm, Value, usize, &str),
) -> Trait {
    Trait {
        key,
        name,
        pick,
        way: Way::Own(way),
    }
}

const TRAITS: &[Trait] = &[
    held("Cow.DATA_VARIANT_ID", "variant", "CowVariant"),
    held("Pig.DATA_VARIANT_ID", "variant", "PigVariant"),
    held("Chicken.DATA_VARIANT_ID", "variant", "ChickenVariant"),
    held("Wolf.DATA_VARIANT_ID", "variant", "WolfVariant"),
    own(
        "Cat.DATA_VARIANT_ID",
        "variant",
        Pick::Kind("CatVariant"),
        |vm, entity, _, name| {
            let own = named(vm, "CatVariant", name);
            let bare = vm.home("DataComponents").is_none();
            let own = if bare { own } else { holder(vm, own) };
            set(vm, entity, "Cat.DATA_VARIANT_ID", own);
        },
    ),
    number(
        "Cat.DATA_TYPE_ID",
        "variant",
        &[
            "tabby",
            "black",
            "red",
            "siamese",
            "british_shorthair",
            "calico",
            "persian",
            "ragdoll",
            "white",
            "jellie",
            "all_black",
        ],
        0,
        -1,
    ),
    held("Frog.DATA_VARIANT_ID", "variant", "FrogVariant"),
    held(
        "ZombieNautilus.DATA_VARIANT_ID",
        "variant",
        "ZombieNautilusVariant",
    ),
    held(
        "Painting.DATA_PAINTING_VARIANT_ID",
        "variant",
        "PaintingVariant",
    ),
    number(
        "Axolotl.DATA_VARIANT",
        "variant",
        &["lucy", "wild", "gold", "cyan", "blue"],
        0,
        -1,
    ),
    number(
        "Parrot.DATA_VARIANT_ID",
        "variant",
        &["red_blue", "blue", "green", "yellow_blue", "gray"],
        0,
        -1,
    ),
    own(
        "Rabbit.DATA_TYPE_ID",
        "variant",
        Pick::Of(&[
            "brown",
            "white",
            "black",
            "white_splotched",
            "gold",
            "salt",
            "evil",
        ]),
        |vm, entity, at, _| {
            let code = if at == 6 { 99 } else { at as i32 };
            set(vm, entity, "Rabbit.DATA_TYPE_ID", Value::Int(code));
        },
    ),
    number("Fox.DATA_TYPE_ID", "variant", &["red", "snow"], 0, -1),
    own(
        "MushroomCow.DATA_TYPE",
        "variant",
        Pick::Of(&["red", "brown"]),
        |vm, entity, at, name| {
            let old = get(vm, entity, "MushroomCow.DATA_TYPE");
            let new = if vm.text(old).is_some() {
                vm.quote(name)
            } else {
                Value::Int(at as i32)
            };
            set(vm, entity, "MushroomCow.DATA_TYPE", new);
        },
    ),
    number(
        "Horse.DATA_ID_TYPE_VARIANT",
        "color",
        &[
            "white",
            "creamy",
            "chestnut",
            "brown",
            "black",
            "gray",
            "dark_brown",
        ],
        0,
        0xff,
    ),
    number(
        "Horse.DATA_ID_TYPE_VARIANT",
        "markings",
        &["none", "white", "white_field", "white_dots", "black_dots"],
        8,
        0xff,
    ),
    number(
        "Llama.DATA_VARIANT_ID",
        "color",
        &["creamy", "white", "brown", "gray"],
        0,
        -1,
    ),
    number("Sheep.DATA_WOOL_ID", "color", &DYES, 0, 15),
    bits("Sheep.DATA_WOOL_ID", "sheared", 16),
    number("Shulker.DATA_COLOR_ID", "color", &DYES, 0, -1),
    own(
        "Cushion.DATA_COLOR",
        "color",
        Pick::Of(&DYES),
        |vm, entity, _, name| {
            let color = vm.member("DyeColor", name);
            set(vm, entity, "Cushion.DATA_COLOR", color);
        },
    ),
    own(
        "TropicalFish.DATA_ID_TYPE_VARIANT",
        "pattern",
        Pick::Of(&FISH),
        |vm, entity, at, _| {
            let key = "TropicalFish.DATA_ID_TYPE_VARIANT";
            let old = get(vm, entity, key).int() & !0xffff;
            let shape = (at as i32 / 6) | ((at as i32 % 6) << 8);
            set(vm, entity, key, Value::Int(old | shape));
        },
    ),
    number(
        "TropicalFish.DATA_ID_TYPE_VARIANT",
        "color",
        &DYES,
        16,
        0xff,
    ),
    number(
        "TropicalFish.DATA_ID_TYPE_VARIANT",
        "stripes",
        &DYES,
        24,
        0xff,
    ),
    own(
        "Villager.DATA_VILLAGER_DATA",
        "biome",
        Pick::Kind("VillagerType"),
        |vm, entity, _, name| {
            villager(vm, entity, "Villager.DATA_VILLAGER_DATA", 0, name);
        },
    ),
    own(
        "Villager.DATA_VILLAGER_DATA",
        "job",
        Pick::Kind("VillagerProfession"),
        |vm, entity, _, name| villager(vm, entity, "Villager.DATA_VILLAGER_DATA", 1, name),
    ),
    own(
        "Villager.DATA_VILLAGER_DATA",
        "level",
        Pick::Of(&LEVELS),
        |vm, entity, _, name| {
            villager(vm, entity, "Villager.DATA_VILLAGER_DATA", 2, name);
        },
    ),
    own(
        "ZombieVillager.DATA_VILLAGER_DATA",
        "biome",
        Pick::Kind("VillagerType"),
        |vm, entity, _, name| villager(vm, entity, "ZombieVillager.DATA_VILLAGER_DATA", 0, name),
    ),
    own(
        "ZombieVillager.DATA_VILLAGER_DATA",
        "job",
        Pick::Kind("VillagerProfession"),
        |vm, entity, _, name| villager(vm, entity, "ZombieVillager.DATA_VILLAGER_DATA", 1, name),
    ),
    own(
        "ZombieVillager.DATA_VILLAGER_DATA",
        "level",
        Pick::Of(&LEVELS),
        |vm, entity, _, name| {
            villager(vm, entity, "ZombieVillager.DATA_VILLAGER_DATA", 2, name);
        },
    ),
    own(
        "Panda.MAIN_GENE_ID",
        "variant",
        Pick::Of(&[
            "normal",
            "lazy",
            "worried",
            "playful",
            "brown",
            "weak",
            "aggressive",
        ]),
        |vm, entity, at, _| {
            for key in ["Panda.MAIN_GENE_ID", "Panda.HIDDEN_GENE_ID"] {
                set(vm, entity, key, Value::Int(at as i32));
            }
        },
    ),
    Trait {
        key: "AbstractCubeMob.ID_SIZE",
        name: "size",
        pick: Pick::Of(&["small", "medium", "big"]),
        way: Way::Own(|vm, entity, at, _| {
            set(vm, entity, "AbstractCubeMob.ID_SIZE", Value::Int(1 << at));
        }),
    },
    number(
        "Phantom.ID_SIZE",
        "size",
        &["0", "1", "2", "3", "4", "5", "6"],
        0,
        -1,
    ),
    number(
        "Pufferfish.PUFF_STATE",
        "puff",
        &["none", "half", "full"],
        0,
        -1,
    ),
    number(
        "Salmon.DATA_TYPE",
        "size",
        &["small", "medium", "large"],
        0,
        -1,
    ),
    Trait {
        key: "Boat.DATA_ID_TYPE",
        name: "wood",
        pick: Pick::Enum("Boat$Type"),
        way: Way::Number {
            shift: 0,
            mask: -1,
            first: 0,
        },
    },
    own(
        "CopperGolem.DATA_WEATHER_STATE",
        "weathering",
        Pick::Of(&["unaffected", "exposed", "weathered", "oxidized"]),
        |vm, entity, _, name| {
            let state = vm.member("WeatheringCopper$WeatherState", name);
            set(vm, entity, "CopperGolem.DATA_WEATHER_STATE", state);
        },
    ),
    own(
        "IronGolem.DATA_FLAGS_ID",
        "cracks",
        Pick::Of(&["none", "few", "some", "many"]),
        |vm, entity, at, _| {
            let health = Value::Float(1.0 - at as f32 * 0.29);
            set(vm, entity, "LivingEntity.DATA_HEALTH_ID", health);
        },
    ),
    own(
        "Shulker.DATA_PEEK_ID",
        "open",
        Pick::Flag,
        |vm, entity, _, _| {
            for key in ["Shulker.currentPeekAmount", "Shulker.currentPeekAmountO"] {
                vm.store(entity, key, Value::Float(1.0));
            }
        },
    ),
    own(
        "Armadillo.ARMADILLO_STATE",
        "rolled_up",
        Pick::Flag,
        |vm, entity, _, _| {
            let scared = vm.member("Armadillo$ArmadilloState", "scared");
            set(vm, entity, "Armadillo.ARMADILLO_STATE", scared);
        },
    ),
    own(
        "Panda.DATA_ID_FLAGS",
        "sitting",
        Pick::Flag,
        |vm, entity, _, _| {
            set(vm, entity, "Panda.DATA_ID_FLAGS", Value::Int(8));
            for key in ["Panda.sitAmount", "Panda.sitAmountO"] {
                vm.store(entity, key, Value::Float(1.0));
            }
        },
    ),
    own(
        "Panda.DATA_ID_FLAGS",
        "on_back",
        Pick::Flag,
        |vm, entity, _, _| {
            set(vm, entity, "Panda.DATA_ID_FLAGS", Value::Int(16));
            for key in ["Panda.onBackAmount", "Panda.onBackAmountO"] {
                vm.store(entity, key, Value::Float(1.0));
            }
        },
    ),
    own("Cat.IS_LYING", "lying", Pick::Flag, |vm, entity, _, _| {
        set(vm, entity, "Cat.IS_LYING", Value::Int(1));
        for key in [
            "Cat.lieDownAmount",
            "Cat.lieDownAmountO",
            "Cat.lieDownAmountTail",
            "Cat.lieDownAmountOTail",
        ] {
            vm.store(entity, key, Value::Float(1.0));
        }
    }),
    flag("Axolotl.DATA_PLAYING_DEAD", "playing_dead"),
    bits("Vex.DATA_FLAGS_ID", "charging", 1),
    flag("AbstractChestedHorse.DATA_ID_CHEST", "chested"),
    bits("AbstractHorse.DATA_ID_FLAGS", "saddle", 4),
    flag("Pig.DATA_SADDLE_ID", "saddle"),
    flag("Strider.DATA_SADDLE_ID", "saddle"),
    bits("TamableAnimal.DATA_FLAGS_ID", "tame", 4),
    bits("TamableAnimal.DATA_FLAGS_ID", "sitting", 1),
    number("Wolf.DATA_COLLAR_COLOR", "collar", &DYES, 0, -1),
    number("Cat.DATA_COLLAR_COLOR", "collar", &DYES, 0, -1),
    own(
        "Wolf.DATA_ANGER_END_TIME",
        "angry",
        Pick::Flag,
        |vm, entity, _, _| {
            set(vm, entity, "Wolf.DATA_ANGER_END_TIME", Value::Long(1 << 40));
        },
    ),
    own(
        "Wolf.DATA_REMAINING_ANGER_TIME",
        "angry",
        Pick::Flag,
        |vm, entity, _, _| {
            set(
                vm,
                entity,
                "Wolf.DATA_REMAINING_ANGER_TIME",
                Value::Int(1 << 20),
            );
        },
    ),
    own(
        "Bee.DATA_ANGER_END_TIME",
        "angry",
        Pick::Flag,
        |vm, entity, _, _| {
            set(vm, entity, "Bee.DATA_ANGER_END_TIME", Value::Long(1 << 40));
        },
    ),
    own(
        "Bee.DATA_REMAINING_ANGER_TIME",
        "angry",
        Pick::Flag,
        |vm, entity, _, _| {
            set(
                vm,
                entity,
                "Bee.DATA_REMAINING_ANGER_TIME",
                Value::Int(1 << 20),
            );
        },
    ),
    bits("Bee.DATA_FLAGS_ID", "nectar", 8),
    bits("Bee.DATA_FLAGS_ID", "stung", 4),
    flag("Creeper.DATA_IS_POWERED", "charged"),
    bits("Fox.DATA_FLAGS_ID", "sitting", 1),
    bits("Fox.DATA_FLAGS_ID", "sleeping", 32),
    bits("Fox.DATA_FLAGS_ID", "crouching", 4),
    Trait {
        key: "Goat.DATA_HAS_LEFT_HORN",
        name: "no_left_horn",
        pick: Pick::Flag,
        way: Way::Bool(false),
    },
    Trait {
        key: "Goat.DATA_HAS_RIGHT_HORN",
        name: "no_right_horn",
        pick: Pick::Flag,
        way: Way::Bool(false),
    },
    own(
        "SnowGolem.DATA_PUMPKIN_ID",
        "sheared",
        Pick::Flag,
        |vm, entity, _, _| {
            set(vm, entity, "SnowGolem.DATA_PUMPKIN_ID", Value::Int(0));
        },
    ),
    flag("Bogged.DATA_SHEARED", "sheared"),
    own(
        "Camel.LAST_POSE_CHANGE_TICK",
        "sitting",
        Pick::Flag,
        |vm, entity, _, _| {
            set(vm, entity, "Camel.LAST_POSE_CHANGE_TICK", Value::Long(-1));
        },
    ),
    flag("Turtle.HAS_EGG", "egg"),
    flag("Bat.DATA_ID_FLAGS", "hanging"),
    flag("Ghast.DATA_IS_CHARGING", "charging"),
    flag("Strider.DATA_SUFFOCATING", "cold"),
    own(
        "PolarBear.DATA_STANDING_ID",
        "standing",
        Pick::Flag,
        |vm, entity, _, _| {
            set(vm, entity, "PolarBear.DATA_STANDING_ID", Value::Int(1));
            vm.store(
                entity,
                "PolarBear.clientSideStandAnimation",
                Value::Float(6.0),
            );
            vm.store(
                entity,
                "PolarBear.clientSideStandAnimationO",
                Value::Float(6.0),
            );
        },
    ),
    flag("Enderman.DATA_CREEPY", "angry"),
    bits("Mob.DATA_MOB_FLAGS_ID", "aggressive", 4),
    bits("Mob.DATA_MOB_FLAGS_ID", "left_handed", 2),
    bits("ArmorStand.DATA_CLIENT_FLAGS", "small", 1),
    bits("ArmorStand.DATA_CLIENT_FLAGS", "arms", 4),
    bits("ArmorStand.DATA_CLIENT_FLAGS", "no_plate", 8),
    Trait {
        key: "EndCrystal.DATA_SHOW_BOTTOM",
        name: "no_base",
        pick: Pick::Flag,
        way: Way::Bool(false),
    },
    own(
        "Painting.motive",
        "variant",
        Pick::Kind("PaintingVariant"),
        |vm, entity, _, name| {
            let picture = named(vm, "PaintingVariant", name);
            vm.store(entity, "Painting.motive", picture);
        },
    ),
    item("ItemFrame.DATA_ITEM"),
    own(
        "ItemFrame.DATA_ITEM",
        "hangs_on",
        Pick::Of(&["wall", "floor", "ceiling"]),
        |vm, entity, at, _| {
            let side = vm.member("Direction", ["SOUTH", "UP", "DOWN"][at]);
            let _ = vm.ask(entity, "ItemFrame.setDirection", &[side]);
        },
    ),
    item("ItemEntity.DATA_ITEM"),
    item("OminousItemSpawner.DATA_ITEM"),
    item("Display$ItemDisplay.DATA_ITEM_STACK_ID"),
    own(
        "Display$BlockDisplay.DATA_BLOCK_STATE_ID",
        "block",
        Pick::Of(&CARRIED),
        |vm, entity, _, name| {
            let block = token(vm, "block", name);
            set(
                vm,
                entity,
                "Display$BlockDisplay.DATA_BLOCK_STATE_ID",
                block,
            );
        },
    ),
    own(
        "Display$TextDisplay.DATA_TEXT_ID",
        "text",
        Pick::Of(&TEXTS),
        |vm, entity, _, text| {
            let text = token(vm, "text", text);
            set(vm, entity, "Display$TextDisplay.DATA_TEXT_ID", text);
        },
    ),
    own(
        "FallingBlockEntity.blockState",
        "block",
        Pick::Of(&FALLING),
        |vm, entity, _, name| {
            let block = token(vm, "block", name);
            vm.store(entity, "FallingBlockEntity.blockState", block);
        },
    ),
    own(
        "Enderman.DATA_CARRY_STATE",
        "carried",
        Pick::Of(&CARRIED),
        |vm, entity, _, name| {
            let block = token(vm, "block", name);
            let block = vm.cell(block);
            set(vm, entity, "Enderman.DATA_CARRY_STATE", block);
        },
    ),
];

pub(super) fn swims(vm: &mut Vm, entity: Value) -> bool {
    [
        "WaterAnimal",
        "AgeableWaterCreature",
        "AbstractNautilus",
        "Guardian",
    ]
    .iter()
    .any(|class| vm.belongs(entity, class))
}

pub(super) fn get(vm: &mut Vm, entity: Value, key: &'static str) -> Value {
    let accessor = vm.fixed(key);
    let data = vm.fetch(entity, "Entity.entityData");
    let found = vm
        .ask(data, "SynchedEntityData.get", &[accessor])
        .unwrap_or(Value::NULL);
    vm.opened(found)
}

pub(super) fn set(vm: &mut Vm, entity: Value, key: &'static str, value: Value) {
    let accessor = vm.fixed(key);
    let data = vm.fetch(entity, "Entity.entityData");
    let value = vm.boxed(value);
    let _ = vm.ask(data, "SynchedEntityData.set", &[accessor, value]);
}

fn villager(vm: &mut Vm, entity: Value, key: &'static str, part: usize, choice: &str) {
    let old = get(vm, entity, key);
    let mut parts: Vec<Value> = vm.fields(old).into_iter().map(|(_, value)| value).collect();
    parts.truncate(3);
    let new = match part {
        0 => named(vm, "VillagerType", choice),
        1 => named(vm, "VillagerProfession", choice),
        _ => Value::Int(choice.parse().unwrap_or(1)),
    };
    if parts.len() == 3 && new != Value::NULL {
        parts[part] = if part == 2 {
            new
        } else {
            worn_as(vm, parts[part], new)
        };
        let data = vm.build("VillagerData.<init>", &parts);
        set(vm, entity, key, data);
    }
}

fn worn_as(vm: &mut Vm, old: Value, new: Value) -> Value {
    let (old, own) = (vm.class_of(old), vm.class_of(new));
    if old.is_some() && old == own {
        new
    } else {
        holder(vm, new)
    }
}

pub(super) fn registered(vm: &mut Vm, class: &str) -> Vec<(Arc<str>, Value)> {
    let class = vm.wake(class);
    let named = vm
        .stage
        .named
        .iter()
        .map(|(id, (name, _))| (name.clone(), Value::Ref(*id)));
    let own = named.filter(|(_, value)| class.is_some() && vm.class_of(*value) == class);
    let mut own: Vec<_> = own.collect();
    own.sort_by_key(|(_, value)| value.id());
    own
}

fn named(vm: &mut Vm, class: &str, name: &str) -> Value {
    let known = registered(vm, class)
        .into_iter()
        .find(|(known, _)| **known == *name);
    known.map_or(Value::NULL, |(_, value)| value)
}

pub(super) fn holder(vm: &mut Vm, value: Value) -> Value {
    if let Some(holder) = vm.stage.holders.get(&value.id()) {
        return *holder;
    }
    let key = vm
        .stage
        .named
        .get(&value.id())
        .map_or(Value::NULL, |(_, key)| *key);
    let holder = vm.make("Holder$Reference");
    if holder == Value::NULL {
        return value;
    }
    vm.store(holder, "Holder$Reference.key", key);
    vm.store(holder, "Holder$Reference.value", value);
    vm.stage.holders.insert(value.id(), holder);
    holder
}

pub(super) fn identifier(vm: &mut Vm, name: &str) -> Value {
    let (home, name) = (vm.quote("minecraft"), vm.quote(name));
    if vm.knows("Identifier.withDefaultNamespace", 1) {
        return vm
            .run_static("Identifier.withDefaultNamespace", &[name])
            .unwrap_or(Value::NULL);
    }
    vm.build("Identifier.<init>", &[home, name])
}

pub(super) fn token(vm: &mut Vm, label: &'static str, name: &str) -> Value {
    let key: (&'static str, Arc<str>) = (label, name.into());
    if let Some(token) = vm.stage.tokens.get(&key) {
        return *token;
    }
    let text = vm.quote(name);
    let token = vm.tag(label, &[text]);
    vm.stage.tokens.insert(key, token);
    token
}

pub(super) fn stack(vm: &mut Vm, item: &str) -> Value {
    let stack = vm.make("ItemStack");
    vm.stage.stacks.insert(stack.id(), item.into());
    stack
}

pub(super) fn asset(item: &str) -> Option<String> {
    let whole = ["_carpet", "_harness"]
        .iter()
        .any(|end| item.ends_with(end));
    if whole || matches!(item, "saddle" | "elytra") {
        return Some(item.to_string());
    }
    let ends = [
        "_helmet",
        "_chestplate",
        "_leggings",
        "_boots",
        "_horse_armor",
        "_nautilus_armor",
        "_armor",
    ];
    let material = ends.iter().find_map(|end| item.strip_suffix(end))?;
    Some(
        match material {
            "golden" => "gold",
            "turtle" => "turtle_scute",
            "wolf" => "armadillo_scute",
            _ => material,
        }
        .to_string(),
    )
}

pub(super) fn animal(vm: &mut Vm, item: &str) -> Value {
    if vm.home("EquipmentLayerRenderer").is_some() {
        return Value::NULL;
    }
    let (file, body) = match item.strip_suffix("_horse_armor") {
        Some("golden") => ("horse/armor/horse_armor_gold".to_string(), "EQUESTRIAN"),
        Some(material) => (format!("horse/armor/horse_armor_{material}"), "EQUESTRIAN"),
        None if item == "wolf_armor" => ("wolf/wolf_armor".to_string(), "CANINE"),
        None => return Value::NULL,
    };
    let file = format!("textures/entity/{file}.png");
    let dyed = if item.starts_with("leather") {
        "DyeableHorseArmorItem"
    } else {
        ""
    };
    let made = ["AnimalArmorItem", dyed, "HorseArmorItem"].map(|class| vm.make(class));
    let made = made
        .into_iter()
        .find(|made| *made != Value::NULL)
        .unwrap_or(Value::NULL);
    let (text, picture) = (vm.quote(&file), identifier(vm, &file));
    let body = vm.member("AnimalArmorItem$BodyType", body);
    vm.store(made, "HorseArmorItem.texture", text);
    vm.store(made, "AnimalArmorItem.textureLocation", picture);
    vm.store(made, "AnimalArmorItem.bodyType", body);
    made
}

pub(super) fn slot(item: &str) -> &'static str {
    match item {
        "elytra" => "CHEST",
        "saddle" => "SADDLE",
        _ if item.ends_with("_helmet") => "HEAD",
        _ if item.ends_with("_chestplate") => "CHEST",
        _ if item.ends_with("_leggings") => "LEGS",
        _ if item.ends_with("_boots") => "FEET",
        _ => "BODY",
    }
}

pub(super) fn equippable(vm: &mut Vm, item: &str) -> Value {
    let Some(asset) = asset(item) else {
        return Value::NULL;
    };
    let gear = vm.make("Equippable");
    let asset = token(vm, "asset", &asset);
    let asset = vm.cell(asset);
    let slot = vm.member("EquipmentSlot", slot(item));
    vm.store(gear, "Equippable.assetId", asset);
    vm.store(gear, "Equippable.slot", slot);
    gear
}

fn choices(vm: &mut Vm, pick: Pick) -> Vec<String> {
    match pick {
        Pick::Flag => vec!["false".into(), "true".into()],
        Pick::Of(names) => names.iter().map(|name| name.to_string()).collect(),
        Pick::Kind(class) => registered(vm, class)
            .into_iter()
            .map(|(name, _)| name.to_string())
            .collect(),
        Pick::Enum(class) => {
            let members = vm.members(class).into_iter();
            members
                .map(|member| vm.name_of(member).to_lowercase())
                .collect()
        }
    }
}

fn fitting(vm: &mut Vm, entity: Value) -> Vec<&'static Trait> {
    let mut found: Vec<&'static Trait> = Vec::new();
    for one in TRAITS {
        if vm.belongs(entity, one.key)
            && found.iter().all(|other| other.name != one.name)
            && (vm.fixed(one.key) != Value::NULL || vm.holds(one.key))
        {
            found.push(one);
        }
    }
    found
}

pub(super) fn traits(vm: &mut Vm, entity: Value) -> Vec<(&'static str, Vec<String>)> {
    let mut found = Vec::new();
    for one in fitting(vm, entity) {
        let choices = choices(vm, one.pick);
        if !choices.is_empty() {
            found.push((one.name, choices));
        }
    }
    found
}

fn usual(vm: &mut Vm, one: &Trait) -> Option<String> {
    match one.pick {
        Pick::Kind("VillagerType") => Some("plains".to_string()),
        Pick::Kind("VillagerProfession") => Some("none".to_string()),
        Pick::Kind(_) => choices(vm, one.pick).first().cloned(),
        Pick::Flag if one.name == "hanging" => Some("false".to_string()),
        _ if SAMPLED.contains(&one.key) => choices(vm, one.pick).first().cloned(),
        _ => None,
    }
}

pub(super) fn wear(vm: &mut Vm, entity: Value, look: &[(&str, &str)]) -> Vec<(Arc<str>, Value)> {
    let mut worn = Vec::new();
    let fitting = fitting(vm, entity);
    let open = fitting
        .iter()
        .filter(|one| look.iter().all(|(name, _)| *name != one.name));
    let usual: Vec<_> = open
        .filter_map(|one| Some((one.name, usual(vm, one)?)))
        .collect();
    let usual = usual.iter().map(|(name, choice)| (*name, &**choice));
    let owned = look.iter().any(|(name, _)| *name == "collar");
    let owned = owned.then_some(("tame", "true"));
    let look: Vec<_> = usual.chain(owned).chain(look.iter().copied()).collect();
    for (name, choice) in &look {
        if *name == "baby" {
            if vm.belongs(entity, "Mob") {
                let _ = vm.ask(entity, "Mob.setBaby", &[Value::Int(1)]);
            }
            continue;
        }
        if *name == "code" {
            let coded = |one: &&&Trait| matches!(one.name, "variant" | "color" | "pattern");
            if let (Some(one), Ok(code)) = (fitting.iter().find(coded), choice.parse()) {
                set(vm, entity, one.key, Value::Int(code));
            }
            continue;
        }
        if let Some(one) = fitting.iter().find(|one| one.name == *name) {
            let choices = choices(vm, one.pick);
            let at = choices.iter().position(|known| known == choice);
            let on = at.map_or(*choice != "false", |at| at > 0);
            match one.way {
                Way::Bool(value) => set(vm, entity, one.key, Value::Int((value == on).into())),
                Way::Bits(bits) if on => {
                    let old = get(vm, entity, one.key).int();
                    set(vm, entity, one.key, Value::Int(old | bits));
                }
                Way::Number { shift, mask, first } => {
                    let old = get(vm, entity, one.key).int() & !(mask << shift);
                    let new = at.unwrap_or(0) as i32 + first;
                    set(vm, entity, one.key, Value::Int(old | new << shift));
                }
                Way::Held => {
                    if let Pick::Kind(class) = one.pick {
                        let new = named(vm, class, choice);
                        if new != Value::NULL {
                            let old = get(vm, entity, one.key);
                            let new = worn_as(vm, old, new);
                            set(vm, entity, one.key, new);
                        }
                    }
                }
                Way::Item => {
                    let stack = stack(vm, choice);
                    set(vm, entity, one.key, stack);
                }
                Way::Own(way) if on || !matches!(one.pick, Pick::Flag) => {
                    way(vm, entity, at.unwrap_or(0), choice);
                }
                _ => {}
            }
        }
        if SLOTS.contains(name) && !matches!(*choice, "false" | "none") {
            let item = if *choice == "true" { name } else { choice };
            let stack = stack(vm, item);
            let slot = match vm.member("EquipmentSlot", name) {
                Value::NULL if *name == "body" => "CHEST".into(),
                _ => name.to_uppercase().into(),
            };
            worn.push((slot, stack));
        }
    }
    if vm.belongs(entity, "Display") {
        let fresh = vm.ask(entity, "Display.createFreshRenderState", &[]);
        vm.store(entity, "Display.renderState", fresh.unwrap_or(Value::NULL));
        let now = [Value::Int(0), Value::Float(0.0)];
        let _ = vm.ask(entity, "Display.updateRenderSubState", &now);
    }
    worn
}

pub(super) const AIM: usize = 60;
pub(super) const LOADED: &str = "loaded";

const TICKS: &[&str] = &[
    "Armadillo.setupAnimationStates",
    "Bat.setupAnimationStates",
    "Camel.setupAnimationStates",
    "CopperGolem.setupAnimationStates",
    "Creaking.setupAnimationStates",
    "Rabbit.setupAnimationStates",
    "Axolotl.tickAnimations",
    "Axolotl.tickAdultAnimations",
];

fn motors(vm: &mut Vm, entity: Value, ticks: f32) {
    use std::f32::consts::{PI, TAU};
    let stroke = (ticks * 0.15 % TAU / PI).min(1.0);
    let stroke = (stroke * stroke * PI).sin() * PI * 0.25;
    for (key, value) in [
        ("Squid.tentacleAngle", stroke),
        ("Squid.oldTentacleAngle", stroke),
        ("Guardian.clientSideTailAnimation", ticks * 0.125),
        ("Guardian.clientSideTailAnimationO", ticks * 0.125),
        ("Guardian.clientSideSpikesAnimation", 1.0),
        ("Guardian.clientSideSpikesAnimationO", 1.0),
        ("EnderDragon.flapTime", ticks * 0.04),
        ("EnderDragon.oFlapTime", ticks * 0.04),
    ] {
        vm.store(entity, key, Value::Float(value));
    }
    vm.store(entity, "EndCrystal.time", Value::Int(ticks as i32));
    vm.store(entity, "ItemEntity.age", Value::Int(ticks as i32));
    vm.store(entity, "ItemEntity.bobOffs", Value::Float(5.9));
    vm.store(entity, "EvokerFangs.clientSideAttackStarted", Value::Int(1));
    vm.store(
        entity,
        "EvokerFangs.lifeTicks",
        Value::Int(22 - ticks as i32 % 20),
    );
    for key in TICKS {
        if vm.belongs(entity, key) {
            let _ = vm.ask(entity, key, &[]);
        }
    }
    let idle = vm.fetch(entity, "Breeze.idle");
    if idle != Value::NULL {
        let _ = vm.ask(
            idle,
            "AnimationState.startIfStopped",
            &[Value::Int(ticks as i32)],
        );
    }
}

fn aim(vm: &mut Vm, entity: Value, ticks: f32) {
    vm.stage.using = None;
    let hand = |(slot, _): &&(Arc<str>, Value)| **slot == *"MAINHAND";
    let Some((_, weapon)) = vm.stage.worn.iter().find(hand).cloned() else {
        return;
    };
    let item = vm.stage.stacks.get(&weapon.id()).cloned();
    let drawn = match item.as_deref() {
        Some("bow") => 20,
        Some("crossbow") => 25,
        Some("trident") => AIM as i32,
        _ => return,
    };
    let raised = get(vm, entity, "Mob.DATA_MOB_FLAGS_ID").int() & 4 != 0;
    if !raised || !vm.belongs(entity, "RangedAttackMob") {
        return;
    }
    let step = (ticks as i32 + 14).rem_euclid(AIM as i32);
    let pulls = step < drawn;
    let crossbow = item.as_deref() == Some("crossbow");
    vm.stage.using = match (pulls, crossbow) {
        (true, _) => Some(step.to_string().into()),
        (false, true) => Some(LOADED.into()),
        (false, false) => None,
    };
    let flag = "LivingEntity.DATA_LIVING_ENTITY_FLAGS";
    let flags = get(vm, entity, flag).int() & !1;
    set(vm, entity, flag, Value::Int(flags | i32::from(pulls)));
    vm.store(entity, "LivingEntity.useItem", weapon);
    vm.store(entity, "LivingEntity.useItemRemaining", Value::Int(-step));
    for key in [
        "Pillager.IS_CHARGING_CROSSBOW",
        "Piglin.DATA_IS_CHARGING_CROSSBOW",
    ] {
        if vm.belongs(entity, key) {
            set(vm, entity, key, Value::Int((pulls && crossbow).into()));
        }
    }
}

pub(super) fn wind(vm: &mut Vm, entity: Value, moment: &Moment) {
    aim(vm, entity, moment.ticks);
    let grown = vm.belongs(entity, "OminousItemSpawner");
    let lived = moment.ticks as i32 + if grown { 48 } else { 0 };
    vm.store(entity, "Entity.tickCount", Value::Int(lived));
    motors(vm, entity, moment.ticks);
    for key in ["LivingEntity.yHeadRot", "LivingEntity.yHeadRotO"] {
        vm.store(entity, key, Value::Float(moment.turn[0]));
    }
    if vm.belongs(entity, "LivingEntity") {
        for key in ["Entity.xRot", "Entity.xRotO"] {
            vm.store(entity, key, Value::Float(moment.turn[1]));
        }
    }
    let walk = vm.fetch(entity, "LivingEntity.walkAnimation");
    let (speed, position) = (Value::Float(moment.speed), Value::Float(moment.walk));
    if walk != Value::NULL {
        vm.store(walk, "WalkAnimationState.speed", speed);
        vm.store(walk, "WalkAnimationState.speedOld", speed);
        vm.store(walk, "WalkAnimationState.position", position);
    } else {
        vm.store(entity, "LivingEntity.animationSpeed", speed);
        vm.store(entity, "LivingEntity.animationSpeedOld", speed);
        vm.store(entity, "LivingEntity.animationPosition", position);
    }
}
