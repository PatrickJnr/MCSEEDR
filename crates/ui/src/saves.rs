use super::*;
use egui::RichText;
use mcseedr_saves::places::{self, Kind, LAST_POSITION, Spot};
use mcseedr_saves::{Limits, Problem, Progress, Report, SOURCES, World};
use std::io::Read;

pub(super) const SAVES_TAB: u8 = 2;
const RECENT_LIMIT: usize = 12;
const SEED_LIMIT: usize = 1_000;
const PAGE: usize = 40;
const BROKEN_SHOWN: usize = 20;
const LARGEST_ICON: u64 = 1 << 20;
const WIDEST_ICON: usize = 256;
pub(super) const WORLDS_STAY: &str = "MCSEEDR looks for your Minecraft worlds only when you press the button for it. It reads level.dat, world_gen_settings.dat, the picture of the world and the names of the files in its data packs. For a world that you open it also reads the saved chunks, entities, points of interest and player files, to show what is built there and where. It changes nothing. Names, folders, seeds and contents of these worlds are never sent, and others never see them. The list of the worlds you opened is only on this computer, and you can clear it.";
const ONLY_READS: &str = "Places that were visited look as they were saved, with everything built there. MCSEEDR makes the rest from the seed. It only reads: nothing in the folder changes, and nothing about it leaves this computer.";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    recent: Vec<Visit>,
    folders: Vec<PathBuf>,
    seeds: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Visit {
    path: PathBuf,
    name: String,
    seed: Option<i64>,
    version: String,
    opened: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Opened {
    path: PathBuf,
    land: bool,
    alone: bool,
    shown: bool,
    world: SavedSeed,
}

impl Opened {
    fn of(world: &World) -> Option<Self> {
        let land = world.shows_land();
        let java = world.edition == Edition::Java;
        Some(Self {
            path: world.path.clone(),
            land,
            alone: land && world.strange_ground(),
            shown: land,
            world: as_saved(world).filter(|_| java)?,
        })
    }
}

pub(super) fn spot_icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Player => icons::USER,
        Kind::Build => icons::HOUSE_LINE,
        Kind::Label => icons::SIGNPOST,
        Kind::Named => icons::TAG,
        Kind::Bed => icons::BED,
        Kind::Portal => icons::SPIRAL,
    }
}

fn mark_of(spot: &Spot) -> Mark {
    let [x, y, z] = spot.at.map(f64::from);
    Mark {
        look: Look::Spot(spot.kind),
        name: spot.name.clone(),
        x: x + 0.5,
        y: Some(y),
        z: z + 0.5,
        found: false,
        guess: false,
    }
}

fn kept_path() -> PathBuf {
    saved_seeds::default_user_dir().join("worlds.json")
}

fn as_saved(world: &World) -> Option<SavedSeed> {
    let seed = world.seed.as_ref().ok()?;
    let (dimension, at) = match world.spawn {
        Some((dimension, at)) => (dimension, Some(at.map(f64::from))),
        None => (Dimension::Overworld, None),
    };
    Some(SavedSeed {
        name: world.name.clone(),
        seed: seed.to_string(),
        edition: world.edition,
        version: world.choice.id.clone(),
        dimension,
        position: at.map(|[x, y, z]| [x + 0.5, y, z + 0.5]),
    })
}

impl Kept {
    fn read() -> Self {
        let text = std::fs::read_to_string(kept_path()).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn visit(&mut self, visit: Visit) {
        if let Some(seed) = visit.seed
            && !self.seeds.contains(&seed)
        {
            self.seeds.insert(0, seed);
            self.seeds.truncate(SEED_LIMIT);
        }
        self.recent.retain(|other| other.path != visit.path);
        self.recent.insert(0, visit);
        self.recent.truncate(RECENT_LIMIT);
    }
}

#[derive(Default)]
enum Picture {
    #[default]
    None,
    Read(egui::ColorImage),
    Shown(egui::TextureHandle),
}

impl Picture {
    fn read(world: &World) -> Self {
        let read = || {
            let file = std::fs::File::open(world.icon()?).ok()?;
            let mut bytes = Vec::new();
            file.take(LARGEST_ICON).read_to_end(&mut bytes).ok()?;
            let image = decode_picture(&bytes)?;
            let sides = image.resolution();
            sides
                .iter()
                .all(|side| *side <= WIDEST_ICON)
                .then_some(image)
        };
        read().map_or(Self::None, Self::Read)
    }

    fn glyph(&mut self, ctx: &egui::Context, edition: Edition) -> Glyph<'static> {
        if let Self::Read(image) = self {
            let image = std::mem::take(image);
            let look = egui::TextureOptions::NEAREST;
            *self = Self::Shown(ctx.load_texture("world-icon", image, look));
        }
        match (self, edition) {
            (Self::Shown(texture), _) => Glyph::Image(texture.id()),
            (_, Edition::Java) => icons::GLOBE_HEMISPHERE_WEST.into(),
            (_, Edition::Bedrock) => icons::DEVICE_MOBILE.into(),
        }
    }
}

struct Card {
    world: World,
    picture: Picture,
    players: Vec<Spot>,
}

struct Shelf {
    report: Report,
    pictures: Vec<Picture>,
    stopped: bool,
}

