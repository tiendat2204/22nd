#!/usr/bin/env bash
# Tests for scripts/bundle.sh. Never installs into /Applications.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BUNDLE="$ROOT/scripts/bundle.sh"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/bundle-test.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT
fail() { echo "FAIL $1: $2" >&2; exit 1; }
pass() { echo "PASS $1"; }

# bundle.sh builds the daemon with libghostty-vt and ships its licence texts, so it needs the
# prefix that scripts/ghostty/build-libghostty-vt.sh makes (GE11).
VT_VERSION="$(sed -n 's/^GHOSTTY_VT_VERSION=//p' "$ROOT/scripts/ghostty/versions.env")"
export GHOSTTY_VT_PREFIX="${GHOSTTY_VT_PREFIX:-$HOME/.cache/22nd-ghostty/vt-$VT_VERSION}"
VT="$GHOSTTY_VT_PREFIX"
[ -f "$VT/lib/libghostty-vt.a" ] && [ -f "$VT/share/licenses/LICENSE-ghostty.txt" ] \
  || fail setup "no libghostty-vt prefix at $VT: run scripts/ghostty/build-libghostty-vt.sh"
REAL_CARGO="$(command -v cargo 2>/dev/null || echo "$HOME/.cargo/bin/cargo")"

BIN="$TMP/bin"; mkdir -p "$BIN"
cp /bin/echo "$BIN/22nd"; cp /bin/echo "$BIN/22nd-daemon"
sips -z 16 16 -s format png /System/Library/CoreServices/DefaultDesktop.heic --out "$TMP/icon.png" >/dev/null 2>&1 \
  || sips -s format png /System/Library/CoreServices/CoreTypes.bundle/Contents/Resources/GenericApplicationIcon.icns --out "$TMP/icon.png" >/dev/null
sips -s format icns "$TMP/icon.png" --out "$TMP/22nd.icns" >/dev/null
ICON="$TMP/22nd.icns"
OUT="$TMP/out"
run() { "$BUNDLE" --frontend egui --bin-dir "$BIN" --icon "$ICON" "$@"; }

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

pkg="$(cd "$ROOT" && source ~/.cargo/env 2>/dev/null; cargo pkgid -p twenty2nd-core)"
ver="${pkg##*[@#]}"
chk CFBundleShortVersionString "$ver"
chk CFBundleVersion "$ver"
pass version_matches_cargo

# the three crates a bundle can come from carry one version (bundle.sh stamps core's)
crate_version() { sed -n 's/^version = "\(.*\)"/\1/p' "$1" | head -n1; }
for f in crates/app/Cargo.toml crates/app-gpui/Cargo.toml; do
  [ "$(crate_version "$ROOT/$f")" = "$ver" ] || fail versions_in_step "$f is $(crate_version "$ROOT/$f"), core is $ver"
done
pass versions_in_step

L="$APP/Contents/Resources/licenses"
[ -s "$L/LICENSE" ] && [ -s "$L/OFL-IBMPlexMono.txt" ] || fail licences_copied "missing"
if [ -f "$ROOT/crates/design/assets/fonts/OFL-Doto.txt" ]; then
  [ -s "$L/OFL-Doto.txt" ] || fail licences_copied "OFL-Doto.txt"
fi
pass licences_copied

# --- GE11: libghostty-vt notices ---
# Ghostty's MIT notice under its own name, then one file per bundled dependency: every one the
# prefix or the sys crate has, the prefix's (from the tarballs the archive was built from) as is.
[ -s "$L/LICENSE-libghostty-vt.txt" ] || fail ghostty_licences_bundled "LICENSE-libghostty-vt.txt missing"
cmp -s "$L/LICENSE-libghostty-vt.txt" "$VT/share/licenses/LICENSE-ghostty.txt" \
  || fail ghostty_licences_bundled "LICENSE-libghostty-vt.txt is not the prefix's LICENSE-ghostty.txt"
