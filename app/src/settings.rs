//! User preferences that are not part of the inventory plan.
//!
//! Kept separate from `cache/planned.json`: the layout mode must survive an Apply (which
//! clears the planned layout), and a corrupt preference must never stop the app starting.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DEFAULT_PATH: &str = "cache/settings.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutMode {
    /// one backpack at a time, CURRENT / PLANNED tabs
    Tabs,
    /// both backpacks next to each other
    SideBySide,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub layout: LayoutMode,
}

impl Default for Settings {
    fn default() -> Self {
        Self { layout: LayoutMode::Tabs }
    }
}

pub fn path() -> PathBuf {
    PathBuf::from(DEFAULT_PATH)
}

pub fn load(path: &Path) -> Settings {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Settings::default();
    };
    serde_json::from_str(&text).unwrap_or_else(|err| {
        eprintln!("[settings] ignoring {}: {err}", path.display());
        Settings::default()
    })
}

pub fn save(path: &Path, settings: &Settings) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_tabs_and_round_trips_the_choice() {
        let dir = std::env::temp_dir().join("tf2sorter-settings-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");

        // no file yet
        assert_eq!(load(&path).layout, LayoutMode::Tabs);

        save(&path, &Settings { layout: LayoutMode::SideBySide }).unwrap();
        assert_eq!(load(&path).layout, LayoutMode::SideBySide);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupt_file_falls_back_to_defaults() {
        let dir = std::env::temp_dir().join("tf2sorter-settings-corrupt");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(load(&path).layout, LayoutMode::Tabs, "the app must still start");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
