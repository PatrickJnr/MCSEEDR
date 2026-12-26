use super::*;

pub(super) const SENT: [&str; 4] = [
    "A random ID that MCSEEDR makes up when you switch this on. It says nothing about you or your computer, and you can change it at any time.",
    "The version of MCSEEDR and the family of your system: Windows, Linux or macOS.",
    "What happened: the app was started, a seed was opened, something was exported, or a feature such as the map was used for the first time since the start.",
    "Only if you also allow it: the number of each seed you open, except those of worlds that you opened from a folder. Anyone with that number can build the same world, so leave this off for private seeds and for servers you play on.",
];
pub(super) const NEVER_SENT: &str = "Never sent: names, files, folders, hardware details, the text you typed as a seed, places, coordinates, anything from your Minecraft worlds including their seeds, or anything from a Minecraft account.";
pub(super) const YOUNG: &str = "If you are under 13, ask a parent before you switch this on.";
pub(super) const STORED: [&str; 4] = [
    "The server adds the time of arrival. Single entries are deleted after 90 days. After that only totals without any ID remain: how often something happened each day, by version and system, and how often a readable seed was opened.",
    "Your ID is kept with the times of its first and last entry, the version and the system. It is deleted 90 days after the last entry.",
    "A seed number is kept in readable form only after three different IDs have opened it. Until then the server keeps only a scrambled form of it.",
    "Your IP address is not stored with the statistics. The server keeps a scrambled form of it for up to two days to stop floods. Cloudflare and the web host keep their own access logs, as for every website.",
];
pub(super) const STOPPING: &str = "Switching this off stops all sending at once. \"Delete my data\" removes everything stored under your ID.";
pub(super) const WEBSITE: &str = "https://mcseedr.grimtech.co.uk";

const APP: &str = "mcseedr-desktop-1";
const EVENTS_PER_CALL: usize = 20;
const COLLECT: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Event {
    AppStart,
    SeedView {
        #[serde(skip_serializing_if = "Option::is_none")]
        seed: Option<String>,
    },
    SeedExport,
    FeatureUse {
        name: &'static str,
    },
}

#[derive(Clone, Default)]
struct Moment {
    seed: Option<i64>,
    files: usize,
    features: Vec<&'static str>,
}

#[derive(Default)]
struct Usage {
    started: bool,
    seed: Option<i64>,
    files: usize,
    used: Vec<&'static str>,
}

impl Usage {
    fn notice(&mut self, now: Moment, on: bool, seeds: bool) -> Vec<Event> {
        let mut events = Vec::new();
        if !std::mem::replace(&mut self.started, true) {
            events.push(Event::AppStart);
        }
        if now.seed.is_some() && now.seed != self.seed {
            self.seed = now.seed;
            let seed = now.seed.filter(|_| seeds).map(|seed| seed.to_string());
            events.push(Event::SeedView { seed });
        }
        if now.files != self.files {
            self.files = now.files;
            events.push(Event::SeedExport);
        }
        if !on {
            return Vec::new();
        }
        for name in now.features {
            if !self.used.contains(&name) {
                self.used.push(name);
                events.push(Event::FeatureUse { name });
            }
        }
        events
    }
}

fn server() -> String {
    std::env::var("MCSEEDR_TELEMETRY_URL").unwrap_or_else(|_| WEBSITE.to_string())
}

fn post(server: &str, path: &str, call: &serde_json::Value) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .max_redirects(0)
        .user_agent("MCSEEDR")
        .build()
        .into();
    let mut answer = agent
        .post(format!("{server}/api/{path}/"))
        .header("Content-Type", "application/json")
        .header("X-MCSEEDR-App", APP)
        .send(call.to_string())
        .map_err(|err| err.to_string())?;
    let text = answer
        .body_mut()
        .read_to_string()
        .map_err(|err| err.to_string())?;
    let answer: serde_json::Value = serde_json::from_str(&text).map_err(|err| err.to_string())?;
    if answer["ok"] == true {
        Ok(())
    } else {
        Err("unexpected answer".to_string())
    }
}

struct Line {
    events: mpsc::Sender<Event>,
    open: Arc<AtomicBool>,
    worker: thread::JoinHandle<()>,
}

