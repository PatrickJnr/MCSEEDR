use crate::nbt::{Order, Tag, read, unpack};
use crate::region::{Region, region_folder, regions_in};
use crate::{LARGEST_CONTENT, LEVEL, bytes_of, tidy, whole};
use mcseedr_core::Dimension;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

pub const LAST_POSITION: &str = "Last position";
const MOST_PLAYERS: usize = 50;
const MOST_SPOTS: usize = 5_000;
const MOST_BUILDS: usize = 200;
const LEAST_BUILD: usize = 3;
const APART: i32 = 2;
const EARLY: Duration = Duration::from_secs(5);
const PORTAL_REACH: i32 = 12;
const SPAWNER_REACH: i32 = 8;
const LAST_JSON_TEXT: i64 = 4189;
const TICKS_IN_HOUR: i64 = 72_000;
const AT_HOME: i64 = 3 * TICKS_IN_HOUR;
const UNDERGROUND: i32 = 50;
const ARROWS: [&str; 2] = ["<----", "---->"];
const NOT_ALIVE: [&str; 4] = ["item", "marker", "item_display", "block_display"];
const ONLY_PLACED: [&str; 5] = [
    "beacon",
    "conduit",
    "enchanting_table",
    "jukebox",
    "shulker_box",
];
const PLACED: [(&str, &str); 28] = [
    ("chest", "chest"),
    ("trapped_chest", "chest"),
    ("bed", "bed"),
    ("barrel", "barrel"),
    ("shulker_box", "shulker box"),
    ("ender_chest", "ender chest"),
    ("furnace", "furnace"),
    ("blast_furnace", "furnace"),
    ("smoker", "furnace"),
    ("hopper", "hopper"),
    ("sign", "sign"),
    ("hanging_sign", "sign"),
    ("beacon", "beacon"),
    ("conduit", "conduit"),
    ("enchanting_table", "enchanting table"),
    ("brewing_stand", "brewing stand"),
    ("banner", "banner"),
    ("campfire", "campfire"),
    ("jukebox", "jukebox"),
    ("lectern", "lectern"),
    ("skull", ""),
    ("dispenser", ""),
    ("dropper", ""),
    ("crafter", ""),
    ("comparator", ""),
    ("daylight_detector", ""),
    ("chiseled_bookshelf", ""),
    ("shelf", ""),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Player,
    Build,
    Label,
    Named,
    Bed,
    Portal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub kind: Kind,
    pub name: String,
    pub detail: String,
    pub dimension: Dimension,
    pub at: [i32; 3],
}

#[derive(Clone)]
struct Thing {
    kind: String,
    at: [i32; 3],
    text: String,
}

#[derive(Default, Clone)]
struct Finds {
    things: Vec<Thing>,
    named: Vec<Thing>,
    boxes: Vec<[i32; 6]>,
    spawners: Vec<[i32; 3]>,
    beds: Vec<[i32; 3]>,
    portals: Vec<[i32; 3]>,
    stayed: HashMap<[i32; 2], i64>,
}

fn in_chunk(parent: &str, name: &str) -> bool {
    const NAMES: [&str; 31] = [
        "",
        "BB",
        "back_text",
        "block_entities",
        "Children",
        "CustomName",
        "custom_name",
        "DataVersion",
        "Entities",
        "entities",
        "extra",
        "front_text",
        "id",
        "InhabitedTime",
        "Level",
        "LootTable",
        "messages",
        "Pos",
        "Starts",
        "starts",
        "Structures",
        "structures",
        "text",
        "Text1",
        "Text2",
        "Text3",
        "Text4",
        "TileEntities",
        "x",
        "y",
        "z",
    ];
    ["starts", "Starts"].contains(&parent) || NAMES.contains(&name)
}

fn in_records(parent: &str, name: &str) -> bool {
    parent == "Sections" || ["Sections", "Records", "pos", "type"].contains(&name)
}

fn in_player(_: &str, name: &str) -> bool {
    const NAMES: [&str; 13] = [
        "Data",
        "Player",
        "Pos",
        "Dimension",
        "respawn",
        "pos",
        "dimension",
        "SpawnX",
        "SpawnY",
        "SpawnZ",
        "SpawnDimension",
        "LastDeathLocation",
        "DataVersion",
    ];
    NAMES.contains(&name)
}

fn plain(tag: &Tag, packed: bool) -> String {
    match tag {
        Tag::Text(text) if packed => {
            serde_json::from_str(text).map_or_else(|_| text.clone(), |value| plain_json(&value))
        }
        Tag::Text(text) => text.clone(),
        Tag::List(items) => items.iter().map(|item| plain(item, packed)).collect(),
        Tag::Map(_) => {
            let parts = ["", "text", "extra"].into_iter();
            parts
                .filter_map(|name| tag.get(name))
                .map(|part| plain(part, false))
                .collect()
        }
        _ => String::new(),
    }
}

