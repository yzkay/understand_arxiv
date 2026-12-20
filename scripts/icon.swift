// `swift scripts/icon.swift <logo> <out.png>`: draws the logo on a white rounded square, 1024 px,
// the size and margins of other Mac app icons. `arxiv --app` makes the app's icon from it.
import AppKit

let args = CommandLine.arguments
guard args.count == 3, let logo = NSImage(contentsOfFile: args[1]) else {
    FileHandle.standardError.write("Usage: swift icon.swift <logo> <out.png>\n".data(using: .utf8)!)
    exit(2)
}
let size = 1024
let bitmap = NSBitmapImageRep(
    bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size, bitsPerSample: 8,
    samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
    bytesPerRow: 0, bitsPerPixel: 0)!
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
let square = NSRect(x: 100, y: 100, width: 824, height: 824)
NSColor.white.setFill()
NSBezierPath(roundedRect: square, xRadius: 185, yRadius: 185).fill()
logo.draw(in: square.insetBy(dx: 90, dy: 90))
NSGraphicsContext.current = nil
try! bitmap.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: args[2]))
