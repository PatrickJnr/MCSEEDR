use std::path::PathBuf;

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

#[cfg(test)]
mod tests {
    use super::default_cache_dir;

    #[test]
    fn cache_directory_is_not_the_repository() {
        let dir = default_cache_dir();
        assert!(!dir.as_os_str().is_empty());
        assert!(!dir.ends_with("MCSEEDR"));
    }
}
