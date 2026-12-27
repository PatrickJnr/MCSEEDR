use crate::signs::sign_words;
use crate::textures::BlockTextures;
use crate::zoo::{DYES, Motion, Zoo, banner};
use chunker_data::McVersion;
use chunker_nbt::{Compound, Tag};
use mcseedr_core::{ActorClip, Mob};
use rustc_hash::FxHashMap;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

pub type MobTraits = Vec<(&'static str, Vec<String>)>;

const PATTERN_CODES: [(&str, &str); 41] = [
    ("bl", "square_bottom_left"),
    ("br", "square_bottom_right"),
    ("tl", "square_top_left"),
    ("tr", "square_top_right"),
    ("bs", "stripe_bottom"),
    ("ts", "stripe_top"),
    ("ls", "stripe_left"),
    ("rs", "stripe_right"),
    ("cs", "stripe_center"),
    ("ms", "stripe_middle"),
    ("drs", "stripe_downright"),
    ("dls", "stripe_downleft"),
    ("ss", "small_stripes"),
    ("cr", "cross"),
    ("sc", "straight_cross"),
    ("bt", "triangle_bottom"),
    ("tt", "triangle_top"),
    ("bts", "triangles_bottom"),
    ("tts", "triangles_top"),
    ("ld", "diagonal_left"),
    ("rd", "diagonal_up_right"),
    ("lud", "diagonal_up_left"),
    ("rud", "diagonal_right"),
    ("mc", "circle"),
    ("mr", "rhombus"),
    ("vh", "half_vertical"),
    ("hh", "half_horizontal"),
    ("vhr", "half_vertical_right"),
    ("hhb", "half_horizontal_bottom"),
    ("bo", "border"),
    ("cbo", "curly_border"),
    ("gra", "gradient"),
    ("gru", "gradient_up"),
    ("bri", "bricks"),
    ("glb", "globe"),
    ("cre", "creeper"),
    ("sku", "skull"),
    ("flo", "flower"),
    ("moj", "mojang"),
    ("pig", "piglin"),
    ("b", "base"),
];

#[derive(Default)]
struct Queue {
    fresh: VecDeque<Arc<str>>,
    again: VecDeque<Arc<str>>,
    busy: bool,
}

#[derive(Default)]
pub(crate) struct Mobs {
    zoo: Mutex<Option<Option<Zoo>>>,
    clips: RwLock<FxHashMap<Arc<str>, Option<Arc<ActorClip>>>>,
    queue: Mutex<Queue>,
}

impl Mobs {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known(&self, look: &str) -> Option<Option<Arc<ActorClip>>> {
        let clips = self.clips.read().unwrap_or_else(PoisonError::into_inner);
        clips.get(look).cloned()
    }

    fn learn(&self, look: Arc<str>, clip: Option<Arc<ActorClip>>) {
        let mut clips = self.clips.write().unwrap_or_else(PoisonError::into_inner);
        clips.insert(look, clip);
    }

    fn next(&self) -> Option<(Arc<str>, Motion)> {
        let mut queue = self.queue();
        if let Some(look) = queue.fresh.pop_front() {
            return Some((look, Motion::Still));
        }
        let Some(look) = queue.again.pop_front() else {
            queue.busy = false;
            return None;
        };
        let walks = look.contains("walking=true");
        Some((look, if walks { Motion::Walk } else { Motion::Idle }))
    }
}

impl BlockTextures {
    fn with_zoo<T>(&self, work: impl FnOnce(&mut Zoo) -> T) -> Option<T> {
        let zoo = self.mobs.zoo.lock();
        let mut zoo = zoo.unwrap_or_else(PoisonError::into_inner);
        let zoo = zoo.get_or_insert_with(|| Zoo::open(Path::new(&self.source)));
        zoo.as_mut().map(work)
    }

    pub fn mob_kinds(&self) -> Vec<String> {
        let kinds = self.with_zoo(|zoo| zoo.kinds().map(str::to_string).collect());
        kinds.unwrap_or_default()
    }

    pub fn mob_lives(&self, kind: &str) -> bool {
        self.with_zoo(|zoo| zoo.lives(kind)).unwrap_or(false)
    }

    pub fn mob_traits(&self, kind: &str) -> MobTraits {
        self.with_zoo(|zoo| zoo.traits(kind, self))
            .unwrap_or_default()
    }

    pub fn mob_clip(&self, look: &str, motion: Motion) -> Option<ActorClip> {
        let work = || {
            banner(look, self)
                .or_else(|| sign_words(look, self))
                .or_else(|| self.with_zoo(|zoo| zoo.clip(look, motion, self)).flatten())
        };
        catch_unwind(AssertUnwindSafe(work)).ok().flatten()
    }

    pub fn clip(self: &Arc<Self>, look: &Arc<str>) -> Option<Arc<ActorClip>> {
        if let Some(known) = self.mobs.known(look) {
            return known;
        }
        self.mobs.learn(look.clone(), None);
        let mut queue = self.mobs.queue();
        queue.fresh.push_back(look.clone());
        if !std::mem::replace(&mut queue.busy, true) {
            let textures = self.clone();
            std::thread::spawn(move || textures.bake_clips());
        }
        None
    }

    pub fn clips_pending(&self) -> bool {
        self.mobs.queue().busy
    }

    fn bake_clips(&self) {
        while let Some((look, motion)) = self.mobs.next() {
            let clip = self.mob_clip(&look, motion).map(Arc::new);
            if clip.is_some() {
                self.mobs.learn(look.clone(), clip);
                if motion == Motion::Still {
                    self.mobs.queue().again.push_back(look);
                }
            }
        }
    }
}

fn plain(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn dye(tag: &Compound, key: &str) -> Option<&'static str> {
    if let Some(name) = tag.get_str(key).map(plain) {
        return DYES.iter().find(|dye| **dye == name).copied();
    }
    let index = usize::try_from(tag.get_i32(key)?).ok()?;
    DYES.get(index).copied()
}

fn look_of(tag: &Compound) -> Option<String> {
    let kind = plain(tag.get_str("id")?);
    let mut traits: Vec<(&str, String)> = Vec::new();
    let on = |key: &str| tag.get_i32(key).is_some_and(|value| value != 0);
    let off = |key: &str| tag.get_i32(key) == Some(0);
    for key in ["variant", "Variant", "Type", "MainGene", "type"] {
        if let Some(name) = tag.get_str(key) {
            let other = tag.get_str("HiddenGene");
            let hidden = matches!(name, "weak" | "brown") && other.is_some_and(|gene| gene != name);
            let name = if hidden { "normal" } else { plain(name) }.to_string();
            traits.push(match (kind, key) {
                ("salmon", _) => ("size", name),
                ("boat" | "chest_boat", _) => ("wood", name),
                _ => ("variant", name),
            });
            break;
        }
    }
    for key in ["Variant", "RabbitType", "CatType"] {
        if let Some(code) = tag.get_i32(key).filter(|code| *code != 0) {
            traits.push(("code", code.to_string()));
        }
    }
    if let Some(data) = tag.get_compound("VillagerData") {
        for (key, name) in [("type", "biome"), ("profession", "job")] {
            traits.extend(
                data.get_str(key)
                    .map(|value| (name, plain(value).to_string())),
            );
        }
        let level = data.get_i32("level").unwrap_or(1).clamp(1, 5);
        traits.push(("level", level.to_string()));
    }
    if matches!(kind, "sheep" | "shulker") {
        traits.extend(dye(tag, "Color").map(|color| ("color", color.to_string())));
    }
    if matches!(kind, "slime" | "magma_cube" | "sulfur_cube") {
        let size = match tag.get_i32("Size").unwrap_or(0) {
            0 => "small",
            1 => "medium",
            _ => "big",
        };
        traits.push(("size", size.to_string()));
    }
    if let Some(state) = tag.get_i32("PuffState") {
        let puff = ["none", "half", "full"][state.clamp(0, 2) as usize];
        traits.push(("puff", puff.to_string()));
    }
    if on("Tame") || tag.contains_key("Owner") {
        traits.push(("tame", "true".to_string()));
        traits.extend(dye(tag, "CollarColor").map(|color| ("collar", color.to_string())));
    }
    if kind.ends_with("item_frame") {
        let place = match tag.get_i32("Facing") {
            Some(0) => Some("ceiling"),
            Some(1) => Some("floor"),
            _ => None,
        };
        traits.extend(place.map(|place| ("hangs_on", place.to_string())));
    }
    let carried = tag.get_compound("carriedBlockState");
    let shown = tag.get_compound("Item").and_then(|item| item.get_str("id"));
    for (name, value) in [
        ("carried", carried.and_then(|state| state.get_str("Name"))),
        ("item", shown),
    ] {
        traits.extend(value.map(|value| (name, plain(value).to_string())));
    }
    let young = tag.get_i32("Age").is_some_and(|age| age < 0) && kind != "frog";
    let baby = on("IsBaby") || young;
    for (name, set) in [
        ("baby", baby),
        (
            "sheared",
            on("Sheared") || kind == "snow_golem" && off("Pumpkin"),
        ),
        ("saddle", on("Saddle") || tag.contains_key("SaddleItem")),
        ("chested", on("ChestedHorse")),
        ("sitting", on("Sitting")),
        ("charged", on("powered")),
        ("egg", on("HasEgg")),
        ("small", on("Small")),
        ("arms", on("ShowArms")),
        ("no_plate", on("NoBasePlate")),
        ("no_base", off("ShowBottom")),
        ("no_left_horn", off("HasLeftHorn")),
        ("no_right_horn", off("HasRightHorn")),
    ] {
        if set {
            traits.push((name, "true".to_string()));
        }
    }
    let equipment = tag.get_compound("equipment");
    let listed = |list: &str, at: usize| tag.get_list(list)?.compounds().nth(at);
    for (slot, list, at) in [
        ("mainhand", "HandItems", 0),
        ("offhand", "HandItems", 1),
        ("feet", "ArmorItems", 0),
        ("legs", "ArmorItems", 1),
        ("chest", "ArmorItems", 2),
        ("head", "ArmorItems", 3),
        ("body", "", 0),
        ("saddle", "", 0),
    ] {
        let stack = equipment.and_then(|equipment| equipment.get_compound(slot));
        let stack = stack.or_else(|| match slot {
            "body" => tag
                .get_compound("body_armor_item")
                .or_else(|| tag.get_compound("ArmorItem"))
                .or_else(|| tag.get_compound("DecorItem")),
            _ => listed(list, at),
        });
        let item = stack.and_then(|stack| stack.get_str("id")).map(plain);
        if let Some(item) = item.filter(|item| *item != "air") {
            traits.push((slot, item.to_string()));
            if slot == "mainhand" && on("LeftHanded") {
                traits.push(("left_handed", "true".to_string()));
            }
        }
    }
    if traits.is_empty() {
        return Some(kind.to_string());
    }
    let traits: Vec<String> = traits
        .iter()
        .map(|(name, choice)| format!("{name}={choice}"))
        .collect();
    Some(format!("{kind}[{}]", traits.join(",")))
}

fn seat_height(version: McVersion, mount: &str, rider: &str) -> f64 {
    let (rider, traits) = rider.split_once('[').unwrap_or((rider, ""));
    let heights = match (mount, rider, traits.contains("baby=true")) {
        ("strider", "strider", _) => [1.65, 1.7, 1.7],
        ("strider", _, false) => [1.06, 1.0, 1.0],
        ("strider", _, true) => [1.46, 1.35, 1.5125],
        ("zombie_nautilus", _, false) => [0.4375; 3],
        ("zombie_nautilus", _, true) => [0.7875, 0.7875, 0.95],
        ("chicken", "zombie_villager", _) => [0.35, 0.35, 0.575],
        ("chicken", ..) => [0.35, 0.35, 0.5125],
        _ => [0.5; 3],
    };
    let changes = [McVersion::V1_20_4, McVersion::V26_1];
    heights[changes.iter().filter(|change| version >= **change).count()]
}

pub(crate) fn mobs_of(version: McVersion, tag: &Compound, corner: [f64; 2]) -> Vec<Mob> {
    let mut mobs = Vec::new();
    let number = |list: &str, at: usize| tag.get_list(list)?.get(at).and_then(Tag::as_f64);
    let place = [0, 1, 2].map(|axis| number("Pos", axis).unwrap_or(f64::NAN));
    let Some(look) = look_of(tag).filter(|_| place.iter().all(|part| part.is_finite())) else {
        return mobs;
    };
    let yaw = match (look.starts_with("painting"), tag.get_i32("Facing")) {
        (_, None) => number("Rotation", 0).unwrap_or(0.0) as f32,
        (true, Some(side)) => side as f32 * 90.0,
        (false, Some(side)) => [0.0, 0.0, 180.0, 0.0, 90.0, 270.0][side.clamp(0, 5) as usize],
    };
    let [x, y, z] = place;
    mobs.push(Mob {
        look: look.into(),
        at: [(x - corner[0]) as f32, y as f32, (z - corner[1]) as f32],
        yaw: tag.get_i32("facing").map_or(yaw, |side| side as f32 * 90.0),
    });
    let riders = tag.get_list("Passengers").into_iter();
    for rider in riders.flat_map(|list| list.compounds()) {
        for rider in mobs_of(version, rider, corner) {
            let mount = mobs[0].look.split('[').next().unwrap_or_default();
            let back = if mount == "chicken" { 0.1 } else { 0.0 };
            let (sin, cos) = mobs[0].yaw.to_radians().sin_cos();
            let [x, _, z] = mobs[0].at;
            let height = seat_height(version, mount, &rider.look);
            mobs.push(Mob {
                at: [x + back * sin, (y + height) as f32, z - back * cos],
                ..rider
            });
        }
    }
    mobs
}

pub(crate) fn banner_look(block: &str, tag: &Compound) -> Option<String> {
    let block = plain(block);
    let (color, kind) = match block.strip_suffix("_wall_banner") {
        Some(color) => (color, "wall_banner"),
        None => (block.strip_suffix("_banner")?, "banner"),
    };
    let mut look = format!("{kind}/{color}");
    let new = tag.get_list("patterns").into_iter();
    for layer in new.flat_map(|list| list.compounds()) {
        if let (Some(pattern), Some(color)) = (layer.get_str("pattern"), dye(layer, "color")) {
            look += &format!("/{}:{color}", plain(pattern));
        }
    }
    let old = tag.get_list("Patterns").into_iter();
    for layer in old.flat_map(|list| list.compounds()) {
        let code = layer.get_str("Pattern").unwrap_or_default();
        let name = PATTERN_CODES.iter().find(|(known, _)| *known == code);
        if let (Some((_, name)), Some(color)) = (name, dye(layer, "Color")) {
            look += &format!("/{name}:{color}");
        }
    }
    Some(look)
}

pub(crate) fn spawner_look(block: &str, tag: &Compound) -> Option<String> {
    let next = tag.get_compound("SpawnData")?;
    let mob = look_of(next.get_compound("entity").unwrap_or(next))?;
    (plain(block) == "spawner").then(|| format!("spawner/{mob}"))
}

pub(crate) fn trial_look(
    block: &str,
    tag: &Compound,
    read: impl Fn(&str) -> Option<Tag>,
) -> Option<String> {
    if plain(block) != "trial_spawner" {
        return None;
    }
    let file = tag.get_str("normal_config").and_then(read);
    let config = match &file {
        Some(file) => file.as_compound()?,
        None => tag.get_compound("normal_config")?,
    };
    let mobs = config.get_list("spawn_potentials")?.compounds();
    let usual = mobs.min_by_key(|one| -one.get_i32("weight").unwrap_or(1))?;
    let mob = look_of(usual.get_compound("data")?.get_compound("entity")?)?;
    Some(format!("trial_spawner/{mob}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chunker_nbt::List;
    use mcseedr_core::place_point;

    #[test]
    fn saved_mobs_become_look_names() {
        let mut horse = Compound::new();
        horse.insert("id", "minecraft:horse");
        horse.insert("Variant", 0x0201);
        horse.insert("Age", -24000);
        assert_eq!(
            look_of(&horse).as_deref(),
            Some("horse[code=513,baby=true]")
        );
        let mut cow = Compound::new();
        cow.insert("id", "minecraft:cow");
        cow.insert("variant", "minecraft:cold");
        let mut place = List::new();
        for part in [33.5f64, 70.0, 18.25] {
            place.push(part);
        }
        cow.insert("Pos", place);
        let mut next = Compound::new();
        next.insert("entity", cow.clone());
        let mut spawner = Compound::new();
        spawner.insert("SpawnData", next);
        let look = spawner_look("minecraft:spawner", &spawner);
        assert_eq!(look.as_deref(), Some("spawner/cow[variant=cold]"));
        assert!(spawner_look("minecraft:trial_spawner", &spawner).is_none());
        let mut choices = List::new();
        for (size, weight) in [(1, 1), (2, 3), (0, 3)] {
            let (mut slime, mut data, mut choice) =
                (Compound::new(), Compound::new(), Compound::new());
            slime.insert("id", "minecraft:slime");
            slime.insert("Size", size);
            data.insert("entity", slime);
            choice.insert("data", data);
            choice.insert("weight", weight);
            choices.push(choice);
        }
        let (mut config, mut inline, mut named) =
            (Compound::new(), Compound::new(), Compound::new());
        config.insert("spawn_potentials", choices);
        inline.insert("normal_config", config.clone());
        named.insert("normal_config", "minecraft:slime/normal");
        for trial in [inline, named] {
            let read = |name: &str| {
                assert_eq!(name, "minecraft:slime/normal");
                Some(Tag::Compound(config.clone()))
            };
            let look = trial_look("minecraft:trial_spawner", &trial, read);
            assert_eq!(look.as_deref(), Some("trial_spawner/slime[size=big]"));
            assert_eq!(trial_look("minecraft:spawner", &trial, read), None);
        }
        let mobs = mobs_of(McVersion::LATEST, &cow, [32.0, 16.0]);
        assert_eq!(mobs.len(), 1);
        assert_eq!(&*mobs[0].look, "cow[variant=cold]");
        assert_eq!(mobs[0].at, [1.5, 70.0, 2.25]);
        let mut zombie = Compound::new();
        zombie.insert("id", "minecraft:zombie");
        let mut gear = Compound::new();
        let mut sword = Compound::new();
        sword.insert("id", "minecraft:iron_sword");
        gear.insert("mainhand", sword);
        zombie.insert("equipment", gear);
        zombie.insert("LeftHanded", true);
        let look = look_of(&zombie);
        assert_eq!(
            look.as_deref(),
            Some("zombie[mainhand=iron_sword,left_handed=true]")
        );
    }

    #[test]
    fn installed_jars_draw_their_mobs() {
        let base = std::env::var_os("LOCALAPPDATA").unwrap_or_default();
        let jars = Path::new(&base).join("MCSEEDR/jars");
        for version in ["1.18", "1.21.1", "26.3"] {
            let Some(textures) = BlockTextures::load_from_jars_dir(&jars, version) else {
                continue;
            };
            let kinds = textures.mob_kinds();
            assert!(kinds.len() > 100, "{version} {}", kinds.len());
            for kind in &kinds {
                let bare = ["area_effect_cloud", "interaction", "marker"].contains(&&**kind);
                let clip = textures.mob_clip(kind, Motion::Still);
                let seen =
                    clip.is_some_and(|clip| !clip.layers.is_empty() && clip.high[1] > clip.low[1]);
                assert_eq!(seen, !bare, "{version} {kind}");
            }
            let bobber = textures.mob_clip("fishing_bobber", Motion::Still).unwrap();
            let [face] = bobber.layers[0].mesh.faces[..] else {
                panic!("{version} bobber");
            };
            let bone = &bobber.layers[0].bones[0];
            let [a, b, c, _] = face.corners.map(|corner| place_point(bone, corner));
            let across = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
            assert!(across > 0.0 && bobber.layers[0].flat, "{version} {face:?}");
            let cow = textures.mob_clip("cow", Motion::Idle).unwrap();
            assert!((150..190).contains(&cow.frames), "{version} {}", cow.frames);
            assert!(
                cow.high[1] > 1.2 && cow.high[1] < 1.7,
                "{version} {:?}",
                cow.high
            );
            let walk = textures.mob_clip("cow[baby=true]", Motion::Walk).unwrap();
            assert!(
                (60..100).contains(&walk.frames),
                "{version} {}",
                walk.frames
            );
            assert!(walk.high[1] < cow.high[1], "{version} {:?}", walk.high);
            let caged = textures.mob_clip("spawner/blaze", Motion::Idle).unwrap();
            assert_eq!(caged.frames, 24, "{version}");
            let inside = (0..3).all(|axis| caged.low[axis] > -0.5 && caged.high[axis] < 1.0);
            assert!(inside, "{version} {:?} {:?}", caged.low, caged.high);
            for (archer, more) in [
                ("skeleton[mainhand=bow", 3),
                ("pillager[mainhand=crossbow", 2),
            ] {
                let clip = |way: &str| textures.mob_clip(&format!("{archer}{way}]"), Motion::Idle);
                let (calm, shoots) = (clip("").unwrap(), clip(",aggressive=true").unwrap());
                assert_eq!(shoots.frames, 180, "{version} {archer}");
                let models = shoots.layers.len() - calm.layers.len();
                assert_eq!(models, more, "{version} {archer}");
            }
            let tall = ["wall", "floor", "ceiling"].map(|place| {
                let look = format!("item_frame[item=diamond,hangs_on={place}]");
                let clip = textures.mob_clip(&look, Motion::Idle).unwrap();
                let middle = [0, 1, 2].map(|axis| clip.high[axis] + clip.low[axis]);
                assert!(
                    middle.iter().all(|at| at.abs() < 0.1),
                    "{version} {middle:?}"
                );
                clip.high[1] - clip.low[1]
            });
            assert!(
                tall[0] > 0.7 && tall[1] < 0.2 && tall[2] < 0.2,
                "{version} {tall:?}"
            );
        }
    }

    #[test]
    fn riders_babies_and_genes_look_as_in_the_game() {
        let born = |kind: &str, yaw: f32| {
            let (mut mob, mut place, mut turn) = (Compound::new(), List::new(), List::new());
            for part in [8.0f64, 64.0, 8.0] {
                place.push(part);
            }
            turn.push(yaw);
            mob.insert("id", format!("minecraft:{kind}"));
            mob.insert("Pos", place);
            mob.insert("Rotation", turn);
            mob
        };
        let ridden = |mount: &str, rider: Compound| {
            let (mut mount, mut riders) = (born(mount, 90.0), List::new());
            riders.push(rider);
            mount.insert("Passengers", riders);
            mount
        };
        let rider = |version: McVersion, tag: &Compound| mobs_of(version, tag, [0.0; 2])[1].at;
        let strider = ridden("strider", born("zombified_piglin", 0.0));
        assert_eq!(rider(McVersion::V1_20_1, &strider), [8.0, 65.06, 8.0]);
        assert_eq!(rider(McVersion::V1_20_4, &strider), [8.0, 65.0, 8.0]);
        let mut zombie = born("zombie", 0.0);
        zombie.insert("IsBaby", true);
        let [x, y, z] = rider(McVersion::V26_3, &ridden("chicken", zombie));
        assert!((x - 8.1).abs() < 1e-4 && y == 64.5125 && (z - 8.0).abs() < 1e-4);
        let mut frog = born("frog", 0.0);
        frog.insert("Age", -24000);
        assert_eq!(look_of(&frog).as_deref(), Some("frog"));
        for (hidden, shown) in [("lazy", "normal"), ("brown", "brown")] {
            let mut panda = born("panda", 0.0);
            panda.insert("MainGene", "brown");
            panda.insert("HiddenGene", hidden);
            let wanted = format!("panda[variant={shown}]");
            assert_eq!(look_of(&panda), Some(wanted));
        }
    }

    #[test]
    fn banner_patterns_of_both_formats_give_the_same_look() {
        let layer = |key: &str, pattern: &str, dye: &str, color: Tag| {
            let mut layer = Compound::new();
            layer.insert(key, pattern);
            layer.insert(dye, color);
            let mut list = List::new();
            list.push(layer);
            list
        };
        let mut new = Compound::new();
        let cyan = Tag::from("cyan");
        new.insert(
            "patterns",
            layer("pattern", "minecraft:rhombus", "color", cyan),
        );
        let mut old = Compound::new();
        old.insert("Patterns", layer("Pattern", "mr", "Color", Tag::from(9)));
        let wanted = Some("wall_banner/white/rhombus:cyan".to_string());
        assert_eq!(banner_look("minecraft:white_wall_banner", &new), wanted);
        assert_eq!(banner_look("minecraft:white_wall_banner", &old), wanted);
        assert_eq!(banner_look("minecraft:chest", &new), None);
    }
}
