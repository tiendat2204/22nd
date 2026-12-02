// 22nd app icon (direction A). Run: swift make-icon.swift <out.iconset>
// Draws everything as shapes (no font dependency). Coordinates are y-down (flipped once).
// Colours match crates/ui/assets/design.tokens.
import AppKit
import CoreGraphics

let S: CGFloat = 1024
guard CommandLine.arguments.count > 1 else { FileHandle.standardError.write(Data("usage: make-icon.swift <out.iconset>\n".utf8)); exit(2) }
let out = CommandLine.arguments[1]
let cs = CGColorSpaceCreateDeviceRGB()
func col(_ hex: UInt32, _ a: CGFloat = 1) -> CGColor {
    CGColor(red: CGFloat((hex >> 16) & 255)/255, green: CGFloat((hex >> 8) & 255)/255, blue: CGFloat(hex & 255)/255, alpha: a)
}
let BG: UInt32 = 0x09090b, FG: UInt32 = 0xfafafa, DIM: UInt32 = 0xa1a1aa, FAINT: UInt32 = 0x71717a
let SURF: UInt32 = 0x27272a, RUN: UInt32 = 0x4ade80, WAIT: UInt32 = 0xfacc15

func makeCtx(_ w: Int, _ h: Int) -> CGContext {
    CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: cs,
              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
}
func save(_ img: CGImage, _ name: String) {
    let rep = NSBitmapImageRep(cgImage: img)
    try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: "\(out)/\(name)"))
}

// 5x7 dot-matrix glyphs (Doto-like proportions)
let GLYPH: [Character: [String]] = [
    "2": [".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####"],
    "n": [".....", ".....", "#.##.", "##..#", "#...#", "#...#", "#...#"],
    "d": ["....#", "....#", ".##.#", "#..##", "#...#", "#..##", ".##.#"],
]

let body = CGRect(x: 100, y: 100, width: 824, height: 824)
let inset = body.insetBy(dx: 74, dy: 74)

func plus(_ ctx: CGContext, _ c: CGPoint, _ r: CGFloat, _ color: UInt32 = FAINT, _ w: CGFloat = 5) {
    ctx.setStrokeColor(col(color)); ctx.setLineWidth(w); ctx.setLineCap(.butt)
    ctx.move(to: CGPoint(x: c.x - r, y: c.y)); ctx.addLine(to: CGPoint(x: c.x + r, y: c.y))
    ctx.move(to: CGPoint(x: c.x, y: c.y - r)); ctx.addLine(to: CGPoint(x: c.x, y: c.y + r))
    ctx.strokePath()
}
func frameWithMarks(_ ctx: CGContext, _ r: CGRect) {
    ctx.setStrokeColor(col(SURF)); ctx.setLineWidth(3); ctx.stroke(r)
    for p in [CGPoint(x: r.minX, y: r.minY), CGPoint(x: r.maxX, y: r.minY),
              CGPoint(x: r.minX, y: r.maxY), CGPoint(x: r.maxX, y: r.maxY)] { plus(ctx, p, 17) }
}
// 135deg hatch (portfolio: 1px lines, 10px repeat, border colour) clipped to `area` minus `hole`
func hatch(_ ctx: CGContext, _ area: CGRect, except hole: CGRect?, spacing: CGFloat = 24, width: CGFloat = 3, color: UInt32 = SURF) {
    ctx.saveGState()
    if let h = hole {
        ctx.addRect(area); ctx.addRect(h); ctx.clip(using: .evenOdd)
    } else { ctx.clip(to: area) }
    ctx.setStrokeColor(col(color)); ctx.setLineWidth(width); ctx.setLineCap(.butt)
    var x = area.minX - area.height
    while x < area.maxX + area.height {
        ctx.move(to: CGPoint(x: x, y: area.maxY)); ctx.addLine(to: CGPoint(x: x + area.height, y: area.minY))
        x += spacing
    }
    ctx.strokePath()
    ctx.restoreGState()
}
// draws glyph cells; `cell` = pitch, `dot` = nil for solid squares, else dot radius
func glyph(_ ctx: CGContext, _ ch: Character, x: CGFloat, y: CGFloat, cell: CGFloat, dot: CGFloat?, on: UInt32, off: UInt32? = nil) {
    for (r, row) in GLYPH[ch]!.enumerated() {
        for (c, v) in row.enumerated() {
            let lit = v == "#"
            if !lit && off == nil { continue }
            if dot != nil { ctx.setFillColor(col(lit ? on : off!)) }
            let cx = x + CGFloat(c) * cell, cyy = y + CGFloat(r) * cell
            if let d = dot {
                ctx.fillEllipse(in: CGRect(x: cx + cell/2 - d, y: cyy + cell/2 - d, width: 2*d, height: 2*d))
            } else {
                ctx.addRect(CGRect(x: cx, y: cyy, width: cell, height: cell))
            }
        }
    }
    if dot == nil { ctx.setFillColor(col(on)); ctx.fillPath() } // one path: no seams between cells
}

