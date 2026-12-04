#!/usr/bin/env bash
# Usage: make-icon.sh [--out DIR] [--check]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
out="$root/crates/app/assets/icon"; check=0
while [ $# -gt 0 ]; do
  case "$1" in
    --out) out="$2"; shift 2;;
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
if [ "$check" = 1 ]; then
  d="$root/crates/app/assets/icon"; rc=0
  for f in 22nd.icns 22nd-256.png 22nd.ico; do cmp -s "$tmp/$f" "$d/$f" || { echo "DIFF $f" >&2; rc=1; }; done
  exit $rc
fi
mkdir -p "$out"
cp "$tmp/22nd.icns" "$tmp/22nd-256.png" "$tmp/22nd.ico" "$out/"
