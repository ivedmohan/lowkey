//! Put text where the cursor is: either type it (unicode key events) or paste it via the clipboard.
use crate::settings::InsertMode;
use anyhow::{Context, Result, anyhow};
use enigo::{Direction, Enigo, Key, Keyboard, Settings as EnigoSettings};
use std::time::Duration;

pub fn insert(text: &str, mode: &InsertMode) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let mut enigo = Enigo::new(&EnigoSettings::default()).map_err(|e| anyhow!("enigo: {e:?}"))?;
    match mode {
        InsertMode::Type => {
            enigo.text(text).map_err(|e| anyhow!("type text: {e:?}"))?;
        }
        InsertMode::Paste => {
            let mut cb = arboard::Clipboard::new().context("clipboard")?;
            let previous = cb.get_text().ok();
            cb.set_text(text.to_string()).context("set clipboard")?;
            std::thread::sleep(Duration::from_millis(40));
            #[cfg(target_os = "macos")]
            let modifier = Key::Meta;
            #[cfg(not(target_os = "macos"))]
            let modifier = Key::Control;
            enigo.key(modifier, Direction::Press).map_err(|e| anyhow!("{e:?}"))?;
            enigo.key(Key::Unicode('v'), Direction::Click).map_err(|e| anyhow!("{e:?}"))?;
            enigo.key(modifier, Direction::Release).map_err(|e| anyhow!("{e:?}"))?;
            if let Some(prev) = previous {
                // give the target app time to read the clipboard before we restore it
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(600));
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        let _ = cb.set_text(prev);
                    }
                });
            }
        }
    }
    Ok(())
}
