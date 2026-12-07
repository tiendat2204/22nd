# shellcheck shell=bash
# Sourced (not run) by every script that builds 22nd-daemon: scripts/bundle.sh,
# scripts/measure-rss.sh, scripts/tests/bundle-upgrade.sh, crates/app-gpui/scripts/{run.sh,
# probe-lib.sh}. It builds the daemon the way the bundle ships it since GE11: with
# `--features ghostty`, linking libghostty-vt statically from the prefix that
# scripts/ghostty/build-libghostty-vt.sh makes.
#
#   ghostty_prefix CALLER   print the prefix as an absolute path (GHOSTTY_VT_PREFIX, relative to
#                           the current directory if relative, else
#                           ~/.cache/22nd-ghostty/vt-<pinned version>). If it holds no
#                           libghostty-vt, print "CALLER: libghostty-vt not found at <prefix>: run
#                           scripts/ghostty/build-libghostty-vt.sh" on stderr and fail.
#   daemon_engine           ghostty, or alacritty when TWENTY2ND_ENGINE=alacritty (any case,
#                           blanks ignored) opts out. Run from a shell with that variable, the
#                           app's daemon also picks alacritty at run time, so the two agree.
#   build_daemon CALLER ENGINE [cargo args...]
#                           cargo build --release -p twenty2nd-daemon --bin 22nd-daemon, plus
#                           `--features ghostty` against the prefix when ENGINE is ghostty, then
#                           the extra args. Runs in the repo root with the caller's environment
#                           (CARGO_TARGET_DIR, CARGO_INCREMENTAL).

_ghostty_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

ghostty_prefix() {
  local caller="$1" version prefix
  version="$(sed -n 's/^GHOSTTY_VT_VERSION=//p' "$_ghostty_root/scripts/ghostty/versions.env")"
  if [ -z "$version" ]; then
    echo "$caller: scripts/ghostty/versions.env does not set GHOSTTY_VT_VERSION" >&2
    return 1
  fi
  prefix="${GHOSTTY_VT_PREFIX:-$HOME/.cache/22nd-ghostty/vt-$version}"
  if [ ! -f "$prefix/lib/libghostty-vt.a" ] || [ ! -f "$prefix/share/licenses/LICENSE-ghostty.txt" ]; then
    echo "$caller: libghostty-vt not found at $prefix: run scripts/ghostty/build-libghostty-vt.sh" >&2
    return 1
  fi
  # Absolute: cargo runs build.rs in crates/ghostty-vt-sys, not in the caller's directory.
  (cd "$prefix" && pwd)
}

daemon_engine() {
  case "$(printf '%s' "${TWENTY2ND_ENGINE:-}" | tr -d '[:space:]' | tr '[:upper:]' '[:lower:]')" in
    alacritty) echo alacritty ;;
    *) echo ghostty ;;
  esac
}

build_daemon() {
  local caller="$1" engine="$2" prefix
  shift 2
  case "$engine" in
    ghostty)
      prefix="$(ghostty_prefix "$caller")" || return 1
      (cd "$_ghostty_root" && GHOSTTY_VT_PREFIX="$prefix" \
        cargo build --release -p twenty2nd-daemon --bin 22nd-daemon --features ghostty "$@")
      ;;
    alacritty)
      echo "$caller: building 22nd-daemon without the ghostty feature (TWENTY2ND_ENGINE=alacritty)" >&2
      (cd "$_ghostty_root" && cargo build --release -p twenty2nd-daemon --bin 22nd-daemon "$@")
      ;;
    *)
      echo "$caller: unknown engine: $engine" >&2
      return 1
      ;;
  esac
}