func icon(_ draw: (CGContext) -> Void) -> CGImage {
    let ctx = makeCtx(Int(S), Int(S))
    ctx.translateBy(x: 0, y: S); ctx.scaleBy(x: 1, y: -1) // y-down
    let path = CGPath(roundedRect: body, cornerWidth: 185, cornerHeight: 185, transform: nil)
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -14), blur: 28, color: col(0x000000, 0.45))
    ctx.setFillColor(col(BG)); ctx.addPath(path); ctx.fillPath()
    ctx.restoreGState()
    ctx.saveGState()
    ctx.addPath(path); ctx.clip()
    ctx.setFillColor(col(BG)); ctx.fill(body)
    draw(ctx)
    ctx.restoreGState()
    return ctx.makeImage()!
}

// A — dot-matrix "22" on an unlit LED grid, hatch in the margin band, "nd" as a small lit superscript.
let iconA = icon { ctx in
    hatch(ctx, body, except: inset)
    frameWithMarks(ctx, inset)
    let pitch: CGFloat = 52, cols = 13, rows = 13
    let gx = inset.midX - CGFloat(cols) * pitch / 2, gy = inset.midY - CGFloat(rows) * pitch / 2
    // unlit grid
    ctx.setFillColor(col(0x1c1c1f))
    for r in 0..<rows { for c in 0..<cols {
        ctx.fillEllipse(in: CGRect(x: gx + CGFloat(c)*pitch + pitch/2 - 8, y: gy + CGFloat(r)*pitch + pitch/2 - 8, width: 16, height: 16))
    } }
    // "22": cols 1..11, rows 5..11; "nd" at half pitch above-right, centres snapped onto the grid
    let d: CGFloat = 20
    glyph(ctx, "2", x: gx + 1*pitch, y: gy + 5*pitch, cell: pitch, dot: d, on: FG)
    glyph(ctx, "2", x: gx + 7*pitch, y: gy + 5*pitch, cell: pitch, dot: d, on: FG)
    let sp = pitch / 2, ox = gx + 7*pitch + pitch/2 - sp/2, oy = gy + 1*pitch + pitch/2 - sp/2
    glyph(ctx, "n", x: ox, y: oy, cell: sp, dot: 9, on: DIM)
    glyph(ctx, "d", x: ox + 6*sp, y: oy, cell: sp, dot: 9, on: DIM)
}

// 16/32 px: BG body + solid-cell "22" only, snapped to whole pixels (no shadow, hatch, frame, grid, "nd").
func drawSmall(ctx: CGContext, px: Int) {
    let cell = px / 16                       // 1 at 16, 2 at 32
    let margin = CGFloat(cell)               // 1 px at 16, 2 px at 32
    let bodyR = CGRect(x: margin, y: margin, width: CGFloat(px) - 2 * margin, height: CGFloat(px) - 2 * margin)
    let radius = bodyR.width * 185 / 824
    ctx.setFillColor(col(BG))
    ctx.addPath(CGPath(roundedRect: bodyR, cornerWidth: radius, cornerHeight: radius, transform: nil)); ctx.fillPath()
    let c = CGFloat(cell)
    let w = 11 * c, h = 7 * c
    let x0 = ((CGFloat(px) - w) / 2 / c).rounded(.down) * c
    let y0 = ((CGFloat(px) - h) / 2 / c).rounded(.down) * c
    glyph(ctx, "2", x: x0, y: y0, cell: c, dot: nil, on: FG)
    glyph(ctx, "2", x: x0 + 6 * c, y: y0, cell: c, dot: nil, on: FG)
}

func scaled(_ img: CGImage, _ px: Int) -> CGImage {
    if px == Int(S) { return img }
    let c = makeCtx(px, px); c.interpolationQuality = .high
    c.draw(img, in: CGRect(x: 0, y: 0, width: px, height: px)); return c.makeImage()!
}
func small(_ px: Int) -> CGImage {
    let c = makeCtx(px, px)
    c.translateBy(x: 0, y: CGFloat(px)); c.scaleBy(x: 1, y: -1)
    drawSmall(ctx: c, px: px)
    return c.makeImage()!
}

try? FileManager.default.createDirectory(atPath: out, withIntermediateDirectories: true)
let sizes: [(String, Int)] = [
    ("icon_16x16", 16), ("icon_16x16@2x", 32), ("icon_32x32", 32), ("icon_32x32@2x", 64),
    ("icon_128x128", 128), ("icon_128x128@2x", 256), ("icon_256x256", 256), ("icon_256x256@2x", 512),
    ("icon_512x512", 512), ("icon_512x512@2x", 1024),
]
for (name, px) in sizes { save(px <= 32 ? small(px) : scaled(iconA, px), "\(name).png") }