fn plain_json(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(plain_json).collect(),
        Value::Object(parts) => {
            let names = ["text", "extra"].into_iter();
            names
                .filter_map(|name| parts.get(name))
                .map(plain_json)
                .collect()
        }
        _ => String::new(),
    }
}

fn sign_text(tag: &Tag, packed: bool) -> String {
    let sides = ["front_text", "back_text"]
        .into_iter()
        .filter_map(|side| tag.at(&[side, "messages"]))
        .flat_map(Tag::items);
    let before = ["Text1", "Text2", "Text3", "Text4"].into_iter();
    let lines = sides.chain(before.filter_map(|name| tag.get(name)));
    let lines = lines.map(|line| tidy(&plain(line, packed)));
    let lines: Vec<String> = lines.filter(|line| !line.is_empty()).collect();
    tidy(&lines.join(" "))
}

fn own_name(tag: &Tag, packed: bool) -> String {
    let name = tag.get("CustomName").or(tag.get("custom_name"));
    name.map(|name| tidy(&plain(name, packed)))
        .unwrap_or_default()
}

fn block_of(tag: &Tag) -> Option<[i32; 3]> {
    if let Some(Tag::Ints(at)) = tag.get("pos") {
        return at.as_slice().try_into().ok();
    }
    let real = |tag: &Tag| match tag {
        Tag::Real(value) if value.abs() < 3.1e7 => Some(value.floor() as i32),
        _ => None,
    };
    if let Some(at) = tag.get("Pos") {
        let at: Option<Vec<i32>> = at.items().iter().map(real).collect();
        return at?.try_into().ok();
    }
    let side = |name| i32::try_from(whole(tag, name)?).ok();
    Some([side("x")?, side("y")?, side("z")?])
}

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn near(a: [i32; 3], b: [i32; 3], reach: i32) -> bool {
    a.iter()
        .zip(b)
        .all(|(a, b)| a.abs_diff(b) <= reach.unsigned_abs())
}

fn dimension_of(tag: Option<&Tag>) -> Option<Dimension> {
    match tag {
        None => Some(Dimension::Overworld),
        Some(Tag::Whole(0)) => Some(Dimension::Overworld),
        Some(Tag::Whole(-1)) => Some(Dimension::Nether),
        Some(Tag::Whole(1)) => Some(Dimension::End),
        Some(Tag::Text(name)) => Dimension::parse(name.strip_prefix("minecraft:")?),
        Some(_) => None,
    }
}

impl Finds {
    fn chunk(&mut self, root: &Tag, place: [i32; 2]) {
        let packed = whole(root, "DataVersion").is_none_or(|version| version <= LAST_JSON_TEXT);
        let body = root.get("Level").unwrap_or(root);
        let blocks = body.get("block_entities").or(body.get("TileEntities"));
        for tag in blocks.map(Tag::items).unwrap_or_default() {
            let id = tag.get("id").and_then(Tag::text);
            let (Some(kind), Some(at)) = (id.map(short), block_of(tag)) else {
                continue;
            };
            if kind == "mob_spawner" {
                self.spawners.push(at);
            }
            if tag.get("LootTable").is_some() {
                continue;
            }
            let text = match kind {
                "sign" | "hanging_sign" => sign_text(tag, packed),
                _ => own_name(tag, packed),
            };
            self.things.push(Thing {
                kind: kind.to_string(),
                at,
                text: text.trim().to_string(),
            });
        }
        let creatures = body.get("Entities").or(body.get("entities"));
        for tag in creatures.map(Tag::items).unwrap_or_default() {
            let id = tag.get("id").and_then(Tag::text);
            let (Some(kind), Some(at)) = (id.map(short), block_of(tag)) else {
                continue;
            };
            let text = own_name(tag, packed);
            if !text.is_empty() && !NOT_ALIVE.contains(&kind) {
                self.named.push(Thing {
                    kind: kind.to_string(),
                    at,
                    text,
                });
            }
        }
        let starts = body.at(&["structures", "starts"]);
        let starts = starts.or(body.at(&["Structures", "Starts"]));
        for (_, start) in starts.map(Tag::entries).unwrap_or_default() {
            let pieces = start.get("Children").map(Tag::items).unwrap_or_default();
            self.boxes
                .extend(pieces.iter().filter_map(|piece| match piece.get("BB") {
                    Some(Tag::Ints(sides)) => <[i32; 6]>::try_from(sides.as_slice()).ok(),
                    _ => None,
                }));
        }
        let stayed = whole(body, "InhabitedTime").unwrap_or(0);
        if stayed > 0 {
            self.stayed.insert(place, stayed);
        }
    }

