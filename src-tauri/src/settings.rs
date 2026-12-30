//! User settings, stored as JSON in the OS config dir (~/Library/Application Support/lowkey/settings.json on macOS,
//! %APPDATA%\lowkey\settings.json on Windows, ~/.config/lowkey/settings.json on Linux).
use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum InsertMode {
    /// Simulate typing the text (unicode key events). Works almost everywhere, keeps the clipboard untouched.
    Type,
    /// Put the text on the clipboard and send paste; restores the previous clipboard text afterwards.
    Paste,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    /// Language codes the user picked (catalog codes, e.g. "en", "hi").
    pub languages: Vec<String>,
    /// The language used when the hotkey is held. Must be one of `languages` (or a script variant the pack offers,
    /// e.g. "hi-Deva").
    pub active_language: String,
    /// rdev key names that must all be held, e.g. ["Function"], ["AltGr"], ["ControlLeft", "MetaLeft"].
    pub hotkey: Vec<String>,
    pub insert_mode: InsertMode,
    pub history_enabled: bool,
    pub history_retention_days: u32,
    /// Threads for the recognizer (0 = auto).
    pub threads: usize,
    pub beam: usize,
    pub show_overlay: bool,
    /// Set once the first-run wizard finished.
    pub setup_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            languages: vec![],
            active_language: String::new(),
            hotkey: default_hotkey(),
            insert_mode: InsertMode::Type,
            history_enabled: true,
            history_retention_days: 30,
            threads: 0,
            beam: 4,
            show_overlay: true,
            setup_done: false,
        }
    }
}

/// Same defaults as Wispr Flow: Fn on macOS, Ctrl+Win on Windows. Linux: right Ctrl (Super is usually taken).
pub fn default_hotkey() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        vec!["Function".into()]
    }
    #[cfg(target_os = "windows")]
    {
        vec!["ControlLeft".into(), "MetaLeft".into()]
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        vec!["ControlRight".into()]
    }
}

pub fn config_dir() -> Result<PathBuf> {
    let base = dirs::config_dir().ok_or_else(|| anyhow!("no config dir"))?;
    Ok(base.join("lowkey"))
}

pub fn settings_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("settings.json"))
}

impl Settings {
    pub fn load() -> Settings {
        let Ok(p) = settings_path() else { return Settings::default() };
        match std::fs::read_to_string(&p) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
                log::warn!("settings.json unreadable ({e}); using defaults");
                Settings::default()
            }),
            Err(_) => Settings::default(),
        }
    }

    pub fn save(&self) -> Result<()> {
        let p = settings_path()?;
        std::fs::create_dir_all(p.parent().unwrap()).context("create config dir")?;
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, &p)?;
        Ok(())
    }

    pub fn effective_threads(&self) -> usize {
        if self.threads > 0 {
            self.threads
        } else {
            std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 4)
        }
    }
}
