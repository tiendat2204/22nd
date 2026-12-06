"""Map U+006D ("m") to glyph 1 of the Lucide subset, in place.

gpui (gpui_apple text_system.rs `load_family`) skips any font without an "m" glyph, so the
private-use-only subset `crates/design/assets/fonts/lucide-22nd.ttf` would never load there. This
adds one cmap entry, U+006D -> the subset's first real glyph; no glyph is added or changed. egui
is unaffected: Lucide is only ever a fallback behind fonts that have their own "m".

Run once after every re-subset (see crates/design/src/icons.rs), from the repo root:

    python3 -I scripts/patch-lucide-m.py

Idempotent. Needs fontTools 4.x.
"""
import os
import sys

from fontTools.ttLib import TTFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PATH = os.path.join(ROOT, "crates", "design", "assets", "fonts", "lucide-22nd.ttf")

font = TTFont(PATH)
order = font.getGlyphOrder()
if len(order) < 2:
    sys.exit("patch-lucide-m: the font has no glyph besides .notdef")
glyph = order[1]
changed = False
for table in font["cmap"].tables:
    if table.isUnicode() and table.cmap.get(0x6D) != glyph:
        table.cmap[0x6D] = glyph
        changed = True
if changed:
    font.save(PATH)
    print(f"patch-lucide-m: mapped U+006D -> {glyph}")
else:
    print(f"patch-lucide-m: already mapped U+006D -> {glyph}")
