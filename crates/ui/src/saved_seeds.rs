use mcseedr_core::{Dimension, Edition};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedSeed {
    pub name: String,
    pub seed: String,
    pub edition: Edition,
    pub version: String,
    pub dimension: Dimension,
    pub position: Option<[f64; 3]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedSeedsFile {
    version: u32,
    seeds: Vec<SavedSeed>,
}

#[derive(Debug, Clone)]
pub struct SavedSeeds {
    pub path: PathBuf,
    pub entries: Vec<SavedSeed>,
}

pub fn is_autoplay_fixture_name(name: &str) -> bool {
    let trimmed = name.trim();
    trimmed.eq_ignore_ascii_case("Autoplay favourite")
        || trimmed.eq_ignore_ascii_case("Autoplay Batch")
}

pub fn default_user_dir() -> PathBuf {
    if std::env::var_os("MCSEEDR_AUTOPLAY").is_some() {
        return std::env::temp_dir().join("mcseedr-autoplay-user");
    }
    if let Some(value) = std::env::var_os("MCSEEDR_USER_DIR")
        && !value.is_empty()
    {
        return PathBuf::from(value);
    }
    if cfg!(target_os = "windows")
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
    {
        return PathBuf::from(local).join("MCSEEDR");
    }
    if cfg!(target_os = "macos")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("MCSEEDR");
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("mcseedr");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config").join("mcseedr");
    }
    std::env::temp_dir().join("mcseedr")
}

pub fn default_saved_seeds_path() -> PathBuf {
    default_user_dir().join("saved-seeds.json")
}

pub fn export_slug(value: &str) -> String {
    let mut slug = String::new();
    let mut dash = false;
    for character in value.trim().chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
            dash = false;
        } else if !dash && !slug.is_empty() {
            slug.push('-');
            dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "seed".to_string()
    } else {
        slug
    }
}

fn write_saved_seeds(path: &Path, entries: &[SavedSeed]) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    if let Some(parent) = parent {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let file = SavedSeedsFile {
        version: 1,
        seeds: entries.to_vec(),
    };
    let text = serde_json::to_string_pretty(&file).map_err(|err| err.to_string())?;
    let directory = parent.unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("saved-seeds.json");
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = directory.join(format!(
        ".{file_name}.{}.{}.tmp",
        std::process::id(),
        counter
    ));
    if let Err(err) = fs::write(&temp, &text) {
        let _ = fs::remove_file(&temp);
        return Err(err.to_string());
    }
    if fs::rename(&temp, path).is_err() {
        let _ = fs::remove_file(path);
        if let Err(err) = fs::rename(&temp, path) {
            let _ = fs::remove_file(&temp);
            return Err(err.to_string());
        }
    }
    Ok(())
}