grep -q "Ghostty contributors" "$L/LICENSE-libghostty-vt.txt" || fail ghostty_licences_bundled "no Ghostty notice"
[ ! -e "$L/LICENSE-ghostty.txt" ] || fail ghostty_licences_bundled "LICENSE-ghostty.txt kept under its prefix name"
cmp -s "$L/LICENSE" "$ROOT/LICENSE" || fail ghostty_licences_bundled "22nd's own LICENSE was replaced"
deps=0
for f in "$VT"/share/licenses/LICENSE-* "$ROOT"/crates/ghostty-vt-sys/licenses/LICENSE-*; do
  [ -f "$f" ] || continue
  n="$(basename "$f")"
  case "$n" in LICENSE-ghostty.txt) continue ;; esac
  [ -s "$L/$n" ] || fail ghostty_licences_bundled "$n missing"
  deps=$((deps + 1))
done
[ "$deps" -gt 0 ] || fail ghostty_licences_bundled "no dependency licences found"
for f in "$VT"/share/licenses/LICENSE-*; do
  [ -f "$f" ] || continue
  n="$(basename "$f")"
  case "$n" in LICENSE-ghostty.txt) continue ;; esac
  cmp -s "$f" "$L/$n" || fail ghostty_licences_bundled "$n differs from the prefix's"
done
pass ghostty_licences_bundled

if GHOSTTY_VT_PREFIX="$TMP/no-prefix" "$BUNDLE" --frontend egui --bin-dir "$BIN" --icon "$ICON" \
  --out "$TMP/o7" --no-sign >/dev/null 2>"$TMP/err"; then
  fail missing_ghostty_prefix_fails "exit 0"
fi
grep -qF "libghostty-vt not found at $TMP/no-prefix: run scripts/ghostty/build-libghostty-vt.sh" "$TMP/err" \
  || fail missing_ghostty_prefix_fails "message: $(cat "$TMP/err")"
[ ! -e "$TMP/o7" ] || fail missing_ghostty_prefix_fails "wrote output"
pass missing_ghostty_prefix_fails

# Without --bin-dir, bundle.sh builds the daemon (only) with `--features ghostty` against the
# prefix. A stub cargo records each build and drops fake binaries; `cargo pkgid` runs for real.
# bundle.sh runs from the prefix's parent with a RELATIVE GHOSTTY_VT_PREFIX: the daemon build
# must get it made absolute (cargo runs build.rs elsewhere), which only bundle.sh can do, so the
# check fails if bundle.sh stops handing the prefix to the daemon build. TWENTY2ND_ENGINE=alacritty
# is set too: it must not change what a bundle ships.
STUB="$TMP/stub-bin"; mkdir -p "$STUB"
cat >"$STUB/cargo" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
if [ "${1:-}" = build ]; then
  echo "$* GHOSTTY_VT_PREFIX=${GHOSTTY_VT_PREFIX:-}" >>"$STUB_LOG"
  mkdir -p "$CARGO_TARGET_DIR/release"
  for b in 22nd 22nd-gpui 22nd-daemon; do cp /bin/echo "$CARGO_TARGET_DIR/release/$b"; done
  exit 0
fi
exec "$REAL_CARGO" "$@"
EOF
chmod +x "$STUB/cargo"
export STUB_LOG="$TMP/cargo.log" REAL_CARGO
VT_ABS="$(cd "$VT" && pwd)"
want_daemon="build --release -p twenty2nd-daemon --bin 22nd-daemon --features ghostty GHOSTTY_VT_PREFIX=$VT_ABS"
for fe in gpui egui; do
  : >"$STUB_LOG"
  BAPP="$(cd "$(dirname "$VT_ABS")" && PATH="$STUB:$PATH" CARGO_TARGET_DIR="$TMP/tgt-$fe" \
    GPUI_TARGET_DIR="$TMP/gtgt-$fe" GHOSTTY_VT_PREFIX="$(basename "$VT_ABS")" TWENTY2ND_ENGINE=alacritty \
    "$BUNDLE" --frontend "$fe" --icon "$ICON" --out "$TMP/built-$fe" --no-sign 2>"$TMP/err" | tail -n1)" \
    || fail daemon_built_with_ghostty_feature "$fe: $(cat "$TMP/err")"
  [ "$BAPP" = "$TMP/built-$fe/22nd.app" ] || fail daemon_built_with_ghostty_feature "$fe: last line was '$BAPP'"
  grep -qxF "$want_daemon" "$STUB_LOG" || fail daemon_built_with_ghostty_feature "$fe: builds were: $(cat "$STUB_LOG")"
  [ "$(grep -c '^build ' "$STUB_LOG")" = 2 ] || fail daemon_built_with_ghostty_feature "$fe: builds were: $(cat "$STUB_LOG")"
  [ "$(grep -c -e '--features' "$STUB_LOG")" = 1 ] \
    || fail daemon_built_with_ghostty_feature "$fe: the app got features too: $(cat "$STUB_LOG")"
  [ "$(grep -cF "GHOSTTY_VT_PREFIX=$VT_ABS" "$STUB_LOG")" = 1 ] \
    || fail daemon_built_with_ghostty_feature "$fe: the prefix reached another build: $(cat "$STUB_LOG")"
  cmp -s "$BAPP/Contents/Resources/licenses/LICENSE-libghostty-vt.txt" "$VT/share/licenses/LICENSE-ghostty.txt" \
    || fail daemon_built_with_ghostty_feature "$fe: notice not from the relative prefix"
  [ -s "$BAPP/Contents/Resources/licenses/LICENSE-libghostty-vt.txt" ] \
    || fail daemon_built_with_ghostty_feature "$fe: notice missing"
