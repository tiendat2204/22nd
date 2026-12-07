#!/usr/bin/env bash
# Replace an installed 22nd.app while its daemon runs sessions: the next launch must take over
# and keep them. Builds two bundles (B's daemon is 2 minutes newer) under a temp dir and runs
# the ignored tests in crates/daemon/tests/bundle_upgrade.rs. Never touches /Applications or
# the real data root.
set -euo pipefail
command -v cargo >/dev/null 2>&1 || { [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"; }
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
TMP="$(mktemp -d /tmp/22nd-bundle-upgrade.XXXXXX)"
trap 'rm -rf "$TMP"' EXIT

cd "$ROOT"
cargo build --release -p twenty2nd -p twenty2nd-daemon >&2

ICON="$ROOT/crates/app/assets/icon/22nd.icns"
[ -f "$ICON" ] || { echo "missing icon: $ICON" >&2; exit 1; }

A_OUT="$TMP/a"
scripts/bundle.sh --frontend egui --bin-dir "$ROOT/target/release" --out "$A_OUT" >/dev/null

scripts/bundle.sh --frontend egui --bin-dir "$ROOT/target/release" --out "$TMP/b" >/dev/null
# bundle.sh stamps the daemon with the copy time, so both bundles may share a build id (version,
# size, mtime seconds). Make B's 2 minutes newer, the way a later build would be.
touch -t "$(date -v+2M +%Y%m%d%H%M.%S)" "$TMP/b/22nd.app/Contents/MacOS/22nd-daemon"

export BUNDLE_A="$A_OUT/22nd.app" BUNDLE_B="$TMP/b/22nd.app"
export TWENTY2ND_HOME="$TMP/home"
mkdir -p "$TWENTY2ND_HOME"
cargo test -p twenty2nd-daemon --test bundle_upgrade -- --ignored --test-threads=1
