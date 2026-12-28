use std::path::PathBuf;
use windows_registry::{CURRENT_USER, Result};

const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\GrimTech.MCSEEDR";

pub(super) fn claim() {
    let _ = claim_in(ENTRY);
}

fn claim_in(entry: &str) -> Result<()> {
    let entry = CURRENT_USER.options().read().write().open(entry)?;
    let window = PathBuf::from(entry.get_string("InstallLocation")?).join(r"current\uninstall.exe");
    match window.is_file() {
        true => entry.set_string("UninstallString", format!("\"{}\"", window.display())),
        false => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_opens_our_uninstall_window() {
        let name = format!("mcseedr-uninstall-{}", std::process::id());
        let root = std::env::temp_dir().join(&name);
        let key = format!(r"Software\Classes\{name}");
        assert!(claim_in(&key).is_err());
        assert!(CURRENT_USER.open(&key).is_err());

        let entry = CURRENT_USER.create(&key).unwrap();
        entry
            .set_string("InstallLocation", root.display().to_string())
            .unwrap();
        entry.set_string("UninstallString", "before").unwrap();
        claim_in(&key).unwrap();
        assert_eq!(entry.get_string("UninstallString").unwrap(), "before");

        let window = root.join(r"current\uninstall.exe");
        std::fs::create_dir_all(window.parent().unwrap()).unwrap();
        std::fs::write(&window, "").unwrap();
        claim_in(&key).unwrap();
        let wanted = format!("\"{}\"", window.display());
        assert_eq!(entry.get_string("UninstallString").unwrap(), wanted);
        std::fs::remove_dir_all(root).unwrap();
        CURRENT_USER.remove_tree(&key).unwrap();
    }
}
