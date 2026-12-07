import Foundation

private func expect(_ condition: @autoclosure () -> Bool, _ message: String) {
    if !condition() {
        fputs("FAIL: \(message)\n", stderr)
        exit(1)
    }
}

private final class FixtureArchive: OptionalFontArchiveProviding {
    let entries: [String]
    let contents: [String: Data]
    private(set) var extractedEntries: [String] = []

    init(entries: [String], contents: [String: Data]) {
        self.entries = entries
        self.contents = contents
    }

    func listEntries(in archiveURL: URL) throws -> [String] { entries }

    func extract(entry: String, from archiveURL: URL, to destinationURL: URL) throws {
        extractedEntries.append(entry)
        guard let data = contents[entry] else {
            throw NSError(domain: "FixtureArchive", code: 1)
        }
        try data.write(to: destinationURL, options: .atomic)
    }
}

private struct FixtureMetadata: OptionalFontMetadataProviding {
    let postScriptNames: [String: Set<String>]

    func postScriptNames(at fontURL: URL) throws -> Set<String> {
        postScriptNames[fontURL.lastPathComponent] ?? []
    }
}

private final class FixtureRegistrar: OptionalFontRegistering {
    var failOnFileName: String?
    var availableNames: Set<String> = []
    private(set) var registered: [URL] = []
    private(set) var unregistered: [URL] = []

    func registerFont(at url: URL) throws {
        if url.lastPathComponent == failOnFileName {
            throw NSError(domain: "FixtureRegistrar", code: 2)
        }
        registered.append(url)
    }

    func unregisterFont(at url: URL) throws {
        unregistered.append(url)
    }

    func isRegisteredByMarkLeaf(at url: URL) -> Bool { registered.contains(url) }

    func isFontAvailable(postScriptName: String) -> Bool { availableNames.contains(postScriptName) }
}

private func makePack(sha256: String = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad") -> OptionalFontPack {
    OptionalFontPack(
        id: "fixture",
        styleID: "fixture-style",
        displayName: "Fixture",
        assetName: "fixture.zip",
        sha256: sha256,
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
}

private func makeRoot(_ name: String) -> URL {
    let root = FileManager.default.temporaryDirectory
        .appendingPathComponent("markleaf-optional-font-installer-\(name)-\(UUID().uuidString)", isDirectory: true)
    try! FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    return root
}

private func run(_ executable: String, _ arguments: [String], cwd: URL? = nil) throws {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: executable)
    process.arguments = arguments
    process.currentDirectoryURL = cwd
    try process.run()
    process.waitUntilExit()
    if process.terminationStatus != 0 {
        throw NSError(domain: "Process", code: Int(process.terminationStatus))
    }
}

private let entries = ["fonts/Alpha-Regular.ttf", "fonts/Alpha-Bold.otf", "fonts/OFL.txt"]
private let contents: [String: Data] = [
    "fonts/Alpha-Regular.ttf": Data("regular".utf8),
    "fonts/Alpha-Bold.otf": Data("bold".utf8),
    "fonts/OFL.txt": Data("license".utf8),
]
private let metadata = FixtureMetadata(postScriptNames: [
    "Alpha-Regular.ttf": ["Alpha-Regular"],
    "Alpha-Bold.otf": ["Alpha-Bold"],
])

let request = OptionalFontInstaller.request(for: OptionalFontCatalog.pack(id: "computer-modern")!)
expect(request.url?.absoluteString ==
       "https://github.com/zhuanshunjishi2017/markleaf/releases/download/1.7.2/MarkLeaf-fontpack-computer-modern.zip",
       "下载请求必须使用固定到已审计版本的资产 URL")
expect(request.cachePolicy == .reloadIgnoringLocalCacheData, "字体下载不得复用过期缓存")
expect(request.timeoutInterval == 60, "字体包下载请求应允许大文件传输但必须有超时")
expect(request.value(forHTTPHeaderField: "User-Agent") == "MarkLeaf/1.7.3 macOS",
       "字体下载请求应包含可识别的 User-Agent")

