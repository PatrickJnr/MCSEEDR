use super::*;
use discord_rich_presence::activity::{Activity, Assets, Button, Timestamps};
use discord_rich_presence::error::Error;
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use mpsc::RecvTimeoutError;

const APPLICATION: &str = "1586152807533256757";
const PACE: Pace = Pace {
    change: Duration::from_secs(15),
    refresh: Duration::from_secs(60),
};
const GOODBYE: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum PresenceMode {
    #[default]
    Off,
    HideSeed,
    ShowSeed,
}

#[derive(Clone, Copy)]
struct Pace {
    change: Duration,
    refresh: Duration,
}

#[derive(Clone, Debug, PartialEq)]
struct Status {
    state: String,
    details: String,
}

impl Status {
    fn new(mode: PresenceMode, seed: Option<i64>, details: String) -> Option<Self> {
        let state = match (mode, seed) {
            (PresenceMode::Off, _) => return None,
            (PresenceMode::ShowSeed, Some(seed)) => format!("Viewing seed {seed}"),
            _ => "Exploring a seed".to_string(),
        };
        Some(Self { state, details })
    }

    fn activity(&self, since: i64) -> Activity<'_> {
        Activity::new()
            .state(&self.state)
            .details(&self.details)
            .timestamps(Timestamps::new().start(since))
            .assets(Assets::new().large_image("logo").large_text("MCSEEDR"))
            .buttons(vec![
                Button::new("MCSEEDR website", telemetry::WEBSITE),
                Button::new("GitHub", HOME_PAGE),
            ])
    }
}

struct Profile<D> {
    discord: D,
    connected: bool,
    since: i64,
    pace: Pace,
    shown: Option<Status>,
    change_at: Instant,
    refresh_at: Instant,
}

impl<D: DiscordIpc> Profile<D> {
    fn new(discord: D, since: i64, pace: Pace) -> Self {
        let now = Instant::now();
        Self {
            discord,
            connected: false,
            since,
            pace,
            shown: None,
            change_at: now,
            refresh_at: now,
        }
    }

    fn due(&self, wanted: &Status) -> Duration {
        let at = if self.shown.as_ref() == Some(wanted) {
            self.refresh_at
        } else {
            self.change_at
        };
        at.saturating_duration_since(Instant::now())
    }

    fn tell(&mut self, status: &Status) -> Result<(), Error> {
        if !self.connected {
            self.discord.connect()?;
            self.connected = true;
        }
        self.discord.set_activity(status.activity(self.since))?;
        self.discord.recv()?;
        Ok(())
    }

    fn show(&mut self, status: &Status) {
        let told = self.tell(status).is_ok();
        let now = Instant::now();
        self.refresh_at = now + self.pace.refresh;
        if told {
            self.change_at = now + self.pace.change;
            self.shown = Some(status.clone());
        } else {
            self.change_at = self.refresh_at;
            self.hide();
        }
    }

    fn hide(&mut self) {
        self.shown = None;
        if std::mem::take(&mut self.connected) {
            let _ = self.discord.clear_activity();
            let _ = self.discord.close();
        }
    }

    fn follow(mut self, orders: &mpsc::Receiver<Option<Status>>) {
        let mut wanted: Option<Status> = None;
        loop {
            let order = match &wanted {
                Some(status) => orders.recv_timeout(self.due(status)),
                None => orders.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match order {
                Ok(status) => wanted = status,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            match &wanted {
                Some(status) if self.due(status).is_zero() => self.show(status),
                Some(_) => {}
                None => self.hide(),
            }
        }
        self.hide();
    }
}

struct Line {
    orders: mpsc::Sender<Option<Status>>,
    gone: mpsc::Receiver<()>,
}

impl Line {
    fn open() -> Self {
        let (orders, queue) = mpsc::channel();
        let (leaving, gone) = mpsc::channel();
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as i64);
        thread::spawn(move || {
            Profile::new(DiscordIpcClient::new(APPLICATION), since, PACE).follow(&queue);
            let _ = leaving.send(());
        });
        Self { orders, gone }
    }
}

#[derive(Default)]
pub(super) struct Presence {
    line: Option<Line>,
    asked: Option<Status>,
}

impl Presence {
    fn ask(&mut self, status: Option<Status>) {
        if status == self.asked {
            return;
        }
        let line = self.line.get_or_insert_with(Line::open);
        let _ = line.orders.send(status.clone());
        self.asked = status;
    }

    pub(super) fn leave(&mut self) {
        if let Some(Line { orders, gone }) = self.line.take() {
            drop(orders);
            let _ = gone.recv_timeout(GOODBYE);
        }
    }
}

impl McseedrApp {
    fn whereabouts(&self) -> String {
        let dimension = self.dimension.label();
        if self.stage() == Stage::Map {
            return format!("{dimension} map");
        }
        let biomes = self.biomes.iter();
        let main = biomes.max_by(|one, two| one.weight.total_cmp(&two.weight));
        match main {
            Some(biome) => format!("{}, {dimension}", pretty(strip_ns(&biome.name))),
            None => dimension.to_string(),
        }
    }

