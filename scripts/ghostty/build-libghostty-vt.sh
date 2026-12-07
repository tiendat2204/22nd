#!/usr/bin/env bash
# Builds libghostty-vt (Ghostty, MIT) once per machine into a minimal prefix:
#   $PREFIX/{lib/libghostty-vt.a, include/ghostty/**, share/licenses/**}
# which crates/ghostty-vt-sys links with its `link` feature (GHOSTTY_VT_PREFIX).
#
# It downloads the pinned Zig and libghostty-vt release tarballs (never a git checkout: its build
# runner segfaults), checks each SHA-256 against scripts/ghostty/versions.env, builds offline with
# `--system <deps>`, keeps only the archive, the headers and the license texts, and deletes the
# toolchain, Zig caches, sources and tarballs. Plan D1 in
# docs/superpowers/plans/2026-12-07-ghostty-engine.md.
#
# Usage: build-libghostty-vt.sh [--prefix DIR] [--keep-toolchain] [--offline DIR]
#   --prefix DIR      install here (default: $GHOSTTY_VT_PREFIX or $CACHE/vt-<version>)
#   --keep-toolchain  keep Zig in $CACHE/zig-<version> (and reuse it next time)
#   --offline DIR     take the tarballs from DIR instead of downloading them
# Environment: GHOSTTY_CACHE_DIR (default ~/.cache/22nd-ghostty), GHOSTTY_VT_VERSIONS (another
# versions file; for scripts/tests/ghostty-build-test.sh).
#
# Download URLs (checksums in versions.env):
#   https://ziglang.org/download/$ZIG_VERSION/zig-{aarch64,x86_64}-macos-$ZIG_VERSION.tar.xz
#   $GHOSTTY_VT_BASE_URL/libghostty-vt-$GHOSTTY_VT_VERSION.tar.gz
#   $GHOSTTY_VT_BASE_URL/libghostty-vt-$GHOSTTY_VT_VERSION-deps.tar.gz
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
die() { echo "build-libghostty-vt: $*" >&2; exit 1; }

versions="${GHOSTTY_VT_VERSIONS:-$here/versions.env}"
# shellcheck source=versions.env
source "$versions"
for k in ZIG_VERSION ZIG_SHA256_AARCH64_MACOS ZIG_SHA256_X86_64_MACOS GHOSTTY_VT_VERSION \
  GHOSTTY_VT_SRC_SHA256 GHOSTTY_VT_DEPS_SHA256 GHOSTTY_VT_BASE_URL; do
  [ -n "${!k:-}" ] || die "$versions does not set $k"
done

cache="${GHOSTTY_CACHE_DIR:-$HOME/.cache/22nd-ghostty}"
prefix="${GHOSTTY_VT_PREFIX:-$cache/vt-$GHOSTTY_VT_VERSION}"
keep_toolchain=0
offline=
while [ $# -gt 0 ]; do
  case "$1" in
    --prefix) [ $# -ge 2 ] || die "--prefix needs a directory"; prefix="$2"; shift 2 ;;
    --keep-toolchain) keep_toolchain=1; shift ;;
    --offline) [ $# -ge 2 ] || die "--offline needs a directory"; offline="$(cd "$2" && pwd)"; shift 2 ;;
    -h | --help) sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown argument: $1" ;;
  esac
done

[ "$(uname -s)" = Darwin ] || die "macOS only (Ghostty is macOS-only in 22nd; Windows keeps alacritty)"
case "$(uname -m)" in
  arm64 | aarch64) zig_arch=aarch64; zig_sha="$ZIG_SHA256_AARCH64_MACOS" ;;
  x86_64) zig_arch=x86_64; zig_sha="$ZIG_SHA256_X86_64_MACOS" ;;
  *) die "unsupported CPU: $(uname -m)" ;;
esac

# The prefix is replaced wholesale, so it must be missing, empty, or an earlier install of this
# script, which writes the marker file. A lib/libghostty-vt.a alone proves nothing (a --prefix of
# /usr/local or /opt/homebrew could hold one), so anything without the marker is refused.
marker=.22nd-ghostty-vt
replaceable() {
  [ ! -e "$1" ] && return 0
  [ -d "$1" ] || return 1
  [ -z "$(ls -A "$1")" ] || [ -f "$1/$marker" ]
}
replaceable "$prefix" ||
  die "refusing to replace $prefix: it is not empty and has no $marker (not made by this script)"

# Disk: Zig (~0.4 GB), sources and the build caches (~0.5 GB) peak around 1.4 GB.
mkdir -p "$cache"
avail_kib="$(df -Pk "$cache" | awk 'NR == 2 { print $4 }')"
[ "$avail_kib" -ge $((2 * 1024 * 1024)) ] ||
  die "need 2 GiB free in $cache, have $((avail_kib / 1024)) MiB"

zig_name="zig-$zig_arch-macos-$ZIG_VERSION"
src_name="libghostty-vt-$GHOSTTY_VT_VERSION"
deps_name="$src_name-deps"
zig_url="https://ziglang.org/download/$ZIG_VERSION/$zig_name.tar.xz"
src_url="$GHOSTTY_VT_BASE_URL/$src_name.tar.gz"
deps_url="$GHOSTTY_VT_BASE_URL/$deps_name.tar.gz"
kept_zig="$cache/zig-$ZIG_VERSION"

# Everything transient lives here (under the cache, never /tmp) and goes on any exit.
scratch="$(mktemp -d "$cache/scratch.XXXXXX")"
stage=
cleanup() {
  rm -rf "$scratch"
  [ -z "$stage" ] || rm -rf "$stage"
}
trap cleanup EXIT

