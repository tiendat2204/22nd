#!/usr/bin/env bash
# Every app-gpui cargo command runs in this crate's own workspace with the shared gpui target
# directory (a cold gpui build is ~4 min and the Zed git db ~0.5 GB, so all worktrees share one).
# Usage: scripts/cargo.sh <cargo args...>   e.g. scripts/cargo.sh test
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export CARGO_TARGET_DIR="${GPUI_TARGET_DIR:-$HOME/.cache/22nd-gpui-target}"
cd "$here"
exec cargo "$@"
