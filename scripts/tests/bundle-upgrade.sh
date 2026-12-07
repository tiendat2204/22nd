#!/usr/bin/env bash
# Replace an installed 22nd.app while its daemon runs sessions: the next launch must take over
# and keep them. Builds two bundles (B's daemon is 2 minutes newer) under a temp dir and runs
# the ignored tests in crates/daemon/tests/bundle_upgrade.rs. Never touches /Applications or
# the real data root.
#
# The upgrade it exercises is the release path since GE11: A stands in for the previous release
# (a daemon without the ghostty feature, so its sessions run alacritty), B is this release (the
# daemon as scripts/bundle.sh builds it, `--features ghostty`, so new sessions run libghostty-vt
# and A's sessions are adopted on alacritty). Needs the libghostty-vt prefix
# (scripts/ghostty/build-libghostty-vt.sh, or GHOSTTY_VT_PREFIX): B links it and both bundles ship
# its licence texts. (The previous release's handoff 3 is covered by the daemon test
# `takeover_from_v3_daemon_keeps_screens`; A here speaks this build's handoff.)
set -euo pipefail
command -v cargo >/dev/null 2>&1 || { [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"; }
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
TMP="$(mktemp -d /tmp/22nd-bundle-upgrade.XXXXXX)"
trap 'rm -rf "$TMP"' EXIT

cd "$ROOT"
# shellcheck source=../ghostty/daemon-build.sh
. scripts/ghostty/daemon-build.sh
# Before any build: a missing prefix stops here and names the script that makes it.
ghostty_prefix bundle-upgrade.sh >/dev/null || exit 1
REL="${CARGO_TARGET_DIR:-$ROOT/target}/release"

ICON="$ROOT/crates/app/assets/icon/22nd.icns"
[ -f "$ICON" ] || { echo "missing icon: $ICON" >&2; exit 1; }

# A: the previous release's stand-in, without the ghostty feature (alacritty).
cargo build --release -p twenty2nd -p twenty2nd-daemon >&2
A_OUT="$TMP/a"
scripts/bundle.sh --frontend egui --bin-dir "$REL" --out "$A_OUT" >/dev/null

# B: this release, its daemon built as bundle.sh builds it (replaces the one in $REL).
build_daemon bundle-upgrade.sh ghostty >&2 || exit 1
scripts/bundle.sh --frontend egui --bin-dir "$REL" --out "$TMP/b" >/dev/null
# bundle.sh stamps the daemon with the copy time, so both bundles may share a build id (version,
# size, mtime seconds). Make B's 2 minutes newer, the way a later build would be.
touch -t "$(date -v+2M +%Y%m%d%H%M.%S)" "$TMP/b/22nd.app/Contents/MacOS/22nd-daemon"

export BUNDLE_A="$A_OUT/22nd.app" BUNDLE_B="$TMP/b/22nd.app"
export TWENTY2ND_HOME="$TMP/home"
mkdir -p "$TWENTY2ND_HOME"
cargo test -p twenty2nd-daemon --test bundle_upgrade -- --ignored --test-threads=1
