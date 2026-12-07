#!/usr/bin/env bash
# Build and run 22nd-gpui with its daemon. `bundle_paths::daemon_exe` looks for `22nd-daemon`
# next to the app binary, so both binaries are copied into a directory of this run's own (never
# the shared target dir, which other worktrees use too).
#
# Usage: scripts/run.sh [--real-home] [-- <22nd-gpui args>]
#   default        a fresh temp TWENTY2ND_HOME (never the real data root); on exit the run's
#                  daemon is stopped and the home and binaries removed
#   --real-home    the real data root (the egui 22nd must not be running: one frontend at a
#                  time); the daemon keeps running after the app quits, as in the bundle
# Env: GPUI_TARGET_DIR (app-gpui target, as scripts/cargo.sh), MAIN_TARGET_DIR (main workspace).
# The daemon is built as the bundle ships it, with `--features ghostty` (needs the libghostty-vt
# prefix: scripts/ghostty/build-libghostty-vt.sh). TWENTY2ND_ENGINE=alacritty builds it without
# the feature and runs new sessions on alacritty.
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

# shellcheck source=../../../scripts/ghostty/daemon-build.sh
. "$repo/scripts/ghostty/daemon-build.sh"
CARGO_TARGET_DIR="$main_target" build_daemon run.sh "$(daemon_engine)" || exit 1
"$here/scripts/cargo.sh" build --release --bin 22nd-gpui

# Canonical (`pwd -P`): the daemon sees its own path resolved (/private/var/…), and cleanup
# matches it by that path.
run_dir="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/22nd-gpui-run.XXXXXX")" && pwd -P)"
cp "$gpui_target/release/22nd-gpui" "$run_dir/22nd-gpui"
cp "$main_target/release/22nd-daemon" "$run_dir/22nd-daemon"

if [ "$real_home" -eq 1 ]; then
    echo "run.sh: binaries in $run_dir (kept: the daemon outlives the app)" >&2
    exec "$run_dir/22nd-gpui" ${args[@]+"${args[@]}"}
fi

home="$(mktemp -d "${TMPDIR:-/tmp}/22nd-gpui-home.XXXXXX")"
cleanup() {
    # This run's daemon is the only process running from $run_dir.
    pkill -f "^$run_dir/22nd-daemon" 2>/dev/null || true
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        pgrep -f "^$run_dir/22nd-daemon" >/dev/null 2>&1 || break
        sleep 0.2
    done
    pkill -9 -f "^$run_dir/22nd-daemon" 2>/dev/null || true
    rm -rf "$home" "$run_dir"
}
trap cleanup EXIT
echo "run.sh: TWENTY2ND_HOME=$home" >&2
TWENTY2ND_HOME="$home" "$run_dir/22nd-gpui" ${args[@]+"${args[@]}"}