impl Shelf {
    fn new(report: Report, stop: &AtomicBool) -> Self {
        let worlds = report.worlds.iter();
        Self {
            pictures: worlds.map(|found| Picture::read(&found.world)).collect(),
            report,
            stopped: stop.load(Ordering::Relaxed),
        }
    }
}

enum Looked {
    World(Box<Card>),
    Many(Shelf),
}

#[derive(Default)]
pub(super) struct Saves {
    kept: Kept,
    job: Job<Progress, Looked>,
    stop: Arc<AtomicBool>,
    card: Option<Card>,
    trouble: Option<String>,
    shelf: Option<Shelf>,
    filter: String,
    pages: usize,
    again: bool,
    pub(super) open: Option<Opened>,
    spots: Vec<Spot>,
    hunt: Job<[usize; 2], Vec<Spot>>,
    early: Arc<Mutex<Option<Vec<Spot>>>>,
    quit: Arc<AtomicBool>,
    words: String,
    spot_pages: usize,
}

impl Saves {
    pub(super) fn busy(&self) -> bool {
        self.job.busy() || self.hunt.busy()
    }

    pub(super) fn leave(&mut self) {
        self.quit.store(true, Ordering::Relaxed);
        self.hunt.stop();
        self.early = Arc::default();
        self.spots.clear();
        self.open = None;
    }

    pub(super) fn leave_for(&mut self, world: &SavedSeed) {
        let open = self.open.as_ref();
        if open.is_some_and(|open| !same_world(&open.world, world)) {
            self.leave();
        }
    }

    pub(super) fn land(&self) -> Option<(PathBuf, bool)> {
        let open = self.open.as_ref().filter(|open| open.land && open.shown)?;
        Some((open.path.clone(), open.alone))
    }

    pub(super) fn spawn(&self) -> Option<(Dimension, [f64; 3])> {
        let world = &self.open.as_ref()?.world;
        Some((world.dimension, world.position?))
    }

    pub(super) fn marks(&self, dimension: Dimension) -> impl Iterator<Item = Mark> {
        let spots = self.spots.iter().rev();
        spots
            .filter(move |spot| spot.dimension == dimension)
            .map(mark_of)
    }

    fn hunt(&mut self, ctx: &egui::Context) {
        let Some(open) = &self.open else {
            return;
        };
        let path = open.path.clone();
        self.quit.store(true, Ordering::Relaxed);
        self.quit = Arc::default();
        self.spots.clear();
        self.spot_pages = 1;
        let quit = self.quit.clone();
        self.early = Arc::default();
        let early = self.early.clone();
        self.hunt.run(ctx, move |tell| {
            Ok(places::find(&path, &quit, &|steps, spots| {
                if spots.is_some() {
                    *early.lock().unwrap_or_else(PoisonError::into_inner) = spots;
                }
                tell(steps);
            }))
        });
    }

    pub(super) fn recall(&mut self) {
        self.kept = Kept::read();
    }

    fn begin(&mut self) -> Arc<AtomicBool> {
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Arc::default();
        self.trouble = None;
        self.again = false;
        self.stop.clone()
    }
}

fn look(
    path: &Path,
    stop: &AtomicBool,
    tell: &dyn Fn(Progress),
) -> std::result::Result<Looked, String> {
    match mcseedr_saves::open(path) {
        Ok(world) => Ok(Looked::World(Box::new(Card {
            picture: Picture::read(&world),
            players: places::players(&world.path),
            world,
        }))),
        Err(problem @ Problem::NotAWorld) => {
            let roots = [path.to_path_buf()];
            let report = mcseedr_saves::scan(&|_| None, &roots, Limits::default(), stop, tell);
            if report.worlds.is_empty() && report.broken.is_empty() {
                return Err(problem.to_string());
            }
            Ok(Looked::Many(Shelf::new(report, stop)))
        }
        Err(problem) => Err(problem.to_string()),
    }
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

fn many(count: u64, word: &str) -> String {
    let end = if count == 1 { "" } else { "s" };
    format!("{count} {word}{end}")
}

fn ago(then: u64, now: u64) -> String {
    const HOUR: u64 = 3_600;
    const DAY: u64 = 24 * HOUR;
    let past = now.saturating_sub(then);
    match past {
        0..120 => "just now".to_string(),
        120..HOUR => format!("{} ago", many(past / 60, "minute")),
        HOUR..DAY => format!("{} ago", many(past / HOUR, "hour")),
        _ if past < 60 * DAY => format!("{} ago", many(past / DAY, "day")),
        _ if past < 730 * DAY => format!("{} ago", many(past / (30 * DAY), "month")),
        _ => format!("{} ago", many(past / (365 * DAY), "year")),
    }
}

fn played(ticks: u64) -> String {
    let minutes = ticks / 1_200;
    if minutes < 120 {
        many(minutes, "minute")
    } else {
        many(minutes / 60, "hour")
    }
}

fn saved_in(world: &World) -> String {
    format!("{} {}", edition_short(world.edition), world.saved_in())
}

fn shown_with(world: &World) -> String {
    let id = &world.choice.id;
    let entry = find(world.edition, id);
    let kind = match entry {
        Some(entry) if is_terrain(entry) => "",
        Some(entry) if entry.capability(Aspect::Biomes).is_supported() => ", as a map",
        _ => ", slime chunks only",
    };
    format!("{} {id}{kind}", edition_short(world.edition))
}

fn rules(world: &World) -> String {
    let mut rules: Vec<&str> = world.mode.into_iter().collect();
    rules.extend(world.difficulty);
    rules.extend(world.hardcore.then_some("Hardcore"));
    rules.extend(world.commands.then_some("commands on"));
    if rules.is_empty() {
        rules.push("Minecraft world");
    }
    rules.join(", ")
}

fn facts(world: &World) -> Vec<(&'static str, String)> {
    let mut facts = vec![
        ("Last saved in", saved_in(world)),
        ("Shown with", shown_with(world)),
    ];
    let age = world.played_ticks.map(played);
    facts.extend(age.map(|age| ("Age of the world", age)));
    if let Some((dimension, [x, y, z])) = world.spawn {
        let place = match dimension {
            Dimension::Overworld => String::new(),
            other => format!(", {}", other.label()),
        };
        facts.push(("Spawn", format!("{x} {y} {z}{place}")));
    }
    let packs = world.packs.iter();
    let packs = packs.filter(|pack| pack.starts_with("file/")).count();
    if packs > 0 {
        facts.push(("Data packs", packs.to_string()));
    }
    facts
}

fn fits(spot: &Spot, words: &str) -> bool {
    let texts = [&spot.name, &spot.detail].map(|text| text.to_lowercase());
    let place = spot.dimension.label().to_lowercase();
    words
        .split_whitespace()
        .all(|word| place.contains(word) || texts.iter().any(|text| text.contains(word)))
}

fn warning(ui: &mut egui::Ui, text: &str, grave: bool) {
    let color = if grave { c_error() } else { c_approx() };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(icons::WARNING).size(14.0).color(color));
        let text = RichText::new(text).size(11.5).color(c_text());
        ui.add(egui::Label::new(text).wrap());
    });
}

