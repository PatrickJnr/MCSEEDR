use super::*;
use scan::places;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::SystemTime;

enum T {
    B(i8),
    I(i32),
    L(i64),
    D(f64),
    S(&'static str),
    Raw(Vec<u8>),
    Ints(Vec<i32>),
    Longs(Vec<i64>),
    List(Vec<T>),
    C(Vec<(&'static str, T)>),
}

use T::*;

struct Pen {
    order: Order,
    out: Vec<u8>,
}

impl Pen {
    fn put<const N: usize>(&mut self, mut bytes: [u8; N]) {
        if self.order == Order::Bedrock {
            bytes.reverse();
        }
        self.out.extend(bytes);
    }

    fn label(&mut self, text: &[u8]) {
        self.put((text.len() as u16).to_be_bytes());
        self.out.extend(text);
    }

    fn tag(&mut self, tag: &T) {
        match tag {
            B(value) => self.put(value.to_be_bytes()),
            I(value) => self.put(value.to_be_bytes()),
            L(value) => self.put(value.to_be_bytes()),
            D(value) => self.put(value.to_be_bytes()),
            S(text) => self.label(text.as_bytes()),
            Raw(text) => self.label(text),
            Ints(all) => {
                self.put((all.len() as i32).to_be_bytes());
                all.iter().for_each(|one| self.put(one.to_be_bytes()));
            }
            Longs(all) => {
                self.put((all.len() as i32).to_be_bytes());
                all.iter().for_each(|one| self.put(one.to_be_bytes()));
            }
            List(all) => {
                self.out.push(all.first().map_or(0, kind));
                self.put((all.len() as i32).to_be_bytes());
                all.iter().for_each(|one| self.tag(one));
            }
            C(all) => {
                for (name, one) in all {
                    self.out.push(kind(one));
                    self.label(name.as_bytes());
                    self.tag(one);
                }
                self.out.push(0);
            }
        }
    }
}

fn kind(tag: &T) -> u8 {
    match tag {
        B(_) => 1,
        I(_) => 3,
        L(_) => 4,
        D(_) => 6,
        S(_) | Raw(_) => 8,
        List(_) => 9,
        C(_) => 10,
        Ints(_) => 11,
        Longs(_) => 12,
    }
}

fn plain(order: Order, root: &T) -> Vec<u8> {
    let mut pen = Pen {
        order,
        out: vec![10],
    };
    pen.label(b"");
    pen.tag(root);
    pen.out
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    packer.write_all(bytes).unwrap();
    packer.finish().unwrap()
}

fn java(root: T) -> Vec<u8> {
    gzip(&plain(Order::Java, &root))
}

fn bedrock(root: T) -> Vec<u8> {
    let body = plain(Order::Bedrock, &root);
    let mut file = 10_u32.to_le_bytes().to_vec();
    file.extend((body.len() as u32).to_le_bytes());
    file.extend(body);
    file
}

fn version(name: &'static str, data: i32) -> T {
    C(vec![
        ("Name", S(name)),
        ("Id", I(data)),
        ("Series", S("main")),
        ("Snapshot", B(0)),
    ])
}

fn dimensions(settings: &'static str, biomes: Vec<(&'static str, T)>) -> T {
    C(vec![
        (
            "minecraft:overworld",
            C(vec![
                ("type", S("minecraft:overworld")),
                (
                    "generator",
                    C(vec![
                        ("type", S("minecraft:noise")),
                        ("settings", S(settings)),
                        ("biome_source", C(biomes)),
                    ]),
                ),
            ]),
        ),
        ("minecraft:the_nether", C(vec![])),
        ("minecraft:the_end", C(vec![])),
    ])
}

fn usual() -> T {
    dimensions(
        "minecraft:overworld",
        vec![
            ("type", S("minecraft:multi_noise")),
            ("preset", S("minecraft:overworld")),
        ],
    )
}

fn old_level() -> Vec<(&'static str, T)> {
    vec![
        ("LevelName", S("Old hills")),
        ("RandomSeed", L(-7_310_442)),
        ("generatorName", S("default")),
        ("generatorVersion", I(1)),
        ("GameType", I(0)),
        ("Difficulty", B(2)),
        ("LastPlayed", L(1_580_000_000_000)),
        ("Time", L(72_000)),
        ("SpawnX", I(-36)),
        ("SpawnY", I(68)),
        ("SpawnZ", I(220)),
        ("DataVersion", I(2230)),
        ("Version", version("1.15.2", 2230)),
    ]
}

fn middle_level(name: &'static str, data: i32, dimensions: T) -> Vec<(&'static str, T)> {
    vec![
        ("LevelName", S("Middle ages")),
        (
            "WorldGenSettings",
            C(vec![
                ("seed", L(20_251_224)),
                ("generate_features", B(1)),
                ("bonus_chest", B(0)),
                ("dimensions", dimensions),
            ]),
        ),
        ("GameType", I(1)),
        ("hardcore", B(0)),
        ("Difficulty", B(3)),
        ("allowCommands", B(1)),
        ("LastPlayed", L(1_730_000_000_000)),
        ("SpawnX", I(16)),
        ("SpawnY", I(71)),
        ("SpawnZ", I(-48)),
        ("DataVersion", I(data)),
        ("Version", version(name, data)),
    ]
}

fn new_level() -> Vec<(&'static str, T)> {
    vec![
        ("LevelName", S("Porridge SMP")),
        ("Version", version("26.4.1", 5141)),
        ("DataVersion", I(5141)),
        ("GameType", I(0)),
        ("LastPlayed", L(1_798_000_000_000)),
        ("Time", L(1_440_000)),
        ("allowCommands", B(0)),
        ("initialized", B(1)),
        (
            "difficulty_settings",
            C(vec![
                ("difficulty", S("hard")),
                ("hardcore", B(1)),
                ("locked", B(0)),
            ]),
        ),
        (
            "spawn",
            C(vec![
                ("dimension", S("minecraft:overworld")),
                ("pos", Ints(vec![128, 70, -256])),
                ("yaw", D(0.0)),
                ("pitch", D(0.0)),
            ]),
        ),
        (
            "DataPacks",
            C(vec![
                ("Enabled", List(vec![S("vanilla"), S("fabric")])),
                ("Disabled", List(vec![])),
            ]),
        ),
        ("enabled_features", List(vec![S("minecraft:vanilla")])),
        ("ServerBrands", List(vec![S("fabric")])),
        ("WasModded", B(1)),
        ("version_history", List(vec![I(4786), I(5141)])),
        ("singleplayer_uuid", Ints(vec![1, 2, 3, 4])),
    ]
}

fn settings(dimensions: T) -> T {
    C(vec![
        (
            "data",
            C(vec![
                ("seed", L(8_123_456_789)),
                ("generate_structures", B(1)),
                ("bonus_chest", B(0)),
                ("dimensions", dimensions),
            ]),
        ),
        ("DataVersion", I(5141)),
    ])
}

fn bedrock_level(version: [i32; 3]) -> T {
    let [major, minor, patch] = version;
    C(vec![
        ("LevelName", S("Pocket")),
        ("RandomSeed", L(-99)),
        ("GameType", I(6)),
        ("Difficulty", I(1)),
        ("Generator", I(1)),
        ("IsHardcore", B(0)),
        ("commandsEnabled", B(1)),
        ("LastPlayed", L(1_750_000_000)),
        ("currentTick", L(2_400)),
        ("SpawnX", I(4)),
        ("SpawnY", I(32_767)),
        ("SpawnZ", I(-8)),
        (
            "lastOpenedWithVersion",
            List(vec![I(major), I(minor), I(patch), I(4), I(0)]),
        ),
        ("abilities", C(vec![("walkSpeed", D(0.1))])),
    ])
}

fn level(data: Vec<(&'static str, T)>) -> Vec<u8> {
    java(C(vec![("Data", C(data))]))
}

struct Lab(PathBuf);

impl Lab {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("mcseedr-saves-{}-{count}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn put(&self, path: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn new_world(&self, name: &str) -> PathBuf {
        self.put(&format!("{name}/level.dat"), &level(new_level()));
        self.put(&format!("{name}/{SETTINGS}"), &java(settings(usual())));
        self.0.join(name)
    }

    fn state(&self) -> BTreeMap<PathBuf, (u64, u64, SystemTime)> {
        let mut state = BTreeMap::new();
        let mut folders = vec![self.0.clone()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let what = fs::metadata(&path).unwrap();
                let mut hash = DefaultHasher::new();
                if what.is_dir() {
                    folders.push(path.clone());
                } else {
                    fs::read(&path).unwrap().hash(&mut hash);
                }
                let facts = (hash.finish(), what.len(), what.modified().unwrap());
                state.insert(path, facts);
            }
        }
        state
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn no_env(_: &str) -> Option<PathBuf> {
    None
}

fn search(more: &[PathBuf], limits: Limits) -> Report {
    scan(&no_env, more, limits, &AtomicBool::new(false), &|_| {})
}

fn graves(world: &World) -> usize {
    world.notes().iter().filter(|note| note.grave).count()
}

fn says(world: &World, words: &str) -> bool {
    world.notes().iter().any(|note| note.text.contains(words))
}

#[test]
fn an_old_world_keeps_its_seed_in_level_dat() {
    let lab = Lab::new();
    lab.put("Hills/level.dat", &level(old_level()));
    let world = open(&lab.0.join("Hills")).unwrap();
    assert_eq!(world.seed, Ok(-7_310_442));
    assert_eq!(world.name, "Old hills");
    assert_eq!(world.edition, Edition::Java);
    assert_eq!(world.saved_in(), "1.15.2");
    assert_eq!(
        (world.choice.id.as_str(), world.choice.fit),
        ("1.15", Fit::Same)
    );
    assert_eq!(world.spawn, Some((Dimension::Overworld, [-36, 68, 220])));
    assert_eq!(
        (world.mode, world.difficulty),
        (Some("Survival"), Some("Normal"))
    );
    assert_eq!(world.last_played, Some(1_580_000_000));
    assert_eq!(world.played_ticks, Some(72_000));
    assert_eq!(world.notes(), []);
    assert_eq!(
        open(&lab.0.join("Hills/level.dat")).unwrap().seed,
        Ok(-7_310_442)
    );
}

#[test]
fn a_world_since_1_16_keeps_its_seed_in_the_generator_settings() {
    for (name, data, id) in [
        ("1.16.5", 2586, "1.16"),
        ("1.18.2", 2975, "1.18"),
        ("1.21.11", 4671, "1.21.11"),
    ] {
        let lab = Lab::new();
        lab.put("w/level.dat", &level(middle_level(name, data, usual())));
        let world = open(&lab.0.join("w")).unwrap();
        assert_eq!(world.seed, Ok(20_251_224), "{name}");
        assert_eq!(
            (world.choice.id.as_str(), world.choice.fit),
            (id, Fit::Same)
        );
        assert_eq!(
            (world.mode, world.difficulty),
            (Some("Creative"), Some("Hard"))
        );
        assert!(world.commands && !world.hardcore && world.fits());
    }
    let layered = vec![
        ("type", S("minecraft:vanilla_layered")),
        ("large_biomes", B(0)),
    ];
    let ground = dimensions("minecraft:overworld", layered);
    let lab = Lab::new();
    lab.put("w/level.dat", &level(middle_level("1.16.1", 2567, ground)));
    assert_eq!(open(&lab.0.join("w")).unwrap().ground, Ground::Normal);
}

#[test]
fn a_world_since_26_1_needs_its_second_file() {
    let lab = Lab::new();
    let folder = lab.new_world("Porridge");
    for path in ["", "level.dat", SETTINGS] {
        let world = open(&folder.join(path)).unwrap();
        assert_eq!(world.seed, Ok(8_123_456_789), "{path}");
        assert_eq!(world.name, "Porridge SMP");
        assert_eq!(
            (world.choice.id.as_str(), world.choice.fit),
            ("26.4.1", Fit::Same)
        );
        assert_eq!(world.spawn, Some((Dimension::Overworld, [128, 70, -256])));
        assert_eq!((world.hardcore, world.difficulty), (true, Some("Hard")));
        assert_eq!(world.brands, ["fabric"]);
        assert!(world.modded && !world.commands && world.fits());
        assert!(says(&world, "played with mods (fabric)"));
        assert!(says(&world, "also played in older versions"));
    }
    let lone = open(&lab.put("Downloads/level.dat", &level(new_level()))).unwrap();
    assert_eq!(lone.seed, Err(NoSeed::Moved));
    assert_eq!(lone.name, "Porridge SMP");
    let words = lone.seed.unwrap_err().to_string();
    assert!(words.contains("Open the folder of the world") && words.contains(SETTINGS));
    let alone = open(&lab.put("Downloads/seed.dat", &java(settings(usual())))).unwrap();
    assert_eq!(alone.seed, Ok(8_123_456_789));
    assert_eq!(alone.choice.id, "26.4.1");
    fs::remove_file(folder.join(SETTINGS)).unwrap();
    assert_eq!(open(&folder).unwrap().seed, Err(NoSeed::FileMissing));
    lab.put(&format!("Porridge/{SETTINGS}"), b"\x1f\x8bbroken");
    assert!(matches!(
        open(&folder).unwrap().seed,
        Err(NoSeed::FileBroken(_))
    ));
}

#[test]
fn a_bedrock_world_is_read_and_named_as_one() {
    let lab = Lab::new();
    lab.put("abc=/level.dat", &bedrock(bedrock_level([1, 21, 120])));
    let world = open(&lab.0.join("abc=")).unwrap();
    assert_eq!(
        (world.edition, world.seed.clone()),
        (Edition::Bedrock, Ok(-99))
    );
    assert_eq!(
        (world.name.as_str(), world.saved_in().as_str()),
        ("Pocket", "1.21.120")
    );
    assert_eq!(
        (world.choice.id.as_str(), world.choice.fit),
        ("1.21", Fit::Same)
    );
    assert_eq!(
        (world.mode, world.difficulty),
        (Some("Spectator"), Some("Easy"))
    );
    assert_eq!(world.last_played, Some(1_750_000_000));
    assert_eq!(world.spawn, Some((Dimension::Overworld, [4, 80, -8])));
    assert!(world.commands && world.fits() && says(&world, "a map of its biomes"));
    for (saved, used) in [([1, 17, 41], "1.17"), ([1, 12, 1], "1.16")] {
        let old = open(&lab.put("old/level.dat", &bedrock(bedrock_level(saved)))).unwrap();
        assert_eq!((old.choice.id.as_str(), old.choice.fit), (used, Fit::Same));
        assert!(!old.fits() && says(&old, "slime chunks only"));
        assert_eq!(old.notes().len(), 1);
    }
}

#[test]
fn unusual_ground_is_never_shown_as_the_world() {
    let made = |kind: &'static str| {
        C(vec![(
            "minecraft:overworld",
            C(vec![(
                "generator",
                C(vec![("type", S(kind)), ("settings", C(vec![]))]),
            )]),
        )])
    };
    let biomes = || {
        vec![
            ("type", S("minecraft:multi_noise")),
            ("preset", S("minecraft:overworld")),
        ]
    };
    let fixed = vec![
        ("type", S("minecraft:fixed")),
        ("biome", S("minecraft:plains")),
    ];
    let cases = [
        (made("minecraft:flat"), Ground::Flat),
        (made("minecraft:debug"), Ground::Debug),
        (
            made("skylands:islands"),
            Ground::Other("skylands:islands".into()),
        ),
        (made("minecraft:noise"), Ground::Customised),
        (
            dimensions("minecraft:amplified", biomes()),
            Ground::Amplified,
        ),
        (
            dimensions("minecraft:large_biomes", biomes()),
            Ground::LargeBiomes,
        ),
        (
            dimensions("pack:tall", biomes()),
            Ground::Other("pack:tall".into()),
        ),
        (
            dimensions("minecraft:overworld", fixed),
            Ground::SingleBiome("plains".into()),
        ),
    ];
    for (made, ground) in cases {
        let lab = Lab::new();
        lab.put("w/level.dat", &level(middle_level("1.21.4", 4189, made)));
        let world = open(&lab.0.join("w")).unwrap();
        assert_eq!(world.ground, ground);
        assert_eq!((world.fits(), graves(&world)), (false, 1), "{ground:?}");
        assert!(world.strange_ground() && !world.shows_land());
        lab.put("w/region/r.0.0.mca", &[0; 12_288]);
        let world = open(&lab.0.join("w")).unwrap();
        assert!(world.fits() && world.shows_land(), "{ground:?}");
        assert_eq!(
            says(&world, "only the places that are saved"),
            ground != Ground::Debug
        );
        assert_eq!(world.seed, Ok(20_251_224));
    }
    for (name, ground) in [
        ("flat", Ground::Flat),
        ("largeBiomes", Ground::LargeBiomes),
        ("amplified", Ground::Amplified),
        ("customized", Ground::Customised),
        ("BIOMESOP", Ground::Other("BIOMESOP".into())),
    ] {
        let lab = Lab::new();
        let mut data = old_level();
        data[2].1 = S(name);
        lab.put("w/level.dat", &level(data));
        assert_eq!(open(&lab.0.join("w")).unwrap().ground, ground);
    }
}

#[test]
fn mods_and_data_packs_are_told_and_unknown_tags_are_ignored() {
    let lab = Lab::new();
    let mut data = middle_level("1.20.1", 3465, usual());
    let packs = vec![
        S("vanilla"),
        S("mod:terrain"),
        S("file/Tall hills.zip"),
        S("file/folder"),
        S("file/harmless"),
        S("file/../../secret"),
        S("file/gone.zip"),
    ];
    data.push(("DataPacks", C(vec![("Enabled", List(packs))])));
    data.push(("ServerBrands", List(vec![S("forge"), S("vanilla")])));
    data.push((
        "enabled_features",
        List(vec![S("minecraft:vanilla"), S("minecraft:trades")]),
    ));
    data.push(("forge:odd", Longs(vec![1, 2, 3])));
    data.push((
        "Player",
        C(vec![("Pos", List(vec![D(0.5), D(64.0), D(0.5)]))]),
    ));
    let mods = (0..200).map(|id| C(vec![("K", S("some:block")), ("V", I(id))]));
    let extra = C(vec![("Registries", C(vec![("ids", List(mods.collect()))]))]);
    let root = C(vec![("fml", extra), ("Data", C(data))]);
    lab.put("w/level.dat", &java(root));
    let mut pack = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    pack.start_file(
        "data/minecraft/worldgen/noise_settings/overworld.json",
        options,
    )
    .unwrap();
    let pack = pack.finish().unwrap().into_inner();
    lab.put("w/datapacks/Tall hills.zip", &pack);
    lab.put("w/datapacks/folder/data/mine/worldgen/biome/a.json", b"{}");
    lab.put("w/datapacks/harmless/data/mine/recipe/a.json", b"{}");
    lab.put("secret/data/mine/worldgen/a.json", b"{}");
    let world = open(&lab.0.join("w")).unwrap();
    assert_eq!(world.seed, Ok(20_251_224));
    assert_eq!(world.ground_packs, ["Tall hills.zip", "folder"]);
    assert_eq!(world.unread_packs, ["../../secret", "gone.zip"]);
    assert_eq!(world.features, ["minecraft:trades"]);
    assert_eq!(world.brands, ["forge"]);
    assert!(world.modded && world.fits());
    assert!(says(&world, "Tall hills.zip changes how the world is made"));
}

#[test]
fn versions_lead_to_the_closest_generator() {
    let nothing = Tag::Map(Vec::new());
    let java = |name: Option<&str>, data| versions::choose(Edition::Java, name, data, &nothing);
    for (name, data, id, fit) in [
        ("26.4.1", 5141, "26.4.1", Fit::Same),
        ("26.4", 5136, "26.4", Fit::Same),
        ("26.4.2", 5150, "26.4.1", Fit::Near),
        ("26.1.2", 4790, "26.1", Fit::Near),
        ("26.9", 6000, "26.4.1", Fit::Newer),
        ("26.4 Snapshot 10", 5128, "26.4-snapshot-10", Fit::Same),
        ("26.2 Pre-Release 6", 4900, "26.2-pre-6", Fit::Same),
        ("26.3 Release Candidate 3", 5022, "26.3-rc-3", Fit::Same),
        ("26.2-snapshot-1", 4883, "26.2-snapshot-1", Fit::Same),
        ("1.21.2 Pre-Release 1", 4072, "1.21.3", Fit::Near),
        ("24w33a", 4058, "1.21.3", Fit::Near),
        ("1.21", 3953, "1.21.1", Fit::Same),
        ("1.20.6", 3839, "1.20", Fit::Same),
        ("1.21.2", 4080, "1.21.3", Fit::Same),
        ("1.20.5", 3837, "1.20", Fit::Same),
        ("1.20.3", 3698, "1.20.4", Fit::Same),
        ("1.20.2", 3578, "1.20.4", Fit::Near),
        ("1.18.1", 2865, "1.18", Fit::Near),
        ("1.20", 3463, "1.20.1", Fit::Same),
        ("1.19.1", 3117, "1.19.2", Fit::Same),
        ("1.16.5", 2586, "1.16", Fit::Same),
        ("1.12.2", 1343, "1.12", Fit::Same),
        ("My modded 1.12", 1343, "1.12", Fit::Same),
    ] {
        let choice = java(Some(name), Some(data));
        assert_eq!((choice.id.as_str(), choice.fit), (id, fit), "{name}");
        assert!(mcseedr_core::version::find(Edition::Java, &choice.id).is_some());
    }
    assert_eq!(java(None, Some(9999)).fit, Fit::Newer);
    for (tags, id) in [
        (vec!["GameType", "Difficulty", "GameRules"], "1.8"),
        (vec!["GameType", "GameRules"], "1.5"),
        (vec!["GameType", "generatorName", "generatorVersion"], "1.2"),
        (vec!["GameType"], "b1.8"),
        (vec![], "b1.7"),
    ] {
        let tags = tags
            .into_iter()
            .map(|name| (name.to_string(), Tag::Whole(0)));
        let data = Tag::Map(tags.collect());
        let choice = versions::choose(Edition::Java, None, None, &data);
        assert_eq!((choice.id.as_str(), choice.fit), (id, Fit::Guess));
    }
}

#[test]
fn the_table_of_data_versions_is_complete_and_in_order() {
    let table = versions::DATA_VERSIONS;
    assert!(table.windows(2).all(|two| two[0].0 < two[1].0));
    let known = mcseedr_core::version::for_edition(Edition::Java).map(|entry| entry.id);
    let named: Vec<&str> = known.skip_while(|id| *id != "1.9").collect();
    let mut listed: Vec<&str> = table.iter().map(|(_, id)| *id).collect();
    for id in &named {
        assert!(listed.contains(id), "{id} has no data version");
    }
    listed.retain(|id| !named.contains(id));
    assert!(listed.is_empty(), "{listed:?} are not known");
}

#[test]
fn a_backup_copy_is_only_used_when_it_must_be_and_is_named() {
    let lab = Lab::new();
    let mut older = old_level();
    older[1].1 = L(5);
    lab.put("w/level.dat_old", &level(older));
    let folder = lab.0.join("w");
    let world = open(&folder).unwrap();
    assert_eq!((world.seed.clone(), world.backup), (Ok(5), true));
    assert!(says(&world, "backup copy level.dat_old"));
    let whole = level(old_level());
    lab.put("w/level.dat", &whole[..whole.len() / 2]);
    assert!(open(&folder).unwrap().backup);
    lab.put("w/level.dat", &whole);
    let world = open(&folder).unwrap();
    assert_eq!((world.seed, world.backup), (Ok(-7_310_442), false));
    assert!(open(&folder.join(BACKUP)).unwrap().backup);
    lab.put("w/level.dat", b"");
    lab.put("w/level.dat_old", b"");
    assert_eq!(
        open(&folder),
        Err(Problem::Damaged(LEVEL.into(), Fault::Short))
    );
}

#[test]
fn wrong_paths_say_what_to_do() {
    let lab = Lab::new();
    let photo = lab.put("photos/cat.txt", b"meow");
    assert_eq!(open(&lab.0.join("photos")), Err(Problem::NotAWorld));
    let problem = open(&photo).unwrap_err();
    assert!(matches!(problem, Problem::Damaged(..)), "{problem}");
    let other = lab.put("photos/player.dat", &java(C(vec![("Pos", I(1))])));
    assert_eq!(open(&other), Err(Problem::OtherFile));
    assert!(matches!(open(&lab.0.join("away")), Err(Problem::Gone(_))));
    let large = lab.put("big/level.dat", b"");
    let file = fs::OpenOptions::new().write(true).open(large).unwrap();
    file.set_len(LARGEST_FILE + 1).unwrap();
    drop(file);
    assert_eq!(
        open(&lab.0.join("big")),
        Err(Problem::TooBig(LEVEL.into(), 16))
    );
}

#[test]
fn hostile_files_end_in_an_error() {
    let whole = plain(Order::Java, &C(vec![("Data", C(new_level()))]));
    for length in 0..whole.len() {
        assert!(parse(&whole[..length]).is_err(), "cut at {length}");
        assert!(parse(&gzip(&whole[..length])).is_err());
    }
    let packed = gzip(&whole);
    for length in 0..packed.len() {
        assert!(parse(&packed[..length]).is_err(), "packed cut at {length}");
    }
    let bomb = gzip(&vec![0; LARGEST_CONTENT as usize + 1]);
    assert!(bomb.len() < 100_000);
    assert_eq!(parse(&bomb), Err(Fault::Swollen(64)));
    let start = |body: &[u8]| [&[10, 0, 0], body].concat();
    let named = |kind: u8, body: &[u8]| start(&[&[kind, 0, 4], &b"Data"[..], body].concat());
    let most = i32::MAX.to_be_bytes();
    for kind in [7, 11, 12] {
        assert!(parse(&named(kind, &most)).is_err());
        assert!(parse(&named(kind, &[255; 4])).is_err());
    }
    for inner in 0..=13 {
        let list = [&[inner], most.as_slice()].concat();
        assert!(parse(&named(9, &list)).is_err(), "list of {inner}");
        let skipped = start(&[&[9, 0, 1, b'x'], list.as_slice()].concat());
        assert!(parse(&skipped).is_err(), "skipped list of {inner}");
    }
    let lists = [9, 0, 0, 0, 1].repeat(100_000);
    assert_eq!(parse(&named(9, &lists)), Err(Fault::Deep));
    assert_eq!(
        parse(&start(&[&[9, 0, 1, b'x'], lists.as_slice()].concat())),
        Err(Fault::Deep)
    );
    let maps = [10, 0, 4, b'D', b'a', b't', b'a'].repeat(100_000);
    assert_eq!(parse(&start(&maps)), Err(Fault::Deep));
    let many = (0..60_000).map(|_| C(vec![])).collect();
    let many = plain(Order::Java, &C(vec![("Data", List(many))]));
    assert_eq!(parse(&many), Err(Fault::Many));
    let bad = |text: &[u8]| {
        let name = C(vec![("LevelName", Raw(text.to_vec()))]);
        parse(&plain(Order::Java, &C(vec![("Data", name)])))
    };
    for text in [
        &[0xff, 0xfe][..],
        &[0xc3],
        &[0xe2, 0x82],
        &[0x80],
        &[0xf0, 0x9f, 0x98],
    ] {
        assert_eq!(bad(text), Err(Fault::Text), "{text:?}");
    }
    let (_, root) = bad(&[0xc0, 0x80, 0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80]).unwrap();
    let name = root.at(&["Data", "LevelName"]).and_then(Tag::text);
    assert_eq!(name, Some("\0\u{1f600}"));
    assert_eq!(parse(&named(77, &[])), Err(Fault::Kind(77)));
}

fn dice() -> impl FnMut(usize) -> usize {
    let mut dice = 0x2545_f491_4f6c_dd1d_u64;
    move |most| {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        (dice % most as u64) as usize
    }
}

#[test]
fn changed_bytes_never_cause_a_panic() {
    let files = [
        plain(Order::Java, &C(vec![("Data", C(new_level()))])),
        plain(
            Order::Java,
            &C(vec![("Data", C(middle_level("1.21.4", 4189, usual())))]),
        ),
        plain(Order::Java, &settings(usual())),
        bedrock(bedrock_level([1, 21, 120])),
    ];
    let mut roll = dice();
    let mut opened = 0;
    for turn in 0..40_000 {
        let mut file = files[turn % files.len()].clone();
        for _ in 0..=roll(4) {
            let at = roll(file.len());
            file[at] = roll(256) as u8;
        }
        if let Ok((edition, root)) = parse(&file) {
            let world = read_world(Path::new("w"), edition, &root);
            assert!(world.name.chars().count() <= LONGEST_TEXT + 1);
            assert!(world.notes().len() < 20);
            opened += 1;
        }
    }
    assert!(opened > 1_000, "{opened}");
}

#[test]
fn strange_values_do_no_harm() {
    let lab = Lab::new();
    let mut data = new_level();
    data[0].1 = S("\u{a7}cRed\u{202e}\n..\\..\\evil\u{7}");
    data[4].1 = L(i64::MIN);
    data[5].1 = L(-1);
    data[9].1 = C(vec![
        ("dimension", S("minecraft:overworld")),
        ("pos", Ints(vec![i32::MAX, i32::MIN, 0])),
    ]);
    lab.put("w/level.dat", &level(data));
    let world = open(&lab.0.join("w")).unwrap();
    assert_eq!(world.name, "Red ..\\..\\evil");
    assert_eq!(
        (world.last_played, world.played_ticks, world.spawn),
        (None, None, None)
    );
    assert_eq!(tidy(&"a".repeat(5_000)).chars().count(), LONGEST_TEXT + 1);
}

#[test]
fn a_world_in_use_can_be_read() {
    let lab = Lab::new();
    let folder = lab.new_world("w");
    let lock = lab.put("w/session.lock", "\u{2603}".as_bytes());
    let mut open_files = fs::OpenOptions::new();
    let game = open_files.read(true).write(true);
    let held = [
        game.open(&lock).unwrap(),
        game.open(folder.join(LEVEL)).unwrap(),
    ];
    assert_eq!(open(&folder).unwrap().seed, Ok(8_123_456_789));
    drop(held);
    let ours = File::open(folder.join(LEVEL)).unwrap();
    fs::rename(folder.join(LEVEL), folder.join(BACKUP)).unwrap();
    drop(ours);
}

#[cfg(windows)]
#[test]
fn a_locked_file_is_named_and_the_backup_is_left_alone() {
    use std::os::windows::fs::OpenOptionsExt;
    let lab = Lab::new();
    let folder = lab.new_world("w");
    lab.put("w/level.dat_old", &level(old_level()));
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(folder.join(LEVEL))
        .unwrap();
    assert_eq!(open(&folder), Err(Problem::Busy(LEVEL.into())));
    drop(held);
    assert_eq!(open(&folder).unwrap().seed, Ok(8_123_456_789));
}

#[test]
fn a_scan_finds_the_worlds_of_every_launcher_and_changes_nothing() {
    let lab = Lab::new();
    let env = |name: &str| Some(lab.0.join(name));
    let all = places(&env);
    let mut count = 0;
    for (source, root, pattern) in &all {
        let world = pattern
            .replacen("*/", "Some pack/", 1)
            .replace('*', "World");
        let folder = root.join(world);
        let folder = folder.strip_prefix(&lab.0).unwrap().to_str().unwrap();
        if source.contains("Bedrock") {
            lab.put(
                &format!("{folder}/level.dat"),
                &bedrock(bedrock_level([1, 21, 120])),
            );
        } else {
            lab.new_world(folder);
            lab.put(&format!("{folder}/session.lock"), b"x");
            lab.put(&format!("{folder}/icon.png"), b"picture");
        }
        count += 1;
    }
    let broken = lab.put("Mine/Broken/level.dat", b"no world");
    lab.put("Mine/deep/er/level.dat", &level(old_level()));
    let before = lab.state();
    let told = std::cell::RefCell::new(Vec::new());
    let mine = [lab.0.join("Mine")];
    let stop = AtomicBool::new(false);
    let report = scan(&env, &mine, Limits::default(), &stop, &|step| {
        told.borrow_mut().push(step)
    });
    for found in &report.worlds {
        let _ = (open(&found.world.path).unwrap(), found.world.icon());
    }
    assert!(before == lab.state(), "a world folder was changed");
    assert_eq!(report.worlds.len(), count + 1);
    assert_eq!(report.broken.len(), 1);
    assert_eq!(report.broken[0].0, broken.parent().unwrap());
    assert!(!report.cut && told.borrow().len() == count + 2);
    let sources: Vec<&str> = report.worlds.iter().map(|found| &*found.source).collect();
    for name in SOURCES.split(", ") {
        let known = cfg!(windows) || name != "ATLauncher";
        let listed = sources.iter().any(|source| source.starts_with(name));
        assert_eq!(listed, known, "{name}: {sources:?}");
    }
    assert!(sources.contains(&"Prism Launcher, Some pack"));
    assert!(sources.contains(&"Mine"));
    let old = report.worlds.iter().find(|found| found.source == "Mine");
    assert!(!old.unwrap().twin);
    assert!(
        report
            .worlds
            .iter()
            .filter(|found| found.source != "Mine")
            .all(|found| found.twin)
    );
    assert!(
        report
            .worlds
            .is_sorted_by_key(|found| std::cmp::Reverse(found.world.last_played))
    );
}

#[test]
fn moved_game_folders_are_found_too() {
    let lab = Lab::new();
    let env = |name: &str| Some(lab.0.join(name));
    let game = places(&env)
        .into_iter()
        .find(|(source, ..)| *source == "Minecraft")
        .unwrap()
        .1;
    let game = game
        .strip_prefix(&lab.0)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let away = lab.0.join("Away");
    let list = serde_json::json!({"profiles": {"a": {"gameDir": away}, "b": {"name": "x"}}});
    lab.put(
        &format!("{game}/launcher_profiles.json"),
        list.to_string().as_bytes(),
    );
    lab.new_world("Away/saves/Hidden");
    let prism = places(&env)
        .into_iter()
        .find(|(source, ..)| *source == "Prism Launcher")
        .unwrap()
        .1;
    let prism = prism.parent().unwrap().strip_prefix(&lab.0).unwrap();
    let packs = lab.0.join("Packs").display().to_string().replace('\\', "/");
    let settings = format!("[General]\nInstanceDir={packs}\nLanguage=en\n");
    lab.put(
        &format!("{}/prismlauncher.cfg", prism.display()),
        settings.as_bytes(),
    );
    lab.new_world("Packs/Big pack/.minecraft/saves/Far");
    let report = scan(
        &env,
        &[],
        Limits::default(),
        &AtomicBool::new(false),
        &|_| {},
    );
    let mut found: Vec<_> = report
        .worlds
        .iter()
        .map(|found| found.source.as_str())
        .collect();
    found.sort();
    assert_eq!(found, ["Minecraft", "Prism Launcher, Big pack"]);
}

#[test]
fn a_scan_has_limits_and_can_be_stopped() {
    let lab = Lab::new();
    for name in 0..30 {
        lab.new_world(&format!("many/w{name:02}"));
    }
    for wide in 0..12 {
        fs::create_dir_all(lab.0.join(format!("wide/{wide}/a/b/c"))).unwrap();
    }
    lab.new_world("five/2/3/4/5");
    lab.new_world("six/2/3/4/5/6/7");
    let many = [lab.0.join("many")];
    let few = Limits {
        worlds: 10,
        ..Limits::default()
    };
    let report = search(&many, few);
    assert_eq!((report.worlds.len(), report.cut), (10, true));
    let short = Limits {
        entries: 20,
        ..Limits::default()
    };
    let report = search(&[lab.0.join("wide")], short);
    assert_eq!((report.worlds.len(), report.cut), (0, true));
    let whole = search(&many, Limits::default());
    assert_eq!((whole.worlds.len(), whole.cut), (30, false));
    assert_eq!(
        search(&[lab.0.join("five")], Limits::default())
            .worlds
            .len(),
        1
    );
    assert_eq!(
        search(&[lab.0.join("six")], Limits::default()).worlds.len(),
        0
    );
    let stop = AtomicBool::new(false);
    let report = scan(&no_env, &many, Limits::default(), &stop, &|step| {
        if step.worlds == 4 {
            stop.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(report.worlds.len(), 4);
}

#[cfg(windows)]
#[test]
fn a_folder_that_leads_back_to_itself_ends() {
    let lab = Lab::new();
    lab.new_world("root/saves/World");
    let link = lab.0.join("root").join("saves").join("loop");
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(lab.0.join("root"))
        .output()
        .unwrap();
    assert!(made.status.success());
    let report = search(&[lab.0.join("root")], Limits::default());
    assert_eq!((report.worlds.len(), report.cut), (1, false));
    fs::remove_dir(&link).unwrap();
}

#[test]
fn the_code_that_reads_worlds_cannot_write() {
    let code = [
        include_str!("lib.rs"),
        include_str!("nbt.rs"),
        include_str!("places.rs"),
        include_str!("region.rs"),
        include_str!("scan.rs"),
        include_str!("versions.rs"),
    ];
    let writes = [
        "File::create",
        "OpenOptions",
        "File::options",
        "fs::write",
        "::rename",
        "remove_",
        "create_dir",
        "set_permissions",
        "set_len",
        "set_modified",
        "set_times",
        "fs::copy",
        "hard_link",
        "symlink_",
        "write_all",
        "io::Write",
        "process::",
        ".lock(",
        "unsafe",
    ];
    for word in writes {
        assert!(code.iter().all(|code| !code.contains(word)), "{word}");
    }
}

fn write_region(folder: &Path, chunks: Vec<(usize, T)>) {
    fs::create_dir_all(folder).unwrap();
    let sector = region::SECTOR as usize;
    let mut file = vec![0; 2 * sector];
    for (index, chunk) in chunks {
        let body = plain(Order::Java, &chunk);
        let start = file.len() / sector;
        file.extend((body.len() as u32 + 1).to_be_bytes());
        file.push(3);
        file.extend(body);
        file.resize(file.len().next_multiple_of(sector), 0);
        let entry = (start << 8 | (file.len() / sector - start)) as u32;
        file[index * 4..index * 4 + 4].copy_from_slice(&entry.to_be_bytes());
    }
    fs::write(folder.join("r.0.0.mca"), file).unwrap();
}

fn block(id: &'static str, [x, y, z]: [i32; 3], more: Vec<(&'static str, T)>) -> T {
    let mut parts = vec![("id", S(id)), ("x", I(x)), ("y", I(y)), ("z", I(z))];
    parts.extend(more);
    C(parts)
}

fn found_in(world: &Path) -> Vec<(places::Kind, String, String, Dimension, [i32; 3])> {
    let steps = std::cell::Cell::new([0, 0]);
    let spots = places::find(world, &AtomicBool::new(false), &|now, _| steps.set(now));
    assert_eq!(steps.get()[0], steps.get()[1]);
    let parts = |spot: places::Spot| (spot.kind, spot.name, spot.detail, spot.dimension, spot.at);
    spots.into_iter().map(parts).collect()
}

fn damage_does_no_harm(world: &Path, region: &str) {
    let path = world.join(region).join("r.0.0.mca");
    let whole = fs::read(&path).unwrap();
    let start = 2 * region::SECTOR as usize;
    let used = whole.iter().rposition(|byte| *byte != 0).unwrap() + 1;
    let mut roll = dice();
    let mut found = 0;
    for turn in 0..400 {
        let mut file = whole.clone();
        for _ in 0..=turn % 4 {
            file[start + roll(used - start)] = roll(256) as u8;
        }
        fs::write(&path, file).unwrap();
        found += found_in(world).len();
    }
    assert!(found > 400, "{found}");
}

#[test]
fn places_that_players_made_are_found_in_a_new_world() {
    use places::Kind::{Bed, Build, Label, Named, Player, Portal};
    let world = Lab::new();
    let home = world.0.join("dimensions/minecraft/overworld");
    let village = C(vec![(
        "Children",
        List(vec![C(vec![("BB", Ints(vec![96, 60, 96, 111, 80, 111]))])]),
    )]);
    let near = C(vec![
        ("DataVersion", I(4671)),
        ("InhabitedTime", L(5 * 72_000)),
        (
            "sections",
            List(vec![C(vec![("data", Longs(vec![7; 300]))])]),
        ),
        (
            "block_entities",
            List(vec![
                block("minecraft:chest", [3, 64, 3], vec![]),
                block("minecraft:chest", [4, 64, 3], vec![]),
                block("minecraft:furnace", [6, 64, 3], vec![]),
                block("minecraft:beehive", [6, 70, 3], vec![]),
                block(
                    "minecraft:sign",
                    [5, 65, 3],
                    vec![(
                        "front_text",
                        C(vec![(
                            "messages",
                            List(vec![
                                C(vec![("", S("Storage"))]),
                                C(vec![
                                    ("text", S("of ")),
                                    ("extra", List(vec![S("the "), S("mill")])),
                                ]),
                                C(vec![("", S(""))]),
                            ]),
                        )]),
                    )],
                ),
            ]),
        ),
    ]);
    let far = C(vec![
        ("DataVersion", I(4671)),
        (
            "structures",
            C(vec![(
                "starts",
                C(vec![("minecraft:village_plains", village)]),
            )]),
        ),
        (
            "block_entities",
            List(vec![
                block("minecraft:chest", [100, 64, 100], vec![]),
                block("minecraft:barrel", [101, 64, 100], vec![]),
                block("minecraft:bell", [102, 64, 100], vec![]),
                block("minecraft:mob_spawner", [120, 20, 120], vec![]),
                block("minecraft:chest", [123, 20, 120], vec![]),
                block(
                    "minecraft:chest",
                    [90, 20, 90],
                    vec![("LootTable", S("any"))],
                ),
            ]),
        ),
    ]);
    write_region(&home.join("region"), vec![(0, near), (6 * 32 + 6, far)]);
    let record = |kind, at: [i32; 3]| C(vec![("pos", Ints(at.to_vec())), ("type", S(kind))]);
    let records = |all| {
        C(vec![(
            "Sections",
            C(vec![("4", C(vec![("Records", List(all))]))]),
        )])
    };
    let beds = vec![
        record("minecraft:home", [7, 64, 3]),
        record("minecraft:home", [104, 64, 104]),
        record("minecraft:home", [300, 64, 300]),
        record("minecraft:meeting", [300, 64, 310]),
    ];
    write_region(&home.join("poi"), vec![(0, records(beds))]);
    let portal = vec![
        record("minecraft:nether_portal", [40, 70, 40]),
        record("minecraft:nether_portal", [40, 71, 40]),
        record("minecraft:nether_portal", [200, 71, 40]),
    ];
    let nether = world.0.join("dimensions/minecraft/the_nether");
    write_region(&nether.join("poi"), vec![(0, records(portal))]);
    let cat = C(vec![
        ("id", S("minecraft:cat")),
        ("Pos", List(vec![D(8.5), D(64.0), D(-3.5)])),
        ("CustomName", S("Smudge")),
    ]);
    let cow = C(vec![
        ("id", S("minecraft:cow")),
        ("Pos", List(vec![D(8.5), D(64.0), D(3.5)])),
    ]);
    let creatures = C(vec![
        ("DataVersion", I(4671)),
        ("Entities", List(vec![cat, cow])),
    ]);
    write_region(&home.join("entities"), vec![(0, creatures)]);
    let player = C(vec![
        ("Pos", List(vec![D(10.7), D(65.0), D(-4.2)])),
        ("Dimension", S("minecraft:the_nether")),
        (
            "respawn",
            C(vec![
                ("dimension", S("minecraft:overworld")),
                ("pos", Ints(vec![7, 64, 3])),
            ]),
        ),
    ]);
    let players = world.0.join("players/data");
    fs::create_dir_all(&players).unwrap();
    fs::write(players.join("a.dat"), java(player)).unwrap();

    let (over, under) = (Dimension::Overworld, Dimension::Nether);
    let row = |kind, name: &str, detail: &str, dimension, at| {
        (kind, name.to_string(), detail.to_string(), dimension, at)
    };
    let contents = "2 chests, 1 bed, 1 furnace, 1 sign";
    let before = world.state();
    assert_eq!(
        found_in(&world.0),
        [
            row(Player, "Last position", "", under, [10, 65, -5]),
            row(Player, "Spawn point", "", over, [7, 64, 3]),
            row(
                Build,
                contents,
                "Played near here for 5 hours",
                over,
                [4, 64, 3]
            ),
            row(Label, "Storage of the mill", "Sign", over, [5, 65, 3]),
            row(Named, "Smudge", "Named cat", over, [8, 64, -4]),
            row(Bed, "Bed", "", over, [300, 64, 300]),
            row(Portal, "Nether portal", "", under, [40, 70, 40]),
            row(Portal, "Nether portal", "", under, [200, 71, 40]),
        ]
    );
    assert_eq!(world.state(), before);
    fs::write(home.join("region/r.0.0.mca"), vec![255; 20_000]).unwrap();
    fs::write(players.join("a.dat"), b"nothing").unwrap();
    assert_eq!(found_in(&world.0).len(), 6);
    damage_does_no_harm(&world.0, "dimensions/minecraft/overworld/region");
}

#[test]
fn places_that_players_made_are_found_in_an_old_world() {
    use places::Kind::{Bed, Label, Player};
    let world = Lab::new();
    let chunk = C(vec![
        ("DataVersion", I(1631)),
        (
            "Level",
            C(vec![(
                "TileEntities",
                List(vec![
                    block("minecraft:bed", [20, 70, 20], vec![]),
                    block("minecraft:bed", [21, 70, 20], vec![]),
                    block(
                        "minecraft:sign",
                        [25, 70, 20],
                        vec![
                            ("Text1", S(r#"{"text":"To the","extra":[{"text":" sea"}]}"#)),
                            ("Text2", S(r#"{"text":""}"#)),
                        ],
                    ),
                    block(
                        "minecraft:sign",
                        [26, 70, 20],
                        vec![("Text2", S(r#"{"text":"<----"}"#))],
                    ),
                ]),
            )]),
        ),
    ]);
    write_region(&world.0.join("region"), vec![(33, chunk)]);
    let player = C(vec![
        ("Pos", List(vec![D(1.0), D(2.0), D(3.0)])),
        ("Dimension", I(-1)),
    ]);
    let level = C(vec![("Data", C(vec![("Player", player)]))]);
    fs::write(world.0.join("level.dat"), java(level)).unwrap();
    let kinds: Vec<_> = found_in(&world.0)
        .into_iter()
        .map(|(kind, name, _, dimension, at)| (kind, name, dimension, at))
        .collect();
    let over = Dimension::Overworld;
    assert_eq!(
        kinds,
        [
            (
                Player,
                "Last position".to_string(),
                Dimension::Nether,
                [1, 2, 3]
            ),
            (Label, "To the sea".to_string(), over, [25, 70, 20]),
            (Bed, "Bed".to_string(), over, [20, 70, 20]),
        ]
    );
    damage_does_no_harm(&world.0, "region");
}
