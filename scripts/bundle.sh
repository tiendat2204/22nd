#!/usr/bin/env bash
# Assemble (and optionally sign/install) 22nd.app.
# usage: scripts/bundle.sh [--frontend egui|gpui] [--bin-dir DIR] [--out DIR] [--icon FILE]
#                          [--no-sign] [--install] [--install-dir DIR]
# --frontend picks the app binary: gpui (default, the macOS daily build) bundles `22nd-gpui`,
# egui bundles `22nd` (kept for Windows until its gpui port)
# (crates/app-gpui, its own workspace, built through crates/app-gpui/scripts/cargo.sh into
# ${GPUI_TARGET_DIR:-$HOME/.cache/22nd-gpui-target}). Same bundle id, daemon, icon, licences
# and signing either way. --bin-dir DIR takes both binaries from DIR instead of building.
# The daemon is built with `--features ghostty`: new sessions run on libghostty-vt (Ghostty, MIT,
# linked statically; TWENTY2ND_ENGINE=alacritty is the fallback), so every bundle needs the
# libghostty-vt prefix (GHOSTTY_VT_PREFIX, default ~/.cache/22nd-ghostty/vt-<version>) made by
# scripts/ghostty/build-libghostty-vt.sh, and carries its licence texts.
# The last stdout line is the bundle path; with --install, "installed <path>" precedes it.
set -euo pipefail
command -v cargo >/dev/null 2>&1 || { [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"; }

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR=""
FRONTEND="gpui"
OUT="$ROOT/target/bundle"
ICON="$ROOT/crates/app/assets/icon/22nd.icns"
SIGN=1
INSTALL=0
INSTALL_DIR="/Applications"
BUNDLE_ID="io.github.tiendat2204.22nd"

die() { echo "bundle.sh: $*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case "$1" in
    --frontend) FRONTEND="${2:?--frontend needs a value}"; shift 2 ;;
    --bin-dir) BIN_DIR="${2:?--bin-dir needs a value}"; shift 2 ;;
    --out) OUT="${2:?--out needs a value}"; shift 2 ;;
    --icon) ICON="${2:?--icon needs a value}"; shift 2 ;;
    --no-sign) SIGN=0; shift ;;
    --install) INSTALL=1; shift ;;
    --install-dir) INSTALL_DIR="${2:?--install-dir needs a value}"; shift 2 ;;
    *) die "unknown argument: $1" ;;
  esac
done

case "$FRONTEND" in
  egui) APP_BIN="22nd" ;;
  gpui) APP_BIN="22nd-gpui" ;;
  *) die "unknown frontend: $FRONTEND (expected egui or gpui)" ;;
esac

# libghostty-vt: the archive the daemon links and the licence texts the bundle ships. Checked
# before any build, so a missing prefix fails at once and names the script that makes it.
VT_VERSION="$(sed -n 's/^GHOSTTY_VT_VERSION=//p' "$ROOT/scripts/ghostty/versions.env")"
[ -n "$VT_VERSION" ] || die "scripts/ghostty/versions.env does not set GHOSTTY_VT_VERSION"
VT_PREFIX="${GHOSTTY_VT_PREFIX:-$HOME/.cache/22nd-ghostty/vt-$VT_VERSION}"
[ -f "$VT_PREFIX/lib/libghostty-vt.a" ] && [ -f "$VT_PREFIX/share/licenses/LICENSE-ghostty.txt" ] \
  || die "libghostty-vt not found at $VT_PREFIX: run scripts/ghostty/build-libghostty-vt.sh"

if [ -n "$BIN_DIR" ]; then
  APP_SRC="$BIN_DIR/$APP_BIN"
  DAEMON_SRC="$BIN_DIR/22nd-daemon"
else
  MAIN_TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
  # The daemon alone gets the feature (one build each, so the app never links libghostty-vt).
  (cd "$ROOT" && GHOSTTY_VT_PREFIX="$VT_PREFIX" \
    cargo build --release -p twenty2nd-daemon --bin 22nd-daemon --features ghostty) >&2
  if [ "$FRONTEND" = egui ]; then
    (cd "$ROOT" && cargo build --release -p twenty2nd) >&2
    APP_SRC="$MAIN_TARGET/release/22nd"
  else
    "$ROOT/crates/app-gpui/scripts/cargo.sh" build --release --bin 22nd-gpui >&2
    APP_SRC="${GPUI_TARGET_DIR:-$HOME/.cache/22nd-gpui-target}/release/22nd-gpui"
  fi
  DAEMON_SRC="$MAIN_TARGET/release/22nd-daemon"
fi

for f in "$APP_SRC" "$DAEMON_SRC"; do
  [ -f "$f" ] || die "missing binary: $f"
done
[ -f "$ICON" ] || die "missing icon: $ICON"

# One version for both frontends: the shared core crate's (bundle-test checks that the app
# crates carry the same one).
PKG="$(cd "$ROOT" && cargo pkgid -p twenty2nd-core)"
VERSION="${PKG##*[@#]}"
[ -n "$VERSION" ] || die "cannot derive version from '$PKG'"