let fixturePack = makePack()
expect(OptionalFontPresentation.actions(for: fixturePack, status: .missing) ==
       OptionalFontActionState(canInstall: true, canUninstall: false, canOpenLicense: true),
       "缺失且许可完整的字体包应允许安装和查看许可")
expect(OptionalFontPresentation.actions(for: fixturePack, status: .installedByMarkLeaf) ==
       OptionalFontActionState(canInstall: false, canUninstall: true, canOpenLicense: true),
       "由 MarkLeaf 安装的字体包应允许卸载")
expect(OptionalFontPresentation.actions(for: fixturePack, status: .partial) ==
       OptionalFontActionState(canInstall: true, canUninstall: true, canOpenLicense: true),
       "不完整安装应允许清理并重新安装")
expect(OptionalFontPresentation.actions(for: fixturePack, status: .installedExternally) ==
       OptionalFontActionState(canInstall: false, canUninstall: false, canOpenLicense: true),
       "外部已安装字体不得由 MarkLeaf 覆盖或删除")
let unavailablePack = OptionalFontPack(
    id: "withheld", styleID: "fixture-style", displayName: "Withheld", assetName: "", sha256: "",
    licenseName: nil, licenseURL: nil, licenseFileName: nil, files: [],
    unavailableReason: "fixture: terms not verified")
expect(!unavailablePack.isInstallable, "没有许可证名和出处的字体包不可安装")
expect(OptionalFontPresentation.actions(for: unavailablePack, status: .unavailable("missing license")) ==
       OptionalFontActionState(canInstall: false, canUninstall: false, canOpenLicense: false),
       "缺少许可信息的字体包只能展示原因，不能提供安装动作")
// 汇文/朝华包不随附许可证文件，但有许可证名和出处：与别的包一样可以安装、查看条款
let unpackLicensed = OptionalFontCatalog.pack(id: "old-typeface")!
expect(unpackLicensed.licenseFileName == nil && unpackLicensed.isInstallable,
       "不随附许可证文件但条款出处明确的字体包应可安装")
expect(OptionalFontPresentation.actions(for: unpackLicensed, status: .missing) ==
       OptionalFontActionState(canInstall: true, canUninstall: false, canOpenLicense: true),
       "汇文/朝华字体包应允许安装和查看授权条款")

do {
    let root = makeRoot("external-status")
    defer { try? FileManager.default.removeItem(at: root) }
    let registrar = FixtureRegistrar()
    registrar.availableNames = ["Alpha-Regular", "Alpha-Bold"]
    let core = OptionalFontInstallerCore(
        storageRoot: root.appendingPathComponent("Fonts"),
        archive: FixtureArchive(entries: entries, contents: contents),
        metadata: metadata,
        registrar: registrar
    )
    expect(core.status(for: fixturePack) == .installedExternally,
           "全部内部名称已由其他来源提供时应识别为外部安装")
    registrar.availableNames = ["Alpha-Regular"]
    expect(core.status(for: fixturePack) == .partial,
           "仅部分内部名称可用时应提示不完整状态")
}

do {
    let root = makeRoot("success")
    defer { try? FileManager.default.removeItem(at: root) }
    let archiveURL = root.appendingPathComponent("download.zip")
    try Data("abc".utf8).write(to: archiveURL)
    let archive = FixtureArchive(entries: entries, contents: contents)
    let registrar = FixtureRegistrar()
    let core = OptionalFontInstallerCore(
        storageRoot: root.appendingPathComponent("Fonts"),
        archive: archive,
        metadata: metadata,
        registrar: registrar
    )

    let installed = try core.installDownloadedArchive(archiveURL, pack: makePack())
    expect(installed.map(\.lastPathComponent) == ["Alpha-Regular.ttf", "Alpha-Bold.otf"],
           "安装结果应保持目录声明顺序")
    expect(installed.allSatisfy { FileManager.default.fileExists(atPath: $0.path) },
           "成功安装后字体文件应位于持久目录")
    let license = root.appendingPathComponent("Fonts/1.7.2/fixture/LICENSE.txt")
    expect(FileManager.default.fileExists(atPath: license.path), "许可证必须随字体保存在安装目录")
    expect(registrar.registered == installed, "仅应注册最终持久路径中的字体")
    expect(archive.extractedEntries == entries, "只应提取白名单字体与许可证")
    expect(core.status(for: makePack()) == .installedByMarkLeaf,
           "持久文件和用户级注册均存在时应识别为 MarkLeaf 已安装")

    try core.uninstall(pack: makePack())
    expect(!FileManager.default.fileExists(atPath: license.deletingLastPathComponent().path),
           "卸载后应删除 MarkLeaf 管理的整包目录")
    expect(Set(registrar.unregistered) == Set(installed), "卸载前应注销该包的全部字体")
    expect(core.status(for: makePack()) == .missing, "卸载完成后状态应恢复为未安装")
} catch {
    fputs("FAIL: 合法字体包安装不应失败：\(error)\n", stderr)
    exit(1)
}

