use crate::paths::default_cache_dir;
use std::env;
use std::fs;
use std::ops::AddAssign;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheSize {
    pub files: u64,
    pub bytes: u64,
}

impl AddAssign for CacheSize {
    fn add_assign(&mut self, other: Self) {
        self.files += other.files;
        self.bytes += other.bytes;
    }
}

#[derive(Clone, Debug)]
pub struct CacheEntry {
    pub id: &'static str,
    pub label: &'static str,
    pub note: &'static str,
    pub clearable: bool,
    pub path: PathBuf,
    pub size: CacheSize,
    pub age_secs: Option<u64>,
}

struct Category {
    id: &'static str,
    label: &'static str,
    note: &'static str,
    clearable: bool,
}

const CATEGORIES: [Category; 7] = [
    Category {
        id: "chunk-cache",
        label: "World cache",
        note: "Generated chunks and structure results. Made again on the next load.",
        clearable: true,
    },
    Category {
        id: "player-skins",
        label: "Player skins",
        note: "Skins and capes downloaded from Mojang. Downloaded again when needed.",
        clearable: true,
    },
    Category {
        id: "version-cache",
        label: "Opened versions",
        note: "Files unpacked from the game jars. Made again when a version opens.",
        clearable: true,
    },
    Category {
        id: "mappings",
        label: "Mappings",
        note: "Official name mappings for versions before 26.1. Downloaded again when needed.",
        clearable: true,
    },
    Category {
        id: "jars",
        label: "Game jars",
        note: "Official client and server jars. Without them the viewer has to download them again.",
        clearable: true,
    },
    Category {
        id: "exports",
        label: "Exports and screenshots",
        note: "Your pictures and exported files. Never cleared.",
        clearable: false,
    },
    Category {
        id: "saved-data",
        label: "Saved seeds and settings",
        note: "Your saved seeds, places and settings. Never cleared.",
        clearable: false,
    },
];

pub fn default_app_dir() -> PathBuf {
    if let Some(value) = env::var_os("MCSEEDR_USER_DIR")
        && !value.is_empty()
    {
        return PathBuf::from(value);
    }
    if cfg!(target_os = "windows")
        && let Some(local) = env::var_os("LOCALAPPDATA")
    {
        return PathBuf::from(local).join("MCSEEDR");
    }
    let cache = default_cache_dir();
    cache
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| cache.clone())
}

pub fn default_jars_dir() -> PathBuf {
    if let Some(value) = env::var_os("MCSEEDR_JARS_DIR")
        && !value.is_empty()
    {
        return PathBuf::from(value);
    }
    default_app_dir().join("jars")
}

pub fn default_mappings_dir() -> PathBuf {
    default_app_dir().join("mappings")
}

pub fn exports_dir() -> PathBuf {
    env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(|home| PathBuf::from(home).join("Pictures").join("MCSEEDR"))
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

fn measure(path: &Path) -> (CacheSize, Option<SystemTime>) {
    let Ok(metadata) = fs::metadata(path) else {
        return Default::default();
    };
    if metadata.is_file() {
        let size = CacheSize {
            files: 1,
            bytes: metadata.len(),
        };
        return (size, metadata.modified().ok());
    }
    measure_all(entries(path))
}

fn measure_all(paths: impl IntoIterator<Item = PathBuf>) -> (CacheSize, Option<SystemTime>) {
    let mut total = CacheSize::default();
    let mut newest = None;
    for path in paths {
        let (size, modified) = measure(&path);
        total += size;
        newest = newest.max(modified);
    }
    (total, newest)
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect()
}

fn home(id: &str, cache_dir: &Path) -> PathBuf {
    match id {
        "version-cache" => cache_dir.to_path_buf(),
        "jars" => default_jars_dir(),
        "mappings" => default_mappings_dir(),
        "exports" => exports_dir(),
        "saved-data" => default_app_dir(),
        _ => cache_dir.join(id),
    }
}

fn contents(id: &str, home: &Path) -> Vec<PathBuf> {
    let named = |keep: fn(&str) -> bool| {
        entries(home).into_iter().filter(move |path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(keep)
        })
    };
    match id {
        "version-cache" => named(|name| {
            name.starts_with(|first: char| first.is_ascii_digit())
                || name.starts_with("b1.")
                || name.starts_with("java-")
        })
        .filter(|path| path.is_dir())
        .collect(),
        "saved-data" => named(|name| name.starts_with("saved-seeds") || name.ends_with(".json"))
            .filter(|path| path.is_file())
            .collect(),
        _ => vec![home.to_path_buf()],
    }
}

pub fn report(cache_dir: &Path) -> Vec<CacheEntry> {
    CATEGORIES
        .iter()
        .map(|category| {
            let path = home(category.id, cache_dir);
            let (size, newest) = measure_all(contents(category.id, &path));
            CacheEntry {
                id: category.id,
                label: category.label,
                note: category.note,
                clearable: category.clearable,
                path,
                size,
                age_secs: newest.map(|time| time.elapsed().unwrap_or_default().as_secs()),
            }
        })
        .collect()
}