    fn records(&mut self, root: &Tag) {
        let sections = root.get("Sections").map(Tag::entries).unwrap_or_default();
        let records = sections
            .iter()
            .filter_map(|(_, section)| section.get("Records"))
            .flat_map(Tag::items);
        for record in records {
            let kind = record.get("type").and_then(Tag::text).map(short);
            let Some(at) = block_of(record) else {
                continue;
            };
            match kind {
                Some("home") => self.beds.push(at),
                Some("nether_portal") => self.portals.push(at),
                _ => {}
            }
        }
    }

    fn add(&mut self, other: Self) {
        self.things.extend(other.things);
        self.named.extend(other.named);
        self.boxes.extend(other.boxes);
        self.spawners.extend(other.spawners);
        self.beds.extend(other.beds);
        self.portals.extend(other.portals);
        self.stayed.extend(other.stayed);
    }

    fn spots(mut self, dimension: Dimension) -> Vec<Spot> {
        let boxes = Boxes::new(&self.boxes);
        let spot = |kind, name: String, detail: String, at| Spot {
            kind,
            name,
            detail,
            dimension,
            at,
        };
        let mut old_beds: Vec<[i32; 3]> = Vec::new();
        for thing in self.things.iter().filter(|thing| thing.kind == "bed") {
            if !self.beds.is_empty() || old_beds.iter().any(|bed| near(*bed, thing.at, 1)) {
                continue;
            }
            old_beds.push(thing.at);
        }
        self.beds.extend(old_beds);
        self.things.retain(|thing| {
            let kind = thing.kind.as_str();
            let known = kind.contains(':') || PLACED.iter().any(|(id, _)| *id == kind);
            let looted = kind == "chest"
                && self
                    .spawners
                    .iter()
                    .any(|spawner| near(*spawner, thing.at, SPAWNER_REACH));
            let own = !thing.text.is_empty() || ONLY_PLACED.contains(&kind);
            let chunk = [thing.at[0] >> 4, thing.at[2] >> 4];
            let stayed = self.stayed.get(&chunk).is_some_and(|time| *time >= AT_HOME);
            let home = stayed && thing.at[1] >= UNDERGROUND;
            let made = !own && !home && boxes.hold(thing.at);
            let arrows = ARROWS.contains(&thing.text.as_str());
            known && kind != "bed" && !looted && !made && !arrows
        });
        self.beds.retain(|at| !boxes.hold(*at));
        self.things.extend(self.beds.iter().map(|at| Thing {
            kind: "bed".to_string(),
            at: *at,
            text: String::new(),
        }));
        let mut spots = Vec::new();
        let mut in_builds = HashSet::new();
        for build in builds(&self.things) {
            let stayed = build
                .iter()
                .filter_map(|thing| self.stayed.get(&[thing.at[0] >> 4, thing.at[2] >> 4]));
            let hours = stayed.max().map_or(0, |ticks| ticks / TICKS_IN_HOUR);
            let detail = match hours {
                0 => String::new(),
                1 => "Played near here for an hour".to_string(),
                hours => format!("Played near here for {hours} hours"),
            };
            in_builds.extend(build.iter().map(|thing| thing.at));
            spots.push(spot(Kind::Build, contents(&build), detail, middle(&build)));
        }
        for thing in self.things.iter().filter(|thing| !thing.text.is_empty()) {
            let kind = short_words(&thing.kind);
            let detail = match thing.kind.as_str() {
                "sign" | "hanging_sign" => "Sign".to_string(),
                _ => format!("Named {kind}"),
            };
            spots.push(spot(Kind::Label, thing.text.clone(), detail, thing.at));
        }
        for thing in &self.named {
            let detail = format!("Named {}", short_words(&thing.kind));
            spots.push(spot(Kind::Named, thing.text.clone(), detail, thing.at));
        }
        for at in self.beds.iter().filter(|at| !in_builds.contains(*at)) {
            spots.push(spot(Kind::Bed, "Bed".to_string(), String::new(), *at));
        }
        self.portals.sort_unstable();
        let mut seen: Vec<[i32; 3]> = Vec::new();
        for at in self.portals {
            if !seen.iter().any(|old| near(*old, at, PORTAL_REACH)) {
                seen.push(at);
                let name = "Nether portal".to_string();
                spots.push(spot(Kind::Portal, name, String::new(), at));
            }
        }
        spots
    }
}