done
pass daemon_built_with_ghostty_feature

# A real (debug) daemon built with the feature: libghostty-vt is linked in statically, so the
# bundle needs no libghostty dylib.
(cd "$ROOT" && "$REAL_CARGO" build -p twenty2nd-daemon --bin 22nd-daemon --features ghostty) >"$TMP/build.log" 2>&1 \
  || fail daemon_links_libghostty_statically "build failed: $(tail -n 20 "$TMP/build.log")"
RBIN="$TMP/rbin"; mkdir -p "$RBIN"
cp /bin/echo "$RBIN/22nd-gpui"
cp "${CARGO_TARGET_DIR:-$ROOT/target}/debug/22nd-daemon" "$RBIN/22nd-daemon"
RAPP="$("$BUNDLE" --bin-dir "$RBIN" --icon "$ICON" --out "$TMP/real" | tail -n1)"
RD="$RAPP/Contents/MacOS/22nd-daemon"
codesign --verify --strict "$RAPP" 2>/dev/null || fail daemon_links_libghostty_statically "codesign"
# Into files, not pipes: `grep -q` closing a pipe early fails the pipeline under pipefail.
nm "$RD" >"$TMP/nm.txt" 2>/dev/null || true
grep -q 'ghostty_terminal_new' "$TMP/nm.txt" || fail daemon_links_libghostty_statically "no libghostty-vt code in the daemon"
otool -L "$RD" >"$TMP/otool.txt"
if grep -qi 'libghostty' "$TMP/otool.txt"; then
  fail daemon_links_libghostty_statically "links a libghostty dylib: $(cat "$TMP/otool.txt")"
fi
pass daemon_links_libghostty_statically

run --out "$OUT" --no-sign >/dev/null
[ -d "$APP" ] || fail rerun_replaces_and_leaves_no_temp "bundle gone"
[ -z "$(ls -A "$OUT" | grep -v '^22nd.app$' || true)" ] || fail rerun_replaces_and_leaves_no_temp "extras: $(ls -A "$OUT")"
pass rerun_replaces_and_leaves_no_temp

SP="$TMP/with spaces/o u t"
SAPP="$(run --out "$SP" --no-sign | tail -n1)"
[ -x "$SAPP/Contents/MacOS/22nd" ] || fail out_dir_with_spaces "not built"
pass out_dir_with_spaces

if "$BUNDLE" --frontend egui --bin-dir "$BIN" --icon "$TMP/nope.icns" --out "$TMP/o2" --no-sign >/dev/null 2>"$TMP/err"; then
  fail missing_icon_fails "exit 0"
fi
grep -q "$TMP/nope.icns" "$TMP/err" || fail missing_icon_fails "path not named"
pass missing_icon_fails

