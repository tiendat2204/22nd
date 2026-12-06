#!/usr/bin/env bash
# `core` (and `design`, once it exists) must build outside this workspace, in a throwaway Cargo
# workspace with a fresh lock file: the future gpui app is its own workspace with its own lock,
# and egui and gpui cannot share one build. Their trees must hold nothing from egui or gpui, and
# their manifests no `=` version pins. egui's text stack (`unicode-properties`, `ab_glyph`,
# `fontdue`, `cosmic-text`) is banned with them.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/22nd-standalone.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

deps="twenty2nd-core = { path = \"$root/crates/core\" }"
uses="use twenty2nd_core as _;"
manifests=("$root/crates/core/Cargo.toml")
if [ -d "$root/crates/design" ]; then
    deps="$deps
twenty2nd-design = { path = \"$root/crates/design\" }"
    uses="$uses
use twenty2nd_design as _;"
    manifests+=("$root/crates/design/Cargo.toml")
fi

mkdir -p "$tmp/standalone/src"
cat >"$tmp/Cargo.toml" <<TOML
[workspace]
resolver = "2"
members = ["standalone"]
TOML
cat >"$tmp/standalone/Cargo.toml" <<TOML
[package]
name = "standalone"
version = "0.0.0"
edition = "2021"
publish = false

[dependencies]
$deps
TOML
printf '%s\n\nfn main() {}\n' "$uses" >"$tmp/standalone/src/main.rs"

# Our own target dir, so nothing is shared with (or written into) the main workspace's.
export CARGO_TARGET_DIR="$tmp/target"
cd "$tmp"
cargo generate-lockfile --quiet
cargo check --quiet

# The tree goes to a file first: under `set -e` a failing `cargo tree` stops the script here
# rather than reading as an empty, clean tree.
cargo tree -e normal --target all >"$tmp/tree.txt"
banned="$(grep -E 'egui|eframe|winit|epaint|gpui|unicode-properties|ab_glyph|fontdue|cosmic-text' "$tmp/tree.txt" || true)"
if [ -n "$banned" ]; then
    echo "check-standalone: UI-framework crates in the tree:" >&2
    echo "$banned" >&2
    exit 1
fi

pins="$(grep -nE '"=' "${manifests[@]}" || true)"
if [ -n "$pins" ]; then
    echo "check-standalone: '=' version pins:" >&2
    echo "$pins" >&2
    exit 1
fi

echo "check-standalone: ok"
