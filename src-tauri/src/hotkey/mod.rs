//! Global hold-to-talk detection. We report Down when every key of the chord is held and Up when any of them
//! lifts. macOS uses its own CGEventTap listener (`mac.rs`): rdev's listener looks up the keyboard layout from the
//! tap thread, which traps on macOS 26 ("dispatch_assert_queue" in TSMGetInputSourceProperty). Other platforms
//! use rdev. Key names are rdev's Debug names on every platform so settings stay portable.
#[cfg(target_os = "macos")]
mod mac;
use std::collections::HashSet;
use std::sync::mpsc::Sender;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    Down,
    Up,
}

/// Human-facing names for the keys we offer in the UI, mapped to rdev's Debug names.
pub const CHOICES: &[(&str, &str)] = &[
    ("Function", "Fn (macOS)"),
    ("AltGr", "Right Option / Right Alt"),
    ("ControlRight", "Right Ctrl"),
    ("MetaRight", "Right Cmd / Right Win"),
    ("ControlLeft+MetaLeft", "Ctrl + Win / Ctrl + Cmd"),
    ("ShiftRight", "Right Shift"),
];

/// Parse ["ControlLeft", "MetaLeft"] or ["ControlLeft+MetaLeft"] into a set of rdev key names.
pub fn chord(spec: &[String]) -> HashSet<String> {
    spec.iter().flat_map(|s| s.split('+')).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// Shared chord tracking: feed key names with their up/down state, get Down/Up for the configured chord.
pub struct Tracker {
    held: HashSet<String>,
    active: bool,
}

impl Tracker {
    pub fn new() -> Tracker {
        Tracker { held: HashSet::new(), active: false }
    }

    pub fn key(&mut self, name: String, down: bool, want: &HashSet<String>) -> Option<HotkeyEvent> {
        if down {
            self.held.insert(name);
        } else {
            self.held.remove(&name);
        }
        if want.is_empty() {
            return None;
        }
        let all_held = want.iter().all(|k| self.held.contains(k));
        if all_held && !self.active {
            self.active = true;
            Some(HotkeyEvent::Down)
        } else if !all_held && self.active {
            self.active = false;
            Some(HotkeyEvent::Up)
        } else {
            None
        }
    }
}

/// Blocks forever; run it on its own thread. `get_chord` is read on every key event so the hotkey can change at
/// runtime. Returns Err when the listener cannot start (missing permission), so the caller can retry.
#[cfg(target_os = "macos")]
pub fn listen(get_chord: impl Fn() -> HashSet<String> + Send + 'static, tx: Sender<HotkeyEvent>) -> Result<(), String> {
    mac::listen(get_chord, tx)
}

#[cfg(not(target_os = "macos"))]
pub fn listen(get_chord: impl Fn() -> HashSet<String> + Send + 'static, tx: Sender<HotkeyEvent>) -> Result<(), String> {
    use rdev::{Event, EventType};
    let mut tracker = Tracker::new();
    let cb = move |ev: Event| {
        let (name, down) = match ev.event_type {
            EventType::KeyPress(k) => (format!("{k:?}"), true),
            EventType::KeyRelease(k) => (format!("{k:?}"), false),
            _ => return,
        };
        if let Some(e) = tracker.key(name, down, &get_chord()) {
            let _ = tx.send(e);
        }
    };
    rdev::listen(cb).map_err(|e| format!("{e:?}"))
}

/// Names rdev would report, for the key picker: the user presses a key and we show what we saw.
pub fn describe(spec: &[String]) -> String {
    let names: Vec<String> = chord(spec).into_iter().collect();
    let mut v: Vec<String> = names
        .iter()
        .map(|n| match n.as_str() {
            "Function" => "Fn".to_string(),
            "AltGr" => if cfg!(target_os = "macos") { "Right ⌥".into() } else { "Right Alt".into() },
            "Alt" => if cfg!(target_os = "macos") { "⌥".into() } else { "Alt".into() },
            "ControlLeft" | "ControlRight" => if n == "ControlRight" { "Right Ctrl".into() } else { "Ctrl".into() },
            "MetaLeft" => if cfg!(target_os = "macos") { "⌘".into() } else { "Win".into() },
            "MetaRight" => if cfg!(target_os = "macos") { "Right ⌘".into() } else { "Right Win".into() },
            "ShiftRight" => "Right Shift".into(),
            "ShiftLeft" => "Shift".into(),
            other => other.to_string(),
        })
        .collect();
    v.sort();
    v.join(" + ")
}
