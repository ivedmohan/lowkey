mod commands;
mod dictation;
mod history;
mod hotkey;
mod insert;
mod macwin;
mod settings;

use dictation::Shared;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::WindowEvent;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let settings = settings::Settings::load();
    let history = history::History::open().expect("open history db");
    let _ = history.prune(settings.history_retention_days);
    let shared = Arc::new(Shared::new(settings, history).expect("init state"));

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(shared.clone())
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::save_settings,
            commands::get_status,
            commands::list_languages,
            commands::install_language,
            commands::remove_language,
            commands::history_list,
            commands::history_delete,
            commands::history_clear,
            commands::history_count,
            commands::mic_test,
            commands::permissions,
            commands::request_accessibility,
            commands::hotkey_choices,
            commands::insert_test,
            commands::show_main,
            commands::app_version,
            commands::ui_log,
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            // tray
            let status_item = MenuItem::with_id(app, "status", "Starting…", false, None::<&str>)?;
            let open = MenuItem::with_id(app, "open", "Open Lowkey", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit Lowkey", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&status_item, &PredefinedMenuItem::separator(app)?, &open, &quit])?;
            *shared.tray_status.lock().unwrap() = Some(status_item);
            let tray = TrayIconBuilder::with_id("main");
            #[cfg(target_os = "macos")]
            let tray = {
                // monochrome template image so the glyph follows the menu bar colour
                let png = include_bytes!("../icons/tray-template@2x.png");
                let icon = tauri::image::Image::from_bytes(png).expect("tray template icon");
                tray.icon_templated(icon)
            };
            #[cfg(not(target_os = "macos"))]
            let tray = tray.icon(app.default_window_icon().cloned().expect("window icon"));
            tray
                .menu(&menu)
                .show_menu_on_left_click(true)
                .tooltip("Lowkey")
                .on_menu_event(|app, ev| match ev.id().as_ref() {
                    "open" => commands::show_main(app.clone()),
                    "quit" => {
                        log::info!("quit from tray menu");
                        app.exit(0)
                    }
                    _ => {}
                })
                .build(app)?;

            // first run: show the window. LOWKEY_SHOW=1 shows it on every start (used when testing).
            if !shared.settings.lock().unwrap().setup_done || std::env::var_os("LOWKEY_SHOW").is_some() {
                commands::show_main(app.handle().clone());
            }

            macwin::make_overlay_panel(app.handle());

            // engine
            shared.load_engine(app.handle());

            // LOWKEY_SELF_TEST=<seconds>: once the engine is ready, hold the virtual hotkey for that long, then release.
            // Text is logged instead of typed. Used by the loopback test in CI/dev; never set in normal use.
            if let Ok(secs) = std::env::var("LOWKEY_SELF_TEST").map(|v| v.parse::<u64>().unwrap_or(8)) {
                let sh3 = shared.clone();
                let app3 = app.handle().clone();
                std::thread::spawn(move || {
                    for _ in 0..200 {
                        if matches!(sh3.status().engine, dictation::EngineStatus::Ready { .. }) {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                    log::info!("self-test: hotkey down for {secs}s");
                    sh3.on_hotkey(&app3, hotkey::HotkeyEvent::Down);
                    std::thread::sleep(std::time::Duration::from_secs(secs));
                    sh3.on_hotkey(&app3, hotkey::HotkeyEvent::Up);
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    log::info!("self-test: done");
                    app3.exit(0);
                });
            }

            // hotkey listener
            let (tx, rx) = std::sync::mpsc::channel::<hotkey::HotkeyEvent>();
            let chord = shared.chord.clone();
            let sh_err = shared.clone();
            let app_err = app.handle().clone();
            std::thread::Builder::new().name("lowkey-hotkey".into()).spawn(move || {
                // On macOS the listener fails until Accessibility is granted; keep retrying so the user does not
                // have to restart the app after clicking the checkbox in System Settings.
                let mut attempt = 0u32;
                loop {
                    let chord = chord.clone();
                    let tx = tx.clone();
                    let sh_ok = sh_err.clone();
                    let app_ok = app_err.clone();
                    let res = hotkey::listen(
                        move || {
                            // first callback means the tap is live: clear any earlier error once
                            if sh_ok.hotkey_error.lock().unwrap().take().is_some() {
                                let _ = tauri::Emitter::emit(&app_ok, dictation::EV_STATUS, sh_ok.status());
                            }
                            chord.lock().unwrap().clone()
                        },
                        tx,
                    );
                    let Err(e) = res else { break };
                    attempt += 1;
                    if attempt == 1 || attempt % 30 == 0 {
                        log::warn!("hotkey listener not available ({e}); retrying");
                    }
                    *sh_err.hotkey_error.lock().unwrap() = Some(e);
                    let _ = tauri::Emitter::emit(&app_err, dictation::EV_STATUS, sh_err.status());
                    std::thread::sleep(std::time::Duration::from_secs(2));
                }
            })?;
            let sh2 = shared.clone();
            let app2 = app.handle().clone();
            std::thread::Builder::new().name("lowkey-dictation".into()).spawn(move || {
                while let Ok(ev) = rx.recv() {
                    sh2.on_hotkey(&app2, ev);
                }
            })?;
            Ok(())
        })
        .on_window_event(|window, event| {
            // closing the main window hides it; the app lives in the tray
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