pub fn clear(category: &str, custom_dir: Option<&Path>) -> Result<CacheSize, String> {
    let chosen = category.trim().to_ascii_lowercase();
    let categories: Vec<&Category> = match chosen.as_str() {
        "safe" | "default" => vec![&CATEGORIES[0]],
        "all" => CATEGORIES.iter().filter(|item| item.clearable).collect(),
        id => CATEGORIES.iter().filter(|item| item.id == id).collect(),
    };
    if categories.is_empty() {
        let known: Vec<&str> = CATEGORIES
            .iter()
            .filter(|item| item.clearable)
            .map(|item| item.id)
            .collect();
        return Err(format!(
            "unknown cache category {chosen}; use safe, all, {}",
            known.join(", ")
        ));
    }
    let cache_dir = custom_dir.map_or_else(default_cache_dir, Path::to_path_buf);
    let mut folders = Vec::new();
    for item in categories {
        if !item.clearable {
            return Err(format!("{} is protected and is never cleared", item.id));
        }
        let home = home(item.id, &cache_dir);
        if matches!(item.id, "jars" | "mappings") {
            if custom_dir.is_some() {
                return Err(format!(
                    "{} is not inside the cache folder you gave; clear it without a cache folder",
                    item.id
                ));
            }
            if home.exists() && !is_inside(&home, &default_app_dir()) {
                return Err(format!(
                    "{} is outside the MCSEEDR folder, so it is not cleared",
                    home.display()
                ));
            }
        }
        folders.extend(contents(item.id, &home));
    }
    let mut total = CacheSize::default();
    for folder in folders {
        total += remove_folder(&folder);
    }
    Ok(total)
}

fn is_inside(path: &Path, folder: &Path) -> bool {
    match (fs::canonicalize(path), fs::canonicalize(folder)) {
        (Ok(path), Ok(folder)) => path != folder && path.starts_with(folder),
        _ => false,
    }
}

fn is_safe_to_remove(path: &Path) -> bool {
    let named = path
        .components()
        .filter(|part| matches!(part, Component::Normal(_)))
        .count();
    let precious = ["USERPROFILE", "HOME", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(env::var_os)
        .map(PathBuf::from)
        .chain([env::temp_dir()])
        .any(|folder| folder.starts_with(path));
    let current = env::current_dir().is_ok_and(|folder| folder.starts_with(path));
    named > 0 && !precious && !current
}

pub fn remove_folder(path: &Path) -> CacheSize {
    if !path.is_dir() || !is_safe_to_remove(path) {
        return CacheSize::default();
    }
    let (before, _) = measure(path);
    let _ = fs::remove_dir_all(path);
    let (left, _) = measure(path);
    CacheSize {
        files: before.files.saturating_sub(left.files),
        bytes: before.bytes.saturating_sub(left.bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache_with_files(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("mcseedr-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for (path, bytes) in [
            ("chunk-cache/ab/one.mcc", 5),
            ("chunk-cache/two.msc", 6),
            ("player-skins/steve.png", 7),
            ("26.3/server.jar", 3),
            ("something-else/keep.bin", 9),
        ] {
            let path = dir.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, vec![1u8; bytes]).unwrap();
        }
        dir
    }

    fn size_of(dir: &Path, id: &str) -> (u64, u64) {
        let report = report(dir);
        let entry = report.iter().find(|entry| entry.id == id).unwrap();
        (entry.size.files, entry.size.bytes)
    }

    #[test]
    fn protected_and_unknown_categories_are_never_cleared() {
        for id in ["saved-data", "exports", "not-a-category", ""] {
            assert!(clear(id, None).is_err(), "{id}");
        }
    }

    #[test]
    fn report_measures_the_given_folder() {
        let dir = cache_with_files("cache-report");
        assert_eq!(size_of(&dir, "chunk-cache"), (2, 11));
        assert_eq!(size_of(&dir, "player-skins"), (1, 7));
        assert_eq!(size_of(&dir, "version-cache"), (1, 3));
        assert!(report(&dir)[0].age_secs.is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clearing_touches_only_the_chosen_category() {
        let dir = cache_with_files("cache-clear");
        for id in ["jars", "mappings", "all"] {
            assert!(clear(id, Some(&dir)).is_err(), "{id}");
        }
        assert_eq!(size_of(&dir, "chunk-cache"), (2, 11));
        let cleared = clear("safe", Some(&dir)).unwrap();
        assert_eq!((cleared.files, cleared.bytes), (2, 11));
        assert!(!dir.join("chunk-cache").exists());
        clear("version-cache", Some(&dir)).unwrap();
        assert!(!dir.join("26.3").exists());
        assert!(dir.join("something-else/keep.bin").exists());
        assert_eq!(size_of(&dir, "player-skins"), (1, 7));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn important_folders_are_never_removed() {
        let current = env::current_dir().unwrap();
        for folder in [
            env::temp_dir(),
            current.clone(),
            current.parent().unwrap().to_path_buf(),
            current.ancestors().last().unwrap().to_path_buf(),
        ] {
            assert!(!is_safe_to_remove(&folder), "{}", folder.display());
        }
        assert!(is_safe_to_remove(&env::temp_dir().join("mcseedr-any")));
    }
}