impl McseedrApp {
    pub(super) fn seed_is_private(&self) -> bool {
        let seed = self.seed().map(Seed::signed);
        seed.is_some_and(|seed| self.saves.kept.seeds.contains(&seed))
    }

    fn change_kept(&mut self, change: impl FnOnce(&mut Kept)) {
        if self.tour.is_some() {
            change(&mut self.saves.kept);
            return;
        }
        self.saves.recall();
        change(&mut self.saves.kept);
        if let Err(error) = write_whole(&kept_path(), &self.saves.kept) {
            self.shell
                .warn(format!("Could not write the list of worlds: {error}"));
        }
    }

    pub(super) fn only_saved_land(&self) -> bool {
        self.dimension == Dimension::Overworld && self.saves.land().is_some_and(|(_, alone)| alone)
    }

    pub(super) fn open_save(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.shell.open(Tool::World, SAVES_TAB);
        self.look_at_save(path, ctx);
    }

    pub(super) fn read_save_again(&mut self, ctx: &egui::Context) {
        if let Some(open) = &self.saves.open {
            self.look_at_save(open.path.clone(), ctx);
            self.saves.again = true;
        }
    }

    fn saved_again(&mut self, found: Option<Card>, ctx: &egui::Context) {
        let Some(before) = self.saves.open.clone() else {
            return;
        };
        let now = found.as_ref().and_then(|card| Opened::of(&card.world));
        let now = now.map(|now| Opened {
            shown: now.land && before.shown,
            ..now
        });
        self.saves.card = found;
        let Some(now) = now.filter(|now| same_world(&now.world, &before.world)) else {
            let name = &before.world.name;
            self.shell.warn(format!(
                "The save {name} could not be read again, so this is only the terrain of its seed."
            ));
            self.saves.leave();
            self.load(ctx, false);
            return;
        };
        let same = (now.land, now.alone) == (before.land, before.alone);
        self.saves.open = Some(now);
        if !same {
            self.load(ctx, false);
        }
        self.saves.hunt(ctx);
    }

    fn look_at_save(&mut self, path: PathBuf, ctx: &egui::Context) {
        let stop = self.saves.begin();
        self.saves
            .job
            .run(ctx, move |tell| look(&path, &stop, tell));
    }

    pub(super) fn find_saves(&mut self, ctx: &egui::Context) {
        self.shell.open(Tool::World, SAVES_TAB);
        let stop = self.saves.begin();
        self.saves.shelf = None;
        let folders = self.saves.kept.folders.clone();
        self.saves.job.run(ctx, move |tell| {
            let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
            let report = mcseedr_saves::scan(&env, &folders, Limits::default(), &stop, tell);
            Ok(Looked::Many(Shelf::new(report, &stop)))
        });
    }

    pub(super) fn add_saves_folder(&mut self, folder: PathBuf, ctx: &egui::Context) {
        self.change_kept(|kept| {
            if !kept.folders.contains(&folder) {
                kept.folders.push(folder);
            }
        });
        self.find_saves(ctx);
    }