do {
    let root = makeRoot("digest")
    defer { try? FileManager.default.removeItem(at: root) }
    let archiveURL = root.appendingPathComponent("download.zip")
    try Data("tampered".utf8).write(to: archiveURL)
    let archive = FixtureArchive(entries: entries, contents: contents)
    let registrar = FixtureRegistrar()
    let core = OptionalFontInstallerCore(
        storageRoot: root.appendingPathComponent("Fonts"),
        archive: archive,
        metadata: metadata,
        registrar: registrar
    )
    _ = try core.installDownloadedArchive(archiveURL, pack: makePack())
    fputs("FAIL: 摘要错误的字体包必须被拒绝\n", stderr)
    exit(1)
} catch OptionalFontInstallerError.digestMismatch {
    // expected
} catch {
    fputs("FAIL: 摘要错误应返回 digestMismatch，实际为 \(error)\n", stderr)
    exit(1)
}

do {
    let root = makeRoot("metadata")
    defer { try? FileManager.default.removeItem(at: root) }
    let archiveURL = root.appendingPathComponent("download.zip")
    try Data("abc".utf8).write(to: archiveURL)
    let archive = FixtureArchive(entries: entries, contents: contents)
    let registrar = FixtureRegistrar()
    let wrongMetadata = FixtureMetadata(postScriptNames: [
        "Alpha-Regular.ttf": ["Unexpected-Regular"],
        "Alpha-Bold.otf": ["Alpha-Bold"],
    ])
    let core = OptionalFontInstallerCore(
        storageRoot: root.appendingPathComponent("Fonts"),
        archive: archive,
        metadata: wrongMetadata,
        registrar: registrar
    )
    _ = try core.installDownloadedArchive(archiveURL, pack: makePack())
    fputs("FAIL: 字体内部名称不匹配时必须拒绝整个包\n", stderr)
    exit(1)
} catch OptionalFontInstallerError.unexpectedPostScriptNames(let fileName) {
    expect(fileName == "Alpha-Regular.ttf", "应准确报告元数据不匹配的字体")
} catch {
    fputs("FAIL: 元数据错误应返回 unexpectedPostScriptNames，实际为 \(error)\n", stderr)
    exit(1)
}

let rollbackRoot = makeRoot("rollback")
do {
    let archiveURL = rollbackRoot.appendingPathComponent("download.zip")
    try Data("abc".utf8).write(to: archiveURL)
    let archive = FixtureArchive(entries: entries, contents: contents)
    let registrar = FixtureRegistrar()
    registrar.failOnFileName = "Alpha-Bold.otf"
    let core = OptionalFontInstallerCore(
        storageRoot: rollbackRoot.appendingPathComponent("Fonts"),
        archive: archive,
        metadata: metadata,
        registrar: registrar
    )
    _ = try core.installDownloadedArchive(archiveURL, pack: makePack())
    fputs("FAIL: 注册部分失败时整个事务必须失败\n", stderr)
    exit(1)
} catch OptionalFontInstallerError.registrationFailed {
    let finalRoot = rollbackRoot.appendingPathComponent("Fonts/1.7.2/fixture")
    expect(!FileManager.default.fileExists(atPath: finalRoot.path), "回滚后不得保留半安装目录")
} catch {
    fputs("FAIL: 注册失败应返回 registrationFailed，实际为 \(error)\n", stderr)
    exit(1)
}
try? FileManager.default.removeItem(at: rollbackRoot)