impl Line {
    fn open(server: String, install: String, collect: Duration) -> Self {
        let (events, queue) = mpsc::channel::<Event>();
        let open = Arc::new(AtomicBool::new(true));
        let allowed = open.clone();
        let worker = thread::spawn(move || {
            while let Ok(first) = queue.recv() {
                thread::sleep(collect);
                let mut events = vec![first];
                events.extend(queue.try_iter().take(EVENTS_PER_CALL - 1));
                if !allowed.load(Ordering::Relaxed) {
                    return;
                }
                let call = serde_json::json!({
                    "install": install,
                    "app": env!("CARGO_PKG_VERSION"),
                    "os": std::env::consts::OS,
                    "events": events,
                });
                let _ = post(&server, "events", &call);
            }
        });
        Self {
            events,
            open,
            worker,
        }
    }

    fn close(self) -> thread::JoinHandle<()> {
        self.open.store(false, Ordering::Relaxed);
        self.worker
    }
}

fn new_install_id() -> String {
    use std::hash::{BuildHasher, RandomState};
    let part = || RandomState::new().hash_one(SystemTime::now());
    format!("{:016x}{:016x}", part(), part())
}

#[derive(Default)]
pub(super) struct Telemetry {
    usage: Usage,
    line: Option<Line>,
    forgetting: Job<(), ()>,
}

