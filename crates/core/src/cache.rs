use crate::paths::default_cache_dir;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct CacheCategoryStat {
    pub id: &'static str,
    pub label: &'static str,
    pub path: PathBuf,
    pub files: u64,
    pub bytes: u64,
    pub clearable: bool,
    pub protected: bool,
    pub note: &'static str,
}

#[derive(Clone, Debug, Default)]
pub struct CacheReport {
    pub categories: Vec<CacheCategoryStat>,
    pub total_files: u64,
    pub total_bytes: u64,
    pub safe_bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct CacheCleanup {
    pub files: u64,
    pub bytes: u64,
}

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

pub fn autoplay_temp_dir() -> PathBuf {
    env::temp_dir().join("mcseedr-autoplay-user")
}

pub fn exports_dir() -> PathBuf {
    env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(|home| PathBuf::from(home).join("Pictures").join("MCSEEDR"))
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

fn directory_stat(path: &Path) -> (u64, u64) {
    let mut files = 0u64;
    let mut bytes = 0u64;
    let Ok(entries) = fs::read_dir(path) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.is_dir() {
            let (nested_files, nested_bytes) = directory_stat(&entry.path());
            files = files.saturating_add(nested_files);
            bytes = bytes.saturating_add(nested_bytes);
        } else if metadata.is_file() {
            files = files.saturating_add(1);
            bytes = bytes.saturating_add(metadata.len());
        }
    }
    (files, bytes)
}

fn is_safe_clean_root(path: &Path) -> bool {
    if path.parent().is_none() || path.as_os_str().is_empty() {
        return false;
    }
    if path == env::temp_dir() {
        return false;
    }
    if let Some(home) = env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
        && path == home
    {
        return false;
    }
    if let Ok(cwd) = env::current_dir()
        && (path == cwd || cwd.starts_with(path))
    {
        return false;
    }
    if let Some(local) = env::var_os("LOCALAPPDATA")
        && path == Path::new(&local)
    {
        return false;
    }
    if cfg!(target_os = "windows") {
        let mut components = path.components();
        if let (Some(std::path::Component::Prefix(_)), Some(std::path::Component::RootDir), None) =
            (components.next(), components.next(), components.next())
        {
            return false;
        }
    }
    true
}

fn clean_directory(path: &Path) -> CacheCleanup {
    if !is_safe_clean_root(path) {
        return CacheCleanup::default();
    }
    let (files, bytes) = directory_stat(path);
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    }
    CacheCleanup { files, bytes }
}

pub fn report() -> CacheReport {
    report_with_cache_dir(&default_cache_dir())
}