// ---- 归档读取器 OptionalFontZipArchive（对着真实的 ZIP 字节）----

func le16(_ value: Int) -> [UInt8] { [UInt8(value & 0xFF), UInt8((value >> 8) & 0xFF)] }
func le32(_ value: Int) -> [UInt8] { (0..<4).map { UInt8((value >> (8 * $0)) & 0xFF) } }

/// 逐位的 CRC-32，独立于被测代码里的查表实现；期望值由 zlib 算出。
func crc32Of(_ data: Data) -> UInt32 {
    var crc: UInt32 = 0xFFFF_FFFF
    for byte in data {
        crc ^= UInt32(byte)
        for _ in 0..<8 {
            crc = crc & 1 == 1 ? 0xEDB8_8320 ^ (crc >> 1) : crc >> 1
        }
    }
    return crc ^ 0xFFFF_FFFF
}

/// 手工拼一个只含存储条目的 ZIP。名字按给定的字节写：GBK 名字、不打 EFS 标志，
/// 复现 1.7.2 的汇文/朝华包——/usr/bin/zip 写出的非 ASCII 名字一定是 UTF-8 并带标志。
func handcraftedZip(_ items: [(name: [UInt8], data: Data, flags: Int)]) -> Data {
    var out = Data()
    var central = Data()
    var localOffsets: [Int] = []
    for item in items {
        localOffsets.append(out.count)
        let crc = Int(crc32Of(item.data))
        out.append(contentsOf: [0x50, 0x4B, 0x03, 0x04]) // PK\x03\x04
        out.append(contentsOf: le16(20) + le16(item.flags) + le16(0) + le16(0) + le16(0x21))
        out.append(contentsOf: le32(crc) + le32(item.data.count) + le32(item.data.count))
        out.append(contentsOf: le16(item.name.count) + le16(0))
        out.append(contentsOf: item.name)
        out.append(item.data)
    }
    for (index, item) in items.enumerated() {
        let crc = Int(crc32Of(item.data))
        central.append(contentsOf: [0x50, 0x4B, 0x01, 0x02]) // PK\x01\x02
        central.append(contentsOf: le16(20) + le16(20) + le16(item.flags) + le16(0) + le16(0) + le16(0x21))
        central.append(contentsOf: le32(crc) + le32(item.data.count) + le32(item.data.count))
        central.append(contentsOf: le16(item.name.count) + le16(0) + le16(0))
        central.append(contentsOf: le16(0) + le16(0) + le32(0x20) + le32(localOffsets[index]))
        central.append(contentsOf: item.name)
    }
    let centralStart = out.count
    out.append(central)
    out.append(contentsOf: [0x50, 0x4B, 0x05, 0x06]) // PK\x05\x06
    out.append(contentsOf: le16(0) + le16(0) + le16(items.count) + le16(items.count))
    out.append(contentsOf: le32(central.count) + le32(centralStart) + le16(0))
    return out
}

expect(crc32Of(Data("font-bytes".utf8)) == 0xAD66_B6BE, "测试用的 CRC-32 参考值应与 zlib 一致")
expect(OptionalFontZipArchive.crc32(Data("font-bytes".utf8)) == 0xAD66_B6BE,
       "读取器的 CRC-32 应与 zlib 一致")
let patternBytes = Data((0..<70_000).map { UInt8((($0 * 31) & 0xFF)) })
expect(OptionalFontZipArchive.crc32(patternBytes) == 0x430B_488E, "读取器的 CRC-32 在大块数据上应正确")

func packMatching(_ digest: String, licenseFileName: String?) -> OptionalFontPack {
    OptionalFontPack(
        id: "fixture", styleID: "fixture-style", displayName: "Fixture", assetName: "fixture.zip",
        sha256: digest, licenseName: "Fixture License",
        licenseURL: URL(string: "https://example.com/license")!, licenseFileName: licenseFileName,
        files: [
            OptionalFontFile(displayName: "Alpha Regular", fileName: "Alpha-Regular.ttf", postScriptNames: ["Alpha-Regular"]),
            OptionalFontFile(displayName: "Alpha Bold", fileName: "Alpha-Bold.otf", postScriptNames: ["Alpha-Bold"]),
        ])
}

