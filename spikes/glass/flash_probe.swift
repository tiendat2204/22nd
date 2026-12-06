// P3 probe for the Glass spike on macOS (throwaway, like the spike).
//
// Captures the spike's window with ScreenCaptureKit at 60 fps while it drives the window like
// an owner would (live resize and move by mouse drag, full screen, minimise/restore, focus loss,
// G both ways), and checks every captured frame:
//   - flash: more than 30 % of the sampled pixels are pure black (all channels < 5) or pure
//     white (all > 250);
//   - hole: more than 20 % of a sidebar column is see-through (alpha < 200), i.e. the blur
//     view lagged behind the window;
//   - stale: the 4 px strip just inside the window's right or bottom edge, across the opaque
//     main area, is not the main-area colour #0b0b0e. The frame then does not match the
//     window's size (old content stretched, clipped or not yet drawn).
// A run of two or more consecutive bad frames fails P3. Bad frames are saved as PNGs.
//
// Needs Screen Recording and Accessibility for the terminal that runs it.
//   swiftc -O spikes/glass/flash_probe.swift -o /tmp/flash_probe
//   target/release/glass & /tmp/flash_probe $! <out dir>

import AppKit
import CoreGraphics
import CoreImage
import CoreMedia
import ScreenCaptureKit

let args = CommandLine.arguments
guard args.count >= 3, let pid = pid_t(args[1]) else {
    print("usage: flash_probe <pid> <out dir>")
    exit(2)
}
_ = NSApplication.shared  // initialises the CoreGraphics session ScreenCaptureKit needs
let outDir = URL(fileURLWithPath: args[2])
try? FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)

let sidebarW = 240.0, titleH = 38.0
let bg: (Int, Int, Int) = (11, 11, 14)

final class Stats: @unchecked Sendable {
    let lock = NSLock()
    var phase = "start"
    var frames = 0
    var bad: [(Int, String, String)] = []  // (frame index, phase, reason)
    var lastBadIndex = -10
    var run = 0
    var longestRun: [String: Int] = [:]
    var framesPerPhase: [String: Int] = [:]
    var saved = 0
    var sizes: [String: (Int, Int, Int, Int)] = [:]  // phase -> min w, max w, min h, max h
    var sampled: Set<String> = []
}
let stats = Stats()

func near(_ p: UnsafePointer<UInt8>, _ c: (Int, Int, Int), _ tol: Int) -> Bool {
    // BGRA
    abs(Int(p[2]) - c.0) <= tol && abs(Int(p[1]) - c.1) <= tol && abs(Int(p[0]) - c.2) <= tol
        && p[3] > 250
}

func savePNG(_ image: CGImage, _ name: String) {
    let url = outDir.appendingPathComponent(name)
    guard let dest = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil)
    else { return }
    CGImageDestinationAddImage(dest, image, nil)
    CGImageDestinationFinalize(dest)
}

