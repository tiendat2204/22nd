#!/usr/bin/env bash
# Assemble (and optionally sign/install) 22nd.app.
# usage: scripts/bundle.sh [--bin-dir DIR] [--out DIR] [--icon FILE] [--no-sign]
#                          [--install] [--install-dir DIR]
# The last stdout line is the bundle path; with --install, "installed <path>" precedes it.
set -euo pipefail
command -v cargo >/dev/null 2>&1 || { [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"; }

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR=""
OUT="$ROOT/target/bundle"
ICON="$ROOT/crates/app/assets/icon/22nd.icns"
SIGN=1
INSTALL=0
INSTALL_DIR="/Applications"
BUNDLE_ID="io.github.tiendat2204.22nd"

die() { echo "bundle.sh: $*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case "$1" in
    --bin-dir) BIN_DIR="${2:?--bin-dir needs a value}"; shift 2 ;;
    --out) OUT="${2:?--out needs a value}"; shift 2 ;;
    --icon) ICON="${2:?--icon needs a value}"; shift 2 ;;
    --no-sign) SIGN=0; shift ;;
    --install) INSTALL=1; shift ;;
    --install-dir) INSTALL_DIR="${2:?--install-dir needs a value}"; shift 2 ;;
    *) die "unknown argument: $1" ;;
  esac
done

if [ -z "$BIN_DIR" ]; then
  (cd "$ROOT" && cargo build --release -p twenty2nd -p twenty2nd-daemon) >&2
  BIN_DIR="$ROOT/target/release"
fi

for f in "$BIN_DIR/22nd" "$BIN_DIR/22nd-daemon"; do
  [ -f "$f" ] || die "missing binary: $f"
done
[ -f "$ICON" ] || die "missing icon: $ICON"

PKG="$(cd "$ROOT" && cargo pkgid -p twenty2nd)"
VERSION="${PKG##*[@#]}"
[ -n "$VERSION" ] || die "cannot derive version from '$PKG'"

mkdir -p "$OUT"
TMP="$OUT/.22nd.app.tmp.$$"
INSTALL_TMP=""
cleanup() { rm -rf "$TMP"; [ -z "$INSTALL_TMP" ] || rm -rf "$INSTALL_TMP"; }
trap cleanup EXIT

C="$TMP/Contents"
mkdir -p "$C/MacOS" "$C/Resources/licenses"
install -m 0755 "$BIN_DIR/22nd" "$C/MacOS/22nd"
install -m 0755 "$BIN_DIR/22nd-daemon" "$C/MacOS/22nd-daemon"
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

P="$C/Info.plist"
plutil -create xml1 "$P"
ins() { plutil -insert "$1" "-$2" "$3" "$P"; }
ins CFBundleExecutable string 22nd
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
  if pgrep -x 22nd >/dev/null 2>&1; then
    echo "quit and reopen 22nd to switch to the new build (sessions are kept)"
  fi
fi

echo "$OUT/22nd.app"