struct Boxes<'a> {
    cells: HashMap<[i32; 2], Vec<&'a [i32; 6]>>,
}

impl<'a> Boxes<'a> {
    fn new(boxes: &'a [[i32; 6]]) -> Self {
        let mut cells: HashMap<[i32; 2], Vec<&[i32; 6]>> = HashMap::new();
        for sides in boxes {
            let [x, _, z, east, _, south] = sides.map(|side| side >> 4);
            for x in x..=east.min(x.saturating_add(32)) {
                for z in z..=south.min(z.saturating_add(32)) {
                    cells.entry([x, z]).or_default().push(sides);
                }
            }
        }
        Self { cells }
    }

    fn hold(&self, at: [i32; 3]) -> bool {
        let cell = self.cells.get(&[at[0] >> 4, at[2] >> 4]);
        cell.is_some_and(|boxes| {
            boxes
                .iter()
                .any(|sides| (0..3).all(|axis| (sides[axis]..=sides[axis + 3]).contains(&at[axis])))
        })
    }
}

fn short_words(kind: &str) -> String {
    let name = kind.rsplit(':').next().unwrap_or(kind);
    tidy(&name.replace('_', " "))
}

fn builds(things: &[Thing]) -> Vec<Vec<&Thing>> {
    let mut chunks: BTreeMap<[i32; 2], Vec<&Thing>> = BTreeMap::new();
    for thing in things {
        let chunk = [thing.at[0] >> 4, thing.at[2] >> 4];
        chunks.entry(chunk).or_default().push(thing);
    }
    let mut builds = Vec::new();
    while let Some((first, things)) = chunks.pop_first() {
        let mut build = things;
        let mut open = vec![first];
        while let Some([x, z]) = open.pop() {
            for x in x - APART..=x + APART {
                for z in z - APART..=z + APART {
                    if let Some(things) = chunks.remove(&[x, z]) {
                        build.extend(things);
                        open.push([x, z]);
                    }
                }
            }
        }
        if build.len() >= LEAST_BUILD {
            builds.push(build);
        }
    }
    builds.sort_by_key(|build| std::cmp::Reverse(build.len()));
    builds.truncate(MOST_BUILDS);
    builds
}

fn middle(build: &[&Thing]) -> [i32; 3] {
    let centre = [0, 1, 2].map(|axis| {
        let mut side: Vec<i32> = build.iter().map(|thing| thing.at[axis]).collect();
        side.sort_unstable();
        side[side.len() / 2]
    });
    let far = |thing: &&&Thing| {
        let apart = |axis: usize| i64::from(thing.at[axis]) - i64::from(centre[axis]);
        [0, 1, 2]
            .map(|axis| apart(axis) * apart(axis))
            .iter()
            .sum::<i64>()
    };
    build
        .iter()
        .min_by_key(far)
        .map_or(centre, |thing| thing.at)
}

fn contents(build: &[&Thing]) -> String {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    let mut more = 0;
    for thing in build {
        let word = PLACED.iter().find(|(id, _)| *id == thing.kind);
        let word = word.map_or("", |(_, word)| *word);
        if word.is_empty() {
            more += 1;
        } else if let Some((_, count)) = counts.iter_mut().find(|(known, _)| *known == word) {
            *count += 1;
        } else {
            counts.push((word, 1));
        }
    }
    let place = |word: &str| PLACED.iter().position(|(_, known)| *known == word);
    counts.sort_by_key(|(word, _)| place(word));
    let shown = counts.len().min(4);
    more += counts[shown..]
        .iter()
        .map(|(_, count)| count)
        .sum::<usize>();
    let mut parts: Vec<String> = counts[..shown]
        .iter()
        .map(|(word, count)| match count {
            1 => format!("1 {word}"),
            count if word.ends_with('x') => format!("{count} {word}es"),
            count => format!("{count} {word}s"),
        })
        .collect();
    match (more, parts.is_empty()) {
        (0, _) => {}
        (more, true) => parts.push(format!("{more} blocks")),
        (more, false) => parts.push(format!("{more} more")),
    }
    parts.join(", ")
}

fn look_in(file: &Path, kind: &str, place: [i32; 2], stop: &AtomicBool) -> Finds {
    let mut finds = Finds::default();
    let Some(mut region) = Region::open(file, place) else {
        return finds;
    };
    let keep = if kind == "poi" { in_records } else { in_chunk };
    for index in 0..1024 {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let tag = region.chunk(index);
        let Some(tag) = tag.and_then(|bytes| read(&bytes, Order::Java, keep).ok()) else {
            continue;
        };
        if kind == "poi" {
            finds.records(&tag);
        } else {
            let [x, z] = [index % 32, index / 32].map(|at| at as i32);
            finds.chunk(&tag, [place[0] * 32 + x, place[1] * 32 + z]);
        }
    }
    finds
}

