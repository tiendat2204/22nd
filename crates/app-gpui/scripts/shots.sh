#!/usr/bin/env bash
# Screenshots of 22nd-gpui for the owner, in 22nd Dark and 22nd Light: the workspace (3 repos,
# 3 shells), the launcher open, the find bar open, Settings → Interface, CHANGES, and Glass on.
# Each is `screencapture -x -l<window id>`; the app prints its window ids with
# TWENTY2ND_GPUI_PRINT_WINDOW=1. Everything runs under a temp TWENTY2ND_HOME and HOME.
#
# Usage: crates/app-gpui/scripts/shots.sh [--no-build] [--out DIR] [--scheme dark|light]
#   --scheme    only this scheme (default both)
#   --out DIR   where the PNGs go (default <repo>/.superpowers/sdd/gpui/shots), named
#               p2-<scheme>-<view>.png
#
# Needs: an unlocked screen (screencapture), and the Accessibility permission for the terminal
# running it (keys go through System Events). What could not be captured is
# listed at the end and the exit status is 1.
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/probe-lib.sh"

BUILD=1
SCHEMES="dark light"
OUT="$repo/.superpowers/sdd/gpui/shots"
while [ $# -gt 0 ]; do
    case "$1" in
        --no-build) BUILD=0; shift ;;
        --out) OUT="$2"; shift 2 ;;
        --scheme) SCHEMES="$2"; shift 2 ;;
        -h|--help) sed -n '2,15p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done
[ "$BUILD" = 1 ] && build_release
stage_binaries
mkdir -p "$OUT"
MISSED=()

shot() { # window-name file
    local id
    id="$(window_id "$1")"
    if [ -z "$id" ] || ! screencapture -x -o -l"$id" "$OUT/$2.png" 2>/dev/null \
        || [ ! -s "$OUT/$2.png" ]; then
        MISSED+=("$2")
        rm -f "$OUT/$2.png"
        return 0
    fi
    echo "shot: $OUT/$2.png"
}

# Settings → Interface: the search jumps to the first page with a hit, and Esc clears the
# search and keeps the page (gpui exposes no accessibility controls, so System Events cannot
# click the page list).
# Keys that fail (System Events busy) are noted; the shot then shows what it shows.
k() {
    keys "$1" || echo "note: System Events failed: $1" >&2
}

show_interface() {
    k 'keystroke "interface"' ; sleep 0.5
    k 'key code 53'
}

for scheme in $SCHEMES; do
    export TWENTY2ND_SCHEME="$scheme"
    launch_app "$scheme"
    open_shells
    sleep 1
    shot main "p2-$scheme-workspace"

    k 'keystroke "t" using command down' ; sleep 0.6
    shot main "p2-$scheme-launcher"
    k 'key code 53' ; sleep 0.3

    k 'keystroke "f" using command down' ; sleep 0.3
    k 'keystroke "hello"' ; sleep 0.6
    shot main "p2-$scheme-find"
    k 'key code 53' ; sleep 0.3

    k 'keystroke "c" using {command down, shift down}' ; sleep 1.5
    shot main "p2-$scheme-changes"
    k 'key code 53' ; sleep 0.3

    # The app's RSS around Settings (Interface keeps its app-icon previews in memory).
    echo "rss $scheme before Settings: $(ps -o rss= -p "$APP" | awk '{printf "%.1f", $1/1024}') MB"
    k 'keystroke "," using command down'
    wait_for 5000 grep -q '^window settings ' "$APP_OUT" || true
    sleep 0.6
    show_interface
    sleep 0.6
    shot settings "p2-$scheme-settings-interface"
    echo "rss $scheme Settings on Interface: $(ps -o rss= -p "$APP" | awk '{printf "%.1f", $1/1024}') MB"
    k 'keystroke "w" using command down' ; sleep 1
    echo "rss $scheme Settings closed: $(ps -o rss= -p "$APP" | awk '{printf "%.1f", $1/1024}') MB"
    stop_app

    launch_app "$scheme-glass" '{"interface_style":"glass"}'
    open_shells
    sleep 1
    shot main "p2-$scheme-glass"
    stop_app
done

if [ "${#MISSED[@]}" -gt 0 ]; then
    echo "not captured (screen locked, no Screen Recording / Accessibility permission?): ${MISSED[*]}" >&2
    exit 1
fi