pub fn report_with_cache_dir(cache_dir: &Path) -> CacheReport {
    let cache_dir = cache_dir.to_path_buf();
    let app_dir = default_app_dir();
    let jars_dir = default_jars_dir();
    let mappings_dir = default_mappings_dir();
    let autoplay_dir = autoplay_temp_dir();
    let exports_dir = exports_dir();
    let (saved_files, saved_bytes) = fs::read_dir(&app_dir)
        .map(|entries| {
            let mut files = 0u64;
            let mut bytes = 0u64;
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                if (name.starts_with("saved-seeds") || name.ends_with(".json"))
                    && let Ok(metadata) = entry.metadata()
                {
                    files += 1;
                    bytes += metadata.len();
                }
            }
            (files, bytes)
        })
        .unwrap_or((0, 0));
    let mut categories = Vec::new();
    let add = |categories: &mut Vec<CacheCategoryStat>,
               id: &'static str,
               label: &'static str,
               path: PathBuf,
               clearable: bool,
               protected: bool,
               note: &'static str| {
        let (files, bytes) = directory_stat(&path);
        categories.push(CacheCategoryStat {
            id,
            label,
            path,
            files,
            bytes,
            clearable,
            protected,
            note,
        });
    };
    add(
        &mut categories,
        "chunk-cache",
        "Chunk cache",
        cache_dir.join("chunk-cache"),
        true,
        false,
        "Generated chunk and structure cache. Old revisions prune on start.",
    );
    add(
        &mut categories,
        "mesh-cache",
        "Mesh cache",
        cache_dir.join("mesh-cache"),
        true,
        false,
        "Cached near chunk meshes. Old revisions prune on start.",
    );
    add(
        &mut categories,
        "player-skins",
        "Player skins",
        cache_dir.join("player-skins"),
        true,
        false,
        "Downloaded Mojang player skins and capes. Never bundled; safe to download again.",
    );
    let (version_files, version_bytes) = fs::read_dir(&cache_dir)
        .map(|entries| {
            let mut files = 0u64;
            let mut bytes = 0u64;
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name == "chunk-cache"
                    || name == "mesh-cache"
                    || name == "player-skins"
                    || !entry.path().is_dir()
                {
                    continue;
                }
                let (nested_files, nested_bytes) = directory_stat(&entry.path());
                files += nested_files;
                bytes += nested_bytes;
            }
            (files, bytes)
        })
        .unwrap_or((0, 0));
    categories.push(CacheCategoryStat {
        id: "version-cache",
        label: "Opened-version cache",
        path: cache_dir.clone(),
        files: version_files,
        bytes: version_bytes,
        clearable: true,
        protected: false,
        note: "Server and client jars copied when a version opens. Clear only with the explicit category.",
    });
    add(
        &mut categories,
        "jars",
        "Downloaded jars",
        jars_dir,
        true,
        false,
        "Official client and server jars used by the viewer. Kept unless explicitly cleared.",
    );
    add(
        &mut categories,
        "mappings",
        "Mappings",
        mappings_dir,
        true,
        false,
        "Pre-26 client mappings used by model extraction. Kept unless explicitly cleared.",
    );
    add(
        &mut categories,
        "autoplay-temp",
        "Autoplay temp",
        autoplay_dir,
        true,
        false,
        "Temporary saved seeds and scratch files from autoplay runs. Removed when a run ends.",
    );
    add(
        &mut categories,
        "exports",
        "Exports and screenshots",
        exports_dir,
        false,
        true,
        "Your PNG exports, saved-seed exports and screenshots. Never cleared by cache tools.",
    );
    categories.push(CacheCategoryStat {
        id: "saved-data",
        label: "Saved seeds and settings",
        path: app_dir,
        files: saved_files,
        bytes: saved_bytes,
        clearable: false,
        protected: true,
        note: "Your saved seeds and settings. Never cleared by cache tools.",
    });
    let total_files = categories.iter().map(|item| item.files).sum();
    let total_bytes = categories.iter().map(|item| item.bytes).sum();
    let safe_bytes = categories
        .iter()
        .filter(|item| {
            item.id == "chunk-cache" || item.id == "mesh-cache" || item.id == "autoplay-temp"
        })
        .map(|item| item.bytes)
        .sum();
    CacheReport {
        categories,
        total_files,
        total_bytes,
        safe_bytes,
    }
}

pub fn clean_autoplay_temp() -> CacheCleanup {
    clean_directory(&autoplay_temp_dir())
}

fn looks_like_version_cache(name: &str) -> bool {
    let first = name.chars().next().unwrap_or_default();
    first.is_ascii_digit() || name.starts_with("b1.") || name.starts_with("java-")
}

fn clean_version_cache(cache_dir: &Path) -> CacheCleanup {
    let mut total = CacheCleanup::default();
    if !is_safe_clean_root(cache_dir) {
        return total;
    }
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return total;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !looks_like_version_cache(&name) || !entry.path().is_dir() {
            continue;
        }
        let cleaned = clean_directory(&entry.path());
        total.files += cleaned.files;
        total.bytes += cleaned.bytes;
    }
    total
}

pub fn clear_safe_in(cache_dir: &Path) -> CacheCleanup {
    let mut total = clean_directory(&cache_dir.join("chunk-cache"));
    let mesh = clean_directory(&cache_dir.join("mesh-cache"));
    total.files += mesh.files;
    total.bytes += mesh.bytes;
    let autoplay = clean_autoplay_temp();
    total.files += autoplay.files;
    total.bytes += autoplay.bytes;
    total
}

pub fn clear_safe() -> Result<CacheCleanup, String> {
    Ok(clear_safe_in(&default_cache_dir()))
}