impl McseedrApp {
    fn features_in_use(&self) -> Vec<&'static str> {
        let tool = match self.shell.tool {
            Some(Tool::Search) => match self.shell.tabs[Tool::Search as usize] {
                2 => Some("seed_search"),
                3 => Some("compare"),
                _ => Some("search"),
            },
            Some(Tool::Places) => Some("places"),
            Some(Tool::Mobs) => Some("mobs"),
            Some(Tool::Player) => Some("player"),
            Some(Tool::Export) => Some("export"),
            _ => None,
        };
        let others = [
            ("map", self.world_ready() && self.stage() == Stage::Map),
            ("walk", self.rig.mode() == CameraMode::Walk),
            ("picture", self.exports.photo.busy()),
        ];
        let others = others
            .into_iter()
            .filter_map(|(name, on)| on.then_some(name));
        tool.into_iter().chain(others).collect()
    }

    pub(super) fn watch_use(&mut self) {
        if self.tour.is_some() {
            return;
        }
        match self.telemetry.forgetting.poll() {
            Some(Ok(())) => {
                self.prefs.telemetry = false;
                self.prefs.telemetry_seeds = false;
                self.prefs.install_id.clear();
                self.shell
                    .say("Your data is deleted and the statistics are off");
            }
            Some(Err(_)) => self.shell.warn(
                "The website did not answer, so nothing is deleted yet. Please try again later.",
            ),
            None => {}
        }
        let on = self.prefs.telemetry && !self.forgetting();
        let seeds = self.prefs.telemetry_seeds && !self.seed_is_private();
        let now = Moment {
            seed: self.seed().map(Seed::signed),
            files: self.shell.files,
            features: self.features_in_use(),
        };
        let events = self.telemetry.usage.notice(now, on, seeds);
        if !on {
            if let Some(line) = self.telemetry.line.take() {
                line.close();
            }
            return;
        }
        if self.prefs.install_id.is_empty() {
            self.prefs.install_id = new_install_id();
        }
        let line = self
            .telemetry
            .line
            .get_or_insert_with(|| Line::open(server(), self.prefs.install_id.clone(), COLLECT));
        for event in events {
            let _ = line.events.send(event);
        }
    }

    pub(super) fn renew_install_id(&mut self) {
        if let Some(line) = self.telemetry.line.take() {
            line.close();
        }
        self.prefs.install_id = new_install_id();
    }

    pub(super) fn forgetting(&self) -> bool {
        self.telemetry.forgetting.busy()
    }

    pub(super) fn forget_me(&mut self, ctx: &egui::Context) {
        let worker = self.telemetry.line.take().map(Line::close);
        let install = self.prefs.install_id.clone();
        self.telemetry.forgetting.run(ctx, move |_| {
            if let Some(worker) = worker {
                let _ = worker.join();
            }
            post(
                &server(),
                "forget",
                &serde_json::json!({ "install": install }),
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn moment(seed: i64, files: usize, features: &[&'static str]) -> Moment {
        Moment {
            seed: Some(seed),
            files,
            features: features.to_vec(),
        }
    }

    fn answering(answer: &'static str) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let (heard, calls) = mpsc::channel();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut call = Vec::new();
                let mut part = [0; 4096];
                loop {
                    let size = stream.read(&mut part).unwrap();
                    call.extend_from_slice(&part[..size]);
                    let text = String::from_utf8_lossy(&call).to_string();
                    let body = text.split_once("\r\n\r\n").map(|(_, body)| body);
                    if size == 0 || body.is_some_and(|body| body.ends_with('}')) {
                        break;
                    }
                }
                stream.write_all(answer.as_bytes()).unwrap();
                let _ = heard.send(String::from_utf8(call).unwrap());
            }
        });
        (server, calls)
    }

    const FINE: &str =
        "HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}";
    const ELSEWHERE: &str = "HTTP/1.1 301 Moved\r\nLocation: http://127.0.0.1:9/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    const SOON: Duration = Duration::from_millis(50);
    const LONG: Duration = Duration::from_secs(5);

    #[test]
    fn everything_is_off_by_default() {
        for prefs in [
            UiSettings::default(),
            serde_json::from_str("{\"fov\": 80.0}").unwrap(),
        ] {
            assert!(!prefs.telemetry && !prefs.telemetry_seeds);
            assert!(prefs.install_id.is_empty());
        }
    }

    #[test]
    fn nothing_is_noticed_while_it_is_off() {
        let mut usage = Usage::default();
        for step in 0..3 {
            let events = usage.notice(moment(step, step as usize, &["map"]), false, true);
            assert_eq!(events, []);
        }
    }

    #[test]
    fn switching_it_on_does_not_report_the_past() {
        let mut usage = Usage::default();
        usage.notice(moment(7, 1, &[]), false, false);
        assert_eq!(usage.notice(moment(7, 1, &[]), true, true), []);
        let seed = Some("8".to_string());
        assert_eq!(
            usage.notice(moment(8, 2, &[]), true, true),
            [Event::SeedView { seed }, Event::SeedExport]
        );
    }

    #[test]
    fn a_feature_counts_once_and_a_seed_only_when_it_changes() {
        let mut usage = Usage::default();
        let first = usage.notice(moment(5, 0, &["map", "walk"]), true, false);
        let expected = [
            Event::AppStart,
            Event::SeedView { seed: None },
            Event::FeatureUse { name: "map" },
            Event::FeatureUse { name: "walk" },
        ];
        assert_eq!(first, expected);
        assert_eq!(usage.notice(moment(5, 0, &["map"]), true, false), []);
        assert_eq!(usage.notice(Moment::default(), true, false), []);
        assert_eq!(usage.notice(moment(5, 0, &[]), true, false), []);
    }

    #[test]
    fn events_arrive_in_the_form_the_server_expects() {
        let (server, calls) = answering(FINE);
        let install = new_install_id();
        let line = Line::open(server, install.clone(), SOON);
        for event in [
            Event::AppStart,
            Event::SeedView {
                seed: Some("-42".to_string()),
            },
            Event::SeedView { seed: None },
            Event::SeedExport,
            Event::FeatureUse { name: "map" },
        ] {
            line.events.send(event).unwrap();
        }
        let call = calls.recv_timeout(LONG).unwrap();
        let (head, body) = call.split_once("\r\n\r\n").unwrap();
        let head = head.to_ascii_lowercase();
        assert!(head.starts_with("post /api/events/ http/1.1\r\n"));
        assert!(head.contains("\r\nx-mcseedr-app: mcseedr-desktop-1"));
        assert!(head.contains("\r\ncontent-type: application/json"));
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        let expected = serde_json::json!({
            "install": install,
            "app": env!("CARGO_PKG_VERSION"),
            "os": std::env::consts::OS,
            "events": [
                { "type": "app_start" },
                { "type": "seed_view", "seed": "-42" },
                { "type": "seed_view" },
                { "type": "seed_export" },
                { "type": "feature_use", "name": "map" },
            ],
        });
        assert_eq!(body, expected);
    }

    #[test]
    fn switching_it_off_keeps_waiting_events_at_home() {
        let (server, calls) = answering(FINE);
        let line = Line::open(server, new_install_id(), SOON);
        line.events.send(Event::AppStart).unwrap();
        line.close().join().unwrap();
        assert!(calls.recv_timeout(SOON).is_err());
    }

    #[test]
    fn only_a_clear_yes_counts_as_deleted() {
        let call = serde_json::json!({ "install": new_install_id() });
        assert_eq!(post(&answering(FINE).0, "forget", &call), Ok(()));
        assert!(post(&answering(ELSEWHERE).0, "forget", &call).is_err());
        assert!(post("http://127.0.0.1:9", "forget", &call).is_err());
    }

    #[test]
    fn an_id_is_random_and_has_32_characters() {
        let (one, two) = (new_install_id(), new_install_id());
        assert_ne!(one, two);
        assert_ne!(one[..16], one[16..]);
        for id in [one, two] {
            assert_eq!(id.len(), 32);
            assert!(id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        }
    }
}