    pub(super) fn show_presence(&mut self) {
        let mode = self.prefs.discord;
        if self.tour.is_some() || mode == PresenceMode::Off {
            self.presence.ask(None);
            return;
        }
        let seed = self.seed().map(Seed::signed);
        self.presence
            .ask(Status::new(mode, seed, self.whereabouts()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[derive(Clone, Default)]
    struct FakeDiscord {
        running: Arc<AtomicBool>,
        heard: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl FakeDiscord {
        fn hear(&self, what: String) -> Result<(), Error> {
            if self.running.load(Ordering::Relaxed) {
                self.heard.lock().unwrap().push(what);
                Ok(())
            } else {
                Err(Error::NotConnected)
            }
        }

        fn count(&self, what: &str) -> usize {
            let heard = self.heard.lock().unwrap();
            heard.iter().filter(|text| text.contains(what)).count()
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
            Ok((1, Value::Null))
        }

        fn close(&mut self) -> Result<(), Error> {
            self.hear("close".to_string())
        }
    }

    const FAST: Pace = Pace {
        change: Duration::from_millis(150),
        refresh: Duration::from_millis(600),
    };

    fn status(seed: i64) -> Option<Status> {
        Status::new(PresenceMode::ShowSeed, Some(seed), "Plains".to_string())
    }

    fn start(discord: &FakeDiscord) -> (mpsc::Sender<Option<Status>>, thread::JoinHandle<()>) {
        let (orders, queue) = mpsc::channel();
        let discord = discord.clone();
        let worker = thread::spawn(move || Profile::new(discord, 5, FAST).follow(&queue));
        (orders, worker)
    }

    fn wait() {
        thread::sleep(Duration::from_millis(60));
    }

    #[test]
    fn the_status_is_off_by_default_and_can_hide_the_seed() {
        assert_eq!(UiSettings::default().discord, PresenceMode::Off);
        let place = "Plains, Overworld".to_string();
        assert_eq!(Status::new(PresenceMode::Off, Some(5), place.clone()), None);
        let hidden = Status::new(PresenceMode::HideSeed, Some(5), place.clone()).unwrap();
        assert_eq!(hidden.state, "Exploring a seed");
        assert!(!format!("{hidden:?}").contains('5'));
        let shown = Status::new(PresenceMode::ShowSeed, Some(-5), place).unwrap();
        assert_eq!(shown.state, "Viewing seed -5");
    }

    #[test]
    fn discord_gets_the_parts_it_expects() {
        let status = status(2_013_921).unwrap();
        let sent = serde_json::to_value(status.activity(1234)).unwrap();
        assert_eq!(sent["state"], "Viewing seed 2013921");
        assert_eq!(sent["details"], "Plains");
        assert_eq!(sent["timestamps"]["start"], 1234);
        assert_eq!(sent["assets"]["large_image"], "logo");
        let buttons = sent["buttons"].as_array().unwrap();
        assert_eq!(buttons.len(), 2);
        for button in buttons {
            assert!(button["label"].as_str().unwrap().len() <= 32);
            assert!(button["url"].as_str().unwrap().starts_with("https://"));
        }
    }

    #[test]
    fn quick_changes_wait_and_only_the_last_one_is_shown() {
        let discord = FakeDiscord::default();
        discord.running.store(true, Ordering::Relaxed);
        let (orders, worker) = start(&discord);
        for seed in 1..=9 {
            orders.send(status(seed)).unwrap();
        }
        wait();
        assert_eq!(discord.count("Viewing seed"), 1);
        thread::sleep(FAST.change);
        assert_eq!(discord.count("Viewing seed"), 2);
        assert_eq!(discord.count("Viewing seed 9"), 1);
        drop(orders);
        worker.join().unwrap();
        assert_eq!(discord.count("\"activity\":null"), 1);
        assert_eq!(discord.count("close"), 1);
    }

    #[test]
    fn switching_off_clears_at_once() {
        let discord = FakeDiscord::default();
        discord.running.store(true, Ordering::Relaxed);
        let (orders, worker) = start(&discord);
        orders.send(status(1)).unwrap();
        orders.send(None).unwrap();
        wait();
        assert_eq!(discord.count("\"activity\":null"), 1);
        drop(orders);
        worker.join().unwrap();
        assert_eq!(discord.count("close"), 1);
    }

    #[test]
    fn a_missing_discord_is_asked_again_only_after_a_while() {
        let discord = FakeDiscord::default();
        let (orders, worker) = start(&discord);
        orders.send(status(1)).unwrap();
        wait();
        discord.running.store(true, Ordering::Relaxed);
        orders.send(status(2)).unwrap();
        wait();
        assert_eq!(discord.count("connect"), 0);
        thread::sleep(FAST.refresh);
        assert_eq!(discord.count("connect"), 1);
        assert_eq!(discord.count("Viewing seed 2"), 1);
        discord.running.store(false, Ordering::Relaxed);
        thread::sleep(FAST.refresh + FAST.change);
        discord.running.store(true, Ordering::Relaxed);
        thread::sleep(FAST.refresh + FAST.change);
        assert_eq!(discord.count("connect"), 2);
        drop(orders);
        worker.join().unwrap();
    }
}