mkdir -p "$OUT"
TMP="$OUT/.22nd.app.tmp.$$"
INSTALL_TMP=""
cleanup() { rm -rf "$TMP"; [ -z "$INSTALL_TMP" ] || rm -rf "$INSTALL_TMP"; }
trap cleanup EXIT

C="$TMP/Contents"
mkdir -p "$C/MacOS" "$C/Resources/licenses"
install -m 0755 "$APP_SRC" "$C/MacOS/$APP_BIN"
install -m 0755 "$DAEMON_SRC" "$C/MacOS/22nd-daemon"
cp "$ICON" "$C/Resources/22nd.icns"
printf 'APPL????' > "$C/PkgInfo"

cp "$ROOT/LICENSE" "$C/Resources/licenses/LICENSE"
cp "$ROOT/crates/design/assets/fonts/OFL.txt" "$C/Resources/licenses/OFL-IBMPlexMono.txt"
DOTO_OFL="$ROOT/crates/design/assets/fonts/OFL-Doto.txt"
if [ -f "$DOTO_OFL" ]; then
  cp "$DOTO_OFL" "$C/Resources/licenses/OFL-Doto.txt"
else
  echo "bundle.sh: warning: $DOTO_OFL not found, Doto licence not bundled" >&2
fi
# libghostty-vt: Ghostty's MIT notice as LICENSE-libghostty-vt.txt, then one LICENSE-<dep>*.txt
# per bundled dependency. The sys crate's committed copies first, then the prefix's, which come
# from the very tarballs the linked archive was built from and so win where both have a file.
copy_vt_licences() { # dir
  local f name
  for f in "$1"/LICENSE-*; do
    [ -f "$f" ] || continue
    name="$(basename "$f")"
    [ "$name" != LICENSE-ghostty.txt ] || name=LICENSE-libghostty-vt.txt
    cp "$f" "$C/Resources/licenses/$name"
  done
}
copy_vt_licences "$ROOT/crates/ghostty-vt-sys/licenses"
copy_vt_licences "$VT_PREFIX/share/licenses"

P="$C/Info.plist"
plutil -create xml1 "$P"
ins() { plutil -insert "$1" "-$2" "$3" "$P"; }
ins CFBundleExecutable string "$APP_BIN"
ins CFBundleIdentifier string "$BUNDLE_ID"
ins CFBundleName string 22nd
ins CFBundleDisplayName string 22nd
ins CFBundleIconFile string 22nd
ins CFBundlePackageType string APPL
ins CFBundleInfoDictionaryVersion string 6.0
ins CFBundleDevelopmentRegion string en
ins CFBundleShortVersionString string "$VERSION"
ins CFBundleVersion string "$VERSION"
ins LSMinimumSystemVersion string 11.0
ins LSApplicationCategoryType string public.app-category.developer-tools
ins NSHighResolutionCapable bool true
ins NSSupportsAutomaticGraphicsSwitching bool true
ins NSHumanReadableCopyright string "MIT License"

if [ "$SIGN" -eq 1 ]; then
  xattr -cr "$TMP"
  codesign --force --sign - --identifier "$BUNDLE_ID.daemon" "$C/MacOS/22nd-daemon" >/dev/null 2>&1 \
    || die "codesign failed for $C/MacOS/22nd-daemon"
  codesign --force --sign - --identifier "$BUNDLE_ID" "$TMP" >/dev/null 2>&1 \
    || die "codesign failed for $TMP"
  codesign --verify --strict --verbose=2 "$TMP" >/dev/null 2>&1 || die "signature verification failed"
fi

rm -rf "$OUT/22nd.app"
mv "$TMP" "$OUT/22nd.app"

if [ "$INSTALL" -eq 1 ]; then
  DEST="$INSTALL_DIR/22nd.app"
  if [ -e "$DEST" ]; then
    existing="$(plutil -extract CFBundleIdentifier raw "$DEST/Contents/Info.plist" 2>/dev/null || true)"
    [ "$existing" = "$BUNDLE_ID" ] || die "refusing to replace $DEST: not a 22nd bundle"
  fi
  mkdir -p "$INSTALL_DIR"
  INSTALL_TMP="$INSTALL_DIR/.22nd.app.tmp.$$"
  ditto "$OUT/22nd.app" "$INSTALL_TMP"
  rm -rf "$DEST"
  mv "$INSTALL_TMP" "$DEST"
  INSTALL_TMP=""
  if [ "$SIGN" -eq 1 ]; then
    codesign --verify --strict "$DEST" >/dev/null 2>&1 || die "installed copy failed signature check: $DEST"
  fi
  echo "installed $DEST"
  if pgrep -x 22nd >/dev/null 2>&1 || pgrep -x 22nd-gpui >/dev/null 2>&1; then
    echo "quit and reopen 22nd to switch to the new build (sessions are kept)"
  fi
fi

echo "$OUT/22nd.app"
