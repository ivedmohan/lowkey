# Gotchas (read before touching anything)

Things learned the hard way while building Lowkey. Keep this list current; add to it when you hit a new one.

## Dependencies
1. **Never add tinyasr as a cargo git dependency.** The upstream repo (github.com/dkaraush/tinyasr) has the model files committed; a git dep clones ~2 GB on every fresh build and in CI. The library source is vendored in `vendor/tinyasr` (Apache-2.0, see `vendor/tinyasr/VENDORED.md` for the pinned commit). Models are downloaded at runtime from Hugging Face using `crates/lowkey-core/catalog.json` (file sizes + sha256 from the HF tree API).
2. The vendored crate prints "profiles for the non root package will be ignored" on every build. Harmless, ignore.
3. **cpal 0.18 API** differs from older examples: `device.description()?.name()` (no `device.name()`), `build_input_stream(config_by_value, ...)` (not `&config`), `SampleRate` is a plain `u32`.
4. `Capture::start` runs the cpal stream on its own thread because `Stream` is not `Send` on every platform; it blocks until the stream is up and returns an error if the device can't be opened. Audio is resampled to 16 kHz mono by `lowkey_core::resample` (own windowed-sinc, no extra crate).

5a. **Debug builds are slower than realtime** for the int4 inference, so `tauri dev` dropped partials and never produced a final. The workspace `Cargo.toml` sets `opt-level = 3` for `tinyasr` and `lowkey-core` under `[profile.dev.package.*]`; keep that. The vendored `kernels::tests::threads_same_bits` test overflows in debug (upstream bug, passes in release), so CI runs `cargo test --workspace --exclude tinyasr`. `cargo clippy -D warnings` fails inside the vendored crate; do not add it to CI for the workspace.
5b. If the input device disappears mid-dictation (headset unplugged), cpal reports `Device disconnected` and the stream goes silent; `dictation::open_capture` reopens on the new default input while the key is still held.

## Platform permissions
5. **macOS needs two permissions**: Microphone (prompt appears on the first `Capture::start`; `src-tauri/Info.plist` carries `NSMicrophoneUsageDescription`) and Accessibility (the rdev global key listener and enigo typing both need it; the wizard calls `request_accessibility`). Permission is tied to the binary: in `tauri dev` that is `target/debug/lowkey`, so it may need re-granting after rebuilds. In dev the mic prompt may be attributed to the terminal that launched the app.
6. The hotkey listener (`rdev::listen`) fails with `ListenError` if Accessibility is missing; the error is surfaced in `Status.hotkey_error`. Fn on macOS is rdev `Key::Function`; Right Option is `AltGr`; Ctrl+Win on Windows is `ControlLeft` + `MetaLeft`.
7. Text insertion uses enigo `text()` (unicode key events) by default; `paste` mode goes through the clipboard and restores the previous text ~600 ms later. If typing lands nowhere, the overlay probably took focus: the overlay window must stay `focus: false`, never call `set_focus` on it.

## macOS overlay (learned the hard way on 2026-12-30)
7a. **rdev crashes the whole app on macOS 26** the moment a key event arrives (it calls TSMGetInputSourceProperty from the tap thread; macOS asserts main queue -> SIGTRAP, exit 133, no panic message, crash report in ~/Library/Logs/DiagnosticReports). macOS uses `src-tauri/src/hotkey/mac.rs`: a listen-only CGEventTap at Session level reading keycodes and modifier flag bits only. rdev stays for Windows/Linux.
7b. **A plain NSWindow never shows over full-screen apps**, even with alwaysOnTop + CanJoinAllSpaces + FullScreenAuxiliary (log said `onActiveSpace=false`). `macwin.rs` swaps the overlay's class to NSPanel at startup, sets NonactivatingPanel style, status level 25, behaviour 0x151, orders it front with `orderFrontRegardless` (tao's `show()` calls makeKeyAndOrderFront). After the class swap the window chrome resets: set opaque=false, clear background, hasShadow=false, or you get a dark rectangle.
7c. **CSS shadows larger than the window margin get clipped into a rectangle** on a transparent window. The pill has a 10px margin; keep its box-shadow within that.
7d. Serde: every enum the frontend reads must be internally tagged (`#[serde(tag = "state")]`). `Phase` shipped untagged once and the overlay silently never entered "listening" (no timer, no red dot) while transcripts still streamed.
7e. `LOWKEY_DRY_INSERT=1` logs the final text instead of typing it; use it for any automated run so nothing gets typed into whatever window has focus on the tester's machine.

