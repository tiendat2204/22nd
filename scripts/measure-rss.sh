#!/usr/bin/env bash
# Idle memory, idle CPU and start time of 22nd (or 22nd-gpui) + 22nd-daemon.
#
# Spec target: idle RSS of `22nd` + `22nd-daemon` <= 150 MB with 9 repos registered and
# 3 terminals open; startup < 1 s. Shells are reported on their own line, not in the sum.
#
# Everything runs under a fresh TWENTY2ND_HOME in /tmp; the owner's data root is never
# touched, and only the processes this script starts are stopped.
#
# Usage: scripts/measure-rss.sh [--app egui|gpui] [--owner-repos FILE] [--no-build] [--idle SECONDS] [--keep]
#   --app egui|gpui     the frontend to measure (default egui). gpui builds through
#                       crates/app-gpui/scripts/cargo.sh build --release and runs 22nd-gpui
#                       from a temp directory with the release daemon copied next to it
#   --owner-repos FILE  register the paths listed in FILE (one per line) instead of 9 temp
#                       git repos (read only: nothing is written into them)
#   --no-build          use target/release as it is
#   --idle SECONDS      idle time before measuring (default 10)
#   --keep              leave the app and daemon running and print how to stop them
#
# The daemon is built the way scripts/bundle.sh ships it: with `--features ghostty`, which needs
# the libghostty-vt prefix (scripts/ghostty/build-libghostty-vt.sh, or GHOSTTY_VT_PREFIX). To
# measure the alacritty fallback, run with TWENTY2ND_ENGINE=alacritty: the daemon is then built
# without the feature and runs alacritty. The engine the shells really ran on (the daemon's
# `spawn id=… engine=…` log lines) is printed with the figures, and a mismatch is warned about,
# so a stale daemon under --no-build cannot pass for the other engine.
#
# Opening the 2nd and 3rd terminal sends Cmd+T to the app through System Events. That needs
# the Accessibility permission for the terminal running this script; without it the script
# says so and measures with the terminals it has.
#
# RISK: System Events types into whatever app is frontmost. Each key step first brings the app
# forward and waits (up to 2 s) until it really is frontmost, and sends nothing if it never is;
# another app can still take the front in the instant between that check and the key. Do not
# type or click elsewhere while it runs.
set -euo pipefail

OWNER_REPOS=""
BUILD=1
IDLE=10
KEEP=0
APP_KIND=egui
while [ $# -gt 0 ]; do
  case "$1" in
    --app) APP_KIND="$2"; shift 2 ;;
    --owner-repos) OWNER_REPOS="$2"; shift 2 ;;
    --no-build) BUILD=0; shift ;;
    --idle) IDLE="$2"; shift 2 ;;
    --keep) KEEP=1; shift ;;
    -h|--help) sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

case "$APP_KIND" in egui|gpui) ;; *) echo "--app: egui or gpui, not $APP_KIND" >&2; exit 2 ;; esac

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=ghostty/daemon-build.sh
. "$ROOT/scripts/ghostty/daemon-build.sh"
WANT_ENGINE="$(daemon_engine)"
# The main workspace's target (CARGO_TARGET_DIR when set, as cargo uses it).
BIN="${CARGO_TARGET_DIR:-$ROOT/target}/release"
if [ "$BUILD" = 1 ]; then
  CARGO_INCREMENTAL=0 build_daemon measure-rss.sh "$WANT_ENGINE" -q || exit 1
  if [ "$APP_KIND" = gpui ]; then
    CARGO_INCREMENTAL=0 "$ROOT/crates/app-gpui/scripts/cargo.sh" build --release -q --bin 22nd-gpui
  else
    (cd "$ROOT" && CARGO_INCREMENTAL=0 cargo build --release -q -p twenty2nd)
  fi
fi
APP_NAME=22nd
if [ "$APP_KIND" = gpui ]; then
  APP_NAME=22nd-gpui
  GPUI_BIN="${GPUI_TARGET_DIR:-$HOME/.cache/22nd-gpui-target}/release"
  [ -x "$GPUI_BIN/22nd-gpui" ] && [ -x "$BIN/22nd-daemon" ] \
    || { echo "no release build in $GPUI_BIN / $BIN" >&2; exit 1; }
