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

# --- small variant ---
cat > "$T/px.swift" <<'S'
import AppKit
// (png colour management shifts values by ~1, so match by threshold)
// usage: px <png> -> prints "fg=<n> badopaque=<n> evenruns=<0|1>"
let rep = NSBitmapImageRep(data: try! Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1])))!
var fg = 0, bad = 0, even = 1
for y in 0..<rep.pixelsHigh {
  var run = 0
  for x in 0...rep.pixelsWide {
    var isFg = false
    if x < rep.pixelsWide {
      var p = [Int](repeating: 0, count: 4); rep.getPixel(&p, atX: x, y: y)
      if p[3] == 255 {
        if p[0] >= 0xf0 && p[1] >= 0xf0 && p[2] >= 0xf0 { fg += 1; isFg = true }
        else if !(p[0] <= 14 && p[1] <= 14 && p[2] <= 18) { bad += 1 }
      }
    }
    if isFg { run += 1 } else { if run % 2 != 0 { even = 0 }; run = 0 }
  }
}
print("fg=\(fg) badopaque=\(bad) evenruns=\(even)")
S
r16=$(swift "$T/px.swift" "$T/rt.iconset/icon_16x16.png")
[ "$r16" = "fg=28 badopaque=0 evenruns=0" ] || fail "small_16_has_only_22: $r16"
pass "small_16_has_only_22"
r32=$(swift "$T/px.swift" "$T/rt.iconset/icon_32x32.png")
[ "$r32" = "fg=112 badopaque=0 evenruns=1" ] || fail "small_32_cells_are_2px: $r32"
pass "small_32_cells_are_2px"
# small variant must differ from downscaled master
sips -z 32 32 "$T/rt.iconset/icon_512x512@2x.png" --out "$T/ds.png" >/dev/null
cmp -s "$T/ds.png" "$T/rt.iconset/icon_32x32.png" && fail "small variant equals downscaled master"
pass "small variant differs from master"

# --- .ico ---
ico="$T/a/22nd.ico"
[ -f "$ico" ] || fail "ico missing"
cmp "$T/a/22nd.ico" "$T/b/22nd.ico" || fail "ico not reproducible"
cmp "$ico" "$root/crates/app/assets/icon/22nd.ico" || fail "committed 22nd.ico is stale (run make-icon.sh)"
python3 - "$ico" <<'P' || fail "ico header"
import struct, sys
d = open(sys.argv[1], "rb").read()
assert d[:4] == b"\x00\x00\x01\x00", "magic"
n = struct.unpack_from("<H", d, 4)[0]
sizes = []
for i in range(n):
    w, h, _, _, planes, bpp, ln, off = struct.unpack_from("<BBBBHHII", d, 6 + 16 * i)
    w = w or 256
    assert w == (h or 256), "square"
    assert d[off:off + 8] == b"\x89PNG\r\n\x1a\n", "png entry"
    assert struct.unpack(">I", d[off + 16:off + 20])[0] == w, "png width matches entry"
    sizes.append(w)
assert sizes == [16, 24, 32, 48, 64, 128, 256], sizes
P
pass "ico header and 7 PNG entries (16 24 32 48 64 128 256)"
