#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
pass(){ echo "PASS $1"; }; fail(){ echo "FAIL $1" >&2; exit 1; }

"$root/scripts/icon/make-icon.sh" --out "$T/a"
iconutil -c iconset "$T/a/22nd.icns" -o "$T/rt.iconset"
while read -r n px; do
  f="$T/rt.iconset/$n.png"; [ -f "$f" ] || fail "missing $n"
  w=$(sips -g pixelWidth "$f" | awk '/pixelWidth/{print $2}'); h=$(sips -g pixelHeight "$f" | awk '/pixelHeight/{print $2}')
  [ "$w" = "$px" ] && [ "$h" = "$px" ] || fail "$n is ${w}x${h}, want $px"
done <<'L'
icon_16x16 16
icon_16x16@2x 32
icon_32x32 32
icon_32x32@2x 64
icon_128x128 128
icon_128x128@2x 256
icon_256x256 256
icon_256x256@2x 512
icon_512x512 512
icon_512x512@2x 1024
L
pass "iconset names and sizes"
[ "$(sips -g pixelWidth "$T/a/22nd-256.png" | awk '/pixelWidth/{print $2}')" = 256 ] || fail "22nd-256 size"
pass "22nd-256.png is 256"
swift "$root/scripts/icon/make-icon.swift" "$T/direct.iconset" >/dev/null
# (iconutil re-encodes PNGs, so compare the generator output, not the round trip)
cmp "$T/direct.iconset/icon_512x512@2x.png" "$root/docs/design/m4/icon-a.png" || fail "master differs from approved mockup"
pass "master equals approved mockup"
"$root/scripts/icon/make-icon.sh" --out "$T/b"
cmp "$T/a/22nd.icns" "$T/b/22nd.icns" || fail "icns not reproducible"
pass "reproducible icns"