fetch() { # file url sha256 -> path of a verified copy
  local file="$1" url="$2" want="$3" path got
  if [ -n "$offline" ]; then
    path="$offline/$file"
    [ -f "$path" ] || die "--offline: $path is missing"
  else
    path="$scratch/dl/$file"
    mkdir -p "$scratch/dl"
    echo "downloading $url" >&2
    curl -fL --proto '=https' --proto-redir '=https' --retry 3 --silent --show-error -o "$path" "$url" || die "download failed: $url"
  fi
  got="$(shasum -a 256 "$path" | cut -d' ' -f1)"
  [ "$got" = "$want" ] || die "checksum mismatch for $file: expected $want, got $got"
  echo "$path"
}

# Verify every tarball before extracting any of them.
# A kept toolchain is reused only if it came from the pinned tarball (its recorded checksum) and
# reports exactly the pinned version; otherwise it is discarded and fetched again.
zig=
if [ -x "$kept_zig/zig" ] && [ "$(cat "$kept_zig/.22nd-sha256" 2>/dev/null)" = "$zig_sha" ] &&
  [ "$("$kept_zig/zig" version 2>/dev/null)" = "$ZIG_VERSION" ]; then
  zig="$kept_zig/zig"
else
  rm -rf "$kept_zig"
  zig_tar="$(fetch "$zig_name.tar.xz" "$zig_url" "$zig_sha")"
fi
src_tar="$(fetch "$src_name.tar.gz" "$src_url" "$GHOSTTY_VT_SRC_SHA256")"
deps_tar="$(fetch "$deps_name.tar.gz" "$deps_url" "$GHOSTTY_VT_DEPS_SHA256")"

# A tarball must unpack to exactly the one directory its name promises.
unpack() { # tarball expected-top-dir into-dir
  mkdir -p "$3"
  tar -xf "$1" -C "$3"
  [ "$(ls "$3")" = "$2" ] || die "$(basename "$1") did not unpack to $2/"
}
if [ -z "$zig" ]; then
  if [ "$keep_toolchain" = 1 ]; then
    unpack "$zig_tar" "$zig_name" "$scratch/zig"
    echo "$zig_sha" >"$scratch/zig/$zig_name/.22nd-sha256"
    mv "$scratch/zig/$zig_name" "$kept_zig"
    zig="$kept_zig/zig"
  else
    unpack "$zig_tar" "$zig_name" "$scratch/zig"
    zig="$scratch/zig/$zig_name/zig"
  fi
fi
zig_have="$("$zig" version)"
case "$zig_have" in
  "${ZIG_VERSION%.*}".*) ;;
  *) die "zig $zig_have does not match the pin $ZIG_VERSION (major.minor must be equal)" ;;
esac
unpack "$src_tar" "$src_name" "$scratch/src"
unpack "$deps_tar" "$deps_name" "$scratch/deps"
src="$scratch/src/$src_name"
deps="$scratch/deps/$deps_name"

echo "building libghostty-vt $GHOSTTY_VT_VERSION with zig $zig_have" >&2
(
  cd "$src"
  ZIG_GLOBAL_CACHE_DIR="$scratch/zig-global-cache" ZIG_LOCAL_CACHE_DIR="$scratch/zig-local-cache" \
    "$zig" build -Doptimize=ReleaseFast --system "$deps" --prefix "$scratch/install"
)
[ -f "$scratch/install/lib/libghostty-vt.a" ] || die "the build installed no lib/libghostty-vt.a"
[ -f "$scratch/install/include/ghostty/vt.h" ] || die "the build installed no include/ghostty/vt.h"

# Stage the minimal prefix next to the final one, then swap it in.
mkdir -p "$(dirname "$prefix")"
stage="$(mktemp -d "$(dirname "$prefix")/.vt-stage.XXXXXX")"
mkdir -p "$stage/lib" "$stage/share/licenses"
cp "$scratch/install/lib/libghostty-vt.a" "$stage/lib/"
echo "libghostty-vt $GHOSTTY_VT_VERSION, made by scripts/ghostty/build-libghostty-vt.sh" >"$stage/$marker"
cp -R "$scratch/install/include" "$stage/include"

# License texts: Ghostty's, each dependency's in the deps tarball, and vendored ones in pkg/*/vendor.
licenses="$stage/share/licenses"
cp "$src/LICENSE" "$licenses/LICENSE-ghostty.txt"
dep_name() { # deps dir name -> its key in a build.zig.zon of the source (else the name before '-')
  local key
  key="$(grep -rh -B4 "\"$1\"" --include=build.zig.zon "$src" 2>/dev/null |
    sed -n 's/^ *\.\([A-Za-z0-9_]*\) = \.{.*/\1/p' | tail -n1 || true)"
  echo "${key:-${1%%-*}}"
}
copy_licenses() { # dir name
  local f base suffix
  for f in "$1"/LICENSE* "$1"/COPYING*; do
    [ -f "$f" ] || continue
    base="$(basename "$f")"
    base="${base%.md}"; base="${base%.txt}"
    suffix="${base#LICENSE}"; suffix="${suffix#COPYING}"
    cp "$f" "$licenses/LICENSE-$2$suffix.txt"
  done
}
for d in "$deps"/*/; do
  d="${d%/}"
  copy_licenses "$d" "$(dep_name "$(basename "$d")")"
done
for d in "$src"/pkg/*/vendor; do
  [ -d "$d" ] && copy_licenses "$d" "$(basename "$(dirname "$d")")"
done

replaceable "$prefix" || die "refusing to replace $prefix: it changed during the build"
rm -rf "$prefix"
mv "$stage" "$prefix"
stage=
[ -z "$(find "$prefix" -name '*.dylib*')" ] || die "a dylib reached $prefix"
echo "installed libghostty-vt $GHOSTTY_VT_VERSION ($(du -sh "$prefix" | cut -f1)) into" >&2
echo "$prefix"
