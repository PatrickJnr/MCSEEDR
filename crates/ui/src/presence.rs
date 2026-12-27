use super::*;
use discord_rich_presence::activity::{
    Activity, ActivityType, Assets, Button, StatusDisplayType, Timestamps,
};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use mpsc::RecvTimeoutError;
use serde_json::Value;
use std::fs::File;
use std::sync::{Mutex, PoisonError};

const APPLICATION: &str = "1586152807533256757";
const WORLD_ART: &str = "island";
const LOGO_ART: &str = "logo";
const NAME: &str = "MCSEEDR";
const TAGLINE: &str = "Type a Minecraft seed. Walk through its world.";
const SITE: &str = "https://mcseedr.grimtech.co.uk/";
const BUTTONS: [(&str, &str); 2] = [
    ("Get MCSEEDR", "https://mcseedr.grimtech.co.uk/download/"),
    ("Website", SITE),
];
const CLOSED: u32 = 2;
const PACE: Pace = Pace {
    settle: Duration::from_secs(2),
    change: Duration::from_secs(15),
    refresh: Duration::from_secs(60),
    retry: Duration::from_secs(5),
};
const GOODBYE: Duration = Duration::from_millis(300);
#[derive(Clone, Copy)]
struct Pace {
    settle: Duration,
    change: Duration,
    refresh: Duration,
    retry: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    ChoosingSeed,
    ChoosingVersion,
    Generating,
    Exploring,
    Structures,
    Biomes,
    SeedSearch,
    Comparing,
    Mobs,
    Player,
    Picture,
    MapPicture,
    Settings,
}

impl Doing {
    fn now(tool: Option<Tool>, tab: u8, chosen: bool, ready: bool, opening: bool) -> Self {
        match (tool, tab) {
            (Some(Tool::World), 1) if !chosen => Self::ChoosingVersion,
            (Some(Tool::World), _) if !chosen => Self::ChoosingSeed,
            (Some(Tool::Search), 0) => Self::Structures,
            (Some(Tool::Search), 1) => Self::Biomes,
            (Some(Tool::Search), 2) => Self::SeedSearch,
            (Some(Tool::Search), _) => Self::Comparing,
            (Some(Tool::Mobs), _) => Self::Mobs,
            (Some(Tool::Player), _) => Self::Player,
            (Some(Tool::Export), 0) => Self::Picture,
            (Some(Tool::Export), _) => Self::MapPicture,
            (Some(Tool::Settings), _) => Self::Settings,
            _ if ready => Self::Exploring,
            _ if opening => Self::Generating,
            _ => Self::ChoosingSeed,
        }
    }

