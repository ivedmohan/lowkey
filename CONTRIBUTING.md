# Contributing

Bug reports and small, focused pull requests are welcome.

## Build

```sh
npm ci
npm run tauri dev        # run the app
cargo build --workspace  # Rust only
cargo test --workspace --exclude tinyasr
```

Linux needs: `libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libasound2-dev libxdo-dev libxtst-dev libx11-dev libxi-dev`.

## Before you open a PR

- Read `GOTCHAS.md`. It lists the traps we already fell into (vendored tinyasr, cpal 0.18 API, macOS permissions, the frontend/Rust event contract).
- Do not modify `vendor/tinyasr`. It is an unmodified copy of upstream; fixes belong upstream at https://github.com/dkaraush/tinyasr.
- Do not add tinyasr as a git dependency (the upstream repo carries ~2 GB of model files).
- Performance numbers in docs come only from `lowkey-bench` output, with machine, pack and clip named. See `crates/lowkey-bench/README.md`.
- Keep PRs to one change. Say which OS you tested on.

By contributing you agree that your contributions are licensed under Apache-2.0.
