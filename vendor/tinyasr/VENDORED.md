# Vendored: tinyasr

Upstream: https://github.com/dkaraush/tinyasr (Apache-2.0, see LICENSE in this folder)
Commit: c2e03f26442ab2e4b9e14c3919a85eede2f86d84 (main, 2026-12-29)
Copied: `src/`, `include/`, `Cargo.toml`, `LICENSE`. Nothing modified.

Why vendored instead of a git dependency: the upstream repository has the model files committed, so a cargo git
dependency clones ~2 GB on every fresh build and in CI. The library itself is a few hundred KB with zero dependencies.
Model files are downloaded at runtime from https://huggingface.co/TelegramMessenger/TinyASR (see crates/lowkey-core/catalog.json).

To update: check out the new upstream commit, copy the same four items over this folder, and change the commit above.
