//! Tauri commands used by the settings window and the first-run wizard.
use crate::dictation::{EV_DOWNLOAD, Shared, Status};
use crate::history::Entry;
use crate::settings::Settings;
use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

type Sh<'a> = State<'a, Arc<Shared>>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[tauri::command]
pub fn get_settings(sh: Sh) -> Settings {
    sh.settings.lock().unwrap().clone()
}

#[tauri::command]
pub fn save_settings(app: AppHandle, sh: Sh, settings: Settings) -> Result<Status, String> {
    sh.apply_settings(&app, settings).map_err(err)?;
    Ok(sh.status())
}

#[tauri::command]
pub fn get_status(sh: Sh) -> Status {
    sh.status()
}

#[derive(Serialize)]
pub struct LanguageRow {
    pub code: String,
    pub name: String,
    pub pack: String,
    pub pack_size: u64,
    pub installed: bool,
}

#[tauri::command]
pub fn list_languages(sh: Sh) -> Vec<LanguageRow> {
    let installed = sh.model_dir.installed_packs(&sh.catalog);
    let mut seen = std::collections::HashSet::new();
    sh.catalog
        .languages()
        .into_iter()
        .filter(|(l, _)| seen.insert(l.code.clone()))
        .map(|(l, _)| {
            let p = sh.catalog.pick_pack(&l.code, &installed).expect("language comes from the catalog");
            LanguageRow { code: l.code, name: l.name, installed: installed.contains(&p.id), pack: p.id.clone(), pack_size: p.size }
        })
        .collect()
}

#[derive(Serialize, Clone)]
pub struct DownloadEvent {
    pub pack: String,
    pub file: String,
    pub received: u64,
    pub total: u64,
    pub stage: String,
    pub error: Option<String>,
}

/// Download the pack for `code` (and the VAD). Progress arrives as `lowkey://download` events; the command returns
/// when the download is finished or failed.
#[tauri::command]
pub async fn install_language(app: AppHandle, sh: Sh<'_>, code: String) -> Result<(), String> {
    let pack = sh.pick_pack(&code).ok_or_else(|| format!("no pack for {code}"))?;
    let dir = sh.model_dir.clone();
    let catalog = sh.catalog.clone();
    let app2 = app.clone();
    let pack_id = pack.id.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        dir.install_pack(&catalog, &pack_id, |p| {
            let _ = app2.emit(EV_DOWNLOAD, DownloadEvent { pack: pack_id.clone(), file: p.file, received: p.received, total: p.total, stage: p.stage.to_string(), error: None });
        })
    })
    .await
    .map_err(err)?;
    if let Err(e) = res {
        let _ = app.emit(EV_DOWNLOAD, DownloadEvent { pack: pack.id.clone(), file: pack.file.clone(), received: 0, total: pack.size, stage: "error".into(), error: Some(e.to_string()) });
        return Err(e.to_string());
    }
    let sh2 = app.state::<Arc<Shared>>();
    sh2.load_engine(&app);
    Ok(())
}

#[tauri::command]
pub fn remove_language(app: AppHandle, sh: Sh, code: String) -> Result<(), String> {
    let pack = sh.pick_pack(&code).ok_or_else(|| format!("no pack for {code}"))?;
    sh.model_dir.remove_pack(&pack.id).map_err(err)?;
    sh.load_engine(&app);
    Ok(())
}

#[tauri::command]
pub fn history_list(sh: Sh, limit: Option<u32>, query: Option<String>) -> Result<Vec<Entry>, String> {
    sh.history.list(limit.unwrap_or(200), query.as_deref()).map_err(err)
}

#[tauri::command]
pub fn history_delete(sh: Sh, id: i64) -> Result<(), String> {
    sh.history.delete(id).map_err(err)
}

#[tauri::command]
pub fn history_clear(sh: Sh) -> Result<(), String> {
    sh.history.clear().map_err(err)
}

#[tauri::command]
pub fn history_count(sh: Sh) -> Result<i64, String> {
    sh.history.count().map_err(err)
}

#[derive(Serialize)]
pub struct MicTest {
    pub device: String,
    pub device_rate: u32,
    pub peak: f32,
    pub rms: f32,
}

/// Capture for `seconds` and report the level. Triggers the OS microphone prompt on first use.
#[tauri::command]
pub async fn mic_test(sh: Sh<'_>, seconds: Option<u64>) -> Result<MicTest, String> {
    let secs = seconds.unwrap_or(2).clamp(1, 10);
    let res = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<MicTest> {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<f32>>();
        let cap = lowkey_core::audio::Capture::start(move |c| {
            let _ = tx.send(c);
        })?;
        let (device, device_rate) = (cap.device_name.clone(), cap.device_rate);
        let t0 = std::time::Instant::now();
        let (mut n, mut sq, mut peak) = (0usize, 0f64, 0f32);
        while t0.elapsed() < std::time::Duration::from_secs(secs) {
            if let Ok(c) = rx.recv_timeout(std::time::Duration::from_millis(50)) {
                n += c.len();
                for &x in &c {
                    sq += (x as f64) * (x as f64);
                    peak = peak.max(x.abs());
                }
            }
        }
        cap.stop();
        Ok(MicTest { device, device_rate, peak, rms: if n > 0 { (sq / n as f64).sqrt() as f32 } else { 0.0 } })
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    *sh.last_mic.lock().unwrap() = Some(res.device.clone());
    Ok(res)
}

#[derive(Serialize)]
pub struct Permissions {
    /// macOS Accessibility (needed for the hotkey listener and for typing). None where not applicable.
    pub accessibility: Option<bool>,
    pub platform: &'static str,
}

#[tauri::command]
pub fn permissions() -> Permissions {
    #[cfg(target_os = "macos")]
    {
        Permissions { accessibility: Some(macos_accessibility_client::accessibility::application_is_trusted()), platform: "macos" }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Permissions { accessibility: None, platform: std::env::consts::OS }
    }
}

/// Ask macOS to show the Accessibility prompt (no-op elsewhere). Returns the current state.
#[tauri::command]
pub fn request_accessibility() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_accessibility_client::accessibility::application_is_trusted_with_prompt()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

#[tauri::command]
pub fn hotkey_choices() -> Vec<(String, String)> {
    crate::hotkey::CHOICES.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// Type a short string after a delay, so the user can click into a text field first.
#[tauri::command]
pub async fn insert_test(sh: Sh<'_>, text: String, delay_ms: Option<u64>) -> Result<(), String> {
    let mode = sh.settings.lock().unwrap().insert_mode.clone();
    tauri::async_runtime::spawn_blocking(move || {
        std::thread::sleep(std::time::Duration::from_millis(delay_ms.unwrap_or(1500)));
        crate::insert::insert(&text, &mode)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub fn show_main(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Frontend diagnostics into the app log (overlay timing while we tune live feedback).
#[tauri::command]
pub fn ui_log(msg: String) {
    log::info!("ui: {msg}");
}
