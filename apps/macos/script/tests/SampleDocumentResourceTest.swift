import Foundation

func expect(_ condition: @autoclosure () -> Bool, _ message: String) {
    guard condition() else {
        fputs("FAIL: \(message)\n", stderr)
        exit(1)
    }
}

expect(SampleDocumentResource.allCases.count == 12, "the help menu lists twelve bundled sample documents")
// 菜单按由浅入深排列：日常写作 → 专用内容块 → 文档级。
expect(SampleDocumentResource.allCases.map(\.fileName) == [
    "markdown-basics.md",
    "lists-and-tasks.md",
    "tables.md",
    "images.md",
    "footnotes-and-links.md",
    "alert-examples.md",
    "code-blocks.md",
    "math-formulas.md",
    "mermaid-diagrams.md",
    "yaml-front-matter-basic.md",
    "yaml-front-matter-advanced.md",
    "TypographyProjectionDemo.md",
], "sample resource names and their basic-to-advanced order must match the bundled files and the Windows help menu")
expect(Set(SampleDocumentResource.allCases.map(\.command)).count == 12, "each sample needs its own menu command")
expect(Set(SampleDocumentResource.allCases.map(\.titleKey)).count == 12, "each sample needs its own menu title")
for sample in SampleDocumentResource.allCases {
    expect(SampleDocumentResource(command: sample.command) == sample, "\(sample.command) should round-trip to \(sample.rawValue)")
    expect(sample.command.hasPrefix("openSample"), "\(sample.command) should keep the openSample prefix shared with Windows")
    // 子菜单已经叫「示例文档」，标题只写主题本身。
    expect(!sample.titleKey.contains("示例"), "\(sample.titleKey) sits under the 示例文档 submenu and must not repeat 示例")
}
expect(SampleDocumentResource(command: "openSampleAlert") == .alertExamples, "alert menu command should map to its sample")
expect(SampleDocumentResource(command: "openSampleYamlBasic") == .yamlBasic, "basic YAML menu command should map to its sample")
expect(SampleDocumentResource(command: "openSampleYamlAdvanced") == .yamlAdvanced, "advanced YAML menu command should map to its sample")
expect(SampleDocumentResource(command: "openSampleTypography") == .typographyDemo, "typography menu command should map to its sample")
expect(SampleDocumentResource(command: "openUnknown") == nil, "unknown commands must not resolve to samples")

let cache = URL(fileURLWithPath: "/tmp/markleaf-sample-cache", isDirectory: true)
for sample in SampleDocumentResource.allCases {
    expect(sample.cachedURL(cacheDirectory: cache).lastPathComponent == sample.fileName,
           "each editable sample cache copy should preserve its file name")
}

let fixtureRoot = FileManager.default.temporaryDirectory
    .appendingPathComponent("markleaf-sample-resource-\(UUID().uuidString).bundle", isDirectory: true)
let resources = fixtureRoot.appendingPathComponent("Contents/Resources/Samples", isDirectory: true)
try FileManager.default.createDirectory(at: resources, withIntermediateDirectories: true)
try """
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.markleaf.SampleResourceTest</string>
<key>CFBundlePackageType</key><string>BNDL</string>
</dict></plist>
""".write(to: fixtureRoot.appendingPathComponent("Contents/Info.plist"), atomically: true, encoding: .utf8)
try "sample".write(to: resources.appendingPathComponent("alert-examples.md"), atomically: true, encoding: .utf8)
defer { try? FileManager.default.removeItem(at: fixtureRoot) }

let fixtureBundle = Bundle(url: fixtureRoot)!
expect(SampleDocumentResource.alertExamples.bundledURL(in: fixtureBundle)?.lastPathComponent == "alert-examples.md",
       "samples should resolve from the bundle Samples directory")

print("PASS")
