pub mod nbt;
pub mod places;
pub mod region;
mod scan;
mod versions;

pub use scan::{Found, Limits, Progress, Report, SOURCES, scan};
pub use versions::{Choice, Fit};

use mcseedr_core::version::{Aspect, find};
use mcseedr_core::{Dimension, Edition};
use nbt::{Fault, Order, Tag};
use region::{region_folder, regions_in};
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

const LEVEL: &str = "level.dat";
const BACKUP: &str = "level.dat_old";
const SETTINGS: &str = "data/minecraft/world_gen_settings.dat";
const LARGEST_FILE: u64 = 16 << 20;
const LARGEST_CONTENT: u64 = 64 << 20;
const LARGEST_PACK: u64 = 64 << 20;
const LONGEST_TEXT: usize = 120;
const MOST_NAMES: usize = 500;
const LAST_WITH_SEED: i64 = 4671;
const WORLD_EDGE: i64 = 30_000_000;
const SWAP: Duration = Duration::from_millis(60);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("{0} is not there any more. It may have been moved, renamed or deleted.")]
    Gone(String),
    #[error(
        "This folder is not a Minecraft world, because it has no level.dat. Choose the folder that has level.dat in it. The worlds of the Minecraft launcher are in .minecraft\\saves."
    )]
    NotAWorld,
    #[error(
        "This file does not belong to a Minecraft world. Choose the folder of a world, or the level.dat in it."
    )]
    OtherFile,
    #[error(
        "{0} cannot be read, because {1}. If the world still opens in Minecraft, save it there and try again. If it does not, use a backup of the world."
    )]
    Damaged(String, Fault),
    #[error(
        "{0} is larger than {1} MB. No normal world has such a file, so MCSEEDR does not read it."
    )]
    TooBig(String, u64),
    #[error(
        "The system does not let MCSEEDR read {0}. Check the permissions of the folder, or copy the world to another folder and open the copy."
    )]
    Denied(String),
    #[error("Another program keeps {0} to itself right now. Try again in a moment.")]
    Busy(String),
    #[error("{0} could not be read: {1}")]
    Reading(String, String),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoSeed {
    #[error(
        "The seed is not in this file. Since Java 26.1 Minecraft keeps it in another file of the world. Open the folder of the world instead, so that MCSEEDR can read data/minecraft/world_gen_settings.dat."
    )]
    Moved,
    #[error(
        "The seed is missing. Since Java 26.1 it is in data/minecraft/world_gen_settings.dat, and this folder does not have that file. If this is a copy, copy the whole world again. Or type /seed in the game and enter the number at the top."
    )]
    FileMissing,
    #[error("The seed cannot be read. {0}")]
    FileBroken(Problem),
    #[error(
        "This world does not say its seed. That happens with worlds that were downloaded from a server or made by another program. If you can open it in the game, type /seed there and enter the number at the top."
    )]
    Absent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ground {
    Normal,
    Flat,
    Debug,
    Amplified,
    LargeBiomes,
    SingleBiome(String),
    Customised,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub text: String,
    pub grave: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct World {
    pub path: PathBuf,
    pub edition: Edition,
    pub name: String,
    pub seed: Result<i64, NoSeed>,
    pub version: Option<String>,
    pub data_version: Option<i64>,
    pub choice: Choice,
    pub mode: Option<&'static str>,
    pub hardcore: bool,
    pub difficulty: Option<&'static str>,
    pub commands: bool,
    pub last_played: Option<u64>,
    pub played_ticks: Option<u64>,
    pub spawn: Option<(Dimension, [i32; 3])>,
    pub packs: Vec<String>,
    pub brands: Vec<String>,
    pub modded: bool,
    pub features: Vec<String>,
    pub ground: Ground,
    pub more_dimensions: usize,
    pub versions_before: usize,
    pub backup: bool,
    pub ground_packs: Vec<String>,
    pub unread_packs: Vec<String>,
    pub land: bool,
}

impl World {
    pub fn icon(&self) -> Option<PathBuf> {
        let icon = self.path.join("icon.png");
        icon.is_file().then_some(icon)
    }

    pub fn fits(&self) -> bool {
        !self.notes().iter().any(|note| note.grave)
    }

    pub fn shows_land(&self) -> bool {
        let entry = find(self.edition, &self.choice.id);
        self.land && entry.is_some_and(|entry| entry.backend == "chunker-worldgen")
    }

    pub fn strange_ground(&self) -> bool {
        self.ground != Ground::Normal
    }

    pub fn notes(&self) -> Vec<Note> {
        let mut notes = Vec::new();
        let mut note = |grave: bool, text: String| notes.push(Note { text, grave });
        let land = self.shows_land();
        let differs = if land {
            "MCSEEDR cannot make its terrain, so the Overworld shows only the places that are saved in the world. The Nether and the End are complete."
        } else {
            "MCSEEDR would show the normal terrain of this seed, which is not the terrain of your Overworld. The Nether and the End do fit."
        };
        if self.edition == Edition::Bedrock {
            let entry = find(self.edition, &self.choice.id);
            let map = entry.is_some_and(|entry| entry.capability(Aspect::Biomes).is_supported());
            let text = if map {
                "This is a Bedrock world. MCSEEDR has a map of its biomes, but the 3D view is for Java worlds only. Bedrock has other caves, plants and structures."
            } else {
                "This is a Bedrock world from before 1.18. Its land and biomes come from an older generator that MCSEEDR does not have, so the map shows slime chunks only."
            };
            note(!map, text.to_string());
        }
        match &self.ground {
            Ground::Normal => {}
            Ground::Flat => note(!land, format!("This is a superflat world. {differs}")),
            Ground::Debug => note(
                !land,
                "This is a debug world. It lists all blocks and has no terrain.".to_string(),
            ),
            Ground::Amplified => note(!land, format!("This world is amplified. {differs}")),
            Ground::LargeBiomes => note(!land, format!("This world has large biomes. {differs}")),
            Ground::SingleBiome(biome) => note(
                !land,
                format!("This world has only one biome ({biome}). {differs}"),
            ),
            Ground::Customised => note(
                !land,
                format!("This world has its own terrain settings. {differs}"),
            ),
            Ground::Other(kind) => note(
                !land,
                format!("MCSEEDR does not know the world type {kind}. {differs}"),
            ),
        }
        let new = if land {
            "places that nobody has visited"
        } else {
            "the terrain"
        };
        for pack in &self.ground_packs {
            note(
                false,
                format!(
                    "The data pack {pack} changes how the world is made. MCSEEDR does not use it, so {new} can be very different."
                ),
            );
        }
        for pack in &self.unread_packs {
            note(
                false,
                format!(
                    "The data pack {pack} could not be checked. If it changes how the world is made, {new} can be different."
                ),
            );
        }
        if self.modded {
            let with = match self.brands.as_slice() {
                [] => String::new(),
                brands => format!(" ({})", brands.join(", ")),
            };
            let text = if land {
                "Visited places look as they were saved. A block from a mod is drawn as a similar block of the game, and places that nobody has visited have the terrain of the game without mods."
            } else {
                "MCSEEDR makes the terrain of the game without mods, so places that a mod changed look different."
            };
            note(
                false,
                format!("This world was played with mods{with}. {text}"),
            );
        }
        if !self.features.is_empty() {
            note(
                false,
                format!(
                    "Experimental features are on ({}). MCSEEDR leaves them out, so some places can look different.",
                    self.features.join(", ")
                ),
            );
        }
        if self.more_dimensions > 0 {
            note(
                false,
                format!(
                    "Dimensions from mods or data packs are not shown: {}.",
                    self.more_dimensions
                ),
            );
        }
        let used = &self.choice.id;
        match self.choice.fit {
            Fit::Same => {}
            Fit::Near => {
                let text = if land {
                    "Visited places look as they were saved, and small differences are possible in the others."
                } else {
                    "Small differences are possible."
                };
                note(
                    false,
                    format!(
                        "MCSEEDR does not have {} and uses {used}, the closest version it has. {text}",
                        self.saved_in()
                    ),
                );
            }
            Fit::Newer => note(
                false,
                format!(
                    "This world was last saved in {}, which is newer than this MCSEEDR knows. It uses {used} instead, so {new} can be different.",
                    self.saved_in()
                ),
            ),
            Fit::Guess => note(
                false,
                format!(
                    "The file does not say which version saved this world. What is in it fits {used}. If the terrain is wrong, choose another version."
                ),
            ),
        }
        if self.versions_before > 0 && !land {
            note(
                false,
                "This world was also played in older versions. Places you explored back then keep the terrain of those versions.".to_string(),
            );
        }
        if self.backup {
            note(
                false,
                "level.dat is missing or damaged. All of this comes from its backup copy level.dat_old, which can be older than the world.".to_string(),
            );
        }
        notes
    }

    pub fn saved_in(&self) -> String {
        match (&self.version, self.data_version) {
            (Some(version), _) => version.clone(),
            (None, Some(data)) => format!("data version {data}"),
            (None, None) => "version unknown".to_string(),
        }
    }

    fn check_packs(&mut self) {
        let packs = self.path.join("datapacks");
        for pack in &self.packs {
            let Some(name) = pack.strip_prefix("file/") else {
                continue;
            };
            match changes_ground(&packs, name) {
                Some(true) => self.ground_packs.push(name.to_string()),
                Some(false) => {}
                None => self.unread_packs.push(name.to_string()),
            }
        }
    }
}

pub fn is_world(folder: &Path) -> bool {
    [LEVEL, BACKUP]
        .iter()
        .any(|name| folder.join(name).is_file())
}

pub fn open(path: &Path) -> Result<World, Problem> {
    let shown = shown_name(path);
    let what = fs::metadata(path).map_err(|error| explain(&error, &shown))?;
    if what.is_dir() {
        let mut world = read_folder(path)?;
        world.check_packs();
        return Ok(world);
    }
    let home = path.parent().unwrap_or(Path::new(""));
    let root = match path.ancestors().nth(3) {
        Some(root) if path == root.join(SETTINGS) && is_world(root) => return open(root),
        _ => load(path)?,
    };
    let (edition, root) = root;
    let settings = edition == Edition::Java && root.at(&["data", "seed"]).is_some();
    if !settings && !is_level(edition, &root) {
        return Err(Problem::OtherFile);
    }
    let mut world = read_world(home, edition, &root);
    world.backup = path.file_name().is_some_and(|name| name == BACKUP);
    if settings {
        world.name = "World without a name".to_string();
        world.path = path.to_path_buf();
    } else if world.seed == Err(NoSeed::Absent) && moved(&world) {
        if home.join("data").is_dir() {
            find_seed(&mut world, home);
        } else {
            world.seed = Err(NoSeed::Moved);
        }
    }
    world.check_packs();
    Ok(world)
}

pub(crate) fn read_folder(folder: &Path) -> Result<World, Problem> {
    let level = |name: &str| {
        let (edition, root) = load(&folder.join(name))?;
        if !is_level(edition, &root) {
            return Err(Problem::Damaged(name.to_string(), Fault::Foreign));
        }
        Ok(read_world(folder, edition, &root))
    };
    let spare = folder.join(BACKUP).is_file();
    let mut first = level(LEVEL);
    if spare && first.as_ref().is_err_and(can_use_backup) {
        std::thread::sleep(SWAP);
        first = level(LEVEL);
    }
    let mut world = match first {
        Err(problem) if spare && can_use_backup(&problem) => {
            let mut world = level(BACKUP).map_err(|_| problem)?;
            world.backup = true;
            world
        }
        Err(Problem::Gone(_)) => return Err(Problem::NotAWorld),
        other => other?,
    };
    if world.seed == Err(NoSeed::Absent) && moved(&world) {
        find_seed(&mut world, folder);
    }
    Ok(world)
}

fn can_use_backup(problem: &Problem) -> bool {
    matches!(problem, Problem::Gone(_) | Problem::Damaged(..))
}

fn moved(world: &World) -> bool {
    world.edition == Edition::Java && world.data_version.is_some_and(|data| data > LAST_WITH_SEED)
}

fn find_seed(world: &mut World, folder: &Path) {
    world.seed = match load(&folder.join(SETTINGS)) {
        Ok((_, root)) => {
            let made = root.get("data").unwrap_or(&root);
            (world.ground, world.more_dimensions) = read_ground(made);
            let seed = made.get("seed").and_then(Tag::whole);
            seed.ok_or(NoSeed::Absent)
        }
        Err(Problem::Gone(_)) => Err(NoSeed::FileMissing),
        Err(problem) => Err(NoSeed::FileBroken(problem)),
    };
}

fn load(path: &Path) -> Result<(Edition, Tag), Problem> {
    parse(&bytes_of(path)?).map_err(|fault| Problem::Damaged(shown_name(path), fault))
}

fn bytes_of(path: &Path) -> Result<Vec<u8>, Problem> {
    let shown = shown_name(path);
    let failed = |error: &std::io::Error| explain(error, &shown);
    if !fs::metadata(path)
        .map_err(|error| failed(&error))?
        .is_file()
    {
        return Err(Problem::Gone(shown));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(LARGEST_FILE + 1).read_to_end(&mut bytes))
        .map_err(|error| failed(&error))?;
    if bytes.len() as u64 > LARGEST_FILE {
        return Err(Problem::TooBig(shown, LARGEST_FILE >> 20));
    }
    Ok(bytes)
}

fn parse(bytes: &[u8]) -> Result<(Edition, Tag), Fault> {
    if let Some((header, body)) = bytes.split_first_chunk::<8>()
        && u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize == body.len()
        && body.first() == Some(&10)
    {
        return Ok((Edition::Bedrock, nbt::read(body, Order::Bedrock, wanted)?));
    }
    let plain = nbt::unpack(bytes, LARGEST_CONTENT)?;
    Ok((Edition::Java, nbt::read(&plain, Order::Java, wanted)?))
}

fn explain(error: &std::io::Error, shown: &str) -> Problem {
    const IN_USE: [i32; 2] = [32, 33];
    let shown = shown.to_string();
    match error.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory => Problem::Gone(shown),
        ErrorKind::PermissionDenied => Problem::Denied(shown),
        _ if cfg!(windows)
            && error
                .raw_os_error()
                .is_some_and(|code| IN_USE.contains(&code)) =>
        {
            Problem::Busy(shown)
        }
        _ => Problem::Reading(shown, error.to_string()),
    }
}

