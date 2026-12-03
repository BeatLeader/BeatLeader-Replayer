// (iOS 1) The app icon for Assets.xcassets/AppIcon.appiconset/icon-1024.png: web/assets/img/favicon-196x196.png scaled to
// 1024 x 1024 over the launch screen's black (iOS icons have no alpha: a transparent pixel shows black on a device and the
// store refuses it). A 1024 px master drawing would be sharper: the favicon is the largest image the repo has.
//   swift make-icon.swift <favicon-196x196.png> <icon-1024.png> [size]
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

let args = CommandLine.arguments
guard args.count >= 3 else {
    print("usage: swift make-icon.swift <in.png> <out.png> [size]")
    exit(2)
}
let input = URL(fileURLWithPath: args[1])
let output = URL(fileURLWithPath: args[2])
let size = args.count > 3 ? (Int(args[3]) ?? 1024) : 1024
guard let source = CGImageSourceCreateWithURL(input as CFURL, nil), let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
    print("cannot read \(input.path)")
    exit(1)
}
guard let space = CGColorSpace(name: CGColorSpace.sRGB),
      let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else {
    print("no bitmap context")
    exit(1)
}
ctx.setFillColor(CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 1))
ctx.fill(CGRect(x: 0, y: 0, width: size, height: size))
ctx.interpolationQuality = .high
ctx.draw(image, in: CGRect(x: 0, y: 0, width: size, height: size))
guard let flat = ctx.makeImage(), let dest = CGImageDestinationCreateWithURL(output as CFURL, UTType.png.identifier as CFString, 1, nil) else {
    print("cannot write \(output.path)")
    exit(1)
}
CGImageDestinationAddImage(dest, flat, nil)
guard CGImageDestinationFinalize(dest) else {
    print("cannot write \(output.path)")
    exit(1)
}
print("\(output.path): \(size) x \(size), opaque, from \(image.width) x \(image.height)")
