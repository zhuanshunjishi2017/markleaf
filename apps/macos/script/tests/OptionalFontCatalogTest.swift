import Foundation

private func expect(_ condition: @autoclosure () -> Bool, _ message: String) {
    if !condition() {
        fputs("FAIL: \(message)\n", stderr)
        exit(1)
    }
}

private let fixturePack = OptionalFontPack(
    id: "fixture",
    styleID: "fixture-style",
    displayName: "Fixture",
    assetName: "fixture.zip",
    sha256: String(repeating: "a", count: 64),
    licenseName: "Fixture License",
    licenseURL: URL(string: "https://example.com/license")!,
    licenseFileName: "OFL.txt",
    files: [
        OptionalFontFile(
            displayName: "Alpha Regular",
            fileName: "Alpha-Regular.ttf",
            postScriptNames: ["Alpha-Regular"]
        ),
        OptionalFontFile(
            displayName: "Alpha Bold",
            fileName: "Alpha-Bold.otf",
            postScriptNames: ["Alpha-Bold"]
        ),
    ]
)

expect(OptionalFontCatalog.packs.count == 3, "应展示三个 Windows 1.7.3 对应字体包")
expect(OptionalFontCatalog.pack(id: "computer-modern")?.isInstallable == true,
       "包含 OFL 的 Computer Modern 字体包应可安装")
expect(OptionalFontCatalog.pack(id: "lxgw-wenkai")?.isInstallable == true,
       "包含 OFL 的霞鹜文楷字体包应可安装")
let oldTypeface = OptionalFontCatalog.pack(id: "old-typeface")!
expect(oldTypeface.isInstallable, "条款出处明确的汇文/朝华字体包应可安装")
expect(oldTypeface.licenseFileName == nil && oldTypeface.licenseName != nil && oldTypeface.licenseURL != nil,
       "汇文/朝华包不随附许可证文件，条款以作者授权页为准")
expect(oldTypeface.licenseURL?.absoluteString == "https://huozi.cool/", "汇文/朝华包的条款出处应是作者的字体站")
expect(oldTypeface.sha256 == "9ba9685369fd22f199fc45987f30cc5a44da5b41c4facd002e66ef10e9d997ad",
       "汇文/朝华包的摘要必须固定到已审计的 Release 资产")

let computerModern = OptionalFontCatalog.pack(id: "computer-modern")!
expect(OptionalFontCatalog.assetURL(for: computerModern).absoluteString ==
       "https://github.com/zhuanshunjishi2017/markleaf/releases/download/1.7.2/MarkLeaf-fontpack-computer-modern.zip",
       "字体资产必须固定到已审计的 Release，而不是 latest")
expect(OptionalFontCatalog.validatesSHA256(
    "0D98D62459A131271D3BCF8B0A3E7831B49F4487FDD1EEDDFEF471B97408DC0A",
    for: computerModern
), "摘要比较应忽略大小写")
expect(!OptionalFontCatalog.validatesSHA256(String(repeating: "0", count: 64), for: computerModern),
       "错误摘要必须被拒绝")

do {
    let entries = try OptionalFontCatalog.validatedArchiveEntries(
        ["fonts/Alpha-Regular.ttf", "fonts/Alpha-Bold.otf", "fonts/OFL.txt"],
        for: fixturePack
    )
    expect(entries.fontEntries == [
        "Alpha-Bold.otf": "fonts/Alpha-Bold.otf",
        "Alpha-Regular.ttf": "fonts/Alpha-Regular.ttf",
    ], "应只返回经过白名单匹配的字体文件")
    expect(entries.licenseEntry == "fonts/OFL.txt", "应保留随字体安装的许可证文件")
} catch {
    fputs("FAIL: 合法归档不应被拒绝：\(error)\n", stderr)
    exit(1)
}

do {
    _ = try OptionalFontCatalog.validatedArchiveEntries(
        ["../Alpha-Regular.ttf", "Alpha-Bold.otf"],
        for: fixturePack
    )
    fputs("FAIL: 路径穿越条目必须被拒绝\n", stderr)
    exit(1)
} catch OptionalFontCatalogError.unsafeArchiveEntry {
    // expected
} catch {
    fputs("FAIL: 路径穿越应返回 unsafeArchiveEntry，实际为 \(error)\n", stderr)
    exit(1)
}

