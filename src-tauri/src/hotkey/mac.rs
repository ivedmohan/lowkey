//! macOS hold-key listener on a listen-only CGEventTap. It reads keycodes and modifier flags only: no keyboard
//! layout lookups, which is what makes rdev trap off the main thread on macOS 26. Needs Accessibility; without it
//! `CGEventTap::new` fails and we return Err so the caller can retry after the user grants it.
use super::{HotkeyEvent, Tracker};
use core_foundation::runloop::{CFRunLoop, kCFRunLoopDefaultMode};
use core_graphics::event::{CGEventFlags, CGEventTap, EventField, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType, CallbackResult};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Virtual keycode -> the name rdev would report, so stored hotkeys mean the same thing on every platform.
fn name(kc: i64) -> String {
    match kc {
        63 => "Function",
        61 => "AltGr",
        58 => "Alt",
        54 => "MetaRight",
        55 => "MetaLeft",
        62 => "ControlRight",
        59 => "ControlLeft",
        60 => "ShiftRight",
        56 => "ShiftLeft",
        57 => "CapsLock",
        other => return format!("Code{other}"),
    }
    .to_string()
}

/// For a FlagsChanged event: is this modifier now down? Uses the device-specific flag bits so left and right keys
/// are tracked separately.
fn modifier_down(kc: i64, flags: CGEventFlags) -> Option<bool> {
    let mask: u64 = match kc {
        63 => 0x0080_0000, // Fn
        56 => 0x0000_0002, // left shift
        60 => 0x0000_0004, // right shift
        59 => 0x0000_0001, // left control
        62 => 0x0000_2000, // right control
        58 => 0x0000_0020, // left option
        61 => 0x0000_0040, // right option
        55 => 0x0000_0008, // left command
        54 => 0x0000_0010, // right command
        57 => 0x0001_0000, // caps lock
        _ => return None,
    };
    Some(flags.bits() & mask != 0)
}

pub fn listen(get_chord: impl Fn() -> HashSet<String> + Send + 'static, tx: Sender<HotkeyEvent>) -> Result<(), String> {
    let tracker = Mutex::new(Tracker::new());
    let reenable = Arc::new(AtomicBool::new(false));
    let reenable2 = reenable.clone();
    let tap = CGEventTap::new(
        CGEventTapLocation::Session,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::ListenOnly,
        vec![CGEventType::KeyDown, CGEventType::KeyUp, CGEventType::FlagsChanged],
        move |_proxy, ty, ev| {
            let kc = ev.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE);
            let down = match ty {
                CGEventType::KeyDown => true,
                CGEventType::KeyUp => false,
                CGEventType::FlagsChanged => match modifier_down(kc, ev.get_flags()) {
                    Some(d) => d,
                    None => return CallbackResult::Keep,
                },
                CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
                    reenable2.store(true, Ordering::Relaxed);
                    return CallbackResult::Keep;
                }
                _ => return CallbackResult::Keep,
            };
            if let Some(e) = tracker.lock().unwrap().key(name(kc), down, &get_chord()) {
                let _ = tx.send(e);
            }
            CallbackResult::Keep
        },
    )
    .map_err(|_| "could not create the key event tap; Accessibility permission is probably missing".to_string())?;
    let source = tap.mach_port().create_runloop_source(0).map_err(|_| "could not create run loop source".to_string())?;
    let rl = CFRunLoop::get_current();
    rl.add_source(&source, unsafe { kCFRunLoopDefaultMode });
    tap.enable();
    log::info!("hotkey: event tap running");
    loop {
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, Duration::from_secs(1), false);
        if reenable.swap(false, Ordering::Relaxed) {
            log::warn!("hotkey: event tap was disabled by the system; re-enabling");
            tap.enable();
        }
    }
}
