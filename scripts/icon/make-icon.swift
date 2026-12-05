// 22nd app icon (direction A). Run: swift make-icon.swift <out.iconset>
// Draws everything as shapes (no font dependency). Coordinates are y-down (flipped once).
// Colours match crates/ui/assets/design.tokens.
import AppKit
import CoreGraphics

let S: CGFloat = 1024
guard CommandLine.arguments.count > 1 else { FileHandle.standardError.write(Data("usage: make-icon.swift <out.iconset> | <out-dir> --variant night|paper|blue-violet|terminal\n".utf8)); exit(2) }
let out = CommandLine.arguments[1]
// With `--variant v`: writes only <v>-256.png and <v>-512.png (the runtime app-icon sets).
let variant: String? = CommandLine.arguments.count > 3 && CommandLine.arguments[2] == "--variant" ? CommandLine.arguments[3] : nil
let cs = CGColorSpaceCreateDeviceRGB()
func col(_ hex: UInt32, _ a: CGFloat = 1) -> CGColor {
    CGColor(red: CGFloat((hex >> 16) & 255)/255, green: CGFloat((hex >> 8) & 255)/255, blue: CGFloat(hex & 255)/255, alpha: a)
}
let BG: UInt32 = 0x09090b, FG: UInt32 = 0xfafafa, DIM: UInt32 = 0xa1a1aa, FAINT: UInt32 = 0x71717a
let SURF: UInt32 = 0x27272a, RUN: UInt32 = 0x4ade80, WAIT: UInt32 = 0xfacc15

// Colourways (spec 11, mockup #p-general). Night is the bundle icon.
struct Style {
    var bg: [CGColor]          // one colour, or a 135deg gradient from first to last
    var lit: CGColor, unlit: CGColor, line: CGColor, mark: CGColor, nd: CGColor?
    var text: String           // "22" or ">_"
}
func style(_ name: String) -> Style {
    switch name {
    case "paper":
        return Style(bg: [col(0xfafafa)], lit: col(0x0b0b0e), unlit: col(0xe4e4e7), line: col(0xd4d4d8),
                     mark: col(0xa1a1aa), nd: col(0x52525b), text: "22")
    case "blue-violet":
        return Style(bg: [col(0x3b82f6), col(0x8b5cf6)], lit: col(0xffffff), unlit: col(0xffffff, 0.18),
                     line: col(0xffffff, 0.25), mark: col(0xffffff, 0.4), nd: col(0xffffff, 0.7), text: "22")
    case "terminal":
        return Style(bg: [col(BG)], lit: col(RUN), unlit: col(0x1c1c1f), line: col(SURF),
                     mark: col(FAINT), nd: nil, text: ">_")
    default:
        return Style(bg: [col(BG)], lit: col(FG), unlit: col(0x1c1c1f), line: col(SURF),
                     mark: col(FAINT), nd: col(DIM), text: "22")
    }
}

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
    ">": ["#....", ".#...", "..#..", "...#.", "..#..", ".#...", "#...."],
    "_": [".....", ".....", ".....", ".....", ".....", ".....", "#####"],
]

let body = CGRect(x: 100, y: 100, width: 824, height: 824)
let inset = body.insetBy(dx: 74, dy: 74)

func plus(_ ctx: CGContext, _ c: CGPoint, _ r: CGFloat, _ color: CGColor, _ w: CGFloat = 5) {
    ctx.setStrokeColor(color); ctx.setLineWidth(w); ctx.setLineCap(.butt)
    ctx.move(to: CGPoint(x: c.x - r, y: c.y)); ctx.addLine(to: CGPoint(x: c.x + r, y: c.y))
    ctx.move(to: CGPoint(x: c.x, y: c.y - r)); ctx.addLine(to: CGPoint(x: c.x, y: c.y + r))
    ctx.strokePath()
}
func frameWithMarks(_ ctx: CGContext, _ r: CGRect, _ st: Style) {
    ctx.setStrokeColor(st.line); ctx.setLineWidth(3); ctx.stroke(r)
    for p in [CGPoint(x: r.minX, y: r.minY), CGPoint(x: r.maxX, y: r.minY),
              CGPoint(x: r.minX, y: r.maxY), CGPoint(x: r.maxX, y: r.maxY)] { plus(ctx, p, 17, st.mark) }
}
// 135deg hatch (portfolio: 1px lines, 10px repeat, border colour) clipped to `area` minus `hole`
func hatch(_ ctx: CGContext, _ area: CGRect, except hole: CGRect?, color: CGColor, spacing: CGFloat = 24, width: CGFloat = 3) {
    ctx.saveGState()
    if let h = hole {
        ctx.addRect(area); ctx.addRect(h); ctx.clip(using: .evenOdd)
    } else { ctx.clip(to: area) }
    ctx.setStrokeColor(color); ctx.setLineWidth(width); ctx.setLineCap(.butt)
    var x = area.minX - area.height
    while x < area.maxX + area.height {
        ctx.move(to: CGPoint(x: x, y: area.maxY)); ctx.addLine(to: CGPoint(x: x + area.height, y: area.minY))
        x += spacing
    }
    ctx.strokePath()
    ctx.restoreGState()
}
// draws glyph cells; `cell` = pitch, `dot` = nil for solid squares, else dot radius
func glyph(_ ctx: CGContext, _ ch: Character, x: CGFloat, y: CGFloat, cell: CGFloat, dot: CGFloat?, on: CGColor, off: CGColor? = nil) {
    for (r, row) in GLYPH[ch]!.enumerated() {
        for (c, v) in row.enumerated() {
            let lit = v == "#"
            if !lit && off == nil { continue }
            if dot != nil { ctx.setFillColor(lit ? on : off!) }
            let cx = x + CGFloat(c) * cell, cyy = y + CGFloat(r) * cell
            if let d = dot {
                ctx.fillEllipse(in: CGRect(x: cx + cell/2 - d, y: cyy + cell/2 - d, width: 2*d, height: 2*d))
            } else {
                ctx.addRect(CGRect(x: cx, y: cyy, width: cell, height: cell))
            }
        }
    }
    if dot == nil { ctx.setFillColor(on); ctx.fillPath() } // one path: no seams between cells
}

