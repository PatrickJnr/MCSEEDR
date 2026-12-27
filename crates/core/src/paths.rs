use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn default_cache_dir() -> PathBuf {
    if let Some(value) = std::env::var_os("MCSEEDR_CACHE_DIR")
        && !value.is_empty()
    {
        return PathBuf::from(value);
    }
    if let Some(value) = std::env::var_os("MCSEEDR_USER_DIR")
        && !value.is_empty()
    {
        return PathBuf::from(value).join("cache");
    }
    if cfg!(target_os = "windows")
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
    {
        return PathBuf::from(local).join("MCSEEDR").join("cache");
    }
    if cfg!(target_os = "macos")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home)
            .join("Library")
            .join("Caches")
            .join("MCSEEDR");
    }
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("mcseedr");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".cache").join("mcseedr");
    }
    PathBuf::from("cache")
}

pub fn default_user_dir() -> PathBuf {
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

pub fn write_text(path: &Path, text: &str) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    if let Some(parent) = parent {
        std::fs::create_dir_all(parent)?;
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = path.with_file_name(format!(".{name}.{}.{counter}.tmp", std::process::id()));
    let written = std::fs::write(&temp, text).and_then(|()| replace_file(&temp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

#[cfg(windows)]
pub fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
    }
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    let source: Vec<u16> = source
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let destination: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let result = unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if result == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::rename(source, destination)
}

#[cfg(test)]
mod tests {
    use super::{default_cache_dir, replace_file};
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn cache_directory_is_not_the_repository() {
        let dir = default_cache_dir();
        assert!(!dir.as_os_str().is_empty());
        assert!(!dir.ends_with("MCSEEDR"));
    }

    #[test]
    fn replace_file_replaces_existing_destination() {
        let dir = std::env::temp_dir().join(format!("mcseedr-replace-file-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let destination = dir.join("target.bin");
        let source: PathBuf = dir.join("source.tmp");
        fs::write(&destination, b"old").unwrap();
        fs::write(&source, b"new").unwrap();
        replace_file(&source, &destination).unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"new");
        assert!(!source.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
