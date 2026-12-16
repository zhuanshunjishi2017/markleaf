import AppKit
import WebKit

func expect(_ condition: @autoclosure () -> Bool, _ message: String) {
    guard condition() else { fputs("FAIL: \(message)\n", stderr); exit(1) }
}

_ = NSApplication.shared
let directory = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let html = """
<!doctype html><html><head><meta name="viewport" content="width=device-width, initial-scale=1">
<style>
html,body{margin:0;padding:0}
div{height:1000px}
.red{background:rgb(255,0,0)}
.green{background:rgb(0,255,0)}
.blue{background:rgb(0,0,255)}
</style>
</head><body><div class="red"></div><div class="green"></div><div class="blue"></div></body></html>
"""

func export(_ options: ExportOptions, name: String, content: String = html) -> Result<[URL], Error> {
    var result: Result<[URL], Error>?
    let exporter = ImageHTMLExporter()
    exporter.export(html: content, options: options,
                    saveBaseURL: directory.appendingPathComponent(name)) { result = $0 }
    let deadline = Date().addingTimeInterval(30)
    while result == nil && Date() < deadline {
        RunLoop.main.run(until: Date().addingTimeInterval(0.02))
    }
    expect(result != nil, "export must complete")
    return result!
}

// A marker at the right edge of the content must survive the default 2x capture.
let padded = """
<!doctype html><html><head><style>
* { box-sizing:border-box }
body { margin:0; background:white }
.markleaf-export-image, #export-root, .markleaf-document { width:calc(1200px + 112px) }
.markleaf-document { padding:0 56px }
section { height:80px; border-right:16px solid red }
</style></head><body class="markleaf-export-image"><main id="export-root" class="markleaf-document"><section></section></main></body></html>
"""
var standard = ExportOptions()
standard.format = "image"
let output = try export(standard, name: "edge.png", content: padded).get()
let edge = NSBitmapImageRep(data: try Data(contentsOf: output[0]))!
expect(edge.pixelsWide == 2400, "default output width")
let marker = edge.colorAt(x: 2272, y: 80)!.usingColorSpace(.deviceRGB)!
expect(marker.redComponent > 0.8 && marker.greenComponent < 0.2, "right edge must be visible inside the gutter")

// Real WKWebView layout: the 200pt code block fits page two with its heading.
let planner = try String(contentsOfFile: CommandLine.arguments[2], encoding: .utf8)
let smartHTML = """
<!doctype html><html><head><style>
body { margin:0; background:#222 }
p,h2,pre { margin:0 }
p { height:380px; background:red }
h2 { height:40px; background:lime }
pre { height:200px; background:blue }
</style></head><body class="markleaf-export-image"><div id="export-root">
<div class="markleaf-document"><p></p><h2></h2><pre></pre></div></div>
<script>\(planner)</script></body></html>
"""
standard.imageMaxHeight = 1000
let smartFiles = try export(standard, name: "smart.png", content: smartHTML).get()
let smart = try smartFiles.map { NSBitmapImageRep(data: try Data(contentsOf: $0))! }
expect(smart.map(\.pixelsHigh) == [824, 544], "move heading + code and add 64px at each seam")
func sample(_ index: Int, _ y: Int) -> NSColor {
    smart[index].colorAt(x: 100, y: y)!.usingColorSpace(.deviceRGB)!
}
expect(sample(0, 759).redComponent > 0.8, "last paragraph row")
expect(sample(0, 760).redComponent < 0.3 && sample(1, 63).greenComponent < 0.3, "dark gutters")
expect(sample(1, 64).greenComponent > 0.8 && sample(1, 144).blueComponent > 0.8, "heading then code")
print("PASS: WKWebView smart pagination and gutters")

for scale in [1.0, 2.0, 3.0, 4.0] {
    var options = ExportOptions()
    options.format = "image"
    options.imageContentWidth = 320
    options.imageMaxHeight = 1000
    options.imageScale = scale
    let urls = try export(options, name: "scale-\(Int(scale)).png").get()
    let bitmaps = try urls.map { url -> NSBitmapImageRep in
        let data = try Data(contentsOf: url)
        return NSBitmapImageRep(data: data)!
    }
    expect(bitmaps.allSatisfy { $0.pixelsWide == Int(320 * scale) },
           "\(scale)x must produce width \(Int(320 * scale)); got \(bitmaps.map(\.pixelsWide))")
    expect(bitmaps.allSatisfy { $0.pixelsHigh <= 1000 }, "slice height must respect output pixel limit")
    expect(bitmaps.reduce(0) { $0 + $1.pixelsHigh } == Int(3000 * scale), "slices must cover content exactly")
    expect(urls.count == Int(ceil(3000 * scale / 1000)), "slice count must use final pixels")
    var completedPixels = 0
    for (sliceIndex, bitmap) in bitmaps.enumerated() {
        let centerY = completedPixels + bitmap.pixelsHigh / 2
        let cssY = Double(centerY) / scale
        let expected: (r: CGFloat, g: CGFloat, b: CGFloat) = cssY < 1000
            ? (1, 0, 0)
            : (cssY < 2000 ? (0, 1, 0) : (0, 0, 1))
        guard let color = bitmap.colorAt(x: bitmap.pixelsWide / 2, y: bitmap.pixelsHigh / 2)?
            .usingColorSpace(.deviceRGB) else {
            expect(false, "slice center must have a readable RGB color")
            continue
        }
        // WebKit color management can shift an otherwise solid CSS channel
        // slightly; keep enough tolerance to identify the dominant band while
        // still rejecting a repeated red viewport in green/blue slices.
        let tolerance: CGFloat = 0.2
        expect(abs(color.redComponent - expected.r) <= tolerance
            && abs(color.greenComponent - expected.g) <= tolerance
            && abs(color.blueComponent - expected.b) <= tolerance,
            "\(scale)x slice \(sliceIndex) must contain its expected source band; "
                + "got rgb(\(color.redComponent),\(color.greenComponent),\(color.blueComponent)) at cssY \(cssY)")
        completedPixels += bitmap.pixelsHigh
    }
    print("PASS: \(scale)x \(bitmaps.map { "\($0.pixelsWide)x\($0.pixelsHigh)" })")
}

var jpeg = ExportOptions()
jpeg.format = "image"
jpeg.imageContentWidth = 320
jpeg.imageFormat = "jpg"
jpeg.imageJpegQuality = 67
let jpgURLs = try export(jpeg, name: "quality.jpg").get()
let jpgData = try Data(contentsOf: jpgURLs[0])
expect(Array(jpgData.prefix(2)) == [0xff, 0xd8], "JPG must contain JPEG data")

for badHeight in [0.0, -1, .nan, .infinity, 999, 30001] {
    var options = ExportOptions()
    options.imageMaxHeight = badHeight
    if case .success = export(options, name: "invalid.png") {
        expect(false, "invalid height must fail safely: \(badHeight)")
    }
}
print("PASS: JPEG encoding and invalid input rejection")
