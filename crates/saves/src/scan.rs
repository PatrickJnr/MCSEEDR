use crate::{Problem, World, is_world, read_folder, shown_name};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const DEEPEST: usize = 5;
const LARGEST_LIST: u64 = 4 << 20;
const PLAIN: &str = "saves/*";
const PRISM: [&str; 2] = ["*/minecraft/saves/*", "*/.minecraft/saves/*"];
const GAME: &str = "Minecraft";

pub const SOURCES: &str =
    "Minecraft, Prism Launcher, Modrinth App, CurseForge, ATLauncher, GDLauncher, FTB App";

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub worlds: usize,
    pub entries: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            worlds: 2_000,
            entries: 100_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub source: String,
    pub worlds: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub world: World,
    pub source: String,
    pub twin: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub worlds: Vec<Found>,
    pub broken: Vec<(PathBuf, Problem)>,
    pub cut: bool,
}

type Lookup<'a> = &'a dyn Fn(&str) -> Option<PathBuf>;

pub fn scan(
    env: Lookup,
    more: &[PathBuf],
    limits: Limits,
    stop: &AtomicBool,
    tell: &dyn Fn(Progress),
) -> Report {
    let mut search = Search {
        limits,
        stop,
        tell,
        entries: 0,
        seen: HashSet::new(),
        report: Report::default(),
    };
    for (source, root, pattern) in places(env) {
        search.expand(source, None, &root, pattern);
    }
    for root in more {
        search.walk(root);
    }
    let mut report = search.report;
    let mut twins: HashMap<_, usize> = HashMap::new();
    let key = |world: &World| {
        let seed = world.seed.clone().ok();
        (world.name.clone(), seed, world.last_played)
    };
    for found in &report.worlds {
        *twins.entry(key(&found.world)).or_default() += 1;
    }
    for found in &mut report.worlds {
        found.twin = twins[&key(&found.world)] > 1;
    }
    let newest = |found: &Found| std::cmp::Reverse(found.world.last_played);
    report.worlds.sort_by_key(newest);
    report
}

pub(crate) fn places(env: Lookup) -> Vec<(&'static str, PathBuf, &'static str)> {
    let (windows, mac) = (cfg!(windows), cfg!(target_os = "macos"));
    let home = env(if windows { "USERPROFILE" } else { "HOME" });
    let under = |path: &str| home.as_ref().map(|home| home.join(path));
    let data = match () {
        () if windows => env("APPDATA"),
        () if mac => under("Library/Application Support"),
        () => env("XDG_DATA_HOME").or_else(|| under(".local/share")),
    };
    let local = env("LOCALAPPDATA").filter(|_| windows);
    let vanilla = match () {
        () if windows => data.as_ref().map(|data| data.join(".minecraft")),
        () if mac => data.as_ref().map(|data| data.join("minecraft")),
        () => under(".minecraft"),
    };
    let ftb = match () {
        () if windows => local.as_ref().map(|local| local.join(".ftba")),
        () if mac => data.as_ref().map(|data| data.join(".ftba")),
        () => under(".ftba"),
    };
    let curseforge = under(if mac {
        "Documents/curseforge/minecraft"
    } else {
        "curseforge/minecraft"
    });
    let mut places = Vec::new();
    let mut place = |source, root: Option<PathBuf>, pattern| {
        places.extend(root.map(|root| (source, root, pattern)));
    };
    for folder in vanilla.iter().flat_map(|folder| game_folders(folder)) {
        place(GAME, Some(folder), PLAIN);
    }
    place(GAME, vanilla, PLAIN);
    if let Some(data) = &data {
        let prism = data.join("PrismLauncher");
        for folder in prism_folders(&prism) {
            for pattern in PRISM {
                place("Prism Launcher", Some(folder.clone()), pattern);
            }
        }
        let join = |path| Some(data.join(path));
        place("Modrinth App", join("ModrinthApp/profiles"), "*/saves/*");
        place(
            "GDLauncher",
            join("gdlauncher_carbon/data/instances"),
            "*/instance/saves/*",
        );
        if windows {
            place("ATLauncher", join("ATLauncher/instances"), "*/saves/*");
        }
    }
    place("CurseForge", curseforge, "Instances/*/saves/*");
    place("FTB App", ftb, "instances/*/saves/*");
    if windows {
        const WORLDS: &str = "*/games/com.mojang/minecraftWorlds/*";
        for name in ["Minecraft Bedrock", "Minecraft Bedrock Preview"] {
            let users = data.as_ref().map(|data| data.join(name).join("Users"));
            place(name, users, WORLDS);
        }
        place(
            "Minecraft Bedrock",
            local.map(|local| local.join("Packages/Microsoft.MinecraftUWP_8wekyb3d8bbwe")),
            "LocalState/games/com.mojang/minecraftWorlds/*",
        );
    }
    places
}

