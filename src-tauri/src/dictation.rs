//! The hold-to-talk state machine and engine lifecycle. One instance lives in Tauri state.
use crate::history::History;
use crate::hotkey::HotkeyEvent;
use crate::insert;
use crate::settings::Settings;
use anyhow::{Result, anyhow};
use lowkey_core::audio::Capture;
use lowkey_core::{Catalog, ModelDir, Recognizer, RecognizerEvent, Transcript};
use serde::Serialize;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub const EV_STATE: &str = "lowkey://state";
pub const EV_TRANSCRIPT: &str = "lowkey://transcript";
pub const EV_STATUS: &str = "lowkey://status";
pub const EV_DOWNLOAD: &str = "lowkey://download";

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum EngineStatus {
    NotConfigured,
    Missing { language: String, pack: String },
    Loading { pack: String },
    Ready { pack: String, langs: Vec<String>, active: String },
    Error { message: String },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum Phase {
    Idle,
    Listening,
    Finishing,
    Inserted { chars: usize },
    Error { message: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct StatePayload {
    pub phase: Phase,
    pub lang: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub engine: EngineStatus,
    pub hotkey: Vec<String>,
    pub hotkey_label: String,
    pub hotkey_error: Option<String>,
    pub mic_device: Option<String>,
    pub installed_packs: Vec<String>,
}

struct Live {
    capture: Capture,
    started: Instant,
}

pub struct Shared {
    pub settings: Mutex<Settings>,
    pub history: History,
    pub catalog: Catalog,
    pub model_dir: ModelDir,
    pub chord: Arc<Mutex<HashSet<String>>>,
    recognizer: Mutex<Option<Recognizer>>,
    engine: Mutex<EngineStatus>,
    live: Mutex<Option<Live>>,
    pub hotkey_error: Mutex<Option<String>>,
    pub last_mic: Mutex<Option<String>>,
    pub tray_status: Mutex<Option<tauri::menu::MenuItem<tauri::Wry>>>,
    overlay_hide_at: Mutex<Option<Instant>>,
    /// Set by LOWKEY_SELF_TEST: log the final text instead of typing it.
    pub self_test: bool,
    last_lang: Mutex<String>,
    fed_samples: Arc<std::sync::atomic::AtomicUsize>,
    partials: std::sync::atomic::AtomicUsize,
}

impl Shared {
    pub fn new(settings: Settings, history: History) -> Result<Shared> {
        let chord = Arc::new(Mutex::new(crate::hotkey::chord(&settings.hotkey)));
        Ok(Shared {
            settings: Mutex::new(settings),
            history,
            catalog: Catalog::builtin(),
            model_dir: ModelDir::default_dir()?,
            chord,
            recognizer: Mutex::new(None),
            engine: Mutex::new(EngineStatus::NotConfigured),
            live: Mutex::new(None),
            hotkey_error: Mutex::new(None),
            last_mic: Mutex::new(None),
            tray_status: Mutex::new(None),
            overlay_hide_at: Mutex::new(None),
            // LOWKEY_DRY_INSERT=1: log the final text instead of typing it (manual testing without a self-test run)
            self_test: std::env::var_os("LOWKEY_SELF_TEST").is_some() || std::env::var_os("LOWKEY_DRY_INSERT").is_some(),
            last_lang: Mutex::new(String::new()),
            fed_samples: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            partials: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    /// The pack to use for a base language code: an installed one if any, else the catalog's first candidate.
    pub fn pick_pack(&self, code: &str) -> Option<lowkey_core::Pack> {
        let installed = self.model_dir.installed_packs(&self.catalog);
        self.catalog.pick_pack(code, &installed).cloned()
    }

    pub fn status(&self) -> Status {
        let s = self.settings.lock().unwrap();
        Status {
            engine: self.engine.lock().unwrap().clone(),
            hotkey: s.hotkey.clone(),
            hotkey_label: crate::hotkey::describe(&s.hotkey),
            hotkey_error: self.hotkey_error.lock().unwrap().clone(),
            mic_device: self.last_mic.lock().unwrap().clone(),
            installed_packs: self.model_dir.installed_packs(&self.catalog),
        }
    }

    fn set_engine(&self, app: &AppHandle, st: EngineStatus) {
        *self.engine.lock().unwrap() = st;
        let _ = app.emit(EV_STATUS, self.status());
        self.update_tray(app, None);
    }

    pub fn update_tray(&self, app: &AppHandle, phase: Option<&Phase>) {
        let text = match (phase, &*self.engine.lock().unwrap()) {
            (Some(Phase::Listening), _) => "Listening…".to_string(),
            (Some(Phase::Finishing), _) => "Finishing…".to_string(),
            (_, EngineStatus::Ready { active, .. }) => {
                let s = self.settings.lock().unwrap();
                format!("Ready · {} · hold {}", active, crate::hotkey::describe(&s.hotkey))
            }
            (_, EngineStatus::Loading { pack }) => format!("Loading {pack}…"),
            (_, EngineStatus::Missing { language, .. }) => format!("Model for {language} not installed"),
            (_, EngineStatus::NotConfigured) => "Not set up yet".to_string(),
            (_, EngineStatus::Error { message }) => format!("Error: {message}"),
        };
        if let Some(item) = &*self.tray_status.lock().unwrap() {
            let _ = item.set_text(text);
        }
        let _ = app;
    }

    /// (Re)load the recognizer for the active language. Runs the load on a thread; status events follow.
    pub fn load_engine(self: &Arc<Self>, app: &AppHandle) {
        let (lang, threads) = {
            let s = self.settings.lock().unwrap();
            (s.active_language.clone(), s.effective_threads())
        };
        if lang.is_empty() {
            self.set_engine(app, EngineStatus::NotConfigured);
            return;
        }
        let base = lang.split('-').next().unwrap_or(&lang).to_string();
        let Some(pack) = self.pick_pack(&base) else {
            self.set_engine(app, EngineStatus::Error { message: format!("no pack for language {lang}") });
            return;
        };
        if !self.model_dir.is_installed(&pack.file, &pack.sha256) || !self.model_dir.vad_path().is_file() {
            *self.recognizer.lock().unwrap() = None;
            self.set_engine(app, EngineStatus::Missing { language: lang, pack: pack.id });
            return;
        }
        if let Some(r) = &*self.recognizer.lock().unwrap() {
            if r.pack_id() == pack.id && !r.is_busy() {
                // same pack: only the active variant changed
                let active = resolve_lang(r.langs(), &lang);
                self.set_engine(app, EngineStatus::Ready { pack: pack.id.clone(), langs: r.langs().to_vec(), active });
                return;
            }
        }
        self.set_engine(app, EngineStatus::Loading { pack: pack.id.clone() });
        let me = self.clone();
        let app2 = app.clone();
        std::thread::spawn(move || {
            let app3 = app2.clone();
            let me2 = me.clone();
            let res = Recognizer::load(&me.model_dir, &pack.id, threads, move |ev| me2.on_recognizer(&app3, ev));
            match res {
                Ok(r) => {
                    let active = resolve_lang(r.langs(), &lang);
                    let langs = r.langs().to_vec();
                    if let Some(old) = me.recognizer.lock().unwrap().replace(r) {
                        old.shutdown();
                    }
                    me.set_engine(&app2, EngineStatus::Ready { pack: pack.id, langs, active });
                }
                Err(e) => me.set_engine(&app2, EngineStatus::Error { message: e.to_string() }),
            }
        });
    }

    fn emit_state(&self, app: &AppHandle, phase: Phase) {
        let lang = self.settings.lock().unwrap().active_language.clone();
        self.update_tray(app, Some(&phase));
        let _ = app.emit(EV_STATE, StatePayload { phase, lang });
    }

    pub fn on_hotkey(self: &Arc<Self>, app: &AppHandle, ev: HotkeyEvent) {
        match ev {
            HotkeyEvent::Down => {
                if let Err(e) = self.begin(app) {
                    log::warn!("begin: {e}");
                    self.emit_state(app, Phase::Error { message: e.to_string() });
                    self.show_overlay(app);
                    self.schedule_hide(app, 1800);
                }
            }
            HotkeyEvent::Up => self.end(app),
        }
    }

    fn begin(self: &Arc<Self>, app: &AppHandle) -> Result<()> {
        if self.live.lock().unwrap().is_some() {
            return Ok(());
        }
        let rec = self.recognizer.lock().unwrap().clone();
        let Some(rec) = rec else {
            return Err(match &*self.engine.lock().unwrap() {
                EngineStatus::Missing { language, .. } => anyhow!("model for {language} is not installed"),
                EngineStatus::Loading { .. } => anyhow!("model is still loading"),
                EngineStatus::NotConfigured => anyhow!("pick a language in Lowkey first"),
                _ => anyhow!("recognizer not ready"),
            });
        };
        if rec.is_busy() {
            return Err(anyhow!("previous dictation still finishing"));
        }
        let (lang, beam) = {
            let s = self.settings.lock().unwrap();
            (resolve_lang(rec.langs(), &s.active_language), s.beam)
        };
        self.fed_samples.store(0, std::sync::atomic::Ordering::Relaxed);
        self.partials.store(0, std::sync::atomic::Ordering::Relaxed);
        let capture = self.open_capture(app, &rec)?;
        log::info!("capturing from '{}' at {} Hz", capture.device_name, capture.device_rate);
        rec.start(&lang, beam)?;
        *self.last_lang.lock().unwrap() = lang;
        *self.live.lock().unwrap() = Some(Live { capture, started: Instant::now() });
        *self.overlay_hide_at.lock().unwrap() = None;
        let _ = app.emit(EV_TRANSCRIPT, Transcript::default());
        self.emit_state(app, Phase::Listening);
        self.show_overlay(app);
        Ok(())
    }

    /// Open the default input device feeding `rec`. If the stream dies (device unplugged), reopen on the new default
    /// while the key is still held so the dictation continues on whatever microphone is left.
    fn open_capture(self: &Arc<Self>, app: &AppHandle, rec: &Recognizer) -> Result<Capture> {
        let rec2 = rec.clone();
        let me = self.clone();
        let app2 = app.clone();
        let rec3 = rec.clone();
        let fed = self.fed_samples.clone();
        let capture = Capture::start_with(
            move |chunk| {
                fed.fetch_add(chunk.len(), std::sync::atomic::Ordering::Relaxed);
                rec2.feed(chunk)
            },
            move |e| {
                log::warn!("audio stream error: {e}; reopening input");
                let me = me.clone();
                let app2 = app2.clone();
                let rec3 = rec3.clone();
                std::thread::spawn(move || {
                    let mut live = me.live.lock().unwrap();
                    if let Some(l) = live.as_mut() {
                        match me.open_capture(&app2, &rec3) {
                            Ok(c) => {
                                log::info!("reopened input on '{}'", c.device_name);
                                let old = std::mem::replace(&mut l.capture, c);
                                drop(live);
                                old.stop();
                            }
                            Err(e) => log::error!("could not reopen input: {e}"),
                        }
                    }
                });
            },
        )?;
        *self.last_mic.lock().unwrap() = Some(capture.device_name.clone());
        Ok(capture)
    }

    fn end(self: &Arc<Self>, app: &AppHandle) {
        let Some(live) = self.live.lock().unwrap().take() else { return };
        let held = live.started.elapsed();
        live.capture.stop();
        if let Some(rec) = &*self.recognizer.lock().unwrap() {
            let _ = rec.stop();
        }
        log::info!(
            "hotkey held {} ms, fed {} samples ({:.1} s at 16 kHz), {} partial updates",
            held.as_millis(),
            self.fed_samples.load(std::sync::atomic::Ordering::Relaxed),
            self.fed_samples.load(std::sync::atomic::Ordering::Relaxed) as f64 / 16000.0,
            self.partials.load(std::sync::atomic::Ordering::Relaxed)
        );
        self.emit_state(app, Phase::Finishing);
    }

    fn on_recognizer(self: &Arc<Self>, app: &AppHandle, ev: RecognizerEvent) {
        match ev {
            RecognizerEvent::Started { .. } => {}
            RecognizerEvent::Partial(t) => {
                self.partials.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let _ = app.emit(EV_TRANSCRIPT, t);
            }
            RecognizerEvent::Final(t) => {
                let _ = app.emit(EV_TRANSCRIPT, t.clone());
                let text = t.text();
                log::info!("final transcript: {} chars", text.chars().count());
                let (mode, hist_on) = {
                    let s = self.settings.lock().unwrap();
                    (s.insert_mode.clone(), s.history_enabled)
                };
                let lang = self.last_lang.lock().unwrap().clone();
                if text.trim().is_empty() {
                    self.emit_state(app, Phase::Idle);
                    self.schedule_hide(app, 600);
                    return;
                }
                let res = if self.self_test {
                    log::info!("self-test final text ({} chars): {text}", text.chars().count());
                    Ok(())
                } else {
                    insert::insert(&text, &mode)
                };
                match res {
                    Ok(()) => {
                        if hist_on {
                            if let Err(e) = self.history.add(&text, &lang, 0, None) {
                                log::warn!("history: {e}");
                            }
                        }
                        self.emit_state(app, Phase::Inserted { chars: text.chars().count() });
                        self.schedule_hide(app, 900);
                    }
                    Err(e) => {
                        log::error!("insert: {e}");
                        self.emit_state(app, Phase::Error { message: format!("could not insert text: {e}") });
                        self.schedule_hide(app, 2500);
                    }
                }
            }
            RecognizerEvent::Error(m) => {
                log::warn!("recognizer: {m}");
                self.emit_state(app, Phase::Error { message: m });
                self.schedule_hide(app, 2000);
            }
        }
    }

    pub fn show_overlay(&self, app: &AppHandle) {
        if !self.settings.lock().unwrap().show_overlay {
            return;
        }
        let Some(w) = app.get_webview_window("overlay") else {
            log::error!("overlay window not found");
            return;
        };
        // bottom-center of the monitor under the cursor (fallback: primary)
        let monitor = app.cursor_position().ok().and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten()).or_else(|| app.primary_monitor().ok().flatten());
        if let Some(m) = monitor {
            let scale = m.scale_factor();
            let size = m.size().to_logical::<f64>(scale);
            let pos = m.position().to_logical::<f64>(scale);
            let (ww, wh) = (560.0, 96.0);
            let x = pos.x + (size.width - ww) / 2.0;
            let y = pos.y + size.height - wh - 72.0;
            if let Err(e) = w.set_position(tauri::LogicalPosition::new(x, y)) {
                log::warn!("overlay position: {e}");
            }
        } else {
            log::warn!("overlay: no monitor found, showing at last position");
        }
        crate::macwin::show_overlay_window(app);
    }

    fn schedule_hide(self: &Arc<Self>, app: &AppHandle, after_ms: u64) {
        let at = Instant::now() + Duration::from_millis(after_ms);
        *self.overlay_hide_at.lock().unwrap() = Some(at);
        let me = self.clone();
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(after_ms + 10));
            let due = matches!(*me.overlay_hide_at.lock().unwrap(), Some(t) if t <= Instant::now());
            if due && me.live.lock().unwrap().is_none() {
                crate::macwin::hide_overlay_window(&app);
                log::info!("overlay hidden");
                me.emit_state(&app, Phase::Idle);
            }
        });
    }

    pub fn apply_settings(self: &Arc<Self>, app: &AppHandle, new: Settings) -> Result<()> {
        new.save()?;
        let reload = {
            let mut s = self.settings.lock().unwrap();
            let reload = s.active_language != new.active_language || s.threads != new.threads;
            *s = new.clone();
            reload
        };
        *self.chord.lock().unwrap() = crate::hotkey::chord(&new.hotkey);
        let _ = self.history.prune(new.history_retention_days);
        if reload {
            self.load_engine(app);
        } else {
            self.update_tray(app, None);
            let _ = app.emit(EV_STATUS, self.status());
        }
        Ok(())
    }
}

/// Map the user's language to a code the loaded pack accepts: exact match, else the first variant with that base.
pub fn resolve_lang(langs: &[String], want: &str) -> String {
    if langs.iter().any(|l| l == want) {
        return want.to_string();
    }
    let base = want.split('-').next().unwrap_or(want);
    langs.iter().find(|l| l.split('-').next() == Some(base)).cloned().unwrap_or_else(|| langs.first().cloned().unwrap_or_default())
}
