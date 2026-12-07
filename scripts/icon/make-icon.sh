#!/usr/bin/env bash
# Usage: make-icon.sh [--out DIR] [--check]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
out="$root/crates/app/assets/icon"; vout="$root/crates/core/assets/icon/variants"; check=0
while [ $# -gt 0 ]; do
  case "$1" in
    --out) out="$2"; vout="$2/variants"; shift 2;;
    --check) check=1; shift;;
    *) echo "unknown arg $1" >&2; exit 2;;
  esac
done
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
swift "$here/make-icon.swift" "$tmp/22nd.iconset" >/dev/null
iconutil -c icns "$tmp/22nd.iconset" -o "$tmp/22nd.icns"
cp "$tmp/22nd.iconset/icon_128x128@2x.png" "$tmp/22nd-256.png"
# .ico: 16/32 use the simplified "22"-only variant; the rest are downscaled from the 1024 master.
ip="$tmp/ico"; mkdir -p "$ip"; ic="$tmp/22nd.iconset"
cp "$ic/icon_16x16.png" "$ip/16.png"; cp "$ic/icon_32x32.png" "$ip/32.png"
cp "$ic/icon_32x32@2x.png" "$ip/64.png"; cp "$ic/icon_128x128.png" "$ip/128.png"
cp "$ic/icon_128x128@2x.png" "$ip/256.png"
for px in 24 48; do sips -z $px $px "$ic/icon_512x512@2x.png" --out "$ip/$px.png" >/dev/null; done
python3 "$here/make-ico.py" "$tmp/22nd.ico" "$ip"/*.png
# Runtime app-icon variants (Settings > General > App icon): <v>-256.png and <v>-512.png, in
# crates/core/assets/icon/variants.
vs="night paper blue-violet terminal"
mkdir -p "$tmp/variants"
for v in $vs; do swift "$here/make-icon.swift" "$tmp/variants" --variant "$v" >/dev/null; done
if [ "$check" = 1 ]; then
  d="$root/crates/app/assets/icon"; rc=0
  for f in 22nd.icns 22nd-256.png 22nd.ico; do cmp -s "$tmp/$f" "$d/$f" || { echo "DIFF $f" >&2; rc=1; }; done
  for v in $vs; do for px in 256 512; do
    cmp -s "$tmp/variants/$v-$px.png" "$root/crates/core/assets/icon/variants/$v-$px.png" || { echo "DIFF variants/$v-$px.png" >&2; rc=1; }
  done; done
  exit $rc
fi
mkdir -p "$out"
cp "$tmp/22nd.icns" "$tmp/22nd-256.png" "$tmp/22nd.ico" "$out/"
# The variants live in core (`prefs::app_icon::png`), which both frontends use.
mkdir -p "$vout"; cp "$tmp"/variants/*.png "$vout/"
