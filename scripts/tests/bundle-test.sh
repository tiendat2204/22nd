#!/usr/bin/env bash
# Tests for scripts/bundle.sh. Never installs into /Applications.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BUNDLE="$ROOT/scripts/bundle.sh"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/bundle-test.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT
fail() { echo "FAIL $1: $2" >&2; exit 1; }
pass() { echo "PASS $1"; }

BIN="$TMP/bin"; mkdir -p "$BIN"
cp /bin/echo "$BIN/22nd"; cp /bin/echo "$BIN/22nd-daemon"
sips -z 16 16 -s format png /System/Library/CoreServices/DefaultDesktop.heic --out "$TMP/icon.png" >/dev/null 2>&1 \
  || sips -s format png /System/Library/CoreServices/CoreTypes.bundle/Contents/Resources/GenericApplicationIcon.icns --out "$TMP/icon.png" >/dev/null
sips -s format icns "$TMP/icon.png" --out "$TMP/22nd.icns" >/dev/null
ICON="$TMP/22nd.icns"
OUT="$TMP/out"
run() { "$BUNDLE" --bin-dir "$BIN" --icon "$ICON" "$@"; }

APP="$(run --out "$OUT" --no-sign | tail -n1)"
[ "$APP" = "$OUT/22nd.app" ] || fail setup "last line was '$APP'"

# --- B1 ---
for f in MacOS/22nd MacOS/22nd-daemon; do
  [ -x "$APP/Contents/$f" ] || fail layout_and_exec_bits "$f not executable"
done
[ -f "$APP/Contents/Info.plist" ] && [ -f "$APP/Contents/Resources/22nd.icns" ] || fail layout_and_exec_bits "missing plist/icns"
[ "$(cat "$APP/Contents/PkgInfo")" = "APPL????" ] || fail layout_and_exec_bits "PkgInfo"
pass layout_and_exec_bits

chk() { [ "$(plutil -extract "$1" raw "$APP/Contents/Info.plist")" = "$2" ] || fail plist_keys "$1 != $2"; }
chk CFBundleExecutable 22nd
chk CFBundleIdentifier io.github.tiendat2204.22nd
chk CFBundleName 22nd
chk CFBundleDisplayName 22nd
chk CFBundleIconFile 22nd
chk CFBundlePackageType APPL
chk CFBundleInfoDictionaryVersion 6.0
chk CFBundleDevelopmentRegion en
chk LSMinimumSystemVersion 11.0
chk LSApplicationCategoryType public.app-category.developer-tools
chk NSHighResolutionCapable true
chk NSSupportsAutomaticGraphicsSwitching true
chk NSHumanReadableCopyright "MIT License"
pass plist_keys

pkg="$(cd "$ROOT" && source ~/.cargo/env 2>/dev/null; cargo pkgid -p twenty2nd)"
ver="${pkg##*[@#]}"
chk CFBundleShortVersionString "$ver"
chk CFBundleVersion "$ver"
pass version_matches_cargo

L="$APP/Contents/Resources/licenses"
[ -s "$L/LICENSE" ] && [ -s "$L/OFL-IBMPlexMono.txt" ] || fail licences_copied "missing"
if [ -f "$ROOT/crates/ui/assets/fonts/OFL-Doto.txt" ]; then
  [ -s "$L/OFL-Doto.txt" ] || fail licences_copied "OFL-Doto.txt"
fi
pass licences_copied

run --out "$OUT" --no-sign >/dev/null
[ -d "$APP" ] || fail rerun_replaces_and_leaves_no_temp "bundle gone"
[ -z "$(ls -A "$OUT" | grep -v '^22nd.app$' || true)" ] || fail rerun_replaces_and_leaves_no_temp "extras: $(ls -A "$OUT")"
pass rerun_replaces_and_leaves_no_temp

SP="$TMP/with spaces/o u t"
SAPP="$(run --out "$SP" --no-sign | tail -n1)"
[ -x "$SAPP/Contents/MacOS/22nd" ] || fail out_dir_with_spaces "not built"
pass out_dir_with_spaces

if "$BUNDLE" --bin-dir "$BIN" --icon "$TMP/nope.icns" --out "$TMP/o2" --no-sign >/dev/null 2>"$TMP/err"; then
  fail missing_icon_fails "exit 0"
fi
grep -q "$TMP/nope.icns" "$TMP/err" || fail missing_icon_fails "path not named"
pass missing_icon_fails

