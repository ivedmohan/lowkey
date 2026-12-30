#!/bin/sh
# Lowkey installer for macOS (arm64, x86_64) and Linux (x86_64).
#   curl -fsSL https://raw.githubusercontent.com/ivedmohan/lowkey/main/scripts/install.sh | sh
# Env: LOWKEY_VERSION=vX.Y.Z pins a release (default: latest). LOWKEY_DRY_RUN=1 prints URLs, downloads nothing.
set -eu

REPO="ivedmohan/lowkey"
DRY="${LOWKEY_DRY_RUN:-}"
say() { printf '%s\n' "$*"; }
die() { printf 'lowkey install: %s\n' "$*" >&2; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || die "needs '$1'"; }
need curl; need uname

# Resolve the tag. "latest" follows the GitHub redirect (no API token, no jq needed).
TAG="${LOWKEY_VERSION:-}"
if [ -z "$TAG" ]; then
  TAG=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest" 2>/dev/null | sed -n 's#.*/tag/##p') || TAG=""
  if [ -z "$TAG" ]; then
    [ -n "$DRY" ] || die "could not find the latest release; set LOWKEY_VERSION=vX.Y.Z"
    TAG="v0.1.0"; say "(dry run: no published release found, assuming $TAG)"
  fi
fi
case "$TAG" in v*) ;; *) TAG="v$TAG" ;; esac
VER="${TAG#v}"
BASE="https://github.com/$REPO/releases/download/$TAG"

# Asset names follow tauri-action's defaults (productName "Lowkey"). They are assumed, not observed:
# CHECK THEM AGAINST THE FIRST REAL RELEASE and fix only these lines if they differ.
OS=$(uname -s); ARCH=$(uname -m)
case "$OS/$ARCH" in
  Darwin/arm64)  ASSET="Lowkey_aarch64.app.tar.gz"; DMG="Lowkey_${VER}_aarch64.dmg" ;;
  Darwin/x86_64) ASSET="Lowkey_x64.app.tar.gz";     DMG="Lowkey_${VER}_x64.dmg" ;;
  Linux/x86_64)  ASSET="Lowkey_${VER}_amd64.AppImage"; DMG="" ;;
  *) die "no prebuilt binary for $OS/$ARCH; build from source (see README)" ;;
esac

say "Lowkey $TAG for $OS/$ARCH"
if [ -n "$DRY" ]; then
  say "would fetch: $BASE/$ASSET"
  say "would fetch: $BASE/$ASSET.sha256 (optional checksum)"
  [ -n "$DMG" ] && say "fallback if missing: $BASE/$DMG"
  exit 0
fi

TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT INT TERM
fetch() { curl -fSL --progress-bar -o "$2" "$1"; }

if ! fetch "$BASE/$ASSET" "$TMP/$ASSET"; then
  [ -n "$DMG" ] || die "download failed: $BASE/$ASSET"
  say "$ASSET not in this release, using $DMG"; ASSET="$DMG"
  fetch "$BASE/$ASSET" "$TMP/$ASSET" || die "download failed: $BASE/$ASSET"
fi
say "downloaded $BASE/$ASSET"

# Release workflow does not publish .sha256 files yet; verify when present, say so when not.
if curl -fsSL -o "$TMP/sum" "$BASE/$ASSET.sha256" 2>/dev/null; then
  want=$(cut -d' ' -f1 < "$TMP/sum")
  if command -v sha256sum >/dev/null 2>&1; then got=$(sha256sum "$TMP/$ASSET" | cut -d' ' -f1)
  else got=$(shasum -a 256 "$TMP/$ASSET" | cut -d' ' -f1); fi
  [ "$want" = "$got" ] || die "sha256 mismatch for $ASSET (expected $want, got $got)"
  say "sha256 verified: $got"
else
  say "no $ASSET.sha256 published for $TAG; checksum NOT verified (download was over HTTPS from GitHub)"
fi

if [ "$OS" = "Darwin" ]; then
  APP="/Applications/Lowkey.app"
  SUDO=""; [ -w /Applications ] || SUDO="sudo"
  case "$ASSET" in
    *.tar.gz) tar -xzf "$TMP/$ASSET" -C "$TMP" ;;
    *.dmg) MNT="$TMP/mnt"; mkdir -p "$MNT"
           hdiutil attach -nobrowse -quiet -mountpoint "$MNT" "$TMP/$ASSET"
           cp -R "$MNT/Lowkey.app" "$TMP/"; hdiutil detach -quiet "$MNT" ;;
  esac
  [ -d "$TMP/Lowkey.app" ] || die "Lowkey.app not found in $ASSET"
  [ -e "$APP" ] && { $SUDO rm -rf "$APP"; say "removed old $APP"; }
  $SUDO mv "$TMP/Lowkey.app" "$APP"
  # Builds are not signed or notarized yet. curl does not set the quarantine flag, so Gatekeeper's
  # "unidentified developer" prompt should not appear; clearing it anyway covers files copied from a
  # browser download. This only touches Lowkey.app.
  $SUDO xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true
  say "installed $APP"
  say "next: open -a Lowkey, then grant Microphone and Accessibility when asked"
else
  BIN="$HOME/.local/bin"; DESK="$HOME/.local/share/applications"
  mkdir -p "$BIN" "$DESK"
  mv "$TMP/$ASSET" "$BIN/lowkey"; chmod +x "$BIN/lowkey"
  say "installed $BIN/lowkey (AppImage)"
  cat > "$DESK/lowkey.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Lowkey
Comment=Hold a key, talk, text appears. Local speech to text.
Exec=$BIN/lowkey
Terminal=false
Categories=Utility;Accessibility;
DESKTOP
  say "wrote $DESK/lowkey.desktop"
  case ":$PATH:" in *":$BIN:"*) ;; *) say "note: $BIN is not on your PATH" ;; esac
  say "note: AppImages need FUSE 2 (Ubuntu 22.04+: sudo apt install libfuse2). X11 only for now."
  say "next: run 'lowkey' or open Lowkey from your app menu"
fi