fn shown_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    tidy(&name.to_string_lossy())
}

pub fn tidy(text: &str) -> String {
    let mut clean = String::new();
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\u{a7}' => drop(letters.next()),
            '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' => {}
            '\u{2060}'..='\u{2069}' | '\u{feff}' => {}
            letter if letter.is_control() || letter.is_whitespace() => clean.push(' '),
            letter => clean.push(letter),
        }
        if clean.chars().count() >= LONGEST_TEXT {
            clean.push('…');
            break;
        }
    }
    clean.trim().to_string()
}

fn wanted(parent: &str, name: &str) -> bool {
    const NAMES: [&str; 52] = [
        "allowCommands",
        "biome",
        "biome_source",
        "BiomeOverride",
        "cheatsEnabled",
        "commandsEnabled",
        "currentTick",
        "data",
        "Data",
        "DataPacks",
        "DataVersion",
        "Difficulty",
        "difficulty",
        "difficulty_settings",
        "dimension",
        "dimensions",
        "doDaylightCycle",
        "Enabled",
        "enabled_features",
        "experiments",
        "experiments_ever_used",
        "GameRules",
        "GameType",
        "generator",
        "Generator",
        "generatorName",
        "generatorVersion",
        "hardcore",
        "initialized",
        "IsHardcore",
        "large_biomes",
        "lastOpenedWithVersion",
        "LastPlayed",
        "LevelName",
        "Name",
        "pos",
        "preset",
        "RandomSeed",
        "saved_with_toggled_experiments",
        "seed",
        "ServerBrands",
        "settings",
        "spawn",
        "SpawnX",
        "SpawnY",
        "SpawnZ",
        "Time",
        "type",
        "Version",
        "version_history",
        "WasModded",
        "WorldGenSettings",
    ];
    parent == "dimensions" || NAMES.contains(&name)
}