fn small_text(path: &Path) -> Option<String> {
    let mut text = String::new();
    let file = fs::File::open(path).ok()?;
    file.take(LARGEST_LIST).read_to_string(&mut text).ok()?;
    Some(text)
}

fn game_folders(vanilla: &Path) -> Vec<PathBuf> {
    let list = small_text(&vanilla.join("launcher_profiles.json"));
    let list: Option<serde_json::Value> = list.and_then(|text| serde_json::from_str(&text).ok());
    let Some(profiles) = list.as_ref().and_then(|list| list["profiles"].as_object()) else {
        return Vec::new();
    };
    let folders = profiles.values().filter_map(|one| one["gameDir"].as_str());
    folders.map(PathBuf::from).collect()
}

fn prism_folders(prism: &Path) -> Vec<PathBuf> {
    let settings = small_text(&prism.join("prismlauncher.cfg")).unwrap_or_default();
    let chosen = settings
        .lines()
        .find_map(|line| line.strip_prefix("InstanceDir="))
        .map(|path| path.trim().trim_matches('"').replace("\\\\", "\\"))
        .filter(|path| !path.is_empty());
    vec![prism.join(chosen.as_deref().unwrap_or("instances"))]
}

struct Search<'a> {
    limits: Limits,
    stop: &'a AtomicBool,
    tell: &'a dyn Fn(Progress),
    entries: usize,
    seen: HashSet<PathBuf>,
    report: Report,
}

impl Search<'_> {
    fn over(&mut self) -> bool {
        let full = self.entries >= self.limits.entries
            || self.report.worlds.len() + self.report.broken.len() >= self.limits.worlds;
        self.report.cut |= full;
        full || self.stop.load(Ordering::Relaxed)
    }

    fn folders(&mut self, folder: &Path, links: bool) -> Vec<PathBuf> {
        let mut folders = Vec::new();
        let Ok(entries) = fs::read_dir(folder) else {
            return folders;
        };
        for entry in entries.flatten() {
            if self.over() {
                break;
            }
            self.entries += 1;
            let path = entry.path();
            let folder = entry
                .file_type()
                .is_ok_and(|kind| kind.is_dir() || (links && kind.is_symlink() && path.is_dir()));
            if folder {
                folders.push(path);
            }
        }
        folders.sort();
        folders
    }

    fn expand(&mut self, source: &str, instance: Option<&str>, root: &Path, pattern: &str) {
        let (before, after) = pattern.split_once('*').unwrap_or((pattern, ""));
        let after = after.trim_start_matches('/');
        for folder in self.folders(&root.join(before), true) {
            if self.over() {
                return;
            }
            if after.is_empty() {
                let source = match instance {
                    Some(instance) if !source.starts_with(GAME) => {
                        format!("{source}, {instance}")
                    }
                    _ => source.to_string(),
                };
                self.consider(&folder, &source);
            } else {
                self.expand(source, Some(&shown_name(&folder)), &folder, after);
            }
        }
    }

    fn walk(&mut self, root: &Path) {
        let source = shown_name(root);
        let mut next = VecDeque::from([(root.to_path_buf(), 0)]);
        while let Some((folder, depth)) = next.pop_front() {
            if self.over() {
                return;
            }
            if !self.consider(&folder, &source) && depth < DEEPEST {
                let inner = self.folders(&folder, false);
                next.extend(inner.into_iter().map(|folder| (folder, depth + 1)));
            }
        }
    }

    fn consider(&mut self, folder: &Path, source: &str) -> bool {
        if !is_world(folder) {
            return false;
        }
        let real = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        if self.seen.insert(real) {
            match read_folder(folder) {
                Ok(world) => self.report.worlds.push(Found {
                    world,
                    source: source.to_string(),
                    twin: false,
                }),
                Err(problem) => self.report.broken.push((folder.to_path_buf(), problem)),
            }
            (self.tell)(Progress {
                source: source.to_string(),
                worlds: self.report.worlds.len(),
            });
        }
        true
    }
}
