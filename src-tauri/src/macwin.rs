//! macOS-only window handling Tauri does not expose: the overlay must float above full-screen apps on every Space
//! without ever becoming key. tao's `show()` calls makeKeyAndOrderFront, so we order the window ourselves.
use tauri::{Manager, Runtime};

#[cfg(target_os = "macos")]
fn with_overlay<R: Runtime>(app: &tauri::AppHandle<R>, f: impl FnOnce(&objc2_app_kit::NSWindow) + Send + 'static) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(w) = app2.get_webview_window("overlay") else { return };
        let Ok(ptr) = w.ns_window() else { return };
        // SAFETY: ns_window() returns a live NSWindow* for this window, and we are on the main thread.
        let win: &objc2_app_kit::NSWindow = unsafe { &*(ptr as *const objc2_app_kit::NSWindow) };
        f(win);
    });
}

#[cfg(target_os = "macos")]
fn apply_panel_flags(win: &objc2_app_kit::NSWindow) {
    use objc2_app_kit::{NSStatusWindowLevel, NSWindowCollectionBehavior};
    win.setLevel(NSStatusWindowLevel);
    win.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    win.setHidesOnDeactivate(false);
    win.setHasShadow(false);
}

/// Called once at startup. Turns the overlay NSWindow into a non-activating NSPanel: only panels reliably appear
/// over full-screen apps on every Space without stealing focus. NSPanel adds no instance variables over NSWindow,
/// so swapping the class of the live object is the same trick tauri-nspanel uses.
#[cfg(target_os = "macos")]
pub fn make_overlay_panel<R: Runtime>(app: &tauri::AppHandle<R>) {
    use objc2::ClassType;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSPanel, NSWindowStyleMask};
    with_overlay(app, |win| {
        let obj: &AnyObject = win;
        // SAFETY: NSPanel is a subclass of NSWindow with no extra ivars; the object stays valid.
        unsafe { AnyObject::set_class(obj, NSPanel::class()) };
        let panel: &NSPanel = unsafe { &*(win as *const objc2_app_kit::NSWindow as *const NSPanel) };
        panel.setStyleMask(panel.styleMask() | NSWindowStyleMask::NonactivatingPanel);
        panel.setFloatingPanel(true);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setWorksWhenModal(true);
        // the class swap resets the window chrome: keep it fully transparent, the pill draws its own shadow
        win.setOpaque(false);
        win.setBackgroundColor(Some(&objc2_app_kit::NSColor::clearColor()));
        win.setHasShadow(false);
        apply_panel_flags(win);
        log::info!("overlay: panel class={:?} level={} behavior={:#x} style={:#x}", obj.class().name(), win.level(), win.collectionBehavior().0, panel.styleMask().0);
    });
}

/// Show without making the window key (keeps the user's app focused and works on full-screen Spaces).
#[cfg(target_os = "macos")]
pub fn show_overlay_window<R: Runtime>(app: &tauri::AppHandle<R>) {
    with_overlay(app, |win| {
        apply_panel_flags(win);
        win.orderFrontRegardless();
        log::info!("overlay shown: level={} behavior={:#x} visible={} onActiveSpace={}", win.level(), win.collectionBehavior().0, win.isVisible(), win.isOnActiveSpace());
    });
}

#[cfg(target_os = "macos")]
pub fn hide_overlay_window<R: Runtime>(app: &tauri::AppHandle<R>) {
    with_overlay(app, |win| win.orderOut(None));
}

#[cfg(not(target_os = "macos"))]
pub fn make_overlay_panel<R: Runtime>(_app: &tauri::AppHandle<R>) {}

#[cfg(not(target_os = "macos"))]
pub fn show_overlay_window<R: Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(w) = app.get_webview_window("overlay") {
        if let Err(e) = w.show() {
            log::error!("overlay show failed: {e}");
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn hide_overlay_window<R: Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(w) = app.get_webview_window("overlay") {
        let _ = w.hide();
    }
}
