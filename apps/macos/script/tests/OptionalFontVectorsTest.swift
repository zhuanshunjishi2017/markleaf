import Foundation

// 三端共用的可选字体测试样本（tests/fixtures/optional-fonts）：归档读取器和归档条目
// 校验各跑一遍。安卓和 Windows 的测试读的是同一批文件、同一份期望，哪一端和大家
// 不一样，两边的测试会各报一次。跑完所有样本再汇总，一次就能看全两端的差异。
// （macOS 的字体名称由 CoreText 读，不走样本里的 PostScript 名称用例。）
let arguments = CommandLine.arguments
guard arguments.count == 2 else {
    fputs("usage: optional-font-vectors-test <fixtures-directory>\n", stderr)
    exit(2)
}
let fixtures = URL(fileURLWithPath: arguments[1])

var failures: [String] = []
func fail(_ message: String) { failures.append(message) }

func loadCases(_ name: String) -> [[String: Any]] {
    let data = try! Data(contentsOf: fixtures.appendingPathComponent(name))
    let root = try! JSONSerialization.jsonObject(with: data) as! [String: Any]
    return root["cases"] as! [[String: Any]]
}

func stringList(_ object: [String: Any], _ key: String) -> [String] {
    guard let value = object[key] else { return [] }
    if let list = value as? [String] { return list }
    if let text = value as? String { return [text] }
    return []
}

// ---- 归档读取器 OptionalFontZipArchive ----

func checkArchives() {
    for testCase in loadCases("zip-cases.json") {
        let name = testCase["name"] as! String
        let expect = testCase["expect"] as! [String: Any]
        let fileURL = fixtures.appendingPathComponent("zip/\(name).zip")
        guard FileManager.default.fileExists(atPath: fileURL.path) else {
            fail("\(name): fixture is missing")
            continue
        }
        if expect["error"] as? Bool == true {
            do {
                _ = try OptionalFontZipArchive(contentsOf: fileURL)
                fail("\(name): should have been rejected")
            } catch {}
            continue
        }
        let archive: OptionalFontZipArchive
        do {
            archive = try OptionalFontZipArchive(contentsOf: fileURL)
        } catch {
            fail("\(name): \(error)")
            continue
        }
        let expected = expect["entries"] as! [[String: Any]]
        let expectedNames = expected.map { $0["name"] as! String }
        let actualNames = archive.entries.map(\.name)
        if actualNames != expectedNames {
            fail("\(name): entries \(actualNames), expected \(expectedNames)")
            continue
        }
        let extractFails = Set(stringList(expect, "extractFails"))
        for entry in expected {
            let entryName = entry["name"] as! String
            guard let found = archive.entry(named: entryName) else {
                fail("\(name): entry \(entryName) is missing")
                continue
            }
            let content = entry["data"] as? String
            if let content, !extractFails.contains(entryName) {
                do {
                    let data = try archive.extract(found)
                    if data != Data(content.utf8) {
                        fail("\(name): \(entryName) content differs")
                    }
                } catch {
                    fail("\(name): extracting \(entryName) failed: \(error)")
                }
            } else {
                do {
                    _ = try archive.extract(found)
                    fail("\(name): extracting \(entryName) should have failed")
                } catch {}
            }
        }
    }
}

// ---- 归档条目校验 OptionalFontCatalog.validatedArchiveEntries ----

func vectorPack(_ definition: [String: Any]) -> OptionalFontPack {
    let license = definition["license"] as? [String: Any]
    let files = (definition["files"] as! [[String: Any]]).map { file in
        OptionalFontFile(
            displayName: file["displayName"] as! String,
            fileName: file["fileName"] as! String,
            postScriptNames: [(file["postScriptNames"] as! [String])[0]])
    }
    return OptionalFontPack(
        id: definition["id"] as! String,
        styleID: definition["styleId"] as! String,
        displayName: definition["displayName"] as! String,
        assetName: definition["assetName"] as! String,
        sha256: definition["sha256"] as! String,
        licenseName: license?["name"] as? String,
        licenseURL: (license?["url"] as? String).flatMap { URL(string: $0) },
        licenseFileName: license?["fileName"] as? String,
        files: files,
        unavailableReason: definition["unavailableReason"] as? String)
}

func describe(_ error: Error) -> (String, [String]) {
    switch error as! OptionalFontCatalogError {
    case .unavailablePack(let id): return ("unavailable", [id])
    case .unsafeArchiveEntry(let entry): return ("unsafeEntry", [entry])
    case .unexpectedFontFile(let name): return ("unexpectedFont", [name])
    case .duplicateFontFile(let name): return ("duplicateFont", [name])
    case .missingFontFiles(let names): return ("missingFonts", names)
    case .missingLicenseFile(let name): return ("missingLicense", [name])
    case .duplicateLicenseFile(let name): return ("duplicateLicense", [name])
    }
}