    fn words(self) -> &'static str {
        match self {
            Self::ChoosingSeed => "Choosing a seed",
            Self::ChoosingVersion => "Choosing a Minecraft version",
            Self::Generating => "Generating a world",
            Self::Exploring => "Exploring a world",
            Self::Structures => "Looking for structures",
            Self::Biomes => "Looking for biomes",
            Self::SeedSearch => "Searching for seeds",
            Self::Comparing => "Comparing two seeds",
            Self::Mobs => "Looking at mobs",
            Self::Player => "Looking at a player skin",
            Self::Picture => "Taking a picture",
            Self::MapPicture => "Exporting a map",
            Self::Settings => "Changing the settings",
        }
    }

    fn in_world(self) -> bool {
        matches!(
            self,
            Self::Generating
                | Self::Exploring
                | Self::Structures
                | Self::Biomes
                | Self::Picture
                | Self::MapPicture
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Status {
    doing: Doing,
    place: Option<(Dimension, Stage)>,
    seed: Option<i64>,
    biome: Option<String>,
    since: i64,
}

impl Status {
    fn allowed(mut self, mode: PresenceMode) -> Option<Self> {
        if mode != PresenceMode::ShowSeed {
            self.seed = None;
            self.biome = None;
        }
        (mode != PresenceMode::Off).then_some(self)
    }

    fn details(&self) -> String {
        match (self.doing, self.seed) {
            (Doing::Exploring, Some(seed)) => format!("Exploring seed {seed}"),
            _ => self.doing.words().to_string(),
        }
    }

    fn state(&self) -> Option<String> {
        let (dimension, stage) = self.place?;
        let dimension = dimension.label();
        Some(match (stage, &self.biome) {
            (Stage::Map, _) => format!("{dimension}, map view"),
            (Stage::World, Some(biome)) => format!("{}, {dimension}", pretty(strip_ns(biome))),
            (Stage::World, None) => format!("{dimension}, 3D view"),
        })
    }

    fn activity(&self) -> Activity<'static> {
        let (large, small) = if self.doing.in_world() {
            (WORLD_ART, LOGO_ART)
        } else {
            (LOGO_ART, WORLD_ART)
        };
        let assets = Assets::new()
            .large_image(large)
            .large_text(TAGLINE)
            .large_url(SITE)
            .small_image(small)
            .small_text(NAME);
        let activity = Activity::new()
            .activity_type(ActivityType::Playing)
            .status_display_type(StatusDisplayType::Details)
            .details(self.details())
            .details_url(SITE)
            .timestamps(Timestamps::new().start(self.since))
            .assets(assets)
            .buttons(BUTTONS.map(|(label, url)| Button::new(label, url)).into());
        match self.state() {
            Some(state) => activity.state(state).state_url(SITE),
            None => activity,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Answer {
    #[default]
    Waiting,
    OtherWindow,
    NoDiscord,
    Refused(String),
    Shown,
}

impl Answer {
    fn read(opcode: u32, said: &Value) -> Self {
        let closed = opcode == CLOSED;
        if !closed && said["evt"] != "ERROR" {
            return Self::Shown;
        }
        let reason = said["data"]["message"].as_str();
        let reason = reason.or(said["message"].as_str());
        Self::Refused(
            reason
                .unwrap_or("no reason given")
                .chars()
                .take(200)
                .collect(),
        )
    }

    fn words(&self) -> String {
        match self {
            Self::Waiting => "Asking Discord.".to_string(),
            Self::OtherWindow => "Another MCSEEDR window is showing its status.".to_string(),
            Self::NoDiscord => {
                "Discord was not found. MCSEEDR keeps trying while Discord starts.".to_string()
            }
            Self::Refused(reason) => format!("Discord refused the status: {reason}"),
            Self::Shown => "Discord has accepted the status. If your profile does not show it, \
                            turn on activity sharing in Discord's settings, under Activity \
                            Privacy, and check that you are not set to invisible."
                .to_string(),
        }
    }
}

struct Order {
    status: Option<Status>,
    at_once: bool,
}

struct Profile<D> {
    discord: D,
    turn: PathBuf,
    held: Option<File>,
    pace: Pace,
    wait: Duration,
    shown: Option<Status>,
    change_at: Instant,
    refresh_at: Instant,
    answer: Arc<Mutex<Answer>>,
}

impl<D: DiscordIpc> Profile<D> {
    fn new(discord: D, turn: PathBuf, pace: Pace) -> Self {
        let now = Instant::now();
        Self {
            discord,
            turn,
            held: None,
            pace,
            wait: pace.retry,
            shown: None,
            change_at: now,
            refresh_at: now,
            answer: Arc::default(),
        }
    }

    fn take_turn(&self) -> Option<File> {
        std::fs::create_dir_all(self.turn.parent()?).ok()?;
        let turn = File::create(&self.turn).ok()?;
        turn.try_lock().ok().map(|()| turn)
    }

    fn due(&self, wanted: &Status) -> Duration {
        let at = if self.shown.as_ref() == Some(wanted) {
            self.refresh_at
        } else {
            self.change_at
        };
        at.saturating_duration_since(Instant::now())
    }

    fn tell(&mut self, status: &Status) -> Answer {
        if self.held.is_none() {
            let Some(turn) = self.take_turn() else {
                return Answer::OtherWindow;
            };
            if self.discord.connect().is_err() {
                return Answer::NoDiscord;
            }
            self.held = Some(turn);
        }
        let sent = self.discord.set_activity(status.activity());
        sent.and_then(|()| self.discord.recv())
            .map_or(Answer::NoDiscord, |(opcode, said)| {
                Answer::read(opcode, &said)
            })
    }

    fn note(&self, answer: Answer) {
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = answer;
    }

    fn show(&mut self, status: &Status) {
        let answer = self.tell(status);
        let now = Instant::now();
        if answer == Answer::Shown {
            self.wait = self.pace.retry;
            self.change_at = now + self.pace.change;
            self.refresh_at = now + self.pace.refresh;
            self.shown = Some(status.clone());
        } else {
            self.hide();
            self.change_at = now + self.wait;
            self.wait = (self.wait * 2).min(self.pace.refresh);
        }
        self.note(answer);
    }

    fn hide(&mut self) {
        self.shown = None;
        if let Some(_turn) = self.held.take() {
            let _ = self.discord.clear_activity();
            let _ = self.discord.close();
        }
    }

    fn follow(mut self, orders: &mpsc::Receiver<Order>) {
        let mut wanted: Option<Status> = None;
        loop {
            let order = match &wanted {
                Some(status) => orders.recv_timeout(self.due(status)),
                None => orders.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match order {
                Ok(Order { status, at_once }) => {
                    let now = Instant::now();
                    if at_once {
                        self.change_at = now;
                        self.wait = self.pace.retry;
                    } else if self.shown == wanted {
                        self.change_at = self.change_at.max(now + self.pace.settle);
                    }
                    wanted = status;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            match &wanted {
                Some(status) if self.due(status).is_zero() => self.show(status),
                Some(_) => {}
                None => {
                    self.hide();
                    self.note(Answer::Waiting);
                }
            }
        }
        self.hide();
    }
}

struct Line {
    orders: mpsc::Sender<Order>,
    gone: mpsc::Receiver<()>,
    answer: Arc<Mutex<Answer>>,
}

impl Line {
    fn open() -> Self {
        let (orders, queue) = mpsc::channel();
        let (leaving, gone) = mpsc::channel();
        let turn = default_user_dir().join("discord.lock");
        let profile = Profile::new(DiscordIpcClient::new(APPLICATION), turn, PACE);
        let answer = profile.answer.clone();
        thread::spawn(move || {
            profile.follow(&queue);
            let _ = leaving.send(());
        });
        Self {
            orders,
            gone,
            answer,
        }
    }
}

fn clock() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as i64)
}

pub(super) struct Presence {
    line: Option<Line>,
    mode: PresenceMode,
    asked: Option<Status>,
    world: String,
    since: i64,
    ready: bool,
    tool: Option<Tool>,
    chosen: bool,
}

impl Presence {
    pub(super) fn new(mode: PresenceMode) -> Self {
        Self {
            line: None,
            mode,
            asked: None,
            world: String::new(),
            since: clock(),
            ready: false,
            tool: None,
            chosen: false,
        }
    }

    pub(super) fn open_world(&mut self, edition: Edition, version: &str, seed: &str) {
        self.chosen = true;
        let world = format!("{edition:?} {version} {seed}");
        if self.world != world {
            self.world = world;
            self.since = clock();
            self.ready = false;
        }
    }

    fn look(&mut self, tool: Option<Tool>, ready: bool) {
        self.ready |= ready;
        if self.tool != tool {
            self.tool = tool;
            self.chosen = false;
        }
    }

    pub(super) fn answer(&self) -> Option<String> {
        let line = self.line.as_ref()?;
        let answer = line.answer.lock().unwrap_or_else(PoisonError::into_inner);
        (self.mode != PresenceMode::Off).then(|| answer.words())
    }

    fn ask(&mut self, mode: PresenceMode, status: Option<Status>) {
        let at_once = self.mode != mode;
        if !at_once && self.asked == status {
            return;
        }
        self.mode = mode;
        self.asked.clone_from(&status);
        let line = self.line.get_or_insert_with(Line::open);
        let _ = line.orders.send(Order { status, at_once });
    }

    pub(super) fn leave(&mut self) {
        if let Some(Line { orders, gone, .. }) = self.line.take() {
            drop(orders);
            let _ = gone.recv_timeout(GOODBYE);
        }
    }
}

impl McseedrApp {
    fn status(&self) -> Status {
        let tab = self
            .shell
            .tool
            .map_or(0, |tool| self.shell.tabs[tool as usize]);
        let Presence { chosen, ready, .. } = self.presence;
        let opening = self.world_ready() || self.streaming().is_some();
        let doing = Doing::now(self.shell.tool, tab, chosen, ready, opening);
        let place = doing.in_world().then(|| (self.dimension, self.stage()));
        let around = matches!(place, Some((_, Stage::World)));
        let biomes = self.biomes.iter().filter(|_| around);
        let biome = biomes.max_by(|one, two| one.weight.total_cmp(&two.weight));
        Status {
            doing,
            place,
            seed: self
                .seed()
                .filter(|_| !self.seed_is_private())
                .map(Seed::signed),
            biome: biome.map(|biome| biome.name.clone()),
            since: self.presence.since,
        }
    }

    pub(super) fn show_presence(&mut self) {
        let near = &self.stream_status;
        let built = near.near_total > 0 && near.near_loaded >= near.near_total;
        let ready = self.world_ready() && (built || self.stage() == Stage::Map);
        self.presence.look(self.shell.tool, ready);
        let mode = match self.tour {
            Some(_) => PresenceMode::Off,
            None => self.prefs.discord,
        };
        let status = match mode {
            PresenceMode::Off => None,
            _ => self.status().allowed(mode),
        };
        self.presence.ask(mode, status);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use discord_rich_presence::error::Error;

    const ALL: [(Doing, &str, bool); 13] = [
        (Doing::ChoosingSeed, "Choosing a seed", false),
        (
            Doing::ChoosingVersion,
            "Choosing a Minecraft version",
            false,
        ),
        (Doing::Generating, "Generating a world", true),
        (Doing::Exploring, "Exploring a world", true),
        (Doing::Structures, "Looking for structures", true),
        (Doing::Biomes, "Looking for biomes", true),
        (Doing::SeedSearch, "Searching for seeds", false),
        (Doing::Comparing, "Comparing two seeds", false),
        (Doing::Mobs, "Looking at mobs", false),
        (Doing::Player, "Looking at a player skin", false),
        (Doing::Picture, "Taking a picture", true),
        (Doing::MapPicture, "Exporting a map", true),
        (Doing::Settings, "Changing the settings", false),
    ];
    const SEED: i64 = 2_013_921;

    fn status(doing: Doing, stage: Stage) -> Status {
        Status {
            doing,
            place: doing.in_world().then_some((Dimension::Overworld, stage)),
            seed: Some(SEED),
            biome: Some("minecraft:cherry_grove".to_string()),
            since: 1234,
        }
    }

    fn sent(status: &Status) -> Value {
        serde_json::to_value(status.activity()).unwrap()
    }

    fn exploring(seed: i64) -> Status {
        Status {
            seed: Some(seed),
            ..status(Doing::Exploring, Stage::World)
        }
    }

    #[derive(Clone, Default)]
    struct FakeDiscord {
        running: Arc<AtomicBool>,
        said: Arc<Mutex<Value>>,
        heard: Arc<Mutex<Vec<(Instant, String)>>>,
    }

    impl FakeDiscord {
        fn running() -> Self {
            let discord = Self::default();
            discord.running.store(true, Ordering::Relaxed);
            discord
        }

        fn hear(&self, what: String) -> Result<(), Error> {
            let there = self.running.load(Ordering::Relaxed);
            let what = if there { what } else { "nobody".to_string() };
            self.heard.lock().unwrap().push((Instant::now(), what));
            there.then_some(()).ok_or(Error::NotConnected)
        }

        fn times(&self, what: &str) -> Vec<Instant> {
            let heard = self.heard.lock().unwrap();
            let hits = heard.iter().filter(|(_, text)| text.contains(what));
            hits.map(|(at, _)| *at).collect()
        }

        fn count(&self, what: &str) -> usize {
            self.times(what).len()
        }

        fn until(&self, what: &str, least: usize) -> Vec<Instant> {
            let since = Instant::now();
            while self.count(what) < least {
                assert!(since.elapsed() < Duration::from_secs(60), "{what}");
                thread::sleep(Duration::from_millis(5));
            }
            self.times(what)
        }
    }

    impl DiscordIpc for FakeDiscord {
        fn get_client_id(&self) -> &str {
            APPLICATION
        }

        fn connect_ipc(&mut self) -> Result<(), Error> {
            self.hear("connect".to_string())
        }

        fn send(&mut self, data: Value, _opcode: u8) -> Result<(), Error> {
            self.hear(data.to_string())
        }

        fn write(&mut self, _data: &[u8]) -> Result<(), Error> {
            Ok(())
        }

        fn read(&mut self, _buffer: &mut [u8]) -> Result<(), Error> {
            Ok(())
        }

        fn recv(&mut self) -> Result<(u32, Value), Error> {
            Ok((1, self.said.lock().unwrap().clone()))
        }

        fn close(&mut self) -> Result<(), Error> {
            self.hear("close".to_string())
        }
    }

    const FAST: Pace = Pace {
        settle: Duration::from_millis(60),
        change: Duration::from_millis(1000),
        refresh: Duration::from_millis(1400),
        retry: Duration::from_millis(250),
    };

    fn turn(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("mcseedr-turn-{name}-{}", std::process::id()))
    }

    fn start(discord: &FakeDiscord, name: &str) -> (mpsc::Sender<Order>, thread::JoinHandle<()>) {
        let (orders, queue) = mpsc::channel();
        let profile = Profile::new(discord.clone(), turn(name), FAST);
        let worker = thread::spawn(move || profile.follow(&queue));
        (orders, worker)
    }

    fn order(orders: &mpsc::Sender<Order>, status: Option<Status>, at_once: bool) {
        orders.send(Order { status, at_once }).unwrap();
    }

    fn finish(orders: mpsc::Sender<Order>, worker: thread::JoinHandle<()>, name: &str) {
        drop(orders);
        worker.join().unwrap();
        std::fs::remove_file(turn(name)).unwrap();
    }

    #[test]
    fn every_screen_says_what_the_user_is_doing() {
        for (doing, words, in_world) in ALL {
            let hidden = status(doing, Stage::World)
                .allowed(PresenceMode::HideSeed)
                .unwrap();
            let sent = sent(&hidden);
            assert_eq!(sent["type"], 0);
            assert_eq!(sent["status_display_type"], 2);
            assert_eq!(sent["details"], words);
            assert_eq!(sent["details_url"], SITE);
            assert_eq!(sent["timestamps"], serde_json::json!({ "start": 1234 }));
            let art = &sent["assets"];
            let (large, small) = if in_world {
                assert_eq!(sent["state"], "Overworld, 3D view");
                assert_eq!(sent["state_url"], SITE);
                ("island", "logo")
            } else {
                assert!(sent.get("state").is_none() && sent.get("state_url").is_none());
                ("logo", "island")
            };
            assert_eq!(art["large_image"], large);
            assert_eq!(art["large_text"], TAGLINE);
            assert_eq!(art["large_url"], SITE);
            assert_eq!(art["small_image"], small);
            assert_eq!(art["small_text"], NAME);
        }
    }

    #[test]
    fn the_seed_and_the_biome_need_their_own_choice() {
        assert_eq!(UiSettings::default().discord, PresenceMode::Off);
        for (doing, _, in_world) in ALL {
            for stage in [Stage::World, Stage::Map] {
                let all = status(doing, stage);
                assert_eq!(all.clone().allowed(PresenceMode::Off), None);
                let hidden = all.clone().allowed(PresenceMode::HideSeed).unwrap();
                let text = sent(&hidden).to_string();
                assert!(!text.contains("2013921") && !text.to_lowercase().contains("cherry"));
                assert_eq!(
                    all.clone().allowed(PresenceMode::ShowSeed),
                    Some(all.clone())
                );
                let shown = sent(&all);
                let seed = shown["details"] == "Exploring seed 2013921";
                assert_eq!(seed, doing == Doing::Exploring);
                assert_eq!(shown.to_string().contains("2013921"), seed);
                let biome = shown["state"] == "Cherry Grove, Overworld";
                assert_eq!(biome, in_world && stage == Stage::World);
            }
        }
        let map = status(Doing::Exploring, Stage::Map);
        assert_eq!(sent(&map)["state"], "Overworld, map view");
        assert_eq!(sent(&exploring(-5))["details"], "Exploring seed -5");
    }

    #[test]
    fn only_the_fields_we_mean_are_sent_and_they_fit() {
        for (doing, ..) in ALL {
            let sent = sent(&status(doing, Stage::World));
            let known = [
                "type",
                "status_display_type",
                "details",
                "details_url",
                "state",
                "state_url",
                "timestamps",
                "assets",
                "buttons",
            ];
            for (field, _) in sent.as_object().unwrap() {
                assert!(known.contains(&field.as_str()), "{field}");
            }
            for text in [
                &sent["details"],
                &sent["state"],
                &sent["assets"]["large_text"],
            ] {
                assert!(text.is_null() || (2..=128).contains(&text.as_str().unwrap().len()));
            }
            let buttons =
                BUTTONS.map(|(label, url)| serde_json::json!({ "label": label, "url": url }));
            assert_eq!(sent["buttons"], serde_json::json!(buttons));
        }
        assert_eq!(
            BUTTONS.map(|(_, url)| url),
            [format!("{SITE}download/"), SITE.to_string()]
        );
        assert!(SITE.starts_with(WEBSITE));
        assert!(
            BUTTONS
                .iter()
                .all(|(label, url)| label.len() <= 32 && url.starts_with(SITE))
        );
    }

    #[test]
    fn an_open_panel_counts_until_a_world_is_chosen_in_it() {
        let world = Some(Tool::World);
        let now = |tool, tab, chosen| Doing::now(tool, tab, chosen, true, true);
        assert_eq!(now(world, 0, false), Doing::ChoosingSeed);
        assert_eq!(now(world, 1, false), Doing::ChoosingVersion);
        assert_eq!(now(world, 0, true), Doing::Exploring);
        assert_eq!(now(Some(Tool::Places), 1, false), Doing::Exploring);
        assert_eq!(now(Some(Tool::Search), 3, false), Doing::Comparing);
        assert_eq!(Doing::now(world, 0, true, false, true), Doing::Generating);
        assert_eq!(Doing::now(None, 0, true, false, false), Doing::ChoosingSeed);

        let mut presence = Presence::new(PresenceMode::Off);
        presence.look(world, true);
        assert!(!presence.chosen);
        presence.open_world(Edition::Java, "26.3", "dasboot");
        presence.look(world, false);
        assert!(presence.chosen);
        presence.look(None, false);
        presence.look(world, false);
        assert!(!presence.chosen);
    }

    #[test]
    fn the_time_starts_again_only_with_another_world() {
        let mut presence = Presence::new(PresenceMode::Off);
        assert!(presence.since > 1_700_000_000_000);
        presence.open_world(Edition::Java, "26.3", "dasboot");
        presence.since = 7;
        presence.look(Some(Tool::Settings), true);
        presence.open_world(Edition::Java, "26.3", "dasboot");
        assert_eq!((presence.since, presence.ready), (7, true));
        presence.open_world(Edition::Java, "26.3", "dasboot2");
        assert!(presence.since > 7 && !presence.ready);
    }

    #[test]
    fn quick_changes_wait_and_only_the_last_one_is_shown() {
        let discord = FakeDiscord::running();
        let (orders, queue) = mpsc::channel();
        for seed in 1..=9 {
            order(&orders, Some(exploring(seed)), false);
        }
        let profile = Profile::new(discord.clone(), turn("quick"), FAST);
        let worker = thread::spawn(move || profile.follow(&queue));
        assert_eq!(discord.until("Exploring seed", 1).len(), 1);
        assert_eq!(discord.count("Exploring seed 9"), 1);
        for seed in 11..=19 {
            order(&orders, Some(exploring(seed)), false);
        }
        let shown = discord.until("Exploring seed", 2);
        assert_eq!(discord.times("Exploring seed 19"), shown[1..]);
        assert!(shown[1] - shown[0] >= FAST.change);
        finish(orders, worker, "quick");
        assert_eq!(discord.count("\"activity\":null"), 1);
        assert_eq!(discord.count("close"), 1);
    }

    #[test]
    fn another_choice_in_the_settings_counts_at_once() {
        let discord = FakeDiscord::running();
        let (orders, worker) = start(&discord, "choice");
        let hidden = exploring(1).allowed(PresenceMode::HideSeed);
        order(&orders, Some(exploring(1)), true);
        order(&orders, hidden, true);
        discord.until("Exploring a world", 1);
        assert_eq!(discord.count("Exploring seed 1"), 1);
        order(&orders, None, true);
        discord.until("close", 1);
        assert_eq!(discord.count("\"activity\":null"), 1);
        finish(orders, worker, "choice");
        assert_eq!(discord.count("close"), 1);
    }

    #[test]
    fn a_missing_discord_is_asked_less_and_less_often() {
        let discord = FakeDiscord::default();
        let mut profile = Profile::new(discord.clone(), turn("missing"), FAST);
        let [first, last] = [FAST.retry, FAST.refresh];
        for wait in [first, first * 2, first * 4, last, last] {
            let before = Instant::now();
            assert_eq!(profile.wait, wait);
            profile.show(&exploring(1));
            assert!(profile.change_at >= before + wait);
            assert!(profile.held.is_none() && profile.shown.is_none());
        }
        discord.running.store(true, Ordering::Relaxed);
        profile.show(&exploring(1));
        assert_eq!(profile.wait, FAST.retry);
        assert_eq!(profile.shown, Some(exploring(1)));
        profile.hide();
        std::fs::remove_file(turn("missing")).unwrap();
    }

    #[test]
    fn the_answer_of_discord_is_kept_for_the_settings() {
        let discord = FakeDiscord::default();
        let mut profile = Profile::new(discord.clone(), turn("answer"), FAST);
        let answer = profile.answer.clone();
        let mut show = || {
            profile.show(&exploring(1));
            answer.lock().unwrap().clone()
        };
        assert_eq!(show(), Answer::NoDiscord);
        discord.running.store(true, Ordering::Relaxed);
        assert_eq!(show(), Answer::Shown);
        *discord.said.lock().unwrap() = serde_json::json!({
            "evt": "ERROR", "data": { "code": 4000, "message": "too long" }
        });
        assert_eq!(show(), Answer::Refused("too long".to_string()));
        *discord.said.lock().unwrap() = Value::Null;
        assert_eq!(show(), Answer::Shown);
        let mut second = Profile::new(discord.clone(), turn("answer"), FAST);
        second.show(&exploring(2));
        assert_eq!(*second.answer.lock().unwrap(), Answer::OtherWindow);
        let closed = serde_json::json!({ "code": 4000, "message": "Invalid Client ID" });
        let refused = Answer::Refused("Invalid Client ID".to_string());
        assert_eq!(Answer::read(CLOSED, &closed), refused);
        profile.hide();
        std::fs::remove_file(turn("answer")).unwrap();
    }

    #[test]
    fn a_restarted_discord_gets_the_status_again() {
        let discord = FakeDiscord::running();
        let (orders, worker) = start(&discord, "restart");
        order(&orders, Some(exploring(1)), true);
        discord.until("Exploring seed 1", 1);
        discord.running.store(false, Ordering::Relaxed);
        discord.until("nobody", 1);
        discord.running.store(true, Ordering::Relaxed);
        discord.until("connect", 2);
        discord.until("Exploring seed 1", 2);
        finish(orders, worker, "restart");
    }

    #[test]
    fn the_first_window_keeps_the_status_until_it_leaves() {
        let discord = FakeDiscord::running();
        let (first, one) = start(&discord, "windows");
        order(&first, Some(exploring(1)), true);
        discord.until("Exploring seed 1", 1);
        let (second, two) = start(&discord, "windows");
        order(&second, Some(exploring(2)), true);
        thread::sleep(FAST.retry * 4);
        assert_eq!(discord.count("connect"), 1);
        assert_eq!(discord.count("Exploring seed 2"), 0);
        drop(first);
        one.join().unwrap();
        discord.until("connect", 2);
        discord.until("Exploring seed 2", 1);
        finish(second, two, "windows");
    }
}