func icon(_ st: Style, _ draw: (CGContext) -> Void) -> CGImage {
    let ctx = makeCtx(Int(S), Int(S))
    ctx.translateBy(x: 0, y: S); ctx.scaleBy(x: 1, y: -1) // y-down
    let path = CGPath(roundedRect: body, cornerWidth: 185, cornerHeight: 185, transform: nil)
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -14), blur: 28, color: col(0x000000, 0.45))
    ctx.setFillColor(st.bg[0]); ctx.addPath(path); ctx.fillPath()
    ctx.restoreGState()
    ctx.saveGState()
    ctx.addPath(path); ctx.clip()
    if st.bg.count > 1 {
        let g = CGGradient(colorsSpace: cs, colors: st.bg as CFArray, locations: nil)!
        ctx.drawLinearGradient(g, start: CGPoint(x: body.minX, y: body.minY), end: CGPoint(x: body.maxX, y: body.maxY), options: [])
    } else { ctx.setFillColor(st.bg[0]); ctx.fill(body) }
    draw(ctx)
    ctx.restoreGState()
    return ctx.makeImage()!
}

// A — dot-matrix "22" on an unlit LED grid, hatch in the margin band, "nd" as a small lit superscript.
// The terminal variant sets ">_" in place of "22" and has no "nd".
func makeIcon(_ st: Style) -> CGImage { icon(st) { ctx in
    hatch(ctx, body, except: inset, color: st.line)
    frameWithMarks(ctx, inset, st)
    let pitch: CGFloat = 52, cols = 13, rows = 13
    let gx = inset.midX - CGFloat(cols) * pitch / 2, gy = inset.midY - CGFloat(rows) * pitch / 2
    // unlit grid
    ctx.setFillColor(st.unlit)
    for r in 0..<rows { for c in 0..<cols {
        ctx.fillEllipse(in: CGRect(x: gx + CGFloat(c)*pitch + pitch/2 - 8, y: gy + CGFloat(r)*pitch + pitch/2 - 8, width: 16, height: 16))
    } }
    // "22": cols 1..11, rows 5..11; "nd" at half pitch above-right, centres snapped onto the grid
    let d: CGFloat = 20
    let chars = Array(st.text)
    glyph(ctx, chars[0], x: gx + 1*pitch, y: gy + 5*pitch, cell: pitch, dot: d, on: st.lit)
    glyph(ctx, chars[1], x: gx + 7*pitch, y: gy + 5*pitch, cell: pitch, dot: d, on: st.lit)
    if let nd = st.nd {
        let sp = pitch / 2, ox = gx + 7*pitch + pitch/2 - sp/2, oy = gy + 1*pitch + pitch/2 - sp/2
        glyph(ctx, "n", x: ox, y: oy, cell: sp, dot: 9, on: nd)
        glyph(ctx, "d", x: ox + 6*sp, y: oy, cell: sp, dot: 9, on: nd)
    }
} }
let iconA = makeIcon(style("night"))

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
    glyph(ctx, "2", x: x0, y: y0, cell: c, dot: nil, on: col(FG))
    glyph(ctx, "2", x: x0 + 6 * c, y: y0, cell: c, dot: nil, on: col(FG))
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
if let v = variant {
    let img = makeIcon(style(v))
    for px in [256, 512] { save(scaled(img, px), "\(v)-\(px).png") }
    exit(0)
}
for (name, px) in sizes { save(px <= 32 ? small(px) : scaled(iconA, px), "\(name).png") }
