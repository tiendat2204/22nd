#!/usr/bin/env python3
"""Pack PNG files into a Windows .ico (PNG-compressed entries). stdlib only.
usage: make-ico.py OUT.ico PNG [PNG...]   (square PNGs; entries are sorted by size)"""
import struct, sys

def png_size(data):
    if data[:8] != b"\x89PNG\r\n\x1a\n" or data[12:16] != b"IHDR":
        raise SystemExit("not a PNG")
    w, h = struct.unpack(">II", data[16:24])
    return w, h

def main():
    if len(sys.argv) < 3:
        raise SystemExit(__doc__)
    out, files = sys.argv[1], sys.argv[2:]
    imgs = []
    for f in files:
        d = open(f, "rb").read()
        w, h = png_size(d)
        if w != h or not 1 <= w <= 256:
            raise SystemExit(f"{f}: need square <=256, got {w}x{h}")
        imgs.append((w, d))
    imgs.sort(key=lambda t: t[0])
    blob = struct.pack("<HHH", 0, 1, len(imgs))
    off = 6 + 16 * len(imgs)
    for w, d in imgs:
        blob += struct.pack("<BBBBHHII", w % 256, w % 256, 0, 0, 1, 32, len(d), off)
        off += len(d)
    blob += b"".join(d for _, d in imgs)
    open(out, "wb").write(blob)

main()