else
  [ -x "$BIN/22nd" ] && [ -x "$BIN/22nd-daemon" ] || { echo "no release build in $BIN" >&2; exit 1; }
fi

# Short: the daemon socket path must stay under 104 bytes.
WORK="$(mktemp -d /tmp/22rss.XXXXXX)"
export TWENTY2ND_HOME="$WORK/h"
mkdir -m 700 "$TWENTY2ND_HOME"
if [ "$APP_KIND" = gpui ]; then
  # The app finds `22nd-daemon` next to itself: both copied into this run's own directory
  # (never the shared target dirs, which other worktrees use).
  mkdir "$WORK/bin"
  cp "$GPUI_BIN/22nd-gpui" "$BIN/22nd-daemon" "$WORK/bin/"
  BIN="$WORK/bin"
fi

now_ms() { perl -MTime::HiRes=time -e 'printf "%d\n", time*1000'; }
json_str() { perl -e '$_=shift; s/(["\\])/\\$1/g; print "\"$_\""' "$1"; }

# --- repos ---------------------------------------------------------------------------------
REPOS=()
if [ -n "$OWNER_REPOS" ]; then
  while IFS= read -r line; do
    [ -n "$line" ] && REPOS+=("$line")
  done < "$OWNER_REPOS"
else
  for i in 1 2 3 4 5 6 7 8 9; do
    # One name with a space, as owners have.
    name="repo-$i"; [ "$i" = 9 ] && name="repo 9"
    dir="$WORK/repos/$name"
    mkdir -p "$dir"
    git -C "$dir" init -q -b main
    printf 'hello %s\n' "$i" > "$dir/README.md"
    git -C "$dir" add README.md
    git -C "$dir" -c user.name=measure -c user.email=measure@example.invalid \
      commit -q -m init
    REPOS+=("$dir")
  done
fi
{
  printf '{"version":1,"repos":['
  sep=""
  for r in "${REPOS[@]}"; do
    printf '%s{"name":%s,"root":%s,"kind":"git"}' "$sep" "$(json_str "$(basename "$r")")" "$(json_str "$r")"
    sep=","
  done
  printf ']}\n'
} > "$TWENTY2ND_HOME/repos.json"
# The first repo is selected, so the app opens one shell there at start.
printf '{"version":1,"selected":%s,"collapsed":[],"worktrees":{},"next_pane":1}\n' \
  "$(json_str "${REPOS[0]}")" > "$TWENTY2ND_HOME/layout.json"

APP=""
DAEMON=""
cleanup() {
  if [ "$KEEP" = 1 ]; then return; fi
  if [ -n "$APP" ]; then kill "$APP" 2>/dev/null; wait "$APP" 2>/dev/null; fi || true
  [ -n "$DAEMON" ] && kill "$DAEMON" 2>/dev/null || true
  sleep 0.5
  rm -rf "$WORK"
}
trap cleanup EXIT

wait_for() { # timeout_ms command...
  local deadline=$(( $(now_ms) + $1 )); shift
  until "$@"; do
    [ "$(now_ms)" -ge "$deadline" ] && return 1
    sleep 0.01
  done
}
spawns() { grep -c 'spawn id=' "$TWENTY2ND_HOME/daemon.log" 2>/dev/null || true; }
has_spawns() { [ "$(spawns)" -ge "$1" ]; }

# --- launch --------------------------------------------------------------------------------
# A fake HOME too: the app's accounts sync and the shells never see the owner's dotfiles.
mkdir -p "$WORK/home"
# A short prompt without user or host names (screenshots).
printf "PROMPT='%%1~ %%# '\n" > "$WORK/home/.zshrc"
T0=$(now_ms)
HOME="$WORK/home" "$BIN/$APP_NAME" > "$WORK/app.log" 2>&1 &
APP=$!
wait_for 10000 test -S "$TWENTY2ND_HOME/daemon.sock" || { echo "daemon never listened" >&2; exit 1; }
T_SOCK=$(now_ms)
# The daemon's pid first, so the cleanup stops it whatever fails next.
wait_for 5000 test -s "$TWENTY2ND_HOME/daemon.lock" || true
DAEMON="$(head -n1 "$TWENTY2ND_HOME/daemon.lock" 2>/dev/null || true)"
wait_for 10000 has_spawns 1 || { echo "no shell started" >&2; cat "$WORK/app.log" >&2; exit 1; }
T_SHELL=$(now_ms)

