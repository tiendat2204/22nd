// 22nd icon directions. Run: swift icons.swift <outdir>
// Draws everything as shapes (no font dependency). Coordinates are y-down (flipped once below).
import AppKit
import CoreGraphics

let S: CGFloat = 1024
let out = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "."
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
func arrow(_ ctx: CGContext, x ax: CGFloat, cy: CGFloat, k: CGFloat, color: UInt32) {
    ctx.setStrokeColor(col(color)); ctx.setFillColor(col(color))
    ctx.setLineCap(.butt); ctx.setLineWidth(46 * k)
    ctx.move(to: CGPoint(x: ax, y: cy)); ctx.addLine(to: CGPoint(x: ax + 118*k, y: cy)); ctx.strokePath()
    ctx.beginPath()
    ctx.move(to: CGPoint(x: ax + 92*k, y: cy - 84*k))
    ctx.addLine(to: CGPoint(x: ax + 196*k, y: cy))
    ctx.addLine(to: CGPoint(x: ax + 92*k, y: cy + 84*k))
    ctx.closePath(); ctx.fillPath()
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

// B — split pane prompt: top pane "➜ 22", bottom pane green "➜ █" (a second session running).
let iconB = icon { ctx in
    frameWithMarks(ctx, inset)
    let mid = inset.midY + 40
    ctx.setStrokeColor(col(SURF)); ctx.setLineWidth(3)
    ctx.move(to: CGPoint(x: body.minX, y: mid)); ctx.addLine(to: CGPoint(x: body.maxX, y: mid)); ctx.strokePath()
    plus(ctx, CGPoint(x: inset.minX, y: mid), 17); plus(ctx, CGPoint(x: inset.maxX, y: mid), 17)
    let k: CGFloat = 0.9
    let ax = inset.minX + 58
    let px: CGFloat = 24 // pixel size of the block digits
    let topCy = inset.minY + (mid - inset.minY) / 2 + 6
    arrow(ctx, x: ax, cy: topCy, k: k, color: FG)
    let dx = ax + 196*k + 50
    glyph(ctx, "2", x: dx, y: topCy - 3.5*px, cell: px, dot: nil, on: FG)
    glyph(ctx, "2", x: dx + 6*px, y: topCy - 3.5*px, cell: px, dot: nil, on: FG)
    let botCy = mid + (inset.maxY - mid) / 2
    arrow(ctx, x: ax, cy: botCy, k: k * 0.78, color: RUN)
    ctx.setFillColor(col(FG))
    ctx.fill(CGRect(x: dx, y: botCy - 66, width: 62, height: 132))
}

// C — worktree tree: trunk with ├─ and └─ to two square nodes coloured by agent state.
let iconC = icon { ctx in
    frameWithMarks(ctx, inset)
    hatch(ctx, inset.insetBy(dx: 3, dy: 3), except: nil, spacing: 24, width: 3, color: 0x161618)
    let w: CGFloat = 30, n: CGFloat = 92
    let tx: CGFloat = inset.minX + 170
    let top = inset.minY + 120, b1 = inset.midY + 10, b2 = inset.maxY - 120
    let ex = inset.maxX - 150
    ctx.setStrokeColor(col(DIM)); ctx.setLineWidth(w); ctx.setLineCap(.butt); ctx.setLineJoin(.miter)
    ctx.move(to: CGPoint(x: tx, y: top)); ctx.addLine(to: CGPoint(x: tx, y: b2 + w/2)); ctx.strokePath()
    ctx.move(to: CGPoint(x: tx, y: b1)); ctx.addLine(to: CGPoint(x: ex, y: b1)); ctx.strokePath()
    ctx.move(to: CGPoint(x: tx - w/2, y: b2)); ctx.addLine(to: CGPoint(x: ex, y: b2)); ctx.strokePath()
    // nodes (squares): main = white, worktrees = running / waiting
    ctx.setFillColor(col(FG)); ctx.fill(CGRect(x: tx - n/2, y: top - n/2, width: n, height: n))
    ctx.setFillColor(col(RUN)); ctx.fill(CGRect(x: ex - n/2, y: b1 - n/2, width: n, height: n))
    ctx.setFillColor(col(WAIT)); ctx.fill(CGRect(x: ex - n/2, y: b2 - n/2, width: n, height: n))
}

// strip: 1024 | 128 | 32 | 32 zoomed x4 (nearest) — on the dark Dock-ish ground and a light one.
func scaled(_ img: CGImage, _ px: Int) -> CGImage {
    let c = makeCtx(px, px); c.interpolationQuality = .high
    c.draw(img, in: CGRect(x: 0, y: 0, width: px, height: px)); return c.makeImage()!
}
func strip(_ img: CGImage, _ name: String) {
    let pad: CGFloat = 48, W = Int(pad + 1024 + pad + 128 + pad + 32 + pad + 128 + pad), H = Int(1024 + 2*pad)
    let c = makeCtx(W, H)
    c.setFillColor(col(0x1e1e21)); c.fill(CGRect(x: 0, y: 0, width: W, height: H))
    c.setFillColor(col(0xe4e4e7)); c.fill(CGRect(x: pad + 1024 + pad/2, y: 0, width: CGFloat(W), height: CGFloat(H)/2 - 40))
    c.draw(img, in: CGRect(x: pad, y: pad, width: 1024, height: 1024))
    var x = pad + 1024 + pad
    let i128 = scaled(img, 128), i32 = scaled(img, 32)
    for (yy) in [CGFloat(H) - pad - 300, pad + 120] { // dark (top) and light (bottom) grounds
        c.draw(i128, in: CGRect(x: x, y: yy, width: 128, height: 128))
        c.draw(i32, in: CGRect(x: x + 128 + pad, y: yy + 48, width: 32, height: 32))
        c.interpolationQuality = .none
        c.draw(i32, in: CGRect(x: x + 128 + pad + 32 + pad, y: yy, width: 128, height: 128))
        c.interpolationQuality = .default
    }
    x += 0
    save(c.makeImage()!, name)
}

for (img, n) in [(iconA, "a"), (iconB, "b"), (iconC, "c")] {
    save(img, "icon-\(n).png")
    strip(img, "icon-\(n)-strip.png")
}
print("ok")
