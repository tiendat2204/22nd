# Shared by scripts/shots.sh and scripts/idle.sh (sourced, not run): build once, then launch
# 22nd-gpui under a temp TWENTY2ND_HOME (never the real data root) with 3 git repos, open 3
# shells, and stop only what was started.
#
# Opening the 2nd and 3rd shell sends ⌘T, Enter (the launcher's Terminal row) through System
# Events: the terminal running the script needs the Accessibility permission. Without it the
# scripts say so and go on with the shells they have.
#
# RISK: System Events types into whatever app is frontmost. Each key step first brings the
# app forward and waits (up to 2 s) until it really is frontmost, and sends nothing if it never
# is; but another app can still take the front in the instant between that check and the key.
# Do not type or click elsewhere while a script runs, and keep other apps from raising windows.
#
# The daemon is built as the bundle ships it, with `--features ghostty` (needs the libghostty-vt
# prefix: scripts/ghostty/build-libghostty-vt.sh). TWENTY2ND_ENGINE=alacritty builds it without
# the feature and runs new sessions on alacritty. `spawn_engines` names what the shells ran on.

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
repo="$(cd "$here/../.." && pwd)"
main_target="${MAIN_TARGET_DIR:-${CARGO_TARGET_DIR:-$repo/target}}"
gpui_target="${GPUI_TARGET_DIR:-$HOME/.cache/22nd-gpui-target}"

# shellcheck source=../../../scripts/ghostty/daemon-build.sh
. "$repo/scripts/ghostty/daemon-build.sh"

build_release() {
    CARGO_TARGET_DIR="$main_target" CARGO_INCREMENTAL=0 \
        build_daemon probe-lib.sh "$(daemon_engine)" -q || exit 1
    CARGO_INCREMENTAL=0 "$here/scripts/cargo.sh" build --release -q --bin 22nd-gpui
}

now_ms() { perl -MTime::HiRes=time -e 'printf "%d\n", time*1000'; }

wait_for() { # timeout_ms command...
    local deadline=$(( $(now_ms) + $1 )); shift
    until "$@"; do
        [ "$(now_ms)" -ge "$deadline" ] && return 1
        sleep 0.05
    done
}

# Short (the daemon socket path must stay under 104 bytes) and canonical.
WORK="$(cd "$(mktemp -d /tmp/22g.XXXXXX)" && pwd -P)"
APP=""
DAEMON=""
APP_LOG=""
APP_OUT=""

stop_app() {
    if [ -n "$APP" ]; then
        kill "$APP" 2>/dev/null || true
        wait "$APP" 2>/dev/null || true
    fi
    if [ -n "$DAEMON" ]; then
        kill "$DAEMON" 2>/dev/null || true
        for _ in 1 2 3 4 5 6 7 8 9 10; do
            kill -0 "$DAEMON" 2>/dev/null || break
            sleep 0.2
        done
        kill -9 "$DAEMON" 2>/dev/null || true
    fi
    APP=""
    DAEMON=""
}

cleanup() {
    stop_app
    rm -rf "$WORK"
}
trap cleanup EXIT

# Binaries copied into this run's own directory: the app finds `22nd-daemon` next to itself.
stage_binaries() {
    mkdir -p "$WORK/bin"
    cp "$gpui_target/release/22nd-gpui" "$main_target/release/22nd-daemon" "$WORK/bin/"
}

# Three small git repos; the first has an uncommitted change (CHANGES has something to show).
make_repos() {
    local name dir sep="" json='{"version":1,"repos":['
    if [ ! -d "$WORK/repos" ]; then
        make_repo_dirs >&2
    fi
    for name in alpha beta gamma; do
        json="$json$sep{\"name\":\"$name\",\"root\":\"$WORK/repos/$name\",\"kind\":\"git\"}"
        sep=","
    done
    printf '%s]}\n' "$json"
}

# Made once per run (each launch registers the same three).
make_repo_dirs() {
    mkdir -p "$WORK/repos"
    local name dir
    for name in alpha beta gamma; do
        dir="$WORK/repos/$name"
        mkdir -p "$dir/src"
        git -C "$dir" init -q -b main
        printf '# %s\n\nA sample repository.\n' "$name" > "$dir/README.md"
        printf 'fn main() {\n    println!("hello from %s");\n}\n' "$name" > "$dir/src/main.rs"
        git -C "$dir" add -A
        git -C "$dir" -c user.name=probe -c user.email=probe@example.invalid commit -q -m init
    done
    printf 'fn main() {\n    println!("hello, world");\n    println!("changed");\n}\n' \
        > "$WORK/repos/alpha/src/main.rs"
    printf 'notes\n' > "$WORK/repos/alpha/NOTES.md"
}

