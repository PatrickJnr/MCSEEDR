use super::*;

const PACK: &str = "GrimTech.MCSEEDR";
const PROGRAM: &str = "mcseedr-ui.exe";
const UPDATER: &str = "Update.exe";
const NEST: &str = "mcseedr-setup-";
const SHARING_VIOLATION: i32 = 32;
static PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.bin"));

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Choices {
    pub telemetry: bool,
    pub discord: PresenceMode,
}

#[derive(Debug)]
pub(super) struct Trouble {
    pub text: String,
    pub log: Option<PathBuf>,
}

impl Trouble {
    fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            log: None,
        }
    }
}

pub(super) fn version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap()
}

pub(super) fn folder() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").filter(|path| !path.is_empty())?;
    Some(PathBuf::from(local).join(PACK))
}

pub(super) fn installed(folder: &Path) -> Option<Version> {
    let about = std::fs::read_to_string(folder.join("current/sq.version")).ok()?;
    let (_, rest) = about.split_once("<version>")?;
    Version::parse(rest.split_once("</version>")?.0.trim()).ok()
}

pub(super) fn is_open(folder: &Path) -> bool {
    std::fs::OpenOptions::new()
        .write(true)
        .open(folder.join("current").join(PROGRAM))
        .is_err_and(|error| error.raw_os_error() == Some(SHARING_VIOLATION))
}

pub(super) fn open_app(folder: &Path) -> std::io::Result<()> {
    let current = folder.join("current");
    Command::new(current.join(PROGRAM))
        .current_dir(&current)
        .spawn()
        .map(|_| ())
}

pub(super) fn only_uninstalls() -> bool {
    PAYLOAD.is_empty()
}

fn nest() -> std::io::Result<PathBuf> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let name = format!("{NEST}{}-{}", std::process::id(), now.as_nanos());
    let nest = std::env::temp_dir().join(name);
    std::fs::create_dir(&nest).map(|()| nest)
}

fn unpack() -> Result<(PathBuf, PathBuf), Trouble> {
    if PAYLOAD.is_empty() {
        return Err(Trouble::new("This build of the setup carries no program."));
    }
    let failed = |error| Trouble::new(format!("The files could not be unpacked: {error}"));
    let nest = nest().map_err(failed)?;
    let program = nest.join("MCSEEDR-setup.exe");
    std::fs::write(&program, PAYLOAD).map_err(|error| {
        clear(&nest);
        failed(error)
    })?;
    Ok((nest, program))
}