    pub(super) fn poll_saves(&mut self, ctx: &egui::Context) {
        let early = self
            .saves
            .early
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(spots) = early {
            self.saves.spots = spots;
        }
        if let Some(found) = self.saves.hunt.poll() {
            self.saves.spots = found.unwrap_or_default();
        }
        let result = self.saves.job.poll();
        if result.is_some() && std::mem::take(&mut self.saves.again) {
            let card = match result {
                Some(Ok(Looked::World(card))) => Some(*card),
                _ => None,
            };
            self.saved_again(card, ctx);
            return;
        }
        match result {
            None => {}
            Some(Err(error)) => {
                self.saves.card = None;
                self.saves.trouble = Some(error);
            }
            Some(Ok(Looked::Many(shelf))) => {
                self.saves.shelf = Some(shelf);
                self.saves.filter.clear();
                self.saves.pages = 1;
            }
            Some(Ok(Looked::World(card))) => {
                let world = &card.world;
                let visit = Visit {
                    path: world.path.clone(),
                    name: world.name.clone(),
                    seed: world.seed.clone().ok(),
                    version: saved_in(world),
                    opened: now(),
                };
                let fits = world.fits();
                if visit.seed.is_some() {
                    self.change_kept(|kept| kept.visit(visit));
                }
                self.saves.card = Some(*card);
                if fits {
                    self.enter_save(ctx);
                }
            }
        }
    }

    fn enter_save(&mut self, ctx: &egui::Context) {
        let Some(card) = &self.saves.card else {
            return;
        };
        let Some(mut world) = as_saved(&card.world) else {
            return;
        };
        let open = Opened::of(&card.world);
        let land = open.as_ref().is_some_and(|open| open.land);
        let last = card.players.iter();
        let last = last
            .filter(|_| land)
            .find(|spot| spot.name == LAST_POSITION)
            .map(|spot| (mark_of(spot), spot.dimension));
        if let Some((mark, dimension)) = &last {
            world.dimension = *dimension;
            world.position = mark.y.map(|y| [mark.x, y, mark.z]);
        }
        self.saves.leave();
        self.saves.open = open;
        self.open_world(&world, ctx);
        if let Some((mark, dimension)) = last {
            self.visit(&mark, dimension, ctx);
        }
        self.saves.hunt(ctx);
        self.keep_session();
    }

    pub(super) fn recent_saves(&self) -> Vec<(String, String, PathBuf)> {
        let visits = self.saves.kept.recent.iter();
        visits
            .map(|visit| {
                let version = visit.version.clone();
                (visit.name.clone(), version, visit.path.clone())
            })
            .collect()
    }

