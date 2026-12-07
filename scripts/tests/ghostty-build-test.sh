#!/usr/bin/env bash
# Tests for scripts/ghostty/build-libghostty-vt.sh. Offline: tiny fake tarballs, a stub `zig`
# and (for the disk check) a stub `df`, all in a temp dir. HOME and the cache dir point there too.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BUILD="$ROOT/scripts/ghostty/build-libghostty-vt.sh"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/ghostty-build-test.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT
fail() { echo "FAIL $1: $2" >&2; exit 1; }
pass() { echo "PASS $1"; }

[ -f "$BUILD" ] || fail setup "$BUILD is missing"
# shellcheck source=../ghostty/versions.env
source "$ROOT/scripts/ghostty/versions.env"
Z="$ZIG_VERSION" V="$GHOSTTY_VT_VERSION"
sha() { shasum -a 256 "$1" | cut -d' ' -f1; }

# --- fixtures ---------------------------------------------------------------------------------
F="$TMP/fixtures"; DL="$TMP/offline"; mkdir -p "$F" "$DL"

# A stub zig: `zig version` prints the pin; `zig build ... --prefix P` writes a fake install
# (archive, dylib, headers, pkg-config) and leaves files in both Zig caches.
for arch in aarch64 x86_64; do
  d="$F/zig-$arch-macos-$Z"; mkdir -p "$d"
  cat >"$d/zig" <<EOF
