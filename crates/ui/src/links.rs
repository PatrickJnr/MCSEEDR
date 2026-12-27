use super::*;
use mcseedr_core::{LINK_LIMIT, LINK_REACH, LINK_SCHEME, SeedLink, is_link};
use saved_seeds::default_user_dir;
use std::ffi::OsString;
use std::fs::File;

const LOOK: Duration = Duration::from_millis(250);
const PATIENCE: Duration = Duration::from_secs(5);
#[cfg(windows)]
const KEY: &str = r"Software\Classes\mcseedr";
const NO_LINK: &str = "Links work for Java releases, not for snapshots and Bedrock.";

pub(super) type Door = Option<File>;

#[derive(Clone, Default, PartialEq, Debug)]
pub(super) enum Opener {
    #[default]
    Nobody,
    Here,
    Elsewhere(PathBuf),
}

#[derive(Default)]
pub(super) struct Links {
    pub(super) first: Option<String>,
    inbox: Option<mpsc::Receiver<String>>,
    opener: Opener,
    checked: Option<Instant>,
}

pub(super) fn asked(words: impl Iterator<Item = OsString>) -> Option<String> {
    let mut words = words.map(|word| word.to_string_lossy().into_owned());
    let first = words.next()?;
    let link = if is_link(&first) {
        let all: Vec<String> = [first].into_iter().chain(words).collect();
        all.join(" ")
    } else if first == "--seed" {
        let mut link = format!("{LINK_SCHEME}://seed/{}?", words.next().unwrap_or_default());
        while let Some(name) = words.next() {
            let value = words.next().unwrap_or_default();
            link += &format!("{}={value}&", name.trim_start_matches('-'));
        }
        link
    } else {
        return None;
    };
    Some(link.chars().take(LINK_LIMIT + 1).collect())
}

pub(super) fn folder() -> PathBuf {
    default_user_dir().join("links")
}

fn door(folder: &Path) -> Door {
    std::fs::create_dir_all(folder).ok()?;
    let door = File::create(folder.join("window")).ok()?;
    door.try_lock().ok().map(|()| door)
}

pub(super) fn enter(folder: &Path, link: Option<&str>) -> Option<Door> {
    let ours = door(folder);
    let Some(link) = link.filter(|_| ours.is_none()) else {
        return Some(ours);
    };
    let note = folder.join(format!("{}.link", std::process::id()));
    if write_whole(&note, &link).is_err() {
        return Some(None);
    }
    let since = Instant::now();
    let mut ours = None;
    while ours.is_none() && since.elapsed() < PATIENCE {
        thread::sleep(LOOK / 10);
        if !note.exists() {
            return None;
        }
        ours = door(folder);
    }
    std::fs::remove_file(&note).is_ok().then_some(ours)
}

fn delivered(folder: &Path) -> Vec<String> {
    let notes = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let take = |path: PathBuf| {
        let written = path.metadata().and_then(|file| file.modified()).ok()?;
        let text = std::fs::read(&path).ok()?;
        std::fs::remove_file(&path).ok()?;
        let fresh = written.elapsed().is_ok_and(|age| age < PATIENCE * 2);
        fresh.then(|| serde_json::from_slice(&text).ok()).flatten()
    };
    notes
        .map(|note| note.path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "link"))
        .filter_map(take)
        .collect()
}

impl Links {
    pub(super) fn listen(
        ctx: &egui::Context,
        folder: PathBuf,
        first: Option<String>,
        mut ours: Door,
    ) -> Self {
        let (tell, inbox) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            loop {
                ours = ours.or_else(|| door(&folder));
                let links = ours.iter().flat_map(|_| delivered(&folder));
                for link in links {
                    if tell.send(link).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
                thread::sleep(LOOK);
            }
        });
        Self {
            first,
            inbox: Some(inbox),
            ..Self::default()
        }
    }
}

#[cfg(windows)]
fn opener(key: &str) -> Opener {
    let command = windows_registry::CURRENT_USER
        .open(format!(r"{key}\shell\open\command"))
        .and_then(|command| command.get_string(""));
    let Ok(command) = command else {
        return Opener::Nobody;
    };
    let quoted = command
        .strip_prefix('"')
        .and_then(|rest| rest.split_once('"'));
    let path = PathBuf::from(quoted.map_or(command.as_str(), |(path, _)| path));
    let real = |path: &Path| path.canonicalize().ok();
    let here = std::env::current_exe().ok().and_then(|exe| real(&exe));
    match here.is_some() && real(&path) == here {
        true => Opener::Here,
        false => Opener::Elsewhere(path),
    }
}

