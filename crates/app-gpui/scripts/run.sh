#!/usr/bin/env bash
# Build and run 22nd-gpui with its daemon. `bundle_paths::daemon_exe` looks for `22nd-daemon`
# next to the app binary, so the daemon (built in the main workspace) is copied there.
#
# Usage: scripts/run.sh [--real-home] [-- <22nd-gpui args>]
#   default        a fresh temp TWENTY2ND_HOME (never the real data root), removed afterwards
#   --real-home    the real data root (the egui 22nd must not be running: one frontend at a time)
# Env: GPUI_TARGET_DIR (app-gpui target, as scripts/cargo.sh), MAIN_TARGET_DIR (main workspace).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
repo="$(cd "$here/../.." && pwd)"
real_home=0
args=()
while [ $# -gt 0 ]; do
    case "$1" in
        --real-home) real_home=1 ;;
        --) shift; args+=("$@"); break ;;
        *) args+=("$1") ;;
    esac
    shift
done

main_target="${MAIN_TARGET_DIR:-$repo/target}"
gpui_target="${GPUI_TARGET_DIR:-$HOME/.cache/22nd-gpui-target}"

(cd "$repo" && CARGO_TARGET_DIR="$main_target" cargo build --release -p twenty2nd-daemon --bin 22nd-daemon)
"$here/scripts/cargo.sh" build --release --bin 22nd-gpui
cp "$main_target/release/22nd-daemon" "$gpui_target/release/22nd-daemon"

if [ "$real_home" -eq 1 ]; then
    exec "$gpui_target/release/22nd-gpui" ${args[@]+"${args[@]}"}
fi
home="$(mktemp -d "${TMPDIR:-/tmp}/22nd-gpui-home.XXXXXX")"
trap 'rm -rf "$home"' EXIT
echo "run.sh: TWENTY2ND_HOME=$home" >&2
TWENTY2ND_HOME="$home" "$gpui_target/release/22nd-gpui" ${args[@]+"${args[@]}"}
