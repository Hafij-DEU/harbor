//! The app was called win11-settings (Harbor Settings) before it became
//! Reefora Settings. This takes over what was stored under the old names.

use std::path::{Path, PathBuf};

/// Runs first in `main`, before any thread starts.
pub fn adopt() {
    // Android Desk and old scripts still set the former variable names.
    for (name, value) in std::env::vars_os() {
        if let Some(rest) = name.to_str().and_then(|n| n.strip_prefix("WIN11_SETTINGS_")) {
            let new = format!("REEFORA_SETTINGS_{rest}");
            if std::env::var_os(&new).is_none() {
                std::env::set_var(new, value);
            }
        }
    }
    let home = super::files::home();
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home.join(".config"), PathBuf::from);
    for (folder, old) in [
        (config, "win11-settings"),
        (home.join(".local/state"), "harbor-settings"),
        (home.join(".local/share"), "harbor-settings"),
    ] {
        if let Err(e) = move_folder(&folder.join(old), &folder.join("reefora-settings")) {
            eprintln!("reefora-settings: could not move {old}: {e}");
        }
    }
}

/// Rename a folder once and leave a link at the old place, so an older
/// version of the app still finds its files.
fn move_folder(old: &Path, new: &Path) -> std::io::Result<()> {
    let real_folder = old.symlink_metadata().is_ok_and(|m| m.is_dir());
    if !real_folder || new.symlink_metadata().is_ok() {
        return Ok(());
    }
    std::fs::rename(old, new)?;
    std::os::unix::fs::symlink(new.file_name().unwrap_or_default(), old)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_once_and_leaves_a_link() {
        let dir = std::env::temp_dir().join(format!("hs-adopt-{}", std::process::id()));
        let (old, new) = (dir.join("old"), dir.join("new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("look"), "colourful").unwrap();
        move_folder(&old, &new).unwrap();
        move_folder(&old, &new).unwrap();
        assert!(!new.is_symlink() && old.is_symlink());
        for folder in [&old, &new] {
            assert_eq!(std::fs::read_to_string(folder.join("look")).unwrap(), "colourful");
        }
        // Both there: nothing is touched.
        let other = dir.join("other");
        std::fs::create_dir(&other).unwrap();
        move_folder(&other, &new).unwrap();
        assert!(other.is_dir() && !other.is_symlink());
        // Nothing there: nothing is made.
        move_folder(&dir.join("none"), &dir.join("made")).unwrap();
        assert!(!dir.join("made").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