# --- terminals 2 and 3 (Cmd+T opens the launcher; Enter on its default row = Terminal) ---
# Keys go only once the app is frontmost (see RISK above); otherwise nothing is sent.
keys() {
  osascript -e "tell application \"System Events\"
      set p to first process whose unix id is $APP
      set frontmost of p to true
      set ready to false
      repeat 40 times
        if frontmost of p then
          set ready to true
          exit repeat
        end if
        delay 0.05
      end repeat
      if not ready then error \"not frontmost: no keys sent\"
      tell p
        $1
      end tell
    end tell" >/dev/null 2>&1
}
sleep 1
for n in 2 3; do
  if ! keys 'keystroke "t" using command down' || ! { sleep 0.3; keys 'key code 36'; }; then
    echo "note: could not send Cmd+T (Accessibility permission, or not frontmost); measuring with $(spawns) terminal(s)" >&2
    break
  fi
  wait_for 5000 has_spawns "$n" || true
done
TERMS=$(spawns)
# The engine(s) the shells ran on, from the daemon's spawn log lines (`… engine=<tag>`).
ENGINE="$(sed -n 's/^.*spawn id=.* engine=//p' "$TWENTY2ND_HOME/daemon.log" 2>/dev/null | sort -u \
  | paste -s -d '|' - || true)"
case "$WANT_ENGINE" in
  ghostty) WANT_TAG="libghostty-vt" ;;
  *) WANT_TAG="alacritty_terminal" ;;
esac
case "$ENGINE" in
  *"|"*) ENGINE_NOTE="mixed engines" ;;
  "$WANT_TAG"*) ENGINE_NOTE="" ;;
  "") ENGINE_NOTE="no engine in daemon.log" ;;
  *) ENGINE_NOTE="expected $WANT_ENGINE (a stale --no-build daemon?)" ;;
esac

# --- idle ----------------------------------------------------------------------------------
cpu_s() { # cumulative CPU seconds of a pid
  ps -o time= -p "$1" | awk -F'[:.]' '{ if (NF==4) print $1*3600+$2*60+$3+$4/100; else print $1*60+$2+$3/100 }'
}
rss_mb() { ps -o rss= -p "$1" | awk '{ printf "%.1f", $1/1024 }'; }

sleep 2
C_APP0=$(cpu_s "$APP"); C_D0=$(cpu_s "$DAEMON")
sleep "$IDLE"
C_APP1=$(cpu_s "$APP"); C_D1=$(cpu_s "$DAEMON")

APP_MB=$(rss_mb "$APP")
D_MB=$(rss_mb "$DAEMON")
SHELLS_KB=0
for pid in $(pgrep -P "$DAEMON" || true); do
  SHELLS_KB=$(( SHELLS_KB + $(ps -o rss= -p "$pid" | tr -d ' ') ))
done

echo "app:                $APP_NAME"
echo "repos registered:   ${#REPOS[@]}"
echo "terminals open:     $TERMS"
echo "engine:             ${ENGINE:-unknown}${ENGINE_NOTE:+ (WARNING: $ENGINE_NOTE)}"
echo "$(printf '%-19s' "$APP_NAME RSS:")$APP_MB MB"
echo "22nd-daemon RSS:    $D_MB MB"
echo "sum:                $(echo "$APP_MB + $D_MB" | bc) MB (target <= 150 MB)"
echo "shells RSS:         $(echo "scale=1; $SHELLS_KB/1024" | bc) MB (not in the sum)"
echo "idle CPU over ${IDLE}s: $APP_NAME $(echo "scale=2; ($C_APP1-$C_APP0)*100/$IDLE" | bc)%, daemon $(echo "scale=2; ($C_D1-$C_D0)*100/$IDLE" | bc)%"
echo "launch -> daemon listening: $(( T_SOCK - T0 )) ms"
echo "launch -> first shell spawned: $(( T_SHELL - T0 )) ms (start-time proxy, target < 1000 ms)"
if [ "$KEEP" = 1 ]; then
  echo "kept running: TWENTY2ND_HOME=$TWENTY2ND_HOME app pid $APP, daemon pid $DAEMON"
  echo "stop with: kill $APP $DAEMON; rm -rf $WORK"
fi