#[cfg(windows)]
fn register(key: &str) -> windows_registry::Result<()> {
    let exe = std::env::current_exe()?;
    let scheme = windows_registry::CURRENT_USER.create(key)?;
    scheme.set_string("", "URL:MCSEEDR seed link")?;
    scheme.set_string("URL Protocol", "")?;
    let command = scheme.create(r"shell\open\command")?;
    command.set_string("", format!("\"{}\" \"%1\"", exe.display()))
}

#[cfg(windows)]
fn forget(key: &str) -> windows_registry::Result<()> {
    windows_registry::CURRENT_USER.remove_tree(key)
}

#[cfg(windows)]
pub(super) fn on_install() {
    let _ = register(KEY);
}

#[cfg(windows)]
pub(super) fn on_uninstall() {
    if opener(KEY) == Opener::Here {
        let _ = forget(KEY);
    }
}

pub(super) fn link_to(world: &SavedSeed) -> Option<String> {
    let version = SeedLink::can_carry(world.edition, &world.version)?;
    let seed = Seed::parse(world.edition, world.seed.trim()).ok()?.signed();
    let at = world.position.map(|[x, _, z]| {
        [x, z].map(|value| {
            value
                .floor()
                .clamp(-f64::from(LINK_REACH), f64::from(LINK_REACH)) as i32
        })
    });
    let dimension = world.dimension;
    let link = SeedLink {
        seed,
        at,
        dimension,
        version,
    };
    Some(link.to_string())
}

pub(super) fn link_btn(link: &Option<String>) -> Btn<'static> {
    let tip = match link {
        Some(_) => "Copy a link to this world",
        None => NO_LINK,
    };
    icon_btn(icons::LINK_SIMPLE, tip).enabled(link.is_some())
}

impl McseedrApp {
    pub(super) fn first_link(&mut self, ctx: &egui::Context) -> bool {
        let first = self.links.first.take();
        first.is_some_and(|text| self.follow_link(&text, ctx))
    }

