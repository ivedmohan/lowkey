# Lowkey

[![CI](https://github.com/ivedmohan/lowkey/actions/workflows/ci.yml/badge.svg)](https://github.com/ivedmohan/lowkey/actions/workflows/ci.yml)

Website and downloads: **https://ivedmohan.github.io/lowkey/**

Hold a key, talk, let go: the text appears where your cursor is, in any app. Lowkey is push-to-talk dictation that runs fully on your machine on [TinyASR](https://github.com/dkaraush/tinyasr), Telegram's open-source speech recognition model. 75 languages, ~30–38 MB per language pack, no account, no cloud, no subscription. macOS, Windows and Linux (X11).

## Install

macOS (Apple Silicon and Intel) and Linux (x86_64):

```sh
curl -fsSL https://raw.githubusercontent.com/ivedmohan/lowkey/main/scripts/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/ivedmohan/lowkey/main/scripts/install.ps1 | iex
```

Or download a `.dmg`, `.msi`, `-setup.exe`, `.AppImage`, `.deb` or `.rpm` from [Releases](https://github.com/ivedmohan/lowkey/releases). The scripts are short; read them first if you like. `LOWKEY_VERSION=v0.1.0` pins a version, `LOWKEY_DRY_RUN=1` prints what would be downloaded and stops.

**Builds are not code-signed yet.** What that means:

- **macOS**: a `.dmg` downloaded with a browser gets the quarantine flag, so the first open shows "Lowkey cannot be opened because it is from an unidentified developer". Right-click the app, choose Open, confirm. The install script does not hit this: curl does not set the flag, and the script clears it on `/Applications/Lowkey.app` anyway.
- **Windows**: SmartScreen shows "Windows protected your PC". Click "More info", then "Run anyway".
- **Linux**: nothing changes. AppImages need FUSE 2 (`sudo apt install libfuse2` on Ubuntu 22.04 and later).

### From source

Needs Rust (stable) and Node 22 or newer.

```sh
git clone https://github.com/ivedmohan/lowkey && cd lowkey
npm ci
npm run tauri build      # bundles land in target/release/bundle/
```

Use `npm run tauri build` rather than a bare `cargo build --release`: the Tauri CLI builds the web UI first and embeds it in the binary.

On Linux (Debian/Ubuntu) install the system libraries first:

```sh
sudo apt install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf \
  libasound2-dev libxdo-dev libxtst-dev libx11-dev libxi-dev
```

## Measured on a MacBook Air M4, 2026-12-30

Pack `en-ru-uk`, language `en`, one 10.43 s English clip of synthetic speech generated with macOS text-to-speech (`bench/audio/en16k.wav`), run through [`lowkey-bench`](crates/lowkey-bench/README.md). The full output, including the transcripts, is committed as [`bench/results/2026-12-30-macbook-air-m4.txt`](bench/results/2026-12-30-macbook-air-m4.txt).

```
$ cargo run --release -p lowkey-bench -- file en-ru-uk en bench/audio/en16k.wav 4
pack=en-ru-uk lang=en threads=4 langs=["en", "ru", "uk"] load=125ms audio=10.43s rss_after_load=62MB
FILE   beam4: 0.097s  (107x realtime)
STREAM compute 1.070s for 10.43s audio (10x realtime), partial updates=30, first partial after 0.10s of audio
rss_end=120MB
```

| Threads | Full pass | Streaming compute | First words | RSS at end |
|---|---|---|---|---|
| 4 | 0.097 s (107x realtime) | 1.070 s for 10.43 s (10x realtime) | after 0.10 s of audio | 120 MB |
| 1 | 0.234 s (45x realtime) | 1.917 s for 10.43 s (5x realtime) | after 0.10 s of audio | 108 MB |

- **Full pass**: the second, higher-accuracy decode that runs over the whole recording when you release the key.
- **Streaming compute**: total time spent producing the live text you see while holding the key (the clip is fed as fast as possible, so this is compute, not wall time of speaking).
- **First words**: how much audio is needed before the first partial text appears.

These are the model's speed and memory numbers on this one machine, not an accuracy benchmark. For word error rates see TinyASR's own [benchmark page](https://dkaraush.github.io/tinyasr/benchmark.html).

## How it works

```
global key listener (rdev)
  -> mic capture (cpal) -> resample to 16 kHz mono
  -> TinyASR streaming session (live text in the overlay)
  -> key released: full-context decode of the whole recording
  -> text typed into the focused app (enigo), or pasted via the clipboard
```

- Speech recognition is the [tinyasr](https://github.com/dkaraush/tinyasr) Rust library, vendored unmodified in `vendor/tinyasr`.
- Language packs download from [Hugging Face](https://huggingface.co/TelegramMessenger/TinyASR) the first time you pick a language. Each file is checked against the sha256 in `crates/lowkey-core/catalog.json` before it is used. Some packs cover several languages (for example `en-ru-uk`).
- History is a local SQLite file holding the text, language and time of each dictation. 30-day retention by default, adjustable, can be turned off. No audio is ever written to disk.
- Paste mode puts the text on the clipboard, pastes, and restores your previous clipboard text shortly after.

Where things live:

| | Models | Settings and history (`settings.json`, `history.sqlite`) |
|---|---|---|
| macOS | `~/Library/Application Support/lowkey/models/` | `~/Library/Application Support/lowkey/` |
| Windows | `%APPDATA%\lowkey\models\` | `%APPDATA%\lowkey\` |
| Linux | `~/.local/share/lowkey/models/` | `~/.config/lowkey/` |

Delete those folders to remove models, settings and history.

## Hotkeys

| | Default |
|---|---|
| macOS | Fn |
| Windows | Ctrl+Win |
| Linux | Right Ctrl |

Hold to talk, release to insert. Change it in Settings.

## Permissions

- **macOS**: Microphone, to hear you (asked on first use). Accessibility, because listening for a global hotkey and typing into other apps both go through the accessibility APIs. Without it the hotkey does nothing. Both are tied to the app binary, so a rebuild or reinstall can ask again.
- **Windows**: microphone access for desktop apps (Settings > Privacy & security > Microphone). Nothing else.
- **Linux**: a working microphone (ALSA, or PulseAudio/PipeWire through ALSA) and an X11 session. Lowkey itself needs no root.

## Privacy

1. Audio never leaves your machine and is never saved to disk.
2. The only network requests are language-pack downloads from Hugging Face, when you install a pack.
3. No account, no telemetry, no analytics.
4. Transcript history stays in a local SQLite file; turn it off or shorten retention in Settings.
5. The code is Apache-2.0; read it.

## Status and roadmap

v0.1: push-to-talk dictation, local history, language packs.

Next:
- Recording / notes mode for longer dictation
- Linux Wayland
- Signed and notarized builds
- Hinglish pack

Known limits:
- Wayland: global hotkeys do not work there yet; use an X11 session for now.
- The Fn key is not visible to the OS on some external keyboards on macOS. Pick another hotkey if holding Fn does nothing.

## Compared to

Rows marked "check" are things I am not sure of; corrections welcome.

| | Lowkey | Wispr Flow | Handy | VoiceInk |
|---|---|---|---|---|
| Where speech is processed | On-device | Cloud | On-device | On-device |
| Price | Free | Subscription (free tier: check) | Free | Paid once (check) |
| Source | Apache-2.0 | Closed | Open source (MIT: check) | Source on GitHub (license: check) |
| Platforms | macOS, Windows, Linux (X11) | macOS, Windows (others: check) | macOS, Windows, Linux | macOS |
| Speech model | TinyASR, ~30–38 MB per pack | Cloud | Whisper (whisper.cpp) or Parakeet, larger models | Whisper (check) |

The main differences from the other on-device options are the small per-language packs and the Apache-2.0 license.

## License

Apache-2.0, see [LICENSE](LICENSE) and [NOTICE](NOTICE).

TinyASR (the library and the models) is Apache-2.0 by Telegram. A copy of the library is vendored in [`vendor/tinyasr`](vendor/tinyasr) with the pinned upstream commit in `VENDORED.md`. Models are not bundled; they are downloaded from Hugging Face at runtime.

## Credits

- [TinyASR](https://github.com/dkaraush/tinyasr) and the [TinyASR models](https://huggingface.co/TelegramMessenger/TinyASR) by Dmytro Karaush / Telegram. Lowkey is a thin app around their work.
- [Tauri](https://tauri.app), [cpal](https://github.com/RustAudio/cpal), [rdev](https://github.com/Narsil/rdev), [enigo](https://github.com/enigo-rs/enigo), [rusqlite](https://github.com/rusqlite/rusqlite).
- Wispr Flow, for the hold-Fn-to-talk interaction and default hotkeys this borrows.