## Tauri
8. Transparent overlay window requires `"macOSPrivateApi": true` in `tauri.conf.json`. The app uses `ActivationPolicy::Accessory` on macOS (no dock icon); closing the main window hides it, the tray owns the lifetime (`Quit Lowkey` in the tray menu exits).
9. Tray icon on macOS uses `icon_templated(...)` (`icon_as_template` is deprecated) so it follows the menu bar colour; provide a monochrome template PNG.
10. Vite is multi-page: `index.html` (main window) and `overlay.html` (overlay). Keep both in `vite.config.ts` `rollupOptions.input`. The main window starts hidden unless `setup_done` is false.
11. Capabilities live in `src-tauri/capabilities/default.json` for windows `main` and `overlay`. If the frontend needs a new core permission (e.g. clipboard, dialog), add it there and the plugin to `src-tauri/Cargo.toml` + `lib.rs`; ask before adding plugins.

## Event and command contract (frontend <-> Rust)
12. Events (`@tauri-apps/api/event` `listen`):
    - `lowkey://state` → `{ phase: { state: "idle" | "listening" | "finishing" | "inserted" | "error", chars?: number, message?: string }, lang: string }`
    - `lowkey://transcript` → `{ committed: string, open: string, tail: string }` (committed never changes; open is fairly sure; tail is the newest, least sure)
    - `lowkey://status` → `Status` (same as `get_status`)
    - `lowkey://download` → `{ pack, file, received, total, stage: "downloading" | "verifying" | "unpacking" | "done" | "error", error?: string }`
13. Commands (`invoke`): `get_settings() -> Settings`, `save_settings({ settings }) -> Status`, `get_status() -> Status`, `list_languages() -> LanguageRow[]`, `install_language({ code })` (resolves when done; progress via events), `remove_language({ code })`, `history_list({ limit?, query? }) -> Entry[]`, `history_delete({ id })`, `history_clear()`, `history_count() -> number`, `mic_test({ seconds? }) -> { device, device_rate, peak, rms }`, `permissions() -> { accessibility: boolean | null, platform }`, `request_accessibility() -> boolean`, `hotkey_choices() -> [string, string][]` (rdev chord, label), `insert_test({ text, delay_ms? })`, `show_main()`, `app_version() -> string`.
14. Types: `Settings = { languages: string[], active_language: string, hotkey: string[], insert_mode: "type" | "paste", history_enabled: boolean, history_retention_days: number, threads: number, beam: number, show_overlay: boolean, setup_done: boolean }`. `Status = { engine: { state: "not_configured" } | { state: "missing", language, pack } | { state: "loading", pack } | { state: "ready", pack, langs: string[], active: string } | { state: "error", message }, hotkey: string[], hotkey_label: string, hotkey_error: string | null, mic_device: string | null, installed_packs: string[] }`. `LanguageRow = { code, name, pack, pack_size, installed }`. `Entry = { id, ts_ms, text, lang, duration_ms, app: string | null }`.
15. Language codes: the catalog uses base codes ("hi", "en"); a loaded pack may expose script variants ("hi", "hi-Deva", "mr-Deva", "uz-Cyrl"). `active_language` may be either; Rust resolves it with `resolve_lang`. When `Status.engine.state === "ready"`, `engine.langs` lists the variants the user may pick from.
16. `hotkey` is a list of rdev key names that must all be held; a single entry may also be written `"ControlLeft+MetaLeft"`. Use `hotkey_choices()` for the picker and `Status.hotkey_label` for display.

## Frontend
20. Language codes are not unique across packs (English is in four). `list_languages` returns one row per code with the pack Rust would pick (an installed one first); key rows by code.
21. The main window starts hidden once setup is done; `LOWKEY_SHOW=1` shows it on start for testing. A window capture is blank until it is shown.
22. All invoke/listen/openUrl calls in the webview go through `src/tauri.ts`, which serves mock data in a plain browser (`npm run dev`, http://localhost:1420/?tab=history|languages|settings|about, `?setup=0&step=N` for the wizard, `/overlay.html` plays a scripted sequence). Mock data is labelled "Generated mock entry" / "MOCK" / "(browser mock)". Review designs there with screenshots before touching the real app.
23. `npx tauri icon` also creates `android/` and `ios/` icon folders; delete them, this is desktop-only. The tray uses `src-tauri/icons/tray-template@2x.png` (black glyph on transparent) as a macOS template image.
24. The hotkey listener retries every 2 s until it can start, so granting Accessibility does not need an app restart.

## Process
17. Numbers in the README/site come only from `cargo run --release -p lowkey-bench -- file <pack> <lang> <wav> [threads]` output, saved under `bench/results/<date>-<machine>.txt` and quoted from there, with machine, pack and clip named. Never type a number by hand.
18. No `Co-Authored-By` or AI attribution in commits. Agents do not commit; the integrator commits.
19. `LOWKEY_SELF_TEST=<secs>` makes the app hold a virtual hotkey once the engine is ready and log the text instead of typing it; it is for loopback tests only.
