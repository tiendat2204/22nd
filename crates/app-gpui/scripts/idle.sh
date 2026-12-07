#!/usr/bin/env bash
# Idle probe of 22nd-gpui (decision 9): launch under a temp TWENTY2ND_HOME with 3 repos and
# 3 shells, wait, then sample `ps -o %cpu,rss` of the app and the daemon once a second. With
# TWENTY2ND_GPUI_STATS=1 the app prints its render counters on stderr every 10 s; while idle
# they must stay flat over the sample (exit status 1 when they move).
#
# Usage: crates/app-gpui/scripts/idle.sh [--no-build] [--wait SECONDS] [--sample SECONDS] [--output]
#   --wait     idle time before sampling (default 60)
#   --sample   sampling time (default 20)
#   --output   load instead of idle: every shell prints a line each 20 ms. The counters then
#              move by design; the report lines give the shell's frames and render time
#              (G11's whole-shell-per-output-frame measurement). Exit status 0.
#
# "Flat" allows the status line's minute clock: one frame per minute boundary in the sample.
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/probe-lib.sh"

BUILD=1
WAIT=60
SAMPLE=20
OUTPUT=0
while [ $# -gt 0 ]; do
    case "$1" in
        --no-build) BUILD=0; shift ;;
        --wait) WAIT="$2"; shift 2 ;;
        --sample) SAMPLE="$2"; shift 2 ;;
        --output) OUTPUT=1; shift ;;
        -h|--help) sed -n '2,15p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done
[ "$BUILD" = 1 ] && build_release
stage_binaries
if [ "$OUTPUT" = 1 ]; then
    export ZSHRC_EXTRA='while :; do print -r -- "line $RANDOM $RANDOM $RANDOM"; sleep 0.02; done'
fi
export TWENTY2ND_GPUI_STATS=1
launch_app idle
open_shells
echo "shells: $(spawns); waiting ${WAIT}s" >&2
sleep "$WAIT"

stats_lines() { grep -c '^stats ' "$APP_LOG" || true; }
last_stats() { { grep '^stats ' "$APP_LOG" || true; } | tail -n1; }
field() { # line key
    printf '%s\n' "$1" | tr ' ' '\n' | awk -F= -v k="$2" '$1 == k { print $2 }'
}
cpu_s() { # cumulative CPU seconds of a pid
    ps -o time= -p "$1" | awk -F'[:.]' '{ if (NF==4) print $1*3600+$2*60+$3+$4/100; else print $1*60+$2+$3/100 }'
}

# The counters at the start: the next report line (at most 10 s away).
n0=$(stats_lines)
wait_for 11000 test "$(stats_lines)" -gt "$n0" || true
START="$(last_stats)"
C_APP0=$(cpu_s "$APP"); C_D0=$(cpu_s "$DAEMON")
printf '%-4s %8s %8s %10s %10s\n' t app_cpu% d_cpu% app_rss_mb d_rss_mb
for t in $(seq 1 "$SAMPLE"); do
    sleep 1
    a=$(ps -o %cpu=,rss= -p "$APP"); d=$(ps -o %cpu=,rss= -p "$DAEMON")
    printf '%-4s %8s %8s %10.1f %10.1f\n' "$t" "$(echo "$a" | awk '{print $1}')" \
        "$(echo "$d" | awk '{print $1}')" "$(echo "$a" | awk '{print $2/1024}')" \
        "$(echo "$d" | awk '{print $2/1024}')"
done
C_APP1=$(cpu_s "$APP"); C_D1=$(cpu_s "$DAEMON")
n1=$(stats_lines)
wait_for 11000 test "$(stats_lines)" -gt "$n1" || true
END="$(last_stats)"

APP_MB=$(ps -o rss= -p "$APP" | awk '{ printf "%.1f", $1/1024 }')
D_MB=$(ps -o rss= -p "$DAEMON" | awk '{ printf "%.1f", $1/1024 }')
echo "RSS: 22nd-gpui $APP_MB MB + daemon $D_MB MB = $(echo "$APP_MB + $D_MB" | bc) MB (budget <= 150 MB)"
echo "engine: $(spawn_engines)"
echo "CPU over ${SAMPLE}s (cumulative): 22nd-gpui $(echo "scale=2; ($C_APP1-$C_APP0)*100/$SAMPLE" | bc)%, daemon $(echo "scale=2; ($C_D1-$C_D0)*100/$SAMPLE" | bc)%"
echo "all report lines:"
grep '^stats ' "$APP_LOG" | sed 's/^/  /'
echo "first: $START"
echo "last:  $END"
if [ -z "$START" ] || [ -z "$END" ]; then
    echo "FAIL: no stats report line from the app (TWENTY2ND_GPUI_STATS=1): start '${START}', end '${END}'" >&2
    exit 1
fi
# The status line's clock (HH:MM, while the window is active) draws once a minute, as in
# egui: allowed is one frame per minute boundary the sample can cross. Anything more is a
# repaint loop.
t0=$(field "$START" t); t1=$(field "$END" t)
span=$(( ${t1%s} - ${t0%s} ))
allowed=$(( span / 60 + 1 ))
moved=0
for k in root shell terminal settings; do
    a=$(field "$START" "$k"); b=$(field "$END" "$k")
    echo "renders $k: ${a:-?} -> ${b:-?}"
    if [ -z "$a" ] || [ -z "$b" ] || [ $(( b - a )) -gt "$allowed" ]; then moved=1; fi
done
if [ "$OUTPUT" = 1 ]; then
    exit 0
fi
if [ "$moved" = 1 ]; then
    echo "FAIL: the render counters moved more than the minute clock allows ($allowed in ${span}s)" >&2
    exit 1
fi
echo "ok: render counters flat (at most the minute clock: $allowed frame(s) allowed in ${span}s)"