# --- B2 ---
SAPP="$(run --out "$TMP/signed" | tail -n1)"
codesign --verify --strict "$SAPP" 2>/dev/null || fail codesign_verifies "bundle"
codesign --verify --strict "$SAPP/Contents/MacOS/22nd-daemon" 2>/dev/null || fail codesign_verifies "daemon"
b="$(codesign -dv "$SAPP" 2>&1)"; d="$(codesign -dv "$SAPP/Contents/MacOS/22nd-daemon" 2>&1)"
echo "$b" | grep -q 'Signature=adhoc' || fail codesign_verifies "bundle not adhoc"
echo "$d" | grep -q 'Signature=adhoc' || fail codesign_verifies "daemon not adhoc"
echo "$b" | grep -q 'Identifier=io.github.tiendat2204.22nd$' || fail codesign_verifies "bundle id"
echo "$d" | grep -q 'Identifier=io.github.tiendat2204.22nd.daemon$' || fail codesign_verifies "daemon id"
codesign --verify --deep --strict "$SAPP" 2>/dev/null || fail codesign_verifies "deep strict"
pass codesign_verifies

[ ! -e "$APP/Contents/_CodeSignature" ] || fail no_sign_flag_skips_signing "bundle sealed"
pass no_sign_flag_skips_signing

APPS="$TMP/apps"; mkdir -p "$APPS"
iout="$(run --out "$TMP/inst-out" --install --install-dir "$APPS")"
echo "$iout" | grep -q "^installed $APPS/22nd.app$" || fail install_into_dir "no 'installed' line: $iout"
codesign --verify --strict "$APPS/22nd.app" 2>/dev/null || fail install_into_dir "not valid"
[ -z "$(ls -A "$APPS" | grep -v '^22nd.app$' || true)" ] || fail install_into_dir "temp left"
pass install_into_dir

FAPPS="$TMP/foreign"; mkdir -p "$FAPPS/22nd.app/Contents"
plutil -create xml1 "$FAPPS/22nd.app/Contents/Info.plist"
plutil -insert CFBundleIdentifier -string com.example.other "$FAPPS/22nd.app/Contents/Info.plist"
before="$(plutil -p "$FAPPS/22nd.app/Contents/Info.plist")"
if run --out "$TMP/f-out" --install --install-dir "$FAPPS" >/dev/null 2>"$TMP/err"; then
  fail install_refuses_foreign_bundle "exit 0"
fi
grep -q "refusing to replace $FAPPS/22nd.app: not a 22nd bundle" "$TMP/err" || fail install_refuses_foreign_bundle "message"
[ "$(plutil -p "$FAPPS/22nd.app/Contents/Info.plist")" = "$before" ] || fail install_refuses_foreign_bundle "touched"
[ ! -e "$FAPPS/22nd.app/Contents/MacOS" ] || fail install_refuses_foreign_bundle "touched"
pass install_refuses_foreign_bundle

echo marker > "$APPS/22nd.app/Contents/old-marker"
run --out "$TMP/inst-out" --install --install-dir "$APPS" >/dev/null
[ ! -e "$APPS/22nd.app/Contents/old-marker" ] || fail install_replaces_own_bundle "old remains"
[ -x "$APPS/22nd.app/Contents/MacOS/22nd" ] || fail install_replaces_own_bundle "new missing"
pass install_replaces_own_bundle

# default (no --install) writes nothing outside --out
EMPTY="$TMP/noinstall"; mkdir -p "$EMPTY"
run --out "$TMP/n-out" --no-sign --install-dir "$EMPTY" >/dev/null
[ -z "$(ls -A "$EMPTY")" ] || fail no_install_without_flag "wrote to install dir"
pass no_install_without_flag

# --- fix round 1 ---
for mode in "" "--no-sign"; do
  o="$("$BUNDLE" --frontend egui --bin-dir "$BIN" --icon "$ICON" --out "$TMP/one-line" $mode 2>/dev/null)"
  [ "$o" = "$TMP/one-line/22nd.app" ] || fail stdout_is_only_bundle_path "mode '$mode': $o"
done
pass stdout_is_only_bundle_path

mkdir -p "$TMP/nobin"; cp /bin/echo "$TMP/nobin/22nd"
if "$BUNDLE" --frontend egui --bin-dir "$TMP/nobin" --icon "$ICON" --out "$TMP/o3" --no-sign >/dev/null 2>"$TMP/err"; then
  fail missing_binary_fails "exit 0"
fi
grep -q "$TMP/nobin/22nd-daemon" "$TMP/err" || fail missing_binary_fails "path not named"
pass missing_binary_fails