fn is_level(edition: Edition, root: &Tag) -> bool {
    match edition {
        Edition::Java => matches!(root.get("Data"), Some(Tag::Map(_))),
        Edition::Bedrock => root.get("LevelName").is_some() || root.get("RandomSeed").is_some(),
    }
}

fn whole(tag: &Tag, name: &str) -> Option<i64> {
    tag.get(name).and_then(Tag::whole)
}

fn on(tag: &Tag, name: &str) -> bool {
    whole(tag, name).is_some_and(|value| value != 0)
}

fn texts(tag: Option<&Tag>) -> Vec<String> {
    let items = tag.map(Tag::items).unwrap_or_default();
    let texts = items.iter().filter_map(Tag::text).map(tidy);
    texts
        .filter(|text| !text.is_empty())
        .take(MOST_NAMES)
        .collect()
}

fn pick<const N: usize>(value: Option<i64>, names: [&'static str; N]) -> Option<&'static str> {
    names.get(usize::try_from(value?).ok()?).copied()
}

fn read_world(folder: &Path, edition: Edition, root: &Tag) -> World {
    let nothing = Tag::Map(Vec::new());
    let java = edition == Edition::Java;
    let data = match edition {
        Edition::Java => root.get("Data").unwrap_or(&nothing),
        Edition::Bedrock => root,
    };
    let settled = data.get("difficulty_settings").unwrap_or(&nothing);
    let made = data.get("WorldGenSettings").or(root.get("data"));
    let made = made.unwrap_or(&nothing);
    let (ground, more_dimensions) = if java {
        match data.get("generatorName").and_then(Tag::text) {
            Some(name) => (old_ground(name), 0),
            None => read_ground(made),
        }
    } else {
        (bedrock_ground(data), 0)
    };
    let seed = whole(made, "seed").or_else(|| whole(data, "RandomSeed"));
    let data_version = whole(data, "DataVersion").or_else(|| whole(root, "DataVersion"));
    let version = if java {
        data.at(&["Version", "Name"])
            .and_then(Tag::text)
            .map(tidy)
            .filter(|name| !name.is_empty())
    } else {
        versions::bedrock_name(data)
    };
    let choice = versions::choose(edition, version.as_deref(), data_version, data);
    let words = settled.get("difficulty").and_then(Tag::text);
    let difficulties = ["Peaceful", "Easy", "Normal", "Hard"];
    let mut names = difficulties.into_iter();
    let difficulty = match words {
        Some(word) => names.find(|name| name.eq_ignore_ascii_case(word)),
        None => pick(whole(data, "Difficulty"), difficulties),
    };
    let modes = ["Survival", "Creative", "Adventure", "Spectator"];
    let mode = match whole(data, "GameType") {
        Some(6) if !java => Some("Spectator"),
        value => pick(value, modes),
    };
    let since = whole(data, "LastPlayed").and_then(|time| u64::try_from(time).ok());
    let name = data.get("LevelName").and_then(Tag::text).map(tidy);
    let brands = texts(data.get("ServerBrands"));
    let history = data.get("version_history").map(Tag::items);
    World {
        path: folder.to_path_buf(),
        edition,
        name: name
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| shown_name(folder)),
        seed: seed.ok_or(NoSeed::Absent),
        version,
        data_version,
        choice,
        mode,
        hardcore: on(data, "hardcore") || on(settled, "hardcore") || on(data, "IsHardcore"),
        difficulty,
        commands: on(data, "allowCommands")
            || on(data, "commandsEnabled")
            || on(data, "cheatsEnabled"),
        last_played: since
            .filter(|time| *time > 0)
            .map(|time| if java { time / 1000 } else { time }),
        played_ticks: whole(data, if java { "Time" } else { "currentTick" })
            .and_then(|ticks| u64::try_from(ticks).ok())
            .filter(|ticks| *ticks > 0),
        spawn: read_spawn(data),
        packs: texts(data.at(&["DataPacks", "Enabled"])),
        modded: on(data, "WasModded")
            || brands
                .iter()
                .any(|brand| !brand.eq_ignore_ascii_case("vanilla")),
        brands: brands
            .into_iter()
            .filter(|brand| !brand.eq_ignore_ascii_case("vanilla"))
            .collect(),
        features: read_features(data),
        ground,
        more_dimensions,
        versions_before: history.map_or(0, |history| history.len().saturating_sub(1)),
        backup: false,
        ground_packs: Vec::new(),
        unread_packs: Vec::new(),
        land: java
            && region_folder(folder, Dimension::Overworld, "region")
                .is_some_and(|folder| !regions_in(&folder).is_empty()),
    }
}

fn read_features(data: &Tag) -> Vec<String> {
    let experiments = data.get("experiments");
    let tried = experiments.is_some_and(|tag| {
        on(tag, "experiments_ever_used") || on(tag, "saved_with_toggled_experiments")
    });
    if tried {
        return vec!["Bedrock experiments".to_string()];
    }
    let mut features = texts(data.get("enabled_features"));
    features.retain(|feature| feature != "minecraft:vanilla");
    features
}

fn read_spawn(data: &Tag) -> Option<(Dimension, [i32; 3])> {
    let (dimension, at) = match data.get("spawn") {
        Some(spawn) => {
            let name = spawn.get("dimension").and_then(Tag::text);
            let name = name.unwrap_or("minecraft:overworld");
            let Some(Tag::Ints(at)) = spawn.get("pos") else {
                return None;
            };
            let at = <[i32; 3]>::try_from(at.as_slice()).ok()?;
            (
                Dimension::parse(name.strip_prefix("minecraft:")?)?,
                at.map(i64::from),
            )
        }
        None => {
            let side = |name| whole(data, name);
            let at = [side("SpawnX")?, side("SpawnY")?, side("SpawnZ")?];
            (Dimension::Overworld, at)
        }
    };
    if whole(data, "initialized") == Some(0) {
        return None;
    }
    let [x, y, z] = at;
    let y = if (-2048..2048).contains(&y) { y } else { 80 };
    let inside = x.abs() < WORLD_EDGE && z.abs() < WORLD_EDGE;
    inside.then_some((dimension, [x as i32, y as i32, z as i32]))
}

fn old_ground(name: &str) -> Ground {
    match name.to_ascii_lowercase().as_str() {
        "default" => Ground::Normal,
        "flat" => Ground::Flat,
        "largebiomes" => Ground::LargeBiomes,
        "amplified" => Ground::Amplified,
        "customized" | "buffet" => Ground::Customised,
        "debug_all_block_states" => Ground::Debug,
        _ => Ground::Other(tidy(name)),
    }
}

fn bedrock_ground(data: &Tag) -> Ground {
    let biome = data.get("BiomeOverride").and_then(Tag::text).map(tidy);
    match (whole(data, "Generator"), biome) {
        (Some(2), _) => Ground::Flat,
        (Some(0), _) => Ground::Other("Old".to_string()),
        (Some(5), _) => Ground::Other("Void".to_string()),
        (_, Some(biome)) if !biome.is_empty() => Ground::SingleBiome(biome),
        _ => Ground::Normal,
    }
}

fn read_ground(made: &Tag) -> (Ground, usize) {
    let dimensions = made.get("dimensions").map(Tag::entries);
    let dimensions = dimensions.unwrap_or_default();
    let known = |name: &str| {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        ["overworld", "the_nether", "the_end"].contains(&name)
    };
    let more = dimensions.iter().filter(|(name, _)| !known(name)).count();
    let main = dimensions
        .iter()
        .find(|(name, _)| name.strip_prefix("minecraft:").unwrap_or(name) == "overworld");
    let ground = main.and_then(|(_, main)| main.get("generator"));
    (ground.map_or(Ground::Normal, generator_ground), more)
}

fn generator_ground(generator: &Tag) -> Ground {
    let word = |tag: Option<&Tag>| {
        let word = tag.and_then(Tag::text).map(tidy);
        word.map(|word| word.strip_prefix("minecraft:").unwrap_or(&word).to_string())
    };
    let kind = word(generator.get("type")).unwrap_or_default();
    match kind.as_str() {
        "noise" => {}
        "flat" => return Ground::Flat,
        "debug" => return Ground::Debug,
        _ => return Ground::Other(kind),
    }
    match word(generator.get("settings")).as_deref() {
        Some("overworld") => {}
        Some("large_biomes") => return Ground::LargeBiomes,
        Some("amplified") => return Ground::Amplified,
        Some(other) => return Ground::Other(other.to_string()),
        None => return Ground::Customised,
    }
    let Some(biomes) = generator.get("biome_source") else {
        return Ground::Normal;
    };
    let preset = word(biomes.get("preset"));
    match word(biomes.get("type")).as_deref() {
        Some("fixed") => Ground::SingleBiome(word(biomes.get("biome")).unwrap_or_default()),
        Some("vanilla_layered") if on(biomes, "large_biomes") => Ground::LargeBiomes,
        Some("vanilla_layered") => Ground::Normal,
        Some("multi_noise") => match preset {
            Some(preset) if preset == "overworld" => Ground::Normal,
            Some(preset) => Ground::Other(preset),
            None => Ground::Customised,
        },
        other => Ground::Other(other.unwrap_or("without biomes").to_string()),
    }
}

fn changes_ground(packs: &Path, name: &str) -> Option<bool> {
    const PARTS: [&str; 3] = ["worldgen", "dimension", "dimension_type"];
    let mut parts = Path::new(name).components();
    let plain =
        matches!((parts.next(), parts.next()), (Some(Component::Normal(one)), None) if one == name);
    if !plain || name.contains(':') {
        return None;
    }
    let path = packs.join(name);
    let what = fs::metadata(&path).ok()?;
    if what.is_dir() {
        let spaces = fs::read_dir(path.join("data")).ok()?;
        let mut spaces = spaces.take(MOST_NAMES).flatten();
        return Some(spaces.any(|space| PARTS.iter().any(|part| space.path().join(part).is_dir())));
    }
    if !what.is_file() || what.len() > LARGEST_PACK {
        return None;
    }
    let pack = zip::ZipArchive::new(File::open(&path).ok()?).ok()?;
    Some(pack.file_names().flatten().any(|file| {
        let steps: Vec<&str> = file.split('/').collect();
        steps
            .windows(3)
            .any(|steps| steps[0] == "data" && PARTS.contains(&steps[2]))
    }))
}

#[cfg(test)]
mod tests;