# A fresh home: `launch_app <name> [settings-json]`. Sets APP, DAEMON, APP_LOG, APP_OUT.
launch_app() {
    local name="$1" settings="${2:-}"
    export TWENTY2ND_HOME="$WORK/$name/h"
    mkdir -p "$WORK/$name/home"
    mkdir -m 700 "$TWENTY2ND_HOME"
    make_repos > "$TWENTY2ND_HOME/repos.json"
    printf '{"version":1,"selected":"%s","collapsed":[],"worktrees":{},"next_pane":1}\n' \
        "$WORK/repos/alpha" > "$TWENTY2ND_HOME/layout.json"
    [ -n "$settings" ] && printf '%s\n' "$settings" > "$TWENTY2ND_HOME/settings.json"
    # A fake HOME: no owner dotfiles or accounts; a short prompt with no user or host name.
    printf "PROMPT='%%1~ %%# '\n%s\n" "${ZSHRC_EXTRA:-}" > "$WORK/$name/home/.zshrc"
    APP_LOG="$WORK/$name/app.err"
    APP_OUT="$WORK/$name/app.out"
    HOME="$WORK/$name/home" TWENTY2ND_GPUI_PRINT_WINDOW=1 \
        "$WORK/bin/22nd-gpui" > "$APP_OUT" 2> "$APP_LOG" &
    APP=$!
    wait_for 15000 test -S "$TWENTY2ND_HOME/daemon.sock" \
        || { echo "daemon never listened" >&2; cat "$APP_LOG" >&2; return 1; }
    # The daemon's pid first, so the cleanup stops it whatever fails next.
    wait_for 5000 test -s "$TWENTY2ND_HOME/daemon.lock" || true
    DAEMON="$(head -n1 "$TWENTY2ND_HOME/daemon.lock" 2>/dev/null || true)"
    wait_for 10000 has_spawns 1 || { echo "no shell started" >&2; cat "$APP_LOG" >&2; return 1; }
    wait_for 10000 grep -q '^window main ' "$APP_OUT" \
        || { echo "no window id printed" >&2; return 1; }
}

spawns() { grep -c 'spawn id=' "$TWENTY2ND_HOME/daemon.log" 2>/dev/null || true; }
# The engine tag(s) of the spawned shells (`spawn id=… engine=<tag>` lines), `|`-separated.
spawn_engines() {
    sed -n 's/^.*spawn id=.* engine=//p' "$TWENTY2ND_HOME/daemon.log" 2>/dev/null | sort -u \
        | paste -s -d '|' - || true
}
has_spawns() { [ "$(spawns)" -ge "$1" ]; }

window_id() { # main | settings
    grep "^window $1 " "$APP_OUT" | tail -n1 | awk '{print $3}'
}

# System Events to the app: `keys 'keystroke "t" using command down'`. The app is brought
# forward and the keys go only once it is frontmost (see RISK above); otherwise nothing is sent
# and the call fails. One retry: System Events now and then refuses a call while busy.
keys() {
    local try
    for try in 1 2; do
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
            if not ready then error \"22nd-gpui is not frontmost: no keys sent\"
            tell p
                $1
            end tell
        end tell" >/dev/null 2>&1 && return 0
        sleep 0.5
    done
    return 1
}

# Shells 2 and 3: ⌘T, Enter.
open_shells() {
    sleep 1
    for n in 2 3; do
        # Two calls, each checking the front first: ⌘T, then Enter in the launcher.
        if ! keys 'keystroke "t" using command down'; then
            echo "note: could not send ⌘T (Accessibility permission, or not frontmost); $(spawns) shell(s)" >&2
            return 0
        fi
        sleep 0.4
        if ! keys 'key code 36'; then
            echo "note: could not send Enter; $(spawns) shell(s)" >&2
            return 0
        fi
        wait_for 5000 has_spawns "$n" || true
    done
    sleep 1
}
