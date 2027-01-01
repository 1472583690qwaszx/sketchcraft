//! Local application data: the autosave snapshot and the recent-files list.
//!
//! Everything lives under a per-user data directory (overridable with
//! `SKETCHCRAFT_DATA_DIR`, otherwise `$XDG_DATA_HOME/sketchcraft` or
//! `~/.local/share/sketchcraft`), so the working directory stays clean.

use std::path::{Path, PathBuf};

pub const AUTOSAVE_NAME: &str = "autosave.skcraft";
pub const RECENT_NAME: &str = "recent.json";
pub const BRUSHES_NAME: &str = "brushes.json";
pub const MAX_RECENT: usize = 8;

/// Directory that holds Sketchcraft's own data (autosave, recent list, settings).
pub fn data_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("SKETCHCRAFT_DATA_DIR") {
        if !d.is_empty() {
            return Some(PathBuf::from(d));
        }
    }
    if let Some(x) = std::env::var_os("XDG_DATA_HOME") {
        if !x.is_empty() {
            return Some(PathBuf::from(x).join("sketchcraft"));
        }
    }
    // Native Windows: HOME is normally unset, but APPDATA always exists.
    #[cfg(target_os = "windows")]
    if let Some(a) = std::env::var_os("APPDATA") {
        if !a.is_empty() {
            return Some(PathBuf::from(a).join("Sketchcraft"));
        }
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    if home.is_empty() {
        return None;
    }
    Some(PathBuf::from(home).join(".local/share").join("sketchcraft"))
}

pub fn autosave_path() -> Option<PathBuf> {
    Some(data_dir()?.join(AUTOSAVE_NAME))
}

pub fn recent_path() -> Option<PathBuf> {
    Some(data_dir()?.join(RECENT_NAME))
}

pub fn settings_path() -> Option<PathBuf> {
    Some(data_dir()?.join(crate::settings::SETTINGS_NAME))
}

/// User brush library (imported / new presets, built-in overrides, deletions).
pub fn brushes_path() -> Option<PathBuf> {
    Some(data_dir()?.join(BRUSHES_NAME))
}

/// Delete the autosave snapshot (called after a real save or when the user discards it).
pub fn clear_autosave() {
    if let Some(p) = autosave_path() {
        let _ = std::fs::remove_file(p);
    }
}

/// Path of an existing autosave snapshot, if there is one waiting to be recovered.
pub fn autosave_exists() -> Option<PathBuf> {
    let p = autosave_path()?;
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

/// Insert `item` at the front of `list`, dropping duplicates and keeping at most `max` entries.
pub fn recent_push(list: &mut Vec<String>, item: &str, max: usize) {
    list.retain(|s| s != item);
    list.insert(0, item.to_string());
    list.truncate(max);
}

pub fn load_recent() -> Vec<PathBuf> {
    let Some(p) = recent_path() else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(&p) else { return Vec::new() };
    let list: Vec<String> = serde_json::from_str(&text).unwrap_or_default();
    list.into_iter().map(PathBuf::from).filter(|p| p.exists()).collect()
}

/// Remember a file the user opened or saved and persist the list; returns the new list.
pub fn add_recent(path: &Path) -> Vec<PathBuf> {
    let mut list: Vec<String> = load_recent().iter().map(|p| p.to_string_lossy().to_string()).collect();
    let item = path.to_string_lossy().to_string();
    recent_push(&mut list, &item, MAX_RECENT);
    if let Some(p) = recent_path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&p, serde_json::to_string_pretty(&list).unwrap_or_default());
    }
    list.into_iter().map(PathBuf::from).collect()
}