do {
    _ = try OptionalFontCatalog.validatedArchiveEntries(
        ["Alpha-Regular.ttf", "Alpha-Bold.otf", "Unexpected.ttf"],
        for: fixturePack
    )
    fputs("FAIL: 未声明的额外字体必须被拒绝\n", stderr)
    exit(1)
} catch OptionalFontCatalogError.unexpectedFontFile("Unexpected.ttf") {
    // expected
} catch {
    fputs("FAIL: 额外字体应返回 unexpectedFontFile，实际为 \(error)\n", stderr)
    exit(1)
}

do {
    _ = try OptionalFontCatalog.validatedArchiveEntries(["Alpha-Regular.ttf", "OFL.txt"], for: fixturePack)
    fputs("FAIL: 缺少声明字体时必须拒绝整个包\n", stderr)
    exit(1)
} catch OptionalFontCatalogError.missingFontFiles(let files) {
    expect(files == ["Alpha-Bold.otf"], "应准确报告缺少的字体文件")
} catch {
    fputs("FAIL: 缺少字体应返回 missingFontFiles，实际为 \(error)\n", stderr)
    exit(1)
}

do {
    _ = try OptionalFontCatalog.validatedArchiveEntries(
        ["Alpha-Regular.ttf", "Alpha-Bold.otf"],
        for: fixturePack
    )
    fputs("FAIL: 缺少许可证文件时必须拒绝整个包\n", stderr)
    exit(1)
} catch OptionalFontCatalogError.missingLicenseFile("OFL.txt") {
    // expected
} catch {
    fputs("FAIL: 缺少许可证应返回 missingLicenseFile，实际为 \(error)\n", stderr)
    exit(1)
}

do {
    // 没有许可证名和出处的包（比如将来接入、条款还没核清的字体）仍在归档处理前被拒绝
    let withheld = OptionalFontPack(
        id: "withheld", styleID: "fixture-style", displayName: "Withheld", assetName: "", sha256: "",
        licenseName: nil, licenseURL: nil, licenseFileName: nil, files: [])
    _ = try OptionalFontCatalog.validatedArchiveEntries([], for: withheld)
    fputs("FAIL: 不可安装字体包必须在归档处理前被拒绝\n", stderr)
    exit(1)
} catch OptionalFontCatalogError.unavailablePack {
    // expected
} catch {
    fputs("FAIL: 不可安装字体包应返回 unavailablePack，实际为 \(error)\n", stderr)
    exit(1)
}

// 不随附许可证文件的字体包（汇文/朝华）：条目名逐个核对于 1.7.2 的包。
do {
    let entries = ["MarkLeaf-fontpack-OldTypeface/"] + oldTypeface.files.map { "MarkLeaf-fontpack-OldTypeface/\($0.fileName)" }
    let validated = try OptionalFontCatalog.validatedArchiveEntries(entries, for: oldTypeface)
    expect(validated.fontEntries.count == 7, "汇文/朝华包的 7 个字体都应匹配上")
    expect(validated.licenseEntry == nil, "汇文/朝华包没有许可证条目")
    expect(oldTypeface.files.map(\.fileName) == [
        "朝華標題A.ttf", "朝華打字機.ttf", "汇文仿宋V1.002.TTF", "汇文港黑V1.001.TTF",
        "汇文明朝体.OTF", "汇文正楷V1.001.TTF", "京華老宋体V3.0.TTF",
    ], "汇文/朝华包的文件名应与 Windows 目录列出的 7 个文件相同")
    expect(oldTypeface.files.map(\.postScriptNames) == [["ZhaohuaMinA-Bold"], ["ZhaohuaTypeWriter-Light"],
           ["HuiwenFangsong-Regular"], ["HuiwenHKHei-Regular"], ["Huiwen-mincho"],
           ["HuiwenZhengkai-Regular"], ["KingHwaOldSong"]], "汇文/朝华包的 PostScript 名称应与字体内部一致")
} catch {
    fputs("FAIL: 不随附许可证文件的字体包不应被拒绝：\(error)\n", stderr)
    exit(1)
}

print("OptionalFontCatalog tests passed")
