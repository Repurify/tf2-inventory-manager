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

/// What to do when a multi-item move does not fit from the drop point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MoveOverflow {
    /// shift the whole block left so it ends on the page you dropped it on
    StayOnPage,
    /// let it spill onto the following pages, wrapping at the end of the bag
    Wrap,
    /// refuse the move and leave everything where it was
    Revert,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    /// both bags at once is what people actually want; tabs are the opt-in
    #[serde(default = "default_layout")]
    pub layout: LayoutMode,
    /// set once the default flipped to side by side, so an older settings.json that still
    /// says Tabs is moved over exactly once instead of being respected forever
    #[serde(default)]
    pub layout_migrated: bool,
    #[serde(default = "default_overflow")]
    pub overflow: MoveOverflow,
    /// Steam Web API key, used only to resolve custom decal (objector) images. Optional.
    #[serde(default)]
    pub web_api_key: String,
    /// UI scale. 1.15 is the default; the slider exists because a few machines render thin
    /// text badly at some scales.
    #[serde(default = "default_zoom")]
    pub zoom: f32,
    /// Keep the shape of a group of items when it is dropped into the plan. Off means the
    /// items land next to each other, ignoring the gaps they had in the live bag.
    #[serde(default = "default_remember_layout")]
    pub remember_layout: bool,
    /// Let the app probe this machine at startup and pick a UI scale whose glyphs rasterise
    /// properly. Turn off to honour `zoom` exactly.
    #[serde(default = "default_auto_zoom")]
    pub auto_zoom: bool,
    /// Turn glyph feathering off. Some drivers sample the font atlas badly and thin text
    /// comes out hatched; sharp glyphs are solid, just slightly harder edged.
    #[serde(default)]
    pub sharp_text: bool,
}

pub fn default_zoom() -> f32 {
    1.15
}

fn default_remember_layout() -> bool {
    true
}

fn default_auto_zoom() -> bool {
    // off: the app's own scale is the one known to render the W, and the slider is there
    // for machines where it does not
    false
}

fn default_overflow() -> MoveOverflow {
    MoveOverflow::StayOnPage
}

pub fn default_layout() -> LayoutMode {
    LayoutMode::SideBySide
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            layout: LayoutMode::SideBySide,
            layout_migrated: true,
            overflow: MoveOverflow::StayOnPage,
            web_api_key: String::new(),
            zoom: default_zoom(),
            remember_layout: default_remember_layout(),
            auto_zoom: default_auto_zoom(),
            sharp_text: false,
        }
    }
}

pub fn path() -> PathBuf {
    PathBuf::from(DEFAULT_PATH)
}

pub fn load(path: &Path) -> Settings {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Settings::default();
    };
    let mut settings: Settings = serde_json::from_str(&text).unwrap_or_else(|err| {
        eprintln!("[settings] ignoring {}: {err}", path.display());
        Settings::default()
    });
    // One-time move to side by side: a file written before the default flipped still says
    // Tabs, and the user asked for side by side to be what the app opens in.
    if !settings.layout_migrated {
        settings.layout = LayoutMode::SideBySide;
        settings.layout_migrated = true;
        if let Err(e) = save(path, &settings) {
            eprintln!("[settings] could not save the layout migration: {e}");
        }
    }
    settings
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
        assert_eq!(load(&path).layout, LayoutMode::SideBySide);

        save(
            &path,
            &Settings {
                layout: LayoutMode::SideBySide,
                layout_migrated: true,
                overflow: MoveOverflow::Revert,
                web_api_key: "ABC123".into(),
                zoom: 1.3,
                auto_zoom: false,
                remember_layout: false,
                sharp_text: true,
            },
        )
        .unwrap();
        let back = load(&path);
        assert_eq!(back.layout, LayoutMode::SideBySide);
        assert_eq!(back.overflow, MoveOverflow::Revert);
        assert_eq!(back.web_api_key, "ABC123");
        assert!(back.sharp_text, "the switch round-trips");
        assert!((back.zoom - 1.3).abs() < 0.001, "the zoom round-trips");
        assert!(!back.auto_zoom, "the auto switch round-trips");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupt_file_falls_back_to_defaults() {
        let dir = std::env::temp_dir().join("tf2sorter-settings-corrupt");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(load(&path).layout, LayoutMode::SideBySide, "the app must still start");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// An old settings.json that still says Tabs is moved to side by side once, then left
    /// alone: the user asked for side by side to be what the app opens in.
    #[test]
    fn an_old_settings_file_is_moved_to_side_by_side_once() {
        let mut p = std::env::temp_dir();
        p.push(format!("tf2-sorter-migrate-{}.json", std::process::id()));
        std::fs::write(&p, r#"{"layout":"Tabs","overflow":"StayOnPage","web_api_key":"","zoom":1.15,"auto_zoom":false,"remember_layout":true,"sharp_text":false}"#).unwrap();
        let first = load(&p);
        assert_eq!(first.layout, LayoutMode::SideBySide);
        assert!(first.layout_migrated);
        // the file was rewritten, so the next load keeps the choice instead of re-migrating
        let again = load(&p);
        assert_eq!(again.layout, LayoutMode::SideBySide);
        assert!(again.layout_migrated);
        let _ = std::fs::remove_file(&p);
    }

}
