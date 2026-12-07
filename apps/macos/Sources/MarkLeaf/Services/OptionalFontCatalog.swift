import Foundation

struct OptionalFontFile: Equatable {
    let displayName: String
    let fileName: String
    let postScriptNames: [String]
}

/// licenseFileName 是字体包里随附的许可证文件的名字，安装时随字体一起解出来；
/// 为 nil 表示包里没有许可证文件（1.7.2 的汇文/朝华包就是），条款只以 licenseURL
/// 指向的作者授权页为准。
struct OptionalFontPack: Equatable, Identifiable {
    let id: String
    let styleID: String
    let displayName: String
    let assetName: String
    let sha256: String
    let licenseName: String?
    let licenseURL: URL?
    let licenseFileName: String?
    let files: [OptionalFontFile]
    let unavailableReason: String?

    init(
        id: String,
        styleID: String,
        displayName: String,
        assetName: String,
        sha256: String,
        licenseName: String?,
        licenseURL: URL?,
        licenseFileName: String?,
        files: [OptionalFontFile],
        unavailableReason: String? = nil
    ) {
        self.id = id
        self.styleID = styleID
        self.displayName = displayName
        self.assetName = assetName
        self.sha256 = sha256
        self.licenseName = licenseName
        self.licenseURL = licenseURL
        self.licenseFileName = licenseFileName
        self.files = files
        self.unavailableReason = unavailableReason
    }

    /// 安装的依据是「有许可证名、有条款出处」；包里是否随附许可证文件不影响
    var isInstallable: Bool {
        unavailableReason == nil && licenseName != nil && licenseURL != nil && !files.isEmpty
    }
}

struct ValidatedOptionalFontArchive: Equatable {
    let fontEntries: [String: String]
    /// 字体包没有随附许可证文件时为 nil
    let licenseEntry: String?
}

enum OptionalFontCatalogError: Error, Equatable {
    case unavailablePack(String)
    case unsafeArchiveEntry(String)
    case unexpectedFontFile(String)
    case duplicateFontFile(String)
    case missingFontFiles([String])
    case missingLicenseFile(String)
    case duplicateLicenseFile(String)
}

enum OptionalFontCatalog {
    /// 1.7.2 的 Release 页面；字体包是这个 Release 的资产。
    static let releaseURL = URL(
        string: "https://github.com/zhuanshunjishi2017/markleaf/releases/tag/\(releaseTag)"
    )!

    // releaseTag 和 packs 来自 OptionalFontCatalog+Generated.swift：
    // 由三端共用的 packages/optional-fonts/catalog.json 生成，不要在这里手写。

    static func pack(id: String) -> OptionalFontPack? {
        packs.first(where: { $0.id == id })
    }

    static func assetURL(for pack: OptionalFontPack) -> URL {
        URL(
            string: "https://github.com/zhuanshunjishi2017/markleaf/releases/download/\(releaseTag)/\(pack.assetName)"
        )!
    }

    static func validatesSHA256(_ actual: String, for pack: OptionalFontPack) -> Bool {
        actual.lowercased() == pack.sha256.lowercased()
    }

    static func validatedArchiveEntries(
        _ archiveEntries: [String],
        for pack: OptionalFontPack
    ) throws -> ValidatedOptionalFontArchive {
        guard pack.isInstallable else {
            throw OptionalFontCatalogError.unavailablePack(pack.id)
        }
        let expectedLicense = pack.licenseFileName

        let expected = Set(pack.files.map(\.fileName))
        var matched: [String: String] = [:]
        var licenseEntry: String?

        for rawEntry in archiveEntries {
            try validateArchivePath(rawEntry)
            if rawEntry.hasSuffix("/") { continue }
            let fileName = (rawEntry as NSString).lastPathComponent
            if let expectedLicense, fileName == expectedLicense {
                guard licenseEntry == nil else {
                    throw OptionalFontCatalogError.duplicateLicenseFile(expectedLicense)
                }
                licenseEntry = rawEntry
                continue
            }
            let ext = (fileName as NSString).pathExtension.lowercased()
            guard ["ttf", "otf", "ttc", "otc"].contains(ext) else { continue }
            guard expected.contains(fileName) else {
                throw OptionalFontCatalogError.unexpectedFontFile(fileName)
            }
            guard matched[fileName] == nil else {
                throw OptionalFontCatalogError.duplicateFontFile(fileName)
            }
            matched[fileName] = rawEntry
        }

        let missing = expected.subtracting(matched.keys).sorted()
        guard missing.isEmpty else {
            throw OptionalFontCatalogError.missingFontFiles(missing)
        }
        // 声明了随附许可证文件的，归档里必须有且只有一个；没有声明的（汇文/朝华）不要求
        if licenseEntry == nil, let expectedLicense {
            throw OptionalFontCatalogError.missingLicenseFile(expectedLicense)
        }
        return ValidatedOptionalFontArchive(fontEntries: matched, licenseEntry: licenseEntry)
    }

    private static func validateArchivePath(_ entry: String) throws {
        let normalized = entry.replacingOccurrences(of: "\\", with: "/")
        let components = normalized.split(separator: "/", omittingEmptySubsequences: false)
        let hasUnsafeComponent = components.contains(where: { $0 == ".." || $0 == "." })
        guard !entry.isEmpty,
              !entry.contains("\\"),
              !entry.contains(":"),
              !entry.hasPrefix("/"),
              !entry.contains("\0"),
              !hasUnsafeComponent else {
            throw OptionalFontCatalogError.unsafeArchiveEntry(entry)
        }
    }
}