pub fn clear_cache_category_in(category: &str, cache_dir: &Path) -> Result<CacheCleanup, String> {
    let normalized = category.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "safe" | "default" => Ok(clear_safe_in(cache_dir)),
        "chunk-cache" => Ok(clean_directory(&cache_dir.join("chunk-cache"))),
        "mesh-cache" => Ok(clean_directory(&cache_dir.join("mesh-cache"))),
        "player-skins" => Ok(clean_directory(&cache_dir.join("player-skins"))),
        "version-cache" => Ok(clean_version_cache(cache_dir)),
        "jars" | "mappings" | "autoplay-temp" | "all" => Err(format!(
            "category {normalized} uses the default MCSEEDR folders and cannot be cleared with --cache-dir"
        )),
        "saved-data" | "exports" | "saved-seeds" => Err(format!(
            "category {normalized} is protected and is never cleared"
        )),
        other => Err(format!(
            "unknown cache category {other}; use safe, chunk-cache, mesh-cache, player-skins, version-cache, jars, mappings, autoplay-temp, all or stats"
        )),
    }
}

pub fn clear_category(category: &str) -> Result<CacheCleanup, String> {
    let normalized = category.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "safe" | "default" => clear_safe(),
        "chunk-cache" => Ok(clean_directory(&default_cache_dir().join("chunk-cache"))),
        "mesh-cache" => Ok(clean_directory(&default_cache_dir().join("mesh-cache"))),
        "player-skins" => Ok(clean_directory(&default_cache_dir().join("player-skins"))),
        "autoplay-temp" => Ok(clean_autoplay_temp()),
        "version-cache" => Ok(clean_version_cache(&default_cache_dir())),
        "jars" => Ok(clean_directory(&default_jars_dir())),
        "mappings" => Ok(clean_directory(&default_mappings_dir())),
        "all" => {
            let mut total = CacheCleanup::default();
            for id in [
                "chunk-cache",
                "mesh-cache",
                "player-skins",
                "autoplay-temp",
                "version-cache",
                "jars",
                "mappings",
            ] {
                let cleaned = clear_category(id)?;
                total.files += cleaned.files;
                total.bytes += cleaned.bytes;
            }
            Ok(total)
        }
        "saved-data" | "exports" | "saved-seeds" => Err(format!(
            "category {normalized} is protected and is never cleared"
        )),
        other => Err(format!(
            "unknown cache category {other}; use safe, chunk-cache, mesh-cache, player-skins, autoplay-temp, version-cache, jars, mappings, all or stats"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_lookup_and_protected_clear_are_honest() {
        assert!(clear_category("saved-data").is_err());
        assert!(clear_category("exports").is_err());
        assert!(clear_category("not-a-category").is_err());
    }

    #[test]
    fn report_uses_requested_cache_dir_for_categories() {
        let dir = env::temp_dir().join(format!("mcseedr-cache-report-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("chunk-cache")).unwrap();
        fs::create_dir_all(dir.join("mesh-cache")).unwrap();
        fs::create_dir_all(dir.join("custom-version")).unwrap();
        fs::write(dir.join("chunk-cache").join("a.bin"), [1u8; 5]).unwrap();
        fs::write(dir.join("mesh-cache").join("b.bin"), [2u8; 7]).unwrap();
        fs::write(dir.join("custom-version").join("c.bin"), [3u8; 3]).unwrap();
        let report = report_with_cache_dir(&dir);
        let chunk = report
            .categories
            .iter()
            .find(|entry| entry.id == "chunk-cache")
            .unwrap();
        assert_eq!(chunk.path, dir.join("chunk-cache"));
        assert_eq!((chunk.files, chunk.bytes), (1, 5));
        let mesh = report
            .categories
            .iter()
            .find(|entry| entry.id == "mesh-cache")
            .unwrap();
        assert_eq!(mesh.path, dir.join("mesh-cache"));
        assert_eq!((mesh.files, mesh.bytes), (1, 7));
        let version = report
            .categories
            .iter()
            .find(|entry| entry.id == "version-cache")
            .unwrap();
        assert_eq!(version.path, dir);
        assert_eq!((version.files, version.bytes), (1, 3));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn directory_stat_counts_nested_files() {
        let dir = env::temp_dir().join(format!("mcseedr-cache-stat-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("nested")).unwrap();
        fs::write(dir.join("a.bin"), [1u8; 10]).unwrap();
        fs::write(dir.join("nested").join("b.bin"), [2u8; 20]).unwrap();
        assert_eq!(directory_stat(&dir), (2, 30));
        let cleaned = clean_directory(&dir);
        assert_eq!(cleaned.files, 2);
        assert_eq!(cleaned.bytes, 30);
        assert!(!dir.exists());
    }
}