# --- G12: gpui frontend ---
GBIN="$TMP/gbin"; mkdir -p "$GBIN"
cp /bin/echo "$GBIN/22nd-gpui"; cp /bin/echo "$GBIN/22nd-daemon"
GAPP="$("$BUNDLE" --frontend gpui --bin-dir "$GBIN" --icon "$ICON" --out "$TMP/gpui" | tail -n1)" || true
[ "$GAPP" = "$TMP/gpui/22nd.app" ] || fail gpui_bundle_runs_gpui_binary "last line was '$GAPP'"
gk() { plutil -extract "$1" raw "$GAPP/Contents/Info.plist"; }
[ "$(gk CFBundleExecutable)" = 22nd-gpui ] || fail gpui_bundle_runs_gpui_binary "CFBundleExecutable $(gk CFBundleExecutable)"
[ "$(gk CFBundleIdentifier)" = io.github.tiendat2204.22nd ] || fail gpui_bundle_runs_gpui_binary "bundle id"
[ "$(gk CFBundleName)" = 22nd ] && [ "$(gk CFBundleIconFile)" = 22nd ] || fail gpui_bundle_runs_gpui_binary "name/icon keys"
for f in 22nd-gpui 22nd-daemon; do
  [ -x "$GAPP/Contents/MacOS/$f" ] || fail gpui_bundle_runs_gpui_binary "$f missing or not executable"
done
[ ! -e "$GAPP/Contents/MacOS/22nd" ] || fail gpui_bundle_runs_gpui_binary "egui binary bundled too"
[ -f "$GAPP/Contents/Resources/22nd.icns" ] && [ -s "$GAPP/Contents/Resources/licenses/LICENSE" ] \
  && [ -s "$GAPP/Contents/Resources/licenses/LICENSE-libghostty-vt.txt" ] \
  || fail gpui_bundle_runs_gpui_binary "icon or licences missing"
codesign --verify --strict "$GAPP" 2>/dev/null || fail gpui_bundle_runs_gpui_binary "codesign bundle"
codesign --verify --strict "$GAPP/Contents/MacOS/22nd-daemon" 2>/dev/null || fail gpui_bundle_runs_gpui_binary "codesign daemon"
gb="$(codesign -dv "$GAPP" 2>&1)"; gd="$(codesign -dv "$GAPP/Contents/MacOS/22nd-daemon" 2>&1)"
echo "$gb" | grep -q 'Identifier=io.github.tiendat2204.22nd$' || fail gpui_bundle_runs_gpui_binary "signed bundle id"
echo "$gb" | grep -q 'Executable=.*/Contents/MacOS/22nd-gpui$' || fail gpui_bundle_runs_gpui_binary "signed executable"
echo "$gd" | grep -q 'Identifier=io.github.tiendat2204.22nd.daemon$' || fail gpui_bundle_runs_gpui_binary "signed daemon id"
pass gpui_bundle_runs_gpui_binary

# the gpui bin dir has no egui `22nd`; asking for egui from it names the missing binary
if "$BUNDLE" --frontend egui --bin-dir "$GBIN" --icon "$ICON" --out "$TMP/o4" --no-sign >/dev/null 2>"$TMP/err"; then
  fail frontend_picks_its_binary "egui from a gpui bin dir: exit 0"
fi
grep -q "missing binary: $GBIN/22nd$" "$TMP/err" || fail frontend_picks_its_binary "path not named"
pass frontend_picks_its_binary

if "$BUNDLE" --frontend qt --bin-dir "$GBIN" --icon "$ICON" --out "$TMP/o5" --no-sign >/dev/null 2>"$TMP/err"; then
  fail unknown_frontend_fails "exit 0"
fi
grep -q "unknown frontend: qt" "$TMP/err" || fail unknown_frontend_fails "message: $(cat "$TMP/err")"
[ ! -e "$TMP/o5" ] || fail unknown_frontend_fails "wrote output"
pass unknown_frontend_fails

# the macOS daily build is gpui: no --frontend bundles 22nd-gpui
DAPP="$("$BUNDLE" --bin-dir "$GBIN" --icon "$ICON" --out "$TMP/o6" --no-sign | tail -n1)" || true
[ "$(plutil -extract CFBundleExecutable raw "$DAPP/Contents/Info.plist")" = 22nd-gpui ] \
  || fail default_frontend_is_gpui "CFBundleExecutable $(plutil -extract CFBundleExecutable raw "$DAPP/Contents/Info.plist" 2>&1)"
pass default_frontend_is_gpui