func checkValidation() {
    let data = try! Data(contentsOf: fixtures.appendingPathComponent("archive-cases.json"))
    let root = try! JSONSerialization.jsonObject(with: data) as! [String: Any]
    var packs: [String: OptionalFontPack] = [:]
    for (id, definition) in root["packs"] as! [String: [String: Any]] {
        packs[id] = vectorPack(definition)
    }
    for testCase in root["cases"] as! [[String: Any]] {
        let name = testCase["name"] as! String
        let pack = packs[testCase["pack"] as? String ?? "default"]!
        let entries = testCase["entries"] as! [String]
        let expect = testCase["expect"] as! [String: Any]
        let expectedError = expect["error"] as? String
        do {
            let validated = try OptionalFontCatalog.validatedArchiveEntries(entries, for: pack)
            if let expectedError {
                fail("\(name): expected \(expectedError), accepted")
            } else {
                let fonts = Set(validated.fontEntries.keys)
                if fonts != Set(stringList(expect, "fonts")) {
                    fail("\(name): fonts \(fonts.sorted()), expected \(stringList(expect, "fonts"))")
                }
                let actualLicense: [String] = validated.licenseEntry.map { [$0] } ?? []
                let expectedLicense = stringList(expect, "licenseEntry")
                if actualLicense != expectedLicense {
                    fail("\(name): license entry \(actualLicense), expected \(expectedLicense)")
                }
            }
        } catch {
            let (kind, argument) = describe(error)
            if kind != expectedError || argument != stringList(expect, "argument") {
                fail("\(name): got \(kind) \(argument), expected \(expectedError ?? "accept") \(stringList(expect, "argument"))")
            }
        }
    }
}

// ---- 1.7.2 Release 上的真实字体包（三个共约 190 MB，不入库）----
// 目录用环境变量 MARKLEAF_FONTPACK_DIR 指定，没设就跳过。把真实的包交给安装器本体，安装目录换成
// 临时目录、登记字体的一步换成空实现：摘要、条目清单、解出来的每个字体的 PostScript 名称
// （CoreText 读）都按清单过一遍。

struct NoFontRegistration: OptionalFontRegistering {
    func registerFont(at url: URL) throws {}
    func unregisterFont(at url: URL) throws {}
    func isRegisteredByMarkLeaf(at url: URL) -> Bool { false }
    func isFontAvailable(postScriptName: String) -> Bool { false }
}

func checkRealPacks() {
    guard
        let directory = ProcessInfo.processInfo.environment["MARKLEAF_FONTPACK_DIR"],
        !directory.isEmpty
    else {
        print("MARKLEAF_FONTPACK_DIR is not set: the real release packs were not checked")
        return
    }
    let root = FileManager.default.temporaryDirectory
        .appendingPathComponent("markleaf-real-packs-\(UUID().uuidString)", isDirectory: true)
    defer { try? FileManager.default.removeItem(at: root) }
    let core = OptionalFontInstallerCore(
        storageRoot: root,
        archive: OptionalFontZipArchive(),
        metadata: CoreTextFontMetadata(),
        registrar: NoFontRegistration())
    for pack in OptionalFontCatalog.packs {
        let fileURL = URL(fileURLWithPath: directory).appendingPathComponent(pack.assetName)
        do {
            let installed = try core.installDownloadedArchive(fileURL, pack: pack)
            if installed.count != pack.files.count {
                fail("\(pack.assetName): installed \(installed.count) files, expected \(pack.files.count)")
            }
            let missing = installed.filter { !FileManager.default.fileExists(atPath: $0.path) }
            if !missing.isEmpty {
                fail("\(pack.assetName): not in the install folder: \(missing.map(\.lastPathComponent))")
            }
            if pack.licenseFileName != nil {
                let license = installed[0].deletingLastPathComponent().appendingPathComponent("LICENSE.txt")
                if !FileManager.default.fileExists(atPath: license.path) {
                    fail("\(pack.assetName): the license file was not installed next to the fonts")
                }
            }
        } catch {
            fail("\(pack.assetName): \(error)")
        }
    }
}

checkArchives()
checkValidation()
checkRealPacks()
if failures.isEmpty {
    print("OptionalFont vectors tests passed")
} else {
    for failure in failures { fputs("FAIL: \(failure)\n", stderr) }
    exit(1)
}