fn clear(path: &Path) {
    for _ in 0..20 {
        let gone = match path.is_dir() {
            true => std::fs::remove_dir_all(path),
            false => std::fs::remove_file(path),
        };
        if gone.is_ok() || !path.exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub(super) fn install(folder: &Path) -> Result<(), Trouble> {
    let (nest, program) = unpack()?;
    let log = nest.join("setup.log");
    let ended = Command::new(&program)
        .args(["--silent", "--log"])
        .arg(&log)
        .arg("--installto")
        .arg(folder)
        .status();
    let trouble = match ended {
        Ok(status) if status.success() && installed(folder) == Some(version()) => {
            #[cfg(windows)]
            uninstall::claim();
            clear(&nest);
            return Ok(());
        }
        Ok(_) => "MCSEEDR could not be installed. What was there before is kept.".to_string(),
        Err(error) => format!("Windows did not start the installer: {error}"),
    };
    clear(&program);
    let log = log.is_file().then_some(log);
    if log.is_none() {
        clear(&nest);
    }
    Err(Trouble { text: trouble, log })
}

pub(super) fn hand_over(words: impl Iterator<Item = OsString>) -> i32 {
    let Ok((nest, program)) = unpack() else {
        return 1;
    };
    let ended = Command::new(&program).args(words).status();
    #[cfg(windows)]
    uninstall::claim();
    clear(&nest);
    ended.ok().and_then(|status| status.code()).unwrap_or(1)
}

pub(super) fn uninstall(folder: &Path) -> Result<(), Trouble> {
    let nest = nest()
        .map_err(|error| Trouble::new(format!("No folder could be made for the log: {error}")))?;
    let log = nest.join("uninstall.log");
    let ended = Command::new(folder.join(UPDATER))
        .args(["--uninstall", "--silent", "--log"])
        .arg(&log)
        .current_dir(std::env::temp_dir())
        .status();
    let text = match ended {
        Ok(_) if !folder.join("current").join(PROGRAM).exists() => {
            clear(&nest);
            return Ok(());
        }
        Ok(_) => "MCSEEDR could not be removed completely.".to_string(),
        Err(error) => format!(
            "Windows did not start the program that removes MCSEEDR: {error}. Run the setup of MCSEEDR once more to repair it, then uninstall."
        ),
    };
    let log = log.is_file().then_some(log);
    if log.is_none() {
        clear(&nest);
    }
    Err(Trouble { text, log })
}

pub(super) fn uninstall_plainly(folder: &Path) -> i32 {
    let ended = Command::new(folder.join(UPDATER))
        .arg("--uninstall")
        .status();
    ended.ok().and_then(|status| status.code()).unwrap_or(1)
}

pub(super) fn around(program: &Path) -> Option<PathBuf> {
    let current = program.parent().filter(|path| path.ends_with("current"))?;
    let root = current.parent()?;
    let owned = root.join(UPDATER).is_file() && !root.join(".portable").exists();
    owned.then(|| root.to_path_buf())
}

pub(super) fn step_aside(program: &Path, root: &Path) -> std::io::Result<()> {
    let nest = nest()?;
    let copy = nest.join("MCSEEDR-uninstall.exe");
    std::fs::copy(program, &copy)
        .and_then(|_| {
            Command::new(&copy)
                .arg(root)
                .current_dir(std::env::temp_dir())
                .spawn()
        })
        .map(|_| ())
        .inspect_err(|_| clear(&nest))
}

fn own_nest(program: &Path) -> Option<&Path> {
    let nest = program.parent()?;
    let named = nest.file_name()?.to_str()?.starts_with(NEST);
    let real = |path: &Path| path.canonicalize().ok();
    let inside = real(nest.parent()?)? == real(&std::env::temp_dir())?;
    (named && inside).then_some(nest)
}

#[cfg(windows)]
pub(super) fn tidy(program: &Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if let Some(nest) = own_nest(program) {
        let _ = Command::new("cmd.exe")
            .raw_arg(r#"/D /V:OFF /C choice /C Y /N /D Y /T 2 >nul & rmdir /S /Q "%MCSEEDR_NEST%""#)
            .env("MCSEEDR_NEST", nest)
            .current_dir(std::env::temp_dir())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

pub(super) fn settings_path() -> PathBuf {
    default_user_dir().join("ui-settings.json")
}

pub(super) fn settings(path: &Path) -> Map<String, Value> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub(super) fn setting<T: DeserializeOwned + Default>(from: &Map<String, Value>, name: &str) -> T {
    from.get(name)
        .and_then(|value| T::deserialize(value).ok())
        .unwrap_or_default()
}

pub(super) fn choices(from: &Map<String, Value>) -> Choices {
    Choices {
        telemetry: setting(from, "telemetry"),
        discord: setting(from, "discord"),
    }
}

pub(super) fn keep(path: &Path, wanted: Choices) -> std::io::Result<()> {
    let mut all = settings(path);
    let before = choices(&all);
    if before == wanted {
        return Ok(());
    }
    if wanted.telemetry && !before.telemetry {
        all.insert("telemetry_seeds".into(), false.into());
    }
    all.insert("telemetry".into(), wanted.telemetry.into());
    all.insert("discord".into(), serde_json::to_value(wanted.discord)?);
    write_text(path, &serde_json::to_string_pretty(&all)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lab(name: &str) -> PathBuf {
        let lab = std::env::temp_dir().join(format!("mcseedr-setup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&lab);
        std::fs::create_dir_all(&lab).unwrap();
        lab
    }

    #[test]
    fn choices_touch_nothing_else() {
        let lab = lab("choices");
        let path = lab.join("user/ui-settings.json");
        let off = Choices {
            telemetry: false,
            discord: PresenceMode::Off,
        };
        assert_eq!(choices(&settings(&path)), off);
        keep(&path, off).unwrap();
        assert!(!path.exists());

        let on = Choices {
            telemetry: true,
            discord: PresenceMode::HideSeed,
        };
        keep(&path, on).unwrap();
        assert_eq!(choices(&settings(&path)), on);
        assert!(!setting::<bool>(&settings(&path), "telemetry_seeds"));

        let old = r#"{"theme":"Nether","telemetry_seeds":true,"later":[1,2],"fov":71.5}"#;
        std::fs::write(&path, old).unwrap();
        keep(&path, on).unwrap();
        let now = settings(&path);
        assert_eq!(choices(&now), on);
        assert!(!setting::<bool>(&now, "telemetry_seeds"));
        assert_eq!(setting::<Theme>(&now, "theme"), Theme::Nether);
        assert_eq!(now["later"], serde_json::json!([1, 2]));
        assert_eq!(now["fov"], serde_json::json!(71.5));
        std::fs::remove_dir_all(lab).unwrap();
    }

    #[test]
    fn an_installed_version_is_recognised() {
        let lab = lab("version");
        assert_eq!(installed(&lab), None);
        std::fs::create_dir(lab.join("current")).unwrap();
        let about = lab.join("current/sq.version");
        std::fs::write(&about, "<id>GrimTech.MCSEEDR</id><version>0.12.3</version>").unwrap();
        assert_eq!(installed(&lab), Some(Version::new(0, 12, 3)));
        std::fs::write(&about, "<version>soon</version>").unwrap();
        assert_eq!(installed(&lab), None);
        assert!(!is_open(&lab));
        std::fs::remove_dir_all(lab).unwrap();
    }

    #[test]
    fn only_an_installed_copy_is_uninstalled() {
        let root = lab("around");
        let program = root.join("current/uninstall.exe");
        assert_eq!(around(&program), None);
        std::fs::write(root.join(UPDATER), "").unwrap();
        assert_eq!(around(&program), Some(root.clone()));
        assert_eq!(around(&root.join("uninstall.exe")), None);
        std::fs::write(root.join(".portable"), "").unwrap();
        assert_eq!(around(&program), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_a_folder_of_its_own_is_cleared_away() {
        let nest = nest().unwrap();
        assert_eq!(own_nest(&nest.join("a.exe")), Some(nest.as_path()));
        let deeper = nest.join(format!("{NEST}1"));
        std::fs::create_dir(&deeper).unwrap();
        assert_eq!(own_nest(&deeper.join("a.exe")), None);
        assert_eq!(own_nest(&std::env::temp_dir().join("a.exe")), None);
        std::fs::remove_dir_all(nest).unwrap();
    }

    #[test]
    fn an_uninstall_that_cannot_start_says_so() {
        let root = lab("gone");
        let trouble = uninstall(&root).unwrap_err();
        assert!(trouble.text.contains("did not start") && trouble.log.is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_setup_without_a_program_says_so() {
        if PAYLOAD.is_empty() {
            let lab = lab("empty");
            let trouble = install(&lab).unwrap_err();
            assert!(trouble.text.contains("carries no program") && trouble.log.is_none());
            std::fs::remove_dir_all(lab).unwrap();
        }
    }
}