do {
    let root = makeRoot("zip-reader")
    defer { try? FileManager.default.removeItem(at: root) }

    // 1. /usr/bin/zip 打的包：Deflate、带扩展字段、嵌套目录
    let source = root.appendingPathComponent("source", isDirectory: true)
    let nested = source.appendingPathComponent("nested", isDirectory: true)
    try FileManager.default.createDirectory(at: nested, withIntermediateDirectories: true)
    try patternBytes.write(to: nested.appendingPathComponent("Fixture.ttf"))
    try Data("license".utf8).write(to: source.appendingPathComponent("OFL.txt"))
    let zipped = root.appendingPathComponent("fixture.zip")
    try run("/usr/bin/zip", ["-q", "-r", zipped.path, "."], cwd: source)

    let archive = OptionalFontZipArchive()
    let listed = try archive.listEntries(in: zipped)
    expect(listed.contains("nested/Fixture.ttf") && listed.contains("OFL.txt"),
           "读取器应列出嵌套字体条目和许可证条目")
    let extracted = root.appendingPathComponent("Fixture.ttf")
    try archive.extract(entry: "nested/Fixture.ttf", from: zipped, to: extracted)
    let extractedBytes = try Data(contentsOf: extracted)
    expect(extractedBytes == patternBytes, "读取器应把 Deflate 条目原样解出")

    // 2. 手工拼的包：GBK 名字、没有 EFS 标志（汇文/朝华包的形状）
    let folder = Array("MarkLeaf-fontpack-OldTypeface/".utf8)
    let gbkSong = folder + [0xBE, 0xA9, 0xC8, 0x41, 0xC0, 0xCF, 0xCB, 0xCE, 0xCC, 0xE5] + Array("V3.0.TTF".utf8)
    let gbkMincho = folder + [0xBB, 0xE3, 0xCE, 0xC4, 0xC3, 0xF7, 0xB3, 0xAF, 0xCC, 0xE5] + Array(".OTF".utf8)
    let handcraftedURL = root.appendingPathComponent("gbk.zip")
    try handcraftedZip([
        (folder, Data(), flags: 0),
        (gbkSong, Data("font-bytes".utf8), flags: 0),
        (gbkMincho, Data("mincho".utf8), flags: 0),
        (folder + Array("汇文港黑V1.001.TTF".utf8), Data("hei".utf8), flags: 0x0800),
    ]).write(to: handcraftedURL)
    let gbk = try OptionalFontZipArchive(contentsOf: handcraftedURL)
    expect(gbk.entries.map(\.name) == [
        "MarkLeaf-fontpack-OldTypeface/",
        "MarkLeaf-fontpack-OldTypeface/京華老宋体V3.0.TTF",
        "MarkLeaf-fontpack-OldTypeface/汇文明朝体.OTF",
        "MarkLeaf-fontpack-OldTypeface/汇文港黑V1.001.TTF",
    ], "GBK 条目名和带 EFS 标志的 UTF-8 条目名都应按原名读出")
    let songFile = root.appendingPathComponent("song.ttf")
    try OptionalFontZipArchive().extract(entry: "MarkLeaf-fontpack-OldTypeface/京華老宋体V3.0.TTF", from: handcraftedURL, to: songFile)
    let songBytes = try Data(contentsOf: songFile)
    expect(songBytes == Data("font-bytes".utf8), "GBK 名字的条目应能按名字取出")

    // 3. 内容与目录里的 CRC 不符：拒绝
    var corrupt = try Data(contentsOf: handcraftedURL)
    let songDataOffset = gbk.entry(named: "MarkLeaf-fontpack-OldTypeface/京華老宋体V3.0.TTF")!.dataOffset
    corrupt[songDataOffset] ^= 0x5A
    let corruptURL = root.appendingPathComponent("corrupt.zip")
    try corrupt.write(to: corruptURL)
    do {
        let corruptArchive = try OptionalFontZipArchive(contentsOf: corruptURL)
        _ = try corruptArchive.extract(corruptArchive.entry(named: "MarkLeaf-fontpack-OldTypeface/京華老宋体V3.0.TTF")!)
        fputs("FAIL: CRC 不符的条目必须被拒绝\n", stderr)
        exit(1)
    } catch {
        // expected
    }

    // 4. 声明了 UTF-8 标志、名字却不是 UTF-8：当残缺归档
    let flaggedURL = root.appendingPathComponent("flagged.zip")
    try handcraftedZip([(gbkSong, Data("x".utf8), flags: 0x0800)]).write(to: flaggedURL)
    do {
        _ = try OptionalFontZipArchive(contentsOf: flaggedURL)
        fputs("FAIL: 标志为 UTF-8 却不是合法 UTF-8 的条目名必须被拒绝\n", stderr)
        exit(1)
    } catch {
        // expected
    }

    // 5. 整个安装流程对着真实的 ZIP 字节跑：解出字体与随附的许可证
    func installRoot(_ name: String, withLicense: Bool) throws -> (root: URL, core: OptionalFontInstallerCore, registrar: FixtureRegistrar, archiveURL: URL) {
        let root = makeRoot(name)
        let source = root.appendingPathComponent("source", isDirectory: true)
        try FileManager.default.createDirectory(at: source, withIntermediateDirectories: true)
        try Data("regular".utf8).write(to: source.appendingPathComponent("Alpha-Regular.ttf"))
        try Data("bold".utf8).write(to: source.appendingPathComponent("Alpha-Bold.otf"))
        if withLicense {
            try Data("license".utf8).write(to: source.appendingPathComponent("OFL.txt"))
        }
        let archiveURL = root.appendingPathComponent("fixture.zip")
        try run("/usr/bin/zip", ["-q", "-r", archiveURL.path, "."], cwd: source)
        let registrar = FixtureRegistrar()
        let core = OptionalFontInstallerCore(
            storageRoot: root.appendingPathComponent("Fonts"),
            archive: OptionalFontZipArchive(),
            metadata: metadata,
            registrar: registrar
        )
        return (root, core, registrar, archiveURL)
    }

    let licensed = try installRoot("zip-install-licensed", withLicense: true)
    defer { try? FileManager.default.removeItem(at: licensed.root) }
    let licensedPack = packMatching(try OptionalFontInstallerCore.sha256(of: licensed.archiveURL), licenseFileName: "OFL.txt")
    let licensedFonts = try licensed.core.installDownloadedArchive(licensed.archiveURL, pack: licensedPack)
    expect(licensedFonts.map(\.lastPathComponent) == ["Alpha-Regular.ttf", "Alpha-Bold.otf"],
           "对着真实 ZIP 安装应得到清单声明顺序的字体文件")
    let regularBytes = try Data(contentsOf: licensedFonts[0])
    let boldBytes = try Data(contentsOf: licensedFonts[1])
    let licenseBytes = try Data(contentsOf: licensedFonts[0].deletingLastPathComponent().appendingPathComponent("LICENSE.txt"))
    expect(regularBytes == Data("regular".utf8) && boldBytes == Data("bold".utf8),
           "对着真实 ZIP 安装应解出条目的原始内容")
    expect(licenseBytes == Data("license".utf8), "随附的许可证文件应与字体保存在同一个安装目录")
    expect(licensed.core.status(for: licensedPack) == .installedByMarkLeaf, "真实 ZIP 安装后状态应为已安装")

    let unlicensed = try installRoot("zip-install-unlicensed", withLicense: false)
    defer { try? FileManager.default.removeItem(at: unlicensed.root) }
    let unlicensedPack = packMatching(try OptionalFontInstallerCore.sha256(of: unlicensed.archiveURL), licenseFileName: nil)
    let unlicensedFonts = try unlicensed.core.installDownloadedArchive(unlicensed.archiveURL, pack: unlicensedPack)
    expect(!FileManager.default.fileExists(atPath: unlicensedFonts[0].deletingLastPathComponent().appendingPathComponent("LICENSE.txt").path),
           "不随附许可证文件的字体包不应凭空多出 LICENSE.txt")
} catch {
    fputs("FAIL: 归档读取器测试失败：\(error)\n", stderr)
    exit(1)
}

print("OptionalFontInstallerCore tests passed")