pub fn find(
    world: &Path,
    stop: &AtomicBool,
    tell: &dyn Fn([usize; 2], Option<Vec<Spot>>),
) -> Vec<Spot> {
    let mut files = Vec::new();
    for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
        for kind in ["region", "entities", "poi"] {
            let Some(folder) = region_folder(world, dimension, kind) else {
                continue;
            };
            let places = regions_in(&folder).into_iter();
            files.extend(places.map(|place| (dimension, kind, folder.clone(), place)));
        }
    }
    files.sort_by_key(|(.., [x, z])| x.unsigned_abs().max(z.unsigned_abs()));
    let next = AtomicUsize::new(0);
    let hands = thread::available_parallelism().map_or(2, |all| (all.get() / 2).clamp(1, 8));
    let mut all: [Finds; 3] = Default::default();
    thread::scope(|scope| {
        let (send, found) = mpsc::channel();
        for _ in 0..hands {
            let send = send.clone();
            let (files, next) = (&files, &next);
            scope.spawn(move || {
                while let Some((dimension, kind, folder, place)) =
                    files.get(next.fetch_add(1, Ordering::Relaxed))
                {
                    let finds = look_in(folder, kind, *place, stop);
                    if send.send((*dimension, finds)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(send);
        let mut told = Instant::now();
        for (done, (dimension, finds)) in found.into_iter().enumerate() {
            all[dimension as usize].add(finds);
            let early = (told.elapsed() >= EARLY).then(|| gather(world, all.clone()));
            if early.is_some() {
                told = Instant::now();
            }
            tell([done + 1, files.len()], early);
        }
    });
    gather(world, all)
}

fn gather(world: &Path, all: [Finds; 3]) -> Vec<Spot> {
    let mut spots = players(world);
    let dimensions = [Dimension::Overworld, Dimension::Nether, Dimension::End];
    for (dimension, finds) in dimensions.into_iter().zip(all) {
        spots.extend(finds.spots(dimension));
    }
    spots.sort_by_key(|spot| spot.kind);
    spots.truncate(MOST_SPOTS);
    spots
}

fn player_files(world: &Path) -> Vec<PathBuf> {
    let folders = [world.join("players").join("data"), world.join("playerdata")];
    let mut files: Vec<(SystemTime, PathBuf)> = folders
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|end| end == "dat"))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    files.sort();
    let files = files.into_iter().rev().map(|(_, path)| path);
    files.take(MOST_PLAYERS).collect()
}

pub fn players(world: &Path) -> Vec<Spot> {
    let open = |path: &Path| {
        let bytes = bytes_of(path).ok()?;
        let bytes = unpack(&bytes, LARGEST_CONTENT).ok()?;
        read(&bytes, Order::Java, in_player).ok()
    };
    let mut players: Vec<Tag> = player_files(world)
        .iter()
        .filter_map(|path| open(path))
        .collect();
    if players.is_empty() {
        let level = open(&world.join(LEVEL));
        players.extend(level.and_then(|level| level.at(&["Data", "Player"]).cloned()));
    }
    let many = players.len() > 1;
    let mut spots = Vec::new();
    for (index, player) in players.iter().enumerate() {
        let mut spot = |name: &str, dimension: Option<Dimension>, at: Option<[i32; 3]>| {
            let (Some(dimension), Some(at)) = (dimension, at) else {
                return;
            };
            spots.push(Spot {
                kind: Kind::Player,
                name: name.to_string(),
                detail: if many {
                    format!("Player {}", index + 1)
                } else {
                    String::new()
                },
                dimension,
                at,
            });
        };
        let stands = player.get("Pos").and_then(|_| block_of(player));
        spot(LAST_POSITION, dimension_of(player.get("Dimension")), stands);
        match player.get("respawn") {
            Some(respawn) => spot(
                "Spawn point",
                dimension_of(respawn.get("dimension")),
                block_of(respawn),
            ),
            None => {
                let side = |name| i32::try_from(whole(player, name)?).ok();
                let at = || Some([side("SpawnX")?, side("SpawnY")?, side("SpawnZ")?]);
                spot(
                    "Spawn point",
                    dimension_of(player.get("SpawnDimension")),
                    at(),
                );
            }
        }
        if let Some(death) = player.get("LastDeathLocation") {
            let dimension = dimension_of(death.get("dimension"));
            spot("Last death", dimension, block_of(death));
        }
    }
    spots
}