final class Output: NSObject, SCStreamOutput {
    func stream(_ stream: SCStream, didOutputSampleBuffer sb: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen,
            let attachments = CMSampleBufferGetSampleAttachmentsArray(sb, createIfNecessary: false)
                as? [[SCStreamFrameInfo: Any]], let info = attachments.first,
            let raw = info[.status] as? Int, SCFrameStatus(rawValue: raw) == .complete,
            let pixels = CMSampleBufferGetImageBuffer(sb)
        else { return }
        let scale = (info[.scaleFactor] as? CGFloat) ?? 1
        var rect = CGRect.zero
        if let dict = info[.contentRect] { CGRectMakeWithDictionaryRepresentation(dict as! CFDictionary, &rect) }
        CVPixelBufferLockBaseAddress(pixels, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(pixels, .readOnly) }
        let base = CVPixelBufferGetBaseAddress(pixels)!.assumingMemoryBound(to: UInt8.self)
        let stride = CVPixelBufferGetBytesPerRow(pixels)
        let w = Int(rect.width * scale), h = Int(rect.height * scale)
        let bw = CVPixelBufferGetWidth(pixels), bh = CVPixelBufferGetHeight(pixels)
        guard w > 300, h > 200, w <= bw, h <= bh else { return }
        func px(_ x: Int, _ y: Int) -> UnsafePointer<UInt8> { UnsafePointer(base + y * stride + x * 4) }
        let s = Double(scale)

        // Flash: sample a grid over the whole window.
        var black = 0, white = 0, n = 0
        for y in Swift.stride(from: 2, to: h - 2, by: 9) {
            for x in Swift.stride(from: 2, to: w - 2, by: 9) {
                let p = px(x, y)
                n += 1
                if p[0] < 5 && p[1] < 5 && p[2] < 5 { black += 1 }
                if p[0] > 250 && p[1] > 250 && p[2] > 250 { white += 1 }
            }
        }
        var reason: String? = nil
        if Double(black) / Double(n) > 0.3 { reason = "black \(black * 100 / n)%" }
        if Double(white) / Double(n) > 0.3 { reason = "white \(white * 100 / n)%" }

        // Stale: strips just inside the right and bottom edges over the opaque main area.
        var off = 0, total = 0
        let top = Int((titleH + 20) * s), left = Int((sidebarW + 20) * s)
        for y in Swift.stride(from: top, to: h - Int(20 * s), by: 5) {
            for dx in 1...4 { total += 1; if !near(px(w - Int(Double(dx) * s), y), bg, 4) { off += 1 } }
        }
        for x in Swift.stride(from: left, to: w - Int(20 * s), by: 5) {
            for dy in 1...4 { total += 1; if !near(px(x, h - Int(Double(dy) * s)), bg, 4) { off += 1 } }
        }
        if reason == nil && total > 0 && Double(off) / Double(total) > 0.2 {
            reason = "edge \(off * 100 / total)% off"
        }

        // Hole: the sidebar column must be covered (by the effect view or Classic's fill). A
        // see-through sidebar means the blur lagged behind the window.
        var holes = 0, column = 0
        for y in Swift.stride(from: top, to: h - Int(20 * s), by: 6) {
            column += 1
            if px(Int(120 * s), y)[3] < 200 { holes += 1 }
        }
        if reason == nil && column > 0 && Double(holes) / Double(column) > 0.2 {
            reason = "hole \(holes * 100 / column)%"
        }

        stats.lock.lock()
        let index = stats.frames
        stats.frames += 1
        let phase = stats.phase
        stats.framesPerPhase[phase, default: 0] += 1
        let old = stats.sizes[phase] ?? (Int.max, 0, Int.max, 0)
        stats.sizes[phase] = (min(old.0, w), max(old.1, w), min(old.2, h), max(old.3, h))
        let sample = stats.sampled.insert(phase).inserted
        var save = false
        if let reason {
            stats.bad.append((index, phase, reason))
            stats.run = stats.lastBadIndex == index - 1 ? stats.run + 1 : 1
            stats.lastBadIndex = index
            stats.longestRun[phase] = max(stats.longestRun[phase] ?? 0, stats.run)
            if stats.saved < 40 { stats.saved += 1; save = true }
        }
        stats.lock.unlock()
        if sample {
            let ci = CIImage(cvPixelBuffer: pixels).cropped(to: CGRect(x: 0, y: bh - h, width: w, height: h))
            if let cg = CIContext().createCGImage(ci, from: ci.extent) { savePNG(cg, "phase-\(phase).png") }
        }
        if save, let reason {
            var cg: CGImage?
            let ci = CIImage(cvPixelBuffer: pixels).cropped(to: CGRect(x: 0, y: bh - h, width: w, height: h))
            cg = CIContext().createCGImage(ci, from: ci.extent)
            if let cg { savePNG(cg, String(format: "bad-%05d-%@-%@.png", index, phase, reason.replacingOccurrences(of: " ", with: "_").replacingOccurrences(of: "%", with: "pc"))) }
        }
    }
}

/// The spike's main window: its largest layer-0 window (it also owns small helper windows).
func windowBounds() -> CGRect? {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    var best: CGRect?
    for w in list where (w[kCGWindowOwnerPID as String] as? pid_t) == pid && (w[kCGWindowLayer as String] as? Int) == 0 {
        guard let d = w[kCGWindowBounds as String] else { continue }
        var r = CGRect.zero
        CGRectMakeWithDictionaryRepresentation(d as! CFDictionary, &r)
        if r.width * r.height > (best.map { $0.width * $0.height } ?? 0) { best = r }
    }
    return best
}

func post(_ type: CGEventType, _ p: CGPoint) {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap)
}

func drag(from a: CGPoint, by d: CGVector, steps: Int) {
    post(.mouseMoved, a); usleep(300_000)
    post(.leftMouseDown, a); usleep(80_000)
    for i in 1...steps {
        let t = Double(i) / Double(steps)
        post(.leftMouseDragged, CGPoint(x: a.x + d.dx * t, y: a.y + d.dy * t))
        usleep(12_000)
    }
    usleep(120_000)
    post(.leftMouseUp, CGPoint(x: a.x + d.dx, y: a.y + d.dy))
    usleep(400_000)
}

func key(_ code: CGKeyCode) {
    for down in [true, false] {
        CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)?.post(tap: .cghidEventTap)
        usleep(30_000)
    }
}