    pub(super) fn saves_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.save_card(ui, ctx);
        self.saved_spots(ui, ctx);
        if let Some(trouble) = &self.saves.trouble {
            problem(ui, trouble);
        }
        let busy = self.saves.job.busy();
        let half = (ui.available_width() - 8.0) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let folder = btn("Open a world")
                .icon(icons::FOLDER_OPEN)
                .tip("Choose the folder of a world, or a folder with many worlds. You can also drop it on this window.")
                .enabled(!busy);
            if folder.width(half).clicked(ui) {
                self.pick(Picked::Save, ctx);
            }
            let file = btn("Open level.dat")
                .icon(icons::FILE)
                .tip("Choose the level.dat of a world")
                .enabled(!busy);
            if file.width(half).clicked(ui) {
                self.pick(Picked::LevelDat, ctx);
            }
        });
        note(ui, ONLY_READS);
        self.found_saves(ui, ctx);
        self.opened_saves(ui, ctx);
        self.save_folders(ui, ctx);
    }

    fn save_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(card) = &mut self.saves.card else {
            return;
        };
        let world = &card.world;
        let last = match world.last_played {
            Some(then) => format!("Last played {}", ago(then, now())),
            None => "Never played".to_string(),
        };
        let head = Row {
            icon: card.picture.glyph(ctx, world.edition),
            title: &world.name,
            detail: &format!("{}\n{last}", rules(world)),
            on: true,
        };
        let (response, close) = head.show(ui, |ui| {
            icon_btn(icons::X, "Close this summary").small().clicked(ui)
        });
        response.on_hover_text(world.path.display().to_string());
        let mut copy = None;
        match &world.seed {
            Ok(seed) => {
                let seed = seed.to_string();
                let line = Row {
                    icon: icons::PLANT.into(),
                    title: &seed,
                    detail: "Seed",
                    on: false,
                };
                let link = as_saved(world).and_then(|world| link_to(&world));
                let (response, (pressed, share)) = line.show(ui, |ui| {
                    (
                        icon_btn(icons::COPY, "Copy the seed").small().clicked(ui),
                        link_btn(&link).small().clicked(ui),
                    )
                });
                if share {
                    copy = link;
                } else if pressed || response.on_hover_text("Copy the seed").clicked() {
                    copy = Some(seed);
                }
            }
            Err(reason) => problem(ui, reason.to_string()),
        }
        ui.spacing_mut().item_spacing.y = 3.0;
        for (label, value) in facts(world) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).size(12.0).color(c_muted()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let value = RichText::new(value).size(12.0);
                    ui.add(egui::Label::new(value).truncate());
                });
            });
        }
        ui.spacing_mut().item_spacing.y = 7.0;
        for told in world.notes() {
            warning(ui, &told.text, told.grave);
        }
        let open = self.saves.open.as_ref();
        let here = open.is_some_and(|open| open.path == world.path);
        let label = match (world.fits(), here) {
            (false, false) => "Open the seed anyway",
            (true, false) => "Open again",
            (_, true) => "Go to the spawn",
        };
        let known = world.seed.is_ok();
        let (enter, again) = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let enter = known && btn(label).icon(icons::MAP_PIN).clicked(ui);
                let again = btn("Read again")
                    .icon(icons::ARROWS_CLOCKWISE)
                    .tip("Reads the world again, to show what changed since you opened it");
                (enter, here && again.clicked(ui))
            })
            .inner;
        ui.add_space(6.0);
        if let Some(seed) = copy {
            self.copy(ctx, seed);
        }
        if close {
            self.saves.card = None;
        } else if again {
            self.read_save_again(ctx);
            self.load(ctx, false);
        } else if enter && here {
            self.find_spawn(ctx);
        } else if enter {
            self.enter_save(ctx);
        }
    }

    fn saved_spots(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(open) = &mut self.saves.open else {
            return;
        };
        if open.land {
            let tip = "Off: the world as it was before anybody changed it, made from the seed";
            let shown = toggle(ui, &mut open.shown, "Show what is saved in this world", tip);
            if shown.changed() {
                self.load(ctx, false);
            }
        }
        let world = self.streamer.world();
        let strangers = world.map(|world| world.unknown_blocks());
        let strangers = strangers.unwrap_or_default();
        if !strangers.is_empty() {
            let count = many(strangers.len() as u64, "block");
            let text = format!(
                "{count} here do not belong to {}, so similar blocks take their place.",
                game_name(self.edition, &self.version_key)
            );
            note(ui, text).on_hover_text(strangers.join("\n"));
        }
        section(ui, "Places in this world");
        if self.saves.hunt.busy() {
            let part = match self.saves.hunt.progress {
                Some([done, all]) if all > 0 => {
                    note(ui, format!("Reading the saved files: {done} of {all}"));
                    Some(done as f32 / all as f32)
                }
                _ => {
                    note(ui, "Reading the saved files");
                    None
                }
            };
            progress_bar(ui, part, 6.0);
            if btn("Stop").icon(icons::X).small().clicked(ui) {
                self.saves.quit.store(true, Ordering::Relaxed);
            }
            if self.saves.spots.is_empty() {
                return;
            }
        } else if self.saves.quit.load(Ordering::Relaxed) {
            note(ui, "You stopped the search, so places can be missing.");
        }
        let spots = &self.saves.spots;
        if spots.is_empty() {
            note(
                ui,
                "No signs, named things, beds, portals or homes of players were found.",
            );
            return;
        }
        text_field(
            ui,
            &mut self.saves.words,
            f32::INFINITY,
            "Search signs, beds, chests and names",
        );
        let words = self.saves.words.trim().to_lowercase();
        let hits: Vec<&Spot> = spots.iter().filter(|spot| fits(spot, &words)).collect();
        let shown = self.saves.spot_pages * PAGE;
        let mut chosen = None;
        for spot in hits.iter().take(shown) {
            let [x, y, z] = spot.at;
            let mut detail = format!("{x} {y} {z}");
            if spot.dimension != Dimension::Overworld {
                detail = format!("{detail}, {}", spot.dimension.label());
            }
            if !spot.detail.is_empty() {
                detail = format!("{}\n{detail}", spot.detail);
            }
            let line = Row {
                icon: spot_icon(spot.kind).into(),
                title: &spot.name,
                detail: &detail,
                on: false,
            };
            if line.show(ui, |_| ()).0.clicked() {
                chosen = Some((mark_of(spot), spot.dimension));
            }
        }
        if hits.is_empty() {
            note(ui, "No place has these words.");
        }
        let left = hits.len().saturating_sub(shown);
        if left > 0 && btn(&format!("Show more ({left})")).small().clicked(ui) {
            self.saves.spot_pages += 1;
        }
        if let Some((mark, dimension)) = chosen {
            self.visit(&mark, dimension, ctx);
        }
    }

    fn found_saves(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        section(ui, "On this computer");
        if self.saves.job.busy() {
            let text = match &self.saves.job.progress {
                Some(step) => format!("{}: {}", step.source, many(step.worlds as u64, "world")),
                None => "Looking for worlds".to_string(),
            };
            note(ui, text);
            progress_bar(ui, None, 6.0);
            if btn("Stop").icon(icons::X).small().clicked(ui) {
                self.saves.stop.store(true, Ordering::Relaxed);
            }
            return;
        }
        let label = match self.saves.shelf {
            Some(_) => "Look again",
            None => "Find my worlds",
        };
        if btn(label).icon(icons::MAGNIFYING_GLASS).clicked(ui) {
            self.find_saves(ctx);
            return;
        }
        let Some(shelf) = &mut self.saves.shelf else {
            note(
                ui,
                format!(
                    "Looks once in the folders of {SOURCES} and Minecraft for Windows, and in the folders you add below. It never looks by itself."
                ),
            );
            return;
        };
        let total = shelf.report.worlds.len();
        if total == 0 {
            note(
                ui,
                "No worlds found. Add the folder that has them below, or open a world by its folder.",
            );
        }
        if total > 5 {
            text_field(ui, &mut self.saves.filter, f32::INFINITY, "Filter by name");
        }
        let words = self.saves.filter.trim().to_lowercase();
        let hits: Vec<usize> = (0..total)
            .filter(|index| {
                let name = &shelf.report.worlds[*index].world.name;
                words.is_empty() || name.to_lowercase().contains(&words)
            })
            .collect();
        let mut open = None;
        let mut copy = None;
        let time = now();
        for index in hits.iter().copied().take(self.saves.pages * PAGE) {
            let found = &shelf.report.worlds[index];
            let world = &found.world;
            let seed = match &world.seed {
                Ok(seed) => format!("Seed {seed}"),
                Err(_) => "The seed cannot be read".to_string(),
            };
            let when = world.last_played.map(|then| ago(then, time));
            let twin = found.twin.then(|| "duplicate".to_string());
            let facts = [Some(saved_in(world)), when, twin];
            let facts: Vec<String> = facts.into_iter().flatten().collect();
            let line = Row {
                icon: shelf.pictures[index].glyph(ctx, world.edition),
                title: &world.name,
                detail: &format!("{}\n{seed}\n{}", facts.join("  ·  "), found.source),
                on: false,
            };
            let link = as_saved(world).and_then(|world| link_to(&world));
            let (response, (pressed, share)) = line.show(ui, |ui| {
                let copy = icon_btn(icons::COPY, "Copy the seed").small();
                (
                    copy.enabled(world.seed.is_ok()).clicked(ui),
                    link_btn(&link).small().clicked(ui),
                )
            });
            let mut tip = world.path.display().to_string();
            if found.twin {
                tip.push_str("\n\nThis world is here more than once: another folder has the same name, seed and time.");
            }
            if response.on_hover_text(tip).clicked() {
                open = Some(world.path.clone());
            }
            if share {
                copy = link;
            } else if pressed && let Ok(seed) = world.seed {
                copy = Some(seed.to_string());
            }
        }
        let left = hits.len().saturating_sub(self.saves.pages * PAGE);
        if left > 0 && btn(&format!("Show more ({left})")).small().clicked(ui) {
            self.saves.pages += 1;
        }
        if total > 0 && hits.is_empty() {
            note(ui, "No world has this name.");
        }
        if shelf.stopped {
            note(ui, "You stopped the search, so worlds can be missing.");
        } else if shelf.report.cut {
            note(
                ui,
                "There is more in these folders than MCSEEDR looks through, so worlds can be missing. Add a smaller folder instead.",
            );
        }
        if !shelf.report.broken.is_empty() {
            section(ui, "Could not be read");
        }
        for (path, problem) in shelf.report.broken.iter().take(BROKEN_SHOWN) {
            let name = path.file_name().unwrap_or(path.as_os_str());
            let problem = problem.to_string();
            let line = row(
                ui,
                icons::WARNING,
                &mcseedr_saves::tidy(&name.to_string_lossy()),
                &problem,
            );
            let tip = format!("{}\n\n{problem}", path.display());
            if line.on_hover_text(tip).clicked() {
                open = Some(path.clone());
            }
        }
        if let Some(seed) = copy {
            self.copy(ctx, seed);
        }
        if let Some(path) = open {
            self.open_save(path, ctx);
        }
    }

    fn opened_saves(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.saves.kept.recent.is_empty() {
            return;
        }
        section(ui, "Opened before");
        let mut open = None;
        let mut forget = None;
        let time = now();
        for visit in &self.saves.kept.recent {
            let line = Row {
                icon: icons::CLOCK_COUNTER_CLOCKWISE.into(),
                title: &visit.name,
                detail: &format!("{}  ·  opened {}", visit.version, ago(visit.opened, time)),
                on: false,
            };
            let (response, pressed) = line.show(ui, |ui| {
                icon_btn(icons::TRASH, "Remove from this list")
                    .small()
                    .clicked(ui)
            });
            let tip = visit.path.display().to_string();
            if response.on_hover_text(tip).clicked() {
                open = Some(visit.path.clone());
            }
            if pressed {
                forget = Some(visit.path.clone());
            }
        }
        let clear = btn("Clear this list")
            .tip("MCSEEDR forgets the names and folders. It keeps the seeds on this computer, so that it never shows or sends them.");
        if clear.small().clicked(ui) {
            self.change_kept(|kept| kept.recent.clear());
        }
        if let Some(path) = forget {
            self.change_kept(|kept| kept.recent.retain(|visit| visit.path != path));
        }
        if let Some(path) = open {
            self.open_save(path, ctx);
        }
    }

    fn save_folders(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        section(ui, "More folders to look in");
        note(
            ui,
            "For MultiMC, backups or worlds in other places. MCSEEDR looks up to five folders deep.",
        );
        let mut remove = None;
        for folder in &self.saves.kept.folders {
            let name = folder.file_name().unwrap_or(folder.as_os_str());
            let line = Row {
                icon: icons::FOLDER.into(),
                title: &name.to_string_lossy(),
                detail: &folder.display().to_string(),
                on: false,
            };
            let (response, pressed) = line.show(ui, |ui| {
                icon_btn(icons::TRASH, "Do not look here any more")
                    .small()
                    .clicked(ui)
            });
            response.on_hover_text(folder.display().to_string());
            if pressed {
                remove = Some(folder.clone());
            }
        }
        if btn("Add a folder")
            .icon(icons::FOLDER_PLUS)
            .small()
            .clicked(ui)
        {
            self.pick(Picked::SavesFolder, ctx);
        }
        if let Some(folder) = remove {
            self.change_kept(|kept| kept.folders.retain(|other| *other != folder));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    enum T {
        I(i32),
        L(i64),
        S(&'static str),
        A(Vec<T>),
        C(Vec<(&'static str, T)>),
    }

    use T::*;

    impl Opened {
        pub(crate) fn at(path: &str, world: SavedSeed) -> Self {
            Self {
                path: PathBuf::from(path),
                land: true,
                alone: false,
                shown: true,
                world,
            }
        }
    }

    fn write(out: &mut Vec<u8>, name: &str, tag: &T) {
        out.push(kind(tag));
        text(out, name);
        content(out, tag);
    }

    fn kind(tag: &T) -> u8 {
        match tag {
            I(_) => 3,
            L(_) => 4,
            S(_) => 8,
            A(_) => 9,
            C(_) => 10,
        }
    }

    fn text(out: &mut Vec<u8>, text: &str) {
        out.extend((text.len() as u16).to_be_bytes());
        out.extend(text.as_bytes());
    }

    fn content(out: &mut Vec<u8>, tag: &T) {
        match tag {
            I(value) => out.extend(value.to_be_bytes()),
            L(value) => out.extend(value.to_be_bytes()),
            S(value) => text(out, value),
            A(items) => {
                out.push(items.first().map_or(0, kind));
                out.extend((items.len() as i32).to_be_bytes());
                items.iter().for_each(|item| content(out, item));
            }
            C(tags) => {
                for (name, tag) in tags {
                    write(out, name, tag);
                }
                out.push(0);
            }
        }
    }

    fn level(kind: &'static str) -> Vec<u8> {
        let version = C(vec![("Name", S("1.15.2")), ("Id", I(2230))]);
        let data = C(vec![
            ("LevelName", S("Old hills")),
            ("RandomSeed", L(-7_310_442)),
            ("generatorName", S(kind)),
            ("LastPlayed", L(1_580_000_000_000)),
            ("SpawnX", I(-36)),
            ("SpawnY", I(68)),
            ("SpawnZ", I(220)),
            ("DataVersion", I(2230)),
            ("Version", version),
        ]);
        let mut out = Vec::new();
        write(&mut out, "", &C(vec![("Data", data)]));
        out
    }

    fn region() -> Vec<u8> {
        let sign = |words, x| {
            C(vec![
                ("id", S("minecraft:sign")),
                ("x", I(x)),
                ("y", I(70)),
                ("z", I(4)),
                ("Text1", S(words)),
            ])
        };
        let signs = A(vec![
            sign("{\"text\":\"Potatoes\"}", 3),
            sign("{\"text\":\"The mine\"}", 9),
        ]);
        let chunk = C(vec![("xPos", I(0)), ("TileEntities", signs)]);
        let mut chunk_bytes = Vec::new();
        write(
            &mut chunk_bytes,
            "",
            &C(vec![("DataVersion", I(2230)), ("Level", chunk)]),
        );
        let mut out = vec![0; 8192];
        out[..4].copy_from_slice(&[0, 0, 2, 1]);
        out.extend((chunk_bytes.len() as u32 + 1).to_be_bytes());
        out.push(3);
        out.extend(chunk_bytes);
        out.resize(8192 + 4096, 0);
        out
    }

    fn open(app: &mut McseedrApp, ctx: &egui::Context, path: &Path) {
        app.open_save(path.to_path_buf(), ctx);
        let late = Instant::now() + Duration::from_secs(20);
        while app.saves.busy() {
            app.poll_saves(ctx);
            assert!(Instant::now() < late);
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_world_folder_reaches_the_explorer_and_stays_as_it_was() {
        let lab = std::env::temp_dir().join(format!("mcseedr-ui-saves-{}", std::process::id()));
        let world = lab.join("saves").join("Old hills");
        fs::create_dir_all(&world).unwrap();
        let file = world.join("level.dat");
        fs::write(&file, level("default")).unwrap();
        let state = || {
            let time = fs::metadata(&file).unwrap().modified().unwrap();
            let names = fs::read_dir(&world).unwrap().count();
            (fs::read(&file).unwrap(), time, names)
        };
        let before = state();
        let ctx = egui::Context::default();
        let mut app = McseedrApp::new(&ctx, UiSettings::default());
        app.tour = Some(tour::Tour::still());
        app.prefs.telemetry_seeds = true;
        open(&mut app, &ctx, &world);
        assert_eq!(app.loaded_seed, "-7310442");
        assert_eq!(
            (app.edition, app.version_key.as_str()),
            (Edition::Java, "1.15")
        );
        assert_eq!(app.dimension, Dimension::Overworld);
        assert_eq!(app.rig.goal().at, [-35.5, 68.0, 220.5]);
        assert!(app.seed_is_private());
        let card = app.saves.card.as_ref().unwrap();
        assert_eq!(card.world.name, "Old hills");
        assert_eq!(facts(&card.world)[1].1, "Java 1.15, as a map");
        assert_eq!(app.recent_saves()[0].0, "Old hills");
        assert!(before == state(), "the world folder was changed");
        app.seed_text = "typed".to_string();
        app.load(&ctx, false);
        assert!(!app.seed_is_private());
        fs::write(&file, level("flat")).unwrap();
        open(&mut app, &ctx, &file);
        assert_eq!(app.loaded_seed, "typed");
        assert!(!app.saves.card.as_ref().unwrap().world.fits());
        app.enter_save(&ctx);
        assert_eq!(app.loaded_seed, "-7310442");
        open(&mut app, &ctx, &lab);
        assert_eq!(app.saves.shelf.as_ref().unwrap().report.worlds.len(), 1);
        fs::remove_dir_all(&lab).unwrap();
        open(&mut app, &ctx, &world);
        assert!(
            app.saves
                .trouble
                .as_ref()
                .unwrap()
                .contains("not there any more")
        );
        assert!(app.saves.card.is_none());
    }

    #[test]
    fn signs_of_a_save_become_places_until_another_world_opens() {
        let lab = std::env::temp_dir().join(format!("mcseedr-ui-signs-{}", std::process::id()));
        fs::create_dir_all(lab.join("region")).unwrap();
        fs::write(lab.join("level.dat"), level("default")).unwrap();
        fs::write(lab.join("region/r.0.0.mca"), region()).unwrap();
        let ctx = egui::Context::default();
        let mut app = McseedrApp::new(&ctx, UiSettings::default());
        app.tour = Some(tour::Tour::still());
        open(&mut app, &ctx, &lab);
        let signs = |app: &McseedrApp| app.marks(Vec::new()).len();
        assert_eq!((app.saves.spots.len(), signs(&app)), (2, 2));
        assert!(fits(&app.saves.spots[0], "sign potato") && !fits(&app.saves.spots[0], "mine"));
        let spot = app.saves.spots[1].clone();
        app.visit(&mark_of(&spot), spot.dimension, &ctx);
        assert_eq!(app.rig.goal().at, [9.5, 72.0, 4.5]);
        app.find_spawn(&ctx);
        assert_eq!(app.rig.goal().at, [-35.5, 70.0, 220.5]);
        app.load(&ctx, false);
        assert_eq!(signs(&app), 2);
        app.read_save_again(&ctx);
        while app.saves.busy() {
            app.poll_saves(&ctx);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(signs(&app), 2);
        app.seed_text = "typed".to_string();
        app.load(&ctx, false);
        assert!(app.saves.open.is_none() && signs(&app) == 0);
        open(&mut app, &ctx, &lab);
        fs::remove_dir_all(&lab).unwrap();
        app.read_save_again(&ctx);
        while app.saves.busy() {
            app.poll_saves(&ctx);
            thread::sleep(Duration::from_millis(2));
        }
        assert!(app.saves.open.is_none() && signs(&app) == 0);
        assert_eq!(app.loaded_seed, "-7310442");
    }

    #[test]
    fn a_saved_overworld_can_be_shown_and_left_out() {
        let ctx = egui::Context::default();
        let mut app = McseedrApp::new(&ctx, UiSettings::default());
        let world = app.this_world();
        app.saves.open = Some(Opened {
            alone: true,
            ..Opened::at("Home", world)
        });
        assert!(app.only_saved_land());
        app.dimension = Dimension::Nether;
        assert!(!app.only_saved_land() && app.saves.land().is_some());
        app.dimension = Dimension::Overworld;
        let open = app.saves.open.as_mut().unwrap();
        open.shown = false;
        assert!(!app.only_saved_land() && app.saves.land().is_none());
    }

    #[test]
    fn times_are_told_in_plain_words() {
        let day = 86_400;
        let told = [30, 600, 7_200, day, 59 * day, 100 * day, 800 * day];
        let told = told.map(|past| ago(2_000_000_000 - past, 2_000_000_000));
        let words = [
            "just now",
            "10 minutes ago",
            "2 hours ago",
            "1 day ago",
            "59 days ago",
            "3 months ago",
            "2 years ago",
        ];
        assert_eq!(told, words);
        assert_eq!(ago(9, 5), "just now");
        assert_eq!(
            [played(1_200), played(1_200 * 60 * 37)],
            ["1 minute", "37 hours"]
        );
    }

    #[test]
    fn the_list_of_opened_worlds_stays_short_and_remembers_the_seeds() {
        let visit = |number: i64| Visit {
            path: PathBuf::from(format!("w{number}")),
            name: String::new(),
            seed: Some(number),
            version: String::new(),
            opened: 0,
        };
        let mut kept = Kept::default();
        (0..1_100).for_each(|number| kept.visit(visit(number)));
        kept.visit(visit(1_095));
        assert_eq!(
            (kept.recent.len(), kept.seeds.len()),
            (RECENT_LIMIT, SEED_LIMIT)
        );
        assert_eq!(kept.recent[0], visit(1_095));
        assert!(kept.seeds.contains(&1_099) && !kept.seeds.contains(&5));
        let text = serde_json::to_string(&kept).unwrap();
        let back: Kept = serde_json::from_str(&text).unwrap();
        assert_eq!((back.recent, back.seeds), (kept.recent, kept.seeds));
    }
}