    pub(super) fn poll_links(&mut self, ctx: &egui::Context) {
        if !self.started {
            return;
        }
        let waiting = self.links.inbox.iter().flat_map(|inbox| inbox.try_iter());
        for text in waiting.collect::<Vec<_>>() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.follow_link(&text, ctx);
        }
    }

    fn follow_link(&mut self, text: &str, ctx: &egui::Context) -> bool {
        let (link, notices) = match SeedLink::parse(text) {
            Ok(link) => link,
            Err(error) => {
                self.shell.warn(error.to_string());
                return false;
            }
        };
        if self.in_studio() {
            self.shell.tool = None;
        }
        ctx.memory_mut(|memory| memory.stop_text_input());
        self.palette = Palette::default();
        self.saves.leave();
        self.edition = Edition::Java;
        self.version_key = link.version.to_string();
        self.seed_text = link.seed.to_string();
        self.dimension = link.dimension;
        self.go_home();
        self.load(ctx, false);
        for notice in notices {
            self.shell.warn(notice.to_string());
        }
        if self.dimension != link.dimension {
            self.shell.warn(format!(
                "{} has no map of the {} here, so this is the Overworld.",
                game_name(self.edition, &self.version_key),
                link.dimension.label()
            ));
        }
        match link.at.filter(|_| self.dimension == link.dimension) {
            Some([x, z]) => {
                let at = [x, z].map(|value| f64::from(value) + 0.5);
                let height = self.rig.goal().at[1];
                let home = Rig::home([at[0], height, at[1]]);
                self.rig.place(CameraMode::Orbit, home);
                self.chart.center_on(at);
            }
            None if self.dimension == Dimension::Overworld => self.landing = Landing::Spawn,
            None => {}
        }
        true
    }

    pub(super) fn copy_link(&mut self, link: Option<String>, ctx: &egui::Context) {
        match link {
            Some(link) => self.copy(ctx, link),
            None => self.shell.warn(NO_LINK),
        }
    }

    pub(super) fn link_here(&self) -> Option<String> {
        if self.loaded_seed.is_empty() {
            return None;
        }
        let mut here = self.this_world();
        if self.stage() == Stage::Map {
            let [x, z] = self.chart.goal.center;
            here.position = Some([x, 0.0, z]);
        }
        link_to(&here)
    }

    #[cfg(windows)]
    pub(super) fn link_setting(&mut self, ui: &mut egui::Ui) {
        let stale = |checked: Instant| checked.elapsed() > Duration::from_secs(1);
        if self.links.checked.is_none_or(stale) {
            self.links.opener = opener(KEY);
            self.links.checked = Some(Instant::now());
        }
        let mut here = self.links.opener == Opener::Here;
        let tip = "A click on a seed link, on a website for example, opens that world here.";
        let pressed = toggle(ui, &mut here, "Open mcseedr:// links with this copy", tip).clicked();
        if let Opener::Elsewhere(path) = &self.links.opener {
            let what = match path.exists() {
                true => "Links open another copy now",
                false => "Links lead to a copy that is gone",
            };
            note(ui, format!("{what}: {}", path.display()));
        }
        if pressed {
            let changed = if here { register(KEY) } else { forget(KEY) };
            if let Err(error) = changed {
                self.shell
                    .warn(format!("Windows did not take the change: {error}"));
            }
            self.links.checked = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lab(name: &str) -> PathBuf {
        let folder = format!("mcseedr-links-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    fn words(line: &[&str]) -> Option<String> {
        asked(line.iter().map(OsString::from))
    }

    #[test]
    fn only_a_link_or_a_seed_on_the_command_line_counts() {
        assert_eq!(words(&[]), None);
        assert_eq!(words(&["--veloapp-install", "0.1.0"]), None);
        assert_eq!(words(&["C:\\worlds\\level.dat"]), None);
        let link = "mcseedr://seed/5?x=1&z=2";
        assert_eq!(words(&[link]).as_deref(), Some(link));
        let joined = words(&[link, "--export", "C:\\"]).unwrap();
        assert!(SeedLink::parse(&joined).is_err());
        let long = words(&[&format!("mcseedr://seed/{}", "1".repeat(9000))]).unwrap();
        assert_eq!(
            SeedLink::parse(&long),
            Err(mcseedr_core::LinkError::TooLong)
        );
        let flags = words(&[
            "--seed", "-9", "--x", "10", "--z", "-20", "--dim", "end", "--v", "1.20.1",
        ]);
        let (link, notices) = SeedLink::parse(&flags.unwrap()).unwrap();
        assert_eq!(
            link.to_string(),
            "mcseedr://seed/-9?x=10&z=-20&dim=end&v=1.20.1"
        );
        assert!(notices.is_empty());
        for odd in [
            &["--seed"][..],
            &["--seed", ""],
            &["--seed", "dasboot"],
            &["--seed", "1 2"],
        ] {
            assert!(SeedLink::parse(&words(odd).unwrap()).is_err(), "{odd:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn broken_unicode_on_the_command_line_is_refused() {
        use std::os::windows::ffi::OsStringExt;
        let mut wide: Vec<u16> = "mcseedr://seed/1".encode_utf16().collect();
        wide.push(0xd800);
        let link = asked([OsString::from_wide(&wide)].into_iter()).unwrap();
        assert!(SeedLink::parse(&link).is_err());
    }

    #[test]
    fn a_second_start_hands_its_link_to_the_open_window() {
        let folder = lab("two");
        let first = enter(&folder, None).unwrap();
        assert!(first.is_some());
        assert!(enter(&folder, None).unwrap().is_none());
        let ctx = egui::Context::default();
        let links = Links::listen(&ctx, folder.clone(), None, first);
        for text in ["mcseedr://seed/1", "mcseedr://seed/2 \u{fc}\""] {
            assert!(enter(&folder, Some(text)).is_none());
            let inbox = links.inbox.as_ref().unwrap();
            assert_eq!(inbox.recv_timeout(PATIENCE).as_deref(), Ok(text));
        }
        std::fs::write(folder.join("broken.link"), [0xff, 0x00]).unwrap();
        assert!(enter(&folder, Some("mcseedr://seed/3")).is_none());
        let inbox = links.inbox.as_ref().unwrap();
        assert_eq!(
            inbox.recv_timeout(PATIENCE).as_deref(),
            Ok("mcseedr://seed/3")
        );
    }

    #[test]
    fn a_link_is_never_lost_when_the_other_window_closes() {
        let folder = lab("gone");
        let first = enter(&folder, None).unwrap();
        let closing = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            drop(first);
        });
        let ours = enter(&folder, Some("mcseedr://seed/4")).expect("nobody took the link");
        assert!(ours.is_some());
        closing.join().unwrap();
        assert!(delivered(&folder).is_empty());
        let note = folder.join("1.link");
        write_whole(&note, &"mcseedr://seed/5").unwrap();
        let old = SystemTime::now() - PATIENCE * 3;
        File::options()
            .write(true)
            .open(&note)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert!(delivered(&folder).is_empty());
        assert!(!note.exists());
    }

    #[cfg(windows)]
    #[test]
    fn registration_can_be_made_seen_and_taken_back() {
        let key = format!(r"Software\Classes\mcseedr-test-{}", std::process::id());
        assert_eq!(opener(&key), Opener::Nobody);
        register(&key).unwrap();
        assert_eq!(opener(&key), Opener::Here);
        let root = windows_registry::CURRENT_USER;
        let scheme = root.open(&key).unwrap();
        assert_eq!(scheme.get_string("URL Protocol").unwrap(), "");
        let command = root.create(format!(r"{key}\shell\open\command")).unwrap();
        let exe = std::env::current_exe().unwrap();
        let written = command.get_string("").unwrap();
        assert_eq!(written, format!("\"{}\" \"%1\"", exe.display()));
        command
            .set_string("", "\"C:\\gone\\mcseedr-ui.exe\" \"%1\"")
            .unwrap();
        let gone = PathBuf::from("C:\\gone\\mcseedr-ui.exe");
        assert_eq!(opener(&key), Opener::Elsewhere(gone));
        forget(&key).unwrap();
        assert_eq!(opener(&key), Opener::Nobody);
    }

    fn app(ctx: &egui::Context) -> McseedrApp {
        let mut app = McseedrApp::new(ctx, UiSettings::default());
        app.tour = Some(tour::Tour::still());
        app.started = true;
        app
    }

    #[test]
    fn a_link_opens_its_world_and_nothing_else() {
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        let prefs = app.prefs.clone();
        assert!(app.follow_link("mcseedr://seed/-77?x=100&z=-200&dim=nether&v=1.16.5", &ctx));
        assert_eq!(
            (app.loaded_seed.as_str(), app.version_key.as_str()),
            ("-77", "1.16")
        );
        assert_eq!(
            (app.edition, app.dimension),
            (Edition::Java, Dimension::Nether)
        );
        assert_eq!(
            [app.rig.goal().at[0], app.rig.goal().at[2]],
            [100.5, -199.5]
        );
        assert_eq!(app.chart.goal.center, [100.5, -199.5]);
        assert_eq!(app.recent[0].seed, "-77");
        assert!(app.prefs == prefs);
        assert!(!app.download.busy());
        for bad in [
            "mcseedr://open/1",
            "mcseedr://seed/x",
            "mcseedr://seed/1?u=http://a.b",
        ] {
            assert!(!app.follow_link(bad, &ctx));
            assert_eq!(app.loaded_seed, "-77");
        }
        let world = SavedSeed {
            name: "Home".to_string(),
            seed: "5".to_string(),
            edition: Edition::Java,
            version: "1.8.9".to_string(),
            dimension: Dimension::Overworld,
            position: None,
        };
        app.saves.open = Some(Opened::at("C:/worlds/Home", world));
        assert!(app.follow_link("mcseedr://seed/5?x=1&z=1&dim=end&v=1.8.9", &ctx));
        assert!(app.saves.open.is_none() && !app.saves.busy());
        assert_eq!(app.dimension, Dimension::Overworld);
        assert!(app.landing == Landing::Spawn);
    }

    #[test]
    fn a_copied_link_opens_the_same_world() {
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        for entry in for_edition(Edition::Java) {
            for (index, seed) in ["dasboot", "-1", "9223372036854775807"].iter().enumerate() {
                let world = SavedSeed {
                    name: "Home".to_string(),
                    seed: seed.to_string(),
                    edition: Edition::Java,
                    version: entry.id.to_string(),
                    dimension: Dimension::ALL[index],
                    position: Some([-12.5, 70.0, 40_000_000.0]),
                };
                let text = link_to(&world).unwrap();
                let (link, notices) = SeedLink::parse(&text).unwrap();
                assert!(notices.is_empty(), "{text}");
                let number = Seed::parse(Edition::Java, seed).unwrap().signed();
                assert_eq!((link.seed, link.version), (number, entry.id));
                assert_eq!(link.at, Some([-13, 30_000_000]));
                assert_eq!(link.dimension, world.dimension);
                assert_eq!(link.to_string(), text);
            }
        }
        let bedrock = for_edition(Edition::Bedrock).next().unwrap();
        app.edition = Edition::Bedrock;
        app.version_key = bedrock.id.to_string();
        app.loaded_seed = "1".to_string();
        assert!(app.link_here().is_none());
    }
}