func setPhase(_ p: String) { stats.lock.lock(); stats.phase = p; stats.lock.unlock(); print("phase", p) }
/// Bring the spike to the front. `NSRunningApplication.activate` alone is ignored when the
/// probe is not the active app, so this goes through Accessibility as well.
func activate() {
    let app = AXUIElementCreateApplication(pid)
    AXUIElementSetAttributeValue(app, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
    var value: CFTypeRef?
    AXUIElementCopyAttributeValue(app, kAXWindowsAttribute as CFString, &value)
    for w in (value as? [AXUIElement]) ?? [] { AXUIElementPerformAction(w, kAXRaiseAction as CFString) }
    NSRunningApplication(processIdentifier: pid)?.activate(options: [])
    usleep(500_000)
}

/// What clicking the window in the Dock does, through Accessibility.
func unminimise() {
    let app = AXUIElementCreateApplication(pid)
    var value: CFTypeRef?
    AXUIElementCopyAttributeValue(app, kAXWindowsAttribute as CFString, &value)
    for w in (value as? [AXUIElement]) ?? [] {
        AXUIElementSetAttributeValue(w, kAXMinimizedAttribute as CFString, kCFBooleanFalse)
    }
}

let keyG: CGKeyCode = 5, keyF: CGKeyCode = 3, keyM: CGKeyCode = 46

let output = Output()

/// Capture the spike's window alone: each frame is the window as composited at that moment,
/// so the frame's edges are the window's edges and the edge check needs no bounds polling.
func startStream() async throws -> SCStream {
    let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
    let mine = content.windows.filter { $0.owningApplication?.processID == pid && $0.windowLayer == 0 }
    guard let window = mine.max(by: { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }) else {
        print("no window for pid \(pid)")
        exit(1)
    }
    let config = SCStreamConfiguration()
    config.width = 3840
    config.height = 2400
    config.scalesToFit = false
    config.minimumFrameInterval = CMTime(value: 1, timescale: 60)
    config.pixelFormat = kCVPixelFormatType_32BGRA
    config.showsCursor = false
    config.queueDepth = 8
    let stream = SCStream(filter: SCContentFilter(desktopIndependentWindow: window), configuration: config, delegate: nil)
    try stream.addStreamOutput(output, type: .screen, sampleHandlerQueue: DispatchQueue(label: "frames"))
    try await stream.startCapture()
    return stream
}

var stream = try await startStream()
activate()
setPhase("idle"); usleep(1_000_000)
guard var b = windowBounds() else { print("no bounds"); exit(1) }
setPhase("resize")
// Live resize by mouse: the corner and both edges, growing and shrinking. The hit area is a
// few points inside the edge; a drag that misses (the first one after activation sometimes
// does) is retried once.
func resize(_ grip: (CGRect) -> CGPoint, _ d: CGVector) {
    for _ in 0..<2 {
        let before = windowBounds() ?? b
        drag(from: grip(before), by: d, steps: 50)
        b = windowBounds() ?? before
        if b.size != before.size { return }
    }
    print("resize drag missed")
}
for _ in 0..<2 {
    resize({ CGPoint(x: $0.maxX - 3, y: $0.maxY - 3) }, CGVector(dx: 260, dy: 160))
    resize({ CGPoint(x: $0.maxX - 3, y: $0.maxY - 3) }, CGVector(dx: -260, dy: -160))
}
resize({ CGPoint(x: $0.maxX - 2, y: $0.midY) }, CGVector(dx: 200, dy: 0))
resize({ CGPoint(x: $0.maxX - 2, y: $0.midY) }, CGVector(dx: -200, dy: 0))
resize({ CGPoint(x: $0.midX, y: $0.maxY - 2) }, CGVector(dx: 0, dy: 140))
resize({ CGPoint(x: $0.midX, y: $0.maxY - 2) }, CGVector(dx: 0, dy: -140))
setPhase("move")
drag(from: CGPoint(x: b.midX, y: b.minY + 19), by: CGVector(dx: 180, dy: 90), steps: 40)
b = windowBounds() ?? b
drag(from: CGPoint(x: b.midX, y: b.minY + 19), by: CGVector(dx: -180, dy: -90), steps: 40)
setPhase("focus")
if let finder = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.finder").first {
    AXUIElementSetAttributeValue(AXUIElementCreateApplication(finder.processIdentifier), kAXFrontmostAttribute as CFString, kCFBooleanTrue)
}
usleep(1_000_000)
activate(); usleep(500_000)
setPhase("toggle")
key(keyG); usleep(1_000_000)
key(keyG); usleep(1_000_000)
setPhase("fullscreen")
key(keyF); usleep(2_000_000)
setPhase("fullscreen-exit")
key(keyF); usleep(2_000_000)
// A window capture ends when its window is minimised: capture again after the restore.
setPhase("minimise")
key(keyM); usleep(1_500_000)
try? await stream.stopCapture()
unminimise()
stream = try await startStream()
setPhase("restored")
activate(); usleep(1_500_000)
setPhase("end"); usleep(300_000)
try await stream.stopCapture()

stats.lock.lock()
print("frames", stats.frames, "per phase", stats.framesPerPhase)
print("sizes (min w, max w, min h, max h)", stats.sizes)
print("bad frames", stats.bad.count, "longest run per phase", stats.longestRun)
for (i, p, r) in stats.bad.prefix(60) { print("  #\(i) \(p): \(r)") }
stats.lock.unlock()