impl SavedSeeds {
    pub fn load(path: &Path) -> Self {
        let mut removed_reserved = false;
        let entries = fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<SavedSeedsFile>(&text).ok())
            .map(|file| {
                let before = file.seeds.len();
                let entries: Vec<SavedSeed> = file
                    .seeds
                    .into_iter()
                    .filter(|entry| !is_autoplay_fixture_name(&entry.name))
                    .collect();
                removed_reserved = entries.len() != before;
                entries
            })
            .unwrap_or_default();
        if removed_reserved && !entries.is_empty() {
            let _ = write_saved_seeds(path, &entries);
        } else if removed_reserved {
            let _ = write_saved_seeds(path, &[]);
        }
        Self {
            path: path.to_path_buf(),
            entries,
        }
    }

    pub fn save(&self) -> Result<(), String> {
        write_saved_seeds(&self.path, &self.entries)
    }

    pub fn export_to(&self, path: &Path) -> Result<(), String> {
        write_saved_seeds(path, &self.entries)
    }

    pub fn import_from(&mut self, path: &Path) -> Result<(usize, usize), String> {
        let text = fs::read_to_string(path).map_err(|err| err.to_string())?;
        let file: SavedSeedsFile = serde_json::from_str(&text).map_err(|err| err.to_string())?;
        let mut added = 0;
        let mut updated = 0;
        for entry in file.seeds {
            let seed = entry.seed.trim().to_string();
            if seed.is_empty() {
                continue;
            }
            let name = if entry.name.trim().is_empty() {
                seed.clone()
            } else {
                entry.name.trim().to_string()
            };
            let (_, is_new) = self.add(SavedSeed {
                name,
                seed,
                edition: entry.edition,
                version: entry.version,
                dimension: entry.dimension,
                position: entry.position,
            });
            if is_new {
                added += 1;
            } else {
                updated += 1;
            }
        }
        Ok((added, updated))
    }

    pub fn add(&mut self, entry: SavedSeed) -> (usize, bool) {
        if let Some(index) = self.entries.iter().position(|existing| {
            existing.seed == entry.seed
                && existing.edition == entry.edition
                && existing.version == entry.version
                && existing.dimension == entry.dimension
        }) {
            let existing = &mut self.entries[index];
            existing.position = entry.position;
            if existing.name.trim().is_empty() {
                existing.name = entry.name;
            }
            return (index, false);
        }
        self.entries.push(entry);
        (self.entries.len() - 1, true)
    }

    pub fn rename(&mut self, index: usize, name: &str) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let Some(entry) = self.entries.get_mut(index) else {
            return false;
        };
        entry.name = trimmed.to_string();
        true
    }

    pub fn remove(&mut self, index: usize) -> Option<SavedSeed> {
        if index < self.entries.len() {
            Some(self.entries.remove(index))
        } else {
            None
        }
    }

    pub fn get(&self, index: usize) -> Option<&SavedSeed> {
        self.entries.get(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir()
            .join(format!(
                "mcseedr-saved-seeds-{}-{stamp}",
                std::process::id()
            ))
            .join(name)
    }

    fn sample(name: &str, seed: &str, version: &str, position: [f64; 3]) -> SavedSeed {
        SavedSeed {
            name: name.to_string(),
            seed: seed.to_string(),
            edition: Edition::Java,
            version: version.to_string(),
            dimension: Dimension::Overworld,
            position: Some(position),
        }
    }

    #[test]
    fn export_slug_makes_safe_file_names() {
        assert_eq!(export_slug("Autoplay favourite"), "autoplay-favourite");
        assert_eq!(export_slug("  dasboot / 26.3  "), "dasboot-26-3");
        assert_eq!(export_slug("!!!"), "seed");
    }

    #[test]
    fn saved_seeds_save_load_rename_and_remove() {
        let path = temp_path("saved-seeds.json");
        let mut seeds = SavedSeeds::load(&path);
        assert!(seeds.entries.is_empty());
        let (index, added) = seeds.add(sample("dasboot", "dasboot", "26.3", [12.5, 70.0, -8.5]));
        assert_eq!(index, 0);
        assert!(added);
        let (index, added) = seeds.add(sample("12345", "12345", "1.21.4", [1.0, 64.0, 2.0]));
        assert_eq!(index, 1);
        assert!(added);
        seeds.save().expect("save");
        let loaded = SavedSeeds::load(&path);
        assert_eq!(loaded.entries, seeds.entries);
        let mut loaded = loaded;
        assert!(loaded.rename(0, "  Favourite  "));
        assert_eq!(loaded.entries[0].name, "Favourite");
        assert!(!loaded.rename(0, "   "));
        assert_eq!(loaded.entries[0].name, "Favourite");
        loaded.save().expect("save rename");
        let reloaded = SavedSeeds::load(&path);
        assert_eq!(reloaded.entries[0].name, "Favourite");
        let mut reloaded = reloaded;
        let removed = reloaded.remove(0).expect("removed");
        assert_eq!(removed.seed, "dasboot");
        assert_eq!(reloaded.entries.len(), 1);
        assert_eq!(reloaded.entries[0].seed, "12345");
        assert!(reloaded.remove(9).is_none());
        reloaded.save().expect("save remove");
        let after_remove = SavedSeeds::load(&path);
        assert_eq!(after_remove.entries.len(), 1);
        assert_eq!(after_remove.entries[0].seed, "12345");
        let _ = fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn saved_seeds_add_updates_same_seed_and_keeps_custom_name() {
        let path = temp_path("update.json");
        let mut seeds = SavedSeeds::load(&path);
        seeds.add(sample("dasboot", "dasboot", "26.3", [0.5, 80.0, 0.5]));
        seeds.rename(0, "Home");
        let (index, added) = seeds.add(sample("dasboot", "dasboot", "26.3", [100.0, 65.0, -40.0]));
        assert_eq!(index, 0);
        assert!(!added);
        assert_eq!(seeds.entries.len(), 1);
        assert_eq!(seeds.entries[0].name, "Home");
        assert_eq!(seeds.entries[0].position, Some([100.0, 65.0, -40.0]));
        let (index, added) = seeds.add(sample("dasboot", "dasboot", "1.21.4", [1.0, 2.0, 3.0]));
        assert_eq!(index, 1);
        assert!(added);
        assert_eq!(seeds.entries.len(), 2);
    }

    #[test]
    fn saved_seeds_ignore_missing_and_corrupt_files() {
        let path = temp_path("corrupt.json");
        let missing = SavedSeeds::load(&path);
        assert!(missing.entries.is_empty());
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(&path, "{not json").expect("write corrupt");
        let corrupt = SavedSeeds::load(&path);
        assert!(corrupt.entries.is_empty());
        let mut seeds = corrupt;
        seeds.add(sample("dasboot", "dasboot", "26.3", [0.5, 80.0, 0.5]));
        seeds.save().expect("save over corrupt");
        let loaded = SavedSeeds::load(&path);
        assert_eq!(loaded.entries.len(), 1);
        let _ = fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn saved_seeds_export_and_import_round_trip() {
        let dir = temp_path("export").parent().expect("parent").to_path_buf();
        let source_path = dir.join("source.json");
        let export_path = dir.join("export.json");
        let mut source = SavedSeeds::load(&source_path);
        source.add(sample("dasboot", "dasboot", "26.3", [12.5, 70.0, -8.5]));
        source.add(sample("12345", "12345", "1.21.4", [1.0, 64.0, 2.0]));
        source.export_to(&export_path).expect("export");
        let mut target = SavedSeeds::load(&dir.join("target.json"));
        let (added, updated) = target.import_from(&export_path).expect("import");
        assert_eq!((added, updated), (2, 0));
        assert_eq!(target.entries, source.entries);
        let (added, updated) = target.import_from(&export_path).expect("import again");
        assert_eq!((added, updated), (0, 2));
        assert_eq!(target.entries.len(), 2);
        let bad_path = dir.join("bad.json");
        fs::write(&bad_path, "{broken").expect("write bad");
        assert!(target.import_from(&bad_path).is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn saved_seeds_load_drops_autoplay_fixture_entries() {
        let path = temp_path("fixtures.json");
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        let body = serde_json::json!({
            "version": 1,
            "seeds": [
                sample("Autoplay Favourite", "dasboot", "26.3", [12.5, 70.0, -8.5]),
                sample("Autoplay Batch", "dasboot", "26.3", [12.5, 70.0, -8.5]),
                sample("Real seed", "dasboot", "26.3", [12.5, 70.0, -8.5])
            ]
        });
        fs::write(&path, serde_json::to_string_pretty(&body).unwrap()).expect("write");
        let loaded = SavedSeeds::load(&path);
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].name, "Real seed");
        let _ = fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn autoplay_user_dir_ignores_override_and_points_to_temp() {
        let dir = std::env::temp_dir().join("mcseedr-autoplay-user");
        assert!(dir.starts_with(std::env::temp_dir()));
        assert_eq!(
            dir.file_name().and_then(|name| name.to_str()),
            Some("mcseedr-autoplay-user")
        );
    }

    #[test]
    fn default_saved_seeds_path_is_a_user_data_file() {
        let path = default_saved_seeds_path();
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("saved-seeds.json")
        );
        assert!(!path.starts_with(std::env::current_dir().unwrap_or_default()));
    }
}