#!/usr/bin/env bash
set -euo pipefail
[ "\$1" = version ] && { echo $Z; exit 0; }
[ "\$1" = build ] || exit 2
prefix=
while [ \$# -gt 0 ]; do [ "\$1" = --prefix ] && prefix=\$2; shift; done
mkdir -p "\$prefix/lib/pkgconfig" "\$prefix/include/ghostty/vt" "\$ZIG_GLOBAL_CACHE_DIR" "\$ZIG_LOCAL_CACHE_DIR"
echo archive >"\$prefix/lib/libghostty-vt.a"
echo dylib >"\$prefix/lib/libghostty-vt.$V.dylib"
ln -s "libghostty-vt.$V.dylib" "\$prefix/lib/libghostty-vt.dylib"
echo pc >"\$prefix/lib/pkgconfig/libghostty-vt.pc"
echo '#include <ghostty/vt/terminal.h>' >"\$prefix/include/ghostty/vt.h"
echo '/* terminal */' >"\$prefix/include/ghostty/vt/terminal.h"
echo cache >"\$ZIG_GLOBAL_CACHE_DIR/blob"; echo cache >"\$ZIG_LOCAL_CACHE_DIR/blob"
EOF
  chmod +x "$d/zig"
  tar -C "$F" -cJf "$DL/zig-$arch-macos-$Z.tar.xz" "zig-$arch-macos-$Z"
done
mkdir -p "$F/libghostty-vt-$V" "$F/libghostty-vt-$V-deps/simdutf-abc/src"
echo 'MIT License (ghostty)' >"$F/libghostty-vt-$V/LICENSE"
echo 'build' >"$F/libghostty-vt-$V/build.zig"
echo 'Apache (simdutf)' >"$F/libghostty-vt-$V-deps/simdutf-abc/LICENSE-APACHE"
echo 'code' >"$F/libghostty-vt-$V-deps/simdutf-abc/src/a.c"
tar -C "$F" -czf "$DL/libghostty-vt-$V.tar.gz" "libghostty-vt-$V"
tar -C "$F" -czf "$DL/libghostty-vt-$V-deps.tar.gz" "libghostty-vt-$V-deps"

# A versions file whose checksums match the fixtures (cases edit copies of it).
GOOD="$TMP/versions.env"
cat >"$GOOD" <<EOF
ZIG_VERSION=$Z
ZIG_SHA256_AARCH64_MACOS=$(sha "$DL/zig-aarch64-macos-$Z.tar.xz")
ZIG_SHA256_X86_64_MACOS=$(sha "$DL/zig-x86_64-macos-$Z.tar.xz")
GHOSTTY_VT_VERSION=$V
GHOSTTY_VT_SRC_SHA256=$(sha "$DL/libghostty-vt-$V.tar.gz")
GHOSTTY_VT_DEPS_SHA256=$(sha "$DL/libghostty-vt-$V-deps.tar.gz")
GHOSTTY_VT_BASE_URL=https://invalid.example/never-fetched
EOF

# Each case gets its own HOME, cache dir and prefix.
run_case() { # name versions-file [extra PATH dir] -- runs the script, sets $C, $OUT, $ERR, $RC
  C="$TMP/case-$1"; mkdir -p "$C/home"
  local path="$PATH"; [ -n "${3:-}" ] && path="$3:$PATH"
  set +e
  env HOME="$C/home" PATH="$path" GHOSTTY_CACHE_DIR="$C/cache" GHOSTTY_VT_VERSIONS="$2" \
    bash "$BUILD" --offline "$DL" --prefix "$C/prefix" >"$C/out" 2>"$C/err"
  RC=$?
  set -e
  OUT="$(cat "$C/out")" ERR="$(cat "$C/err")"
}
no_scratch() { [ -z "$(find "$C/cache" -mindepth 1 -maxdepth 1 -name 'scratch*' 2>/dev/null)" ]; }

# --- checksum_mismatch_aborts_before_extract --------------------------------------------------
sed "s/^GHOSTTY_VT_SRC_SHA256=.*/GHOSTTY_VT_SRC_SHA256=$(printf '0%.0s' {1..64})/" "$GOOD" >"$TMP/bad.env"
run_case mismatch "$TMP/bad.env"
[ "$RC" -ne 0 ] || fail checksum_mismatch_aborts_before_extract "exit 0"
grep -q "libghostty-vt-$V.tar.gz" <<<"$ERR" || fail checksum_mismatch_aborts_before_extract "stderr does not name the file: $ERR"
[ -z "$(find "$C/prefix" -mindepth 1 2>/dev/null)" ] || fail checksum_mismatch_aborts_before_extract "prefix not empty"
[ -z "$(find "$C/cache" -name 'build.zig' 2>/dev/null)" ] || fail checksum_mismatch_aborts_before_extract "source was extracted"
no_scratch || fail checksum_mismatch_aborts_before_extract "scratch dir left behind"
pass checksum_mismatch_aborts_before_extract

# --- low_disk_refuses -------------------------------------------------------------------------
STUB="$TMP/stub-df"; mkdir -p "$STUB"
cat >"$STUB/df" <<'EOF'
#!/usr/bin/env bash
echo 'Filesystem 1024-blocks Used Available Capacity Mounted on'
echo '/dev/fake 999999999 998951423 1048576 99% /'
EOF
chmod +x "$STUB/df"
run_case lowdisk "$GOOD" "$STUB"
[ "$RC" -ne 0 ] || fail low_disk_refuses "exit 0"
grep -q "need 2 GiB" <<<"$ERR" || fail low_disk_refuses "stderr: $ERR"
[ ! -e "$C/prefix" ] || fail low_disk_refuses "prefix created"
pass low_disk_refuses

# --- prefix_holds_only_archive_headers_licenses -----------------------------------------------
run_case ok "$GOOD"
[ "$RC" -eq 0 ] || fail prefix_holds_only_archive_headers_licenses "exit $RC: $ERR"
P="$C/prefix"
[ -f "$P/lib/libghostty-vt.a" ] || fail prefix_holds_only_archive_headers_licenses "no archive"
[ -f "$P/include/ghostty/vt.h" ] && [ -f "$P/include/ghostty/vt/terminal.h" ] || fail prefix_holds_only_archive_headers_licenses "headers missing"
[ -z "$(find "$P" -name '*.dylib*')" ] || fail prefix_holds_only_archive_headers_licenses "dylib kept: $(find "$P" -name '*.dylib*')"
[ "$(find "$P/lib" -mindepth 1)" = "$P/lib/libghostty-vt.a" ] || fail prefix_holds_only_archive_headers_licenses "lib/ holds more: $(find "$P/lib" -mindepth 1)"
[ "$(cd "$P" && ls | tr '\n' ' ')" = "include lib share " ] || fail prefix_holds_only_archive_headers_licenses "top level: $(ls "$P")"
grep -q ghostty "$P/share/licenses/LICENSE-ghostty.txt" || fail prefix_holds_only_archive_headers_licenses "ghostty license missing"
grep -q simdutf "$P/share/licenses/LICENSE-simdutf-APACHE.txt" || fail prefix_holds_only_archive_headers_licenses "dep license missing: $(ls "$P/share/licenses")"
no_scratch || fail prefix_holds_only_archive_headers_licenses "scratch dir left behind"
[ -z "$(find "$C/cache" -name blob)" ] || fail prefix_holds_only_archive_headers_licenses "zig cache left behind"
[ -z "$(find "$C/cache" -maxdepth 1 -name 'zig-*')" ] || fail prefix_holds_only_archive_headers_licenses "toolchain kept without --keep-toolchain"
[ "$(tail -n1 <<<"$OUT")" = "$P" ] || fail prefix_holds_only_archive_headers_licenses "last line is not the prefix: $OUT"
pass prefix_holds_only_archive_headers_licenses

echo "ghostty-build-test: all passed"
