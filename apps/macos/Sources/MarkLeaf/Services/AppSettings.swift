import Foundation

enum CJKLanguageTag: String, Codable, CaseIterable {
    case simplifiedChinese = "zh-Hans"
    case traditionalChinese = "zh-Hant"
    case japanese = "ja"
    case korean = "ko"
}

/// 应用设置：镜像 C# AppSettings 的核心子集，JSON 持久化到
/// ~/Library/Application Support/MarkLeaf/settings.json（原子写入，与 C# 一致）。
/// 状态栏命令反馈显示模式（对应 Windows StatusBarCommandDisplayMode）。
enum StatusBarCommandDisplayMode: String, Codable, CaseIterable {
    case always
    case temporary
    case hidden
}

/// 状态栏自定义设置（对应 Windows StatusBarSettings）。
struct StatusBarSettings: Codable, Equatable {
    var sidebarToggleVisible = true
    var commandStatusVisible = true
    var commandDisplayMode = StatusBarCommandDisplayMode.always
    var wordCountVisible = true
    var blockTypeVisible = true
    var positionVisible = true
    var encodingVisible = true
    var newLineVisible = true
    var modeToggleVisible = true
    var zoomVisible = true
}

enum ExternalFileOpenPreferenceModel {
    static let orderedModes = ExternalFileOpenMode.allCases

    static func titles(language: String) -> [String] {
        [
            L10n.translate("在新窗口中打开", language: language),
            L10n.translate("在当前窗口的新标签页中打开", language: language),
            L10n.translate("在当前标签页中打开", language: language),
        ]
    }

    static func selectedIndex(for mode: ExternalFileOpenMode) -> Int {
        orderedModes.firstIndex(of: mode) ?? 0
    }

    static func mode(at index: Int) -> ExternalFileOpenMode {
        orderedModes.indices.contains(index) ? orderedModes[index] : .newWindow
    }
}

/// 工作区文件打开方式：默认新标签页；也可始终替换当前标签文档。
enum WorkspaceFileOpenPreferenceModel {
    static func titles(language: String) -> [String] {
        [
            L10n.translate("在新标签页中打开", language: language),
            L10n.translate("在当前标签中打开", language: language),
        ]
    }

    static func selectedIndex(opensInNewTab: Bool) -> Int {
        opensInNewTab ? 0 : 1
    }

    static func opensInNewTab(at index: Int) -> Bool {
        index == 0
    }
}

enum StartupActionMigration {
    static func migrate(rawValue: String?) -> AppSettings.StartupAction {
        switch rawValue {
        case AppSettings.StartupAction.newDocument.rawValue: return .newDocument
        case AppSettings.StartupAction.openLastWorkspace.rawValue: return .openLastWorkspace
        case AppSettings.StartupAction.restoreSession.rawValue: return .restoreSession
        case "openLastWorkspaceAndFiles": return .restoreSession
        default: return .restoreSession
        }
    }
}

struct AppSettings: Codable {
    var schemaVersion = 3

    init() {}

    /// 容错解码：缺键时回退默认值（对应 C# JsonSettingsService.NormalizeCurrent 的容错思路）。
    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        schemaVersion = try container.decodeIfPresent(Int.self, forKey: .schemaVersion) ?? 3
        displayLanguage = try container.decodeIfPresent(String.self, forKey: .displayLanguage) ?? ""
        autoCheckForUpdates = try container.decodeIfPresent(Bool.self, forKey: .autoCheckForUpdates) ?? true
        skippedUpdateVersion = try container.decodeIfPresent(String.self, forKey: .skippedUpdateVersion)
        lastChangelogShownVersion = try container.decodeIfPresent(String.self, forKey: .lastChangelogShownVersion)
        markdownStyle = try container.decodeIfPresent(String.self, forKey: .markdownStyle) ?? "serif"
        let decodedTheme = try container.decodeIfPresent(String.self, forKey: .colorTheme) ?? "apple-blue"
        colorTheme = ThemeIDNormalizer.normalize(decodedTheme)
        zoomPercent = try container.decodeIfPresent(Int.self, forKey: .zoomPercent) ?? 100
        restoreZoomOnOpen = try container.decodeIfPresent(Bool.self, forKey: .restoreZoomOnOpen) ?? true
        ctrlWheelZoom = try container.decodeIfPresent(Bool.self, forKey: .ctrlWheelZoom) ?? true
        autoHideScrollbars = try container.decodeIfPresent(Bool.self, forKey: .autoHideScrollbars) ?? true
        followSystemTheme = try container.decodeIfPresent(Bool.self, forKey: .followSystemTheme) ?? true
        defaultLightThemeID = ThemeIDNormalizer.normalize(
            try container.decodeIfPresent(String.self, forKey: .defaultLightThemeID) ?? "apple-blue"
        )
        defaultDarkThemeID = ThemeIDNormalizer.normalize(
            try container.decodeIfPresent(String.self, forKey: .defaultDarkThemeID) ?? "apple-dark"
        )
        visualLineHeight = try container.decodeIfPresent(Double.self, forKey: .visualLineHeight) ?? 1.75
        visualFontSize = try container.decodeIfPresent(Int.self, forKey: .visualFontSize) ?? 16
        visualMaxContentWidth = try container.decodeIfPresent(Int.self, forKey: .visualMaxContentWidth) ?? 820
        visualIgnoreMaxWidth = try container.decodeIfPresent(Bool.self, forKey: .visualIgnoreMaxWidth) ?? false
        sourceFontSize = try container.decodeIfPresent(Int.self, forKey: .sourceFontSize) ?? 14
        sourceFontFamily = try container.decodeIfPresent(String.self, forKey: .sourceFontFamily) ?? Self.defaultSourceFontFamily
        sourceCjkFontFamily = try container.decodeIfPresent(String.self, forKey: .sourceCjkFontFamily) ?? Self.defaultSourceCjkFontFamily
        cjkLanguageTag = try container.decodeIfPresent(CJKLanguageTag.self, forKey: .cjkLanguageTag) ?? .simplifiedChinese
        visualCjkAutoSpacing = try container.decodeIfPresent(Bool.self, forKey: .visualCjkAutoSpacing) ?? true
        allowTableColumnResize = try container.decodeIfPresent(Bool.self, forKey: .allowTableColumnResize) ?? true
        visualAdaptiveJustification = try container.decodeIfPresent(Bool.self, forKey: .visualAdaptiveJustification) ?? false
        sourceIndentWidth = try container.decodeIfPresent(Int.self, forKey: .sourceIndentWidth) ?? 2
        exitBlockOnEmptyEnter = try container.decodeIfPresent(Bool.self, forKey: .exitBlockOnEmptyEnter) ?? false
        useShiftEnterHardBreak = try container.decodeIfPresent(Bool.self, forKey: .useShiftEnterHardBreak) ?? true
        escapeLiteralSymbols = try container.decodeIfPresent(Bool.self, forKey: .escapeLiteralSymbols) ?? false
        escapeMarkdownLiteralSymbols = try container.decodeIfPresent(Bool.self, forKey: .escapeMarkdownLiteralSymbols) ?? false
        codeBlockSpellcheck = try container.decodeIfPresent(Bool.self, forKey: .codeBlockSpellcheck) ?? false
        markdownCodeFence = try container.decodeIfPresent(String.self, forKey: .markdownCodeFence) ?? "backtick"
        markdownEmphasisMarker = try container.decodeIfPresent(String.self, forKey: .markdownEmphasisMarker) ?? "asterisk"
        markdownBulletMarker = try container.decodeIfPresent(String.self, forKey: .markdownBulletMarker) ?? "dash"
        codeFormatterPaths = try container.decodeIfPresent([String: String].self, forKey: .codeFormatterPaths) ?? [:]
        sqlFormatterDialect = SQLFormatterDialect.normalized(
            try container.decodeIfPresent(String.self, forKey: .sqlFormatterDialect) ?? SQLFormatterDialect.ansi.rawValue
        )
        showParagraphBlockHandle = try container.decodeIfPresent(Bool.self, forKey: .showParagraphBlockHandle) ?? true
        inlineCommonActions = try container.decodeIfPresent(Bool.self, forKey: .inlineCommonActions) ?? true
        showCodeHighlight = try container.decodeIfPresent(Bool.self, forKey: .showCodeHighlight) ?? true
        suppressUnsafeEmphasisPrompt = try container.decodeIfPresent(Bool.self, forKey: .suppressUnsafeEmphasisPrompt) ?? false
        unsafeEmphasisAction = try container.decodeIfPresent(String.self, forKey: .unsafeEmphasisAction) ?? UnsafeEmphasisAction.literal.rawValue
        exportSettings = try container.decodeIfPresent(PersistedExportSettings.self, forKey: .exportSettings) ?? PersistedExportSettings()
        exportSettings.normalize()
        startupAction = StartupActionMigration.migrate(
            rawValue: try container.decodeIfPresent(String.self, forKey: .startupAction)
        )
        associateMarkdownFiles = try container.decodeIfPresent(Bool.self, forKey: .associateMarkdownFiles) ?? false
        associateTextFiles = try container.decodeIfPresent(Bool.self, forKey: .associateTextFiles) ?? false
        recordRecentFiles = try container.decodeIfPresent(Bool.self, forKey: .recordRecentFiles) ?? true
        recordRecentFolders = try container.decodeIfPresent(Bool.self, forKey: .recordRecentFolders) ?? true
        autoSaveEnabled = try container.decodeIfPresent(Bool.self, forKey: .autoSaveEnabled) ?? false
        saveOnDocumentSwitch = try container.decodeIfPresent(Bool.self, forKey: .saveOnDocumentSwitch) ?? true
        externalFileOpenMode = try container.decodeIfPresent(
            ExternalFileOpenMode.self,
            forKey: .externalFileOpenMode
        ) ?? .newWindow
        workspaceOpenInNewTab = try container.decodeIfPresent(
            Bool.self,
            forKey: .workspaceOpenInNewTab
        ) ?? true
        multiTabEnabled = try container.decodeIfPresent(Bool.self, forKey: .multiTabEnabled) ?? true
        snapshotIntervalSeconds = try container.decodeIfPresent(Int.self, forKey: .snapshotIntervalSeconds) ?? 30
        newLineStyle = try container.decodeIfPresent(String.self, forKey: .newLineStyle) ?? "lf"
        defaultEncoding = try container.decodeIfPresent(String.self, forKey: .defaultEncoding) ?? DocumentEncodingPolicy.utf8.rawValue
        topMostWindow = try container.decodeIfPresent(Bool.self, forKey: .topMostWindow) ?? false
        clipboardImageHandling = try container.decodeIfPresent(String.self, forKey: .clipboardImageHandling) ?? "copyToAssets"
        fileImageHandling = try container.decodeIfPresent(String.self, forKey: .fileImageHandling) ?? "copyToAssets"
        imageDefaultDirectory = try container.decodeIfPresent(String.self, forKey: .imageDefaultDirectory) ?? ""
        useRelativePaths = try container.decodeIfPresent(Bool.self, forKey: .useRelativePaths) ?? true
        prefixRelativeWithDotSlash = try container.decodeIfPresent(Bool.self, forKey: .prefixRelativeWithDotSlash) ?? true
        lastFolder = try container.decodeIfPresent(String.self, forKey: .lastFolder)
        lastFile = try container.decodeIfPresent(String.self, forKey: .lastFile)
        recentFolders = try container.decodeIfPresent([String].self, forKey: .recentFolders) ?? []
        recentFiles = try container.decodeIfPresent([String].self, forKey: .recentFiles) ?? []
        workspaceWidth = try container.decodeIfPresent(Int.self, forKey: .workspaceWidth) ?? 230
        // 260 是开发期临时加宽的默认值，恢复原始宽度。
        if workspaceWidth == 260 { workspaceWidth = 230 }
        outlineWidth = try container.decodeIfPresent(Int.self, forKey: .outlineWidth) ?? 230
        outlineDetached = try container.decodeIfPresent(Bool.self, forKey: .outlineDetached) ?? false
        sidebarVisible = try container.decodeIfPresent(Bool.self, forKey: .sidebarVisible) ?? true
        statusBarVisible = try container.decodeIfPresent(Bool.self, forKey: .statusBarVisible) ?? true
        statusBar = try container.decodeIfPresent(StatusBarSettings.self, forKey: .statusBar) ?? StatusBarSettings()
        workspaceListMode = try container.decodeIfPresent(Bool.self, forKey: .workspaceListMode) ?? false
        workspaceSortOrder = try container.decodeIfPresent(
            WorkspaceSortOrder.self,
            forKey: .workspaceSortOrder
        ) ?? .modifiedTimeDescending
        sidebarTab = try container.decodeIfPresent(String.self, forKey: .sidebarTab) ?? "workspace"
    }

    // 空串表示跟随系统，持久化时保留用户的选择。
    var displayLanguage = ""
    var resolvedDisplayLanguage: String {
        displayLanguage.isEmpty ? Self.detectSystemLanguage() : displayLanguage
    }

    // 更新（对齐 Windows：启动时静默检查；被跳过的版本不再自动提醒）
    var autoCheckForUpdates = true
    var skippedUpdateVersion: String?
    /// 已自动展示过「更新内容」的应用版本；用于保证每个版本只在首次启动时展示一次。
    var lastChangelogShownVersion: String?

    /// 首次运行未设置语言时跟随系统语言。
    static func detectSystemLanguage(preferred: [String] = Locale.preferredLanguages) -> String {
        let lang = preferred.first ?? "zh-Hans"
        if lang.hasPrefix("zh-Hant") || lang.hasPrefix("zh-HK") || lang.hasPrefix("zh-TW") || lang.hasPrefix("zh-MO") {
            return "zh-Hant"
        }
        if lang.hasPrefix("ja") { return "ja" }
        if lang.hasPrefix("en") { return "en" }
        return "zh-Hans"
    }

    // 外观
    var markdownStyle = "serif"
    var colorTheme = "apple-blue"
    var zoomPercent = 100
    var restoreZoomOnOpen = true
    // 是否启用 ⌘ + 滚轮缩放（触控板捏合始终可用，不受此开关控制）
    var ctrlWheelZoom = true
    var autoHideScrollbars = true
    /// 与操作系统同步：系统浅色/深色自动使用默认浅色/深色主题（对齐 Windows「跟随系统颜色模式」）。
    var followSystemTheme = true
    var defaultLightThemeID = "apple-blue"
    var defaultDarkThemeID = "apple-dark"

    // 编辑器
    var visualLineHeight: Double = 1.75
    var visualFontSize = 16
    var visualMaxContentWidth = 820
    /// 无视最大宽度限制（Windows 1.7.3 VisualIgnoreMaxContentWidth）。
    var visualIgnoreMaxWidth = false
    var sourceFontSize = 14
    /// 源码模式西文（等宽）字体：对应 Windows SourceFontFamily（默认 Cascadia Mono）
    var sourceFontFamily = AppSettings.defaultSourceFontFamily
    /// 源码模式中文字体：对应 Windows SourceCjkFontFamily（默认 Microsoft YaHei）
    var sourceCjkFontFamily = AppSettings.defaultSourceCjkFontFamily
    var cjkLanguageTag = CJKLanguageTag.simplifiedChinese
    var visualCjkAutoSpacing = true
    var allowTableColumnResize = true
    var visualAdaptiveJustification = false
    var sourceIndentWidth = 2
    // Markdown 编辑行为（与 Windows 1.7.2 EditorSettings 对齐）。
    var exitBlockOnEmptyEnter = false
    var useShiftEnterHardBreak = true
    var escapeLiteralSymbols = false
    var escapeMarkdownLiteralSymbols = false
    var codeBlockSpellcheck = false
    var markdownCodeFence = "backtick"
    var markdownEmphasisMarker = "asterisk"
    var markdownBulletMarker = "dash"
    /// 可选外部格式化器：工具 ID -> 可执行文件路径；留空时只在 PATH 中探测。
    var codeFormatterPaths: [String: String] = [:]
    var sqlFormatterDialect = SQLFormatterDialect.ansi
    var showParagraphBlockHandle = true
    var inlineCommonActions = true
    var showCodeHighlight = true
    var suppressUnsafeEmphasisPrompt = false
    var unsafeEmphasisAction = UnsafeEmphasisAction.literal.rawValue
    var exportSettings = PersistedExportSettings()

    static let defaultSourceFontFamily = "Menlo"
    static let defaultSourceCjkFontFamily = "PingFang SC"

    // 文件
    var startupAction = StartupAction.restoreSession
    // 默认不接管文件关联：只有用户主动勾选后才把 MarkLeaf 设为对应类型默认编辑器（对齐 Windows 默认 false）。
    var associateMarkdownFiles = false
    var associateTextFiles = false
    var recordRecentFiles = true
    var recordRecentFolders = true
    var autoSaveEnabled = false
    /// 切换文档（打开另一文件）时自动保存当前文档（对齐 Windows FileSettings.SaveOnDocumentSwitch）。
    var saveOnDocumentSwitch = true
    var externalFileOpenMode = ExternalFileOpenMode.newWindow
    /// 工作区文件默认在新标签页中打开；关闭后在当前标签中替换文档。
    var workspaceOpenInNewTab = true
    /// 多标签页默认启用；关闭后窗口退化为单文档模式。
    var multiTabEnabled = true
    var snapshotIntervalSeconds = 30
    var newLineStyle = "lf"
    var defaultEncoding = DocumentEncodingPolicy.utf8.rawValue
    var topMostWindow = false
    var clipboardImageHandling = "copyToAssets"
    var fileImageHandling = "copyToAssets"
    var imageDefaultDirectory = ""
    var useRelativePaths = true
    var prefixRelativeWithDotSlash = true

    // 工作区
    var lastFolder: String?
    var lastFile: String?
    var recentFolders: [String] = []
    var recentFiles: [String] = []

    // 窗口
    var workspaceWidth = 230
    var outlineWidth = 230
    var outlineDetached = false
    var sidebarVisible = true
    var statusBarVisible = true
    var statusBar = StatusBarSettings()
    var sidebarTab = "workspace"
    var workspaceListMode = false
    var workspaceSortOrder = WorkspaceSortOrder.modifiedTimeDescending
    enum StartupAction: String, Codable {
        case newDocument
        case openLastWorkspace
        case openLastWorkspaceAndFiles
        case restoreSession
    }

    // MARK: - 数值边界（对齐 Windows PreferencesDialog NumericUpDown 范围）

    static let snapshotIntervalRange = 10...300
    static let visualLineHeightRange: ClosedRange<Double> = 1.0...3.0
    static let visualFontSizeRange = 12...24
    static let visualMaxContentWidthRange = 600...1200
    static let sourceFontSizeRange = 12...24
    static let sourceIndentWidthRange = 2...8

    /// 将数值设置夹紧到 Windows 对应范围（UI 保存前调用）。
    mutating func clampSettingRanges() {
        snapshotIntervalSeconds = Self.clamp(snapshotIntervalSeconds, to: Self.snapshotIntervalRange)
        visualLineHeight = min(max(visualLineHeight, Self.visualLineHeightRange.lowerBound), Self.visualLineHeightRange.upperBound)
        visualFontSize = Self.clamp(visualFontSize, to: Self.visualFontSizeRange)
        visualMaxContentWidth = Self.clamp(visualMaxContentWidth, to: Self.visualMaxContentWidthRange)
        sourceFontSize = Self.clamp(sourceFontSize, to: Self.sourceFontSizeRange)
        sourceIndentWidth = Self.clamp(sourceIndentWidth, to: Self.sourceIndentWidthRange)
        markdownCodeFence = markdownCodeFence == "tilde" ? "tilde" : "backtick"
        markdownEmphasisMarker = markdownEmphasisMarker == "underscore" ? "underscore" : "asterisk"
        markdownBulletMarker = ["dash", "asterisk", "plus"].contains(markdownBulletMarker) ? markdownBulletMarker : "dash"
    }

    mutating func normalizeThemeIDs() {
        colorTheme = ThemeIDNormalizer.normalize(colorTheme)
        defaultLightThemeID = ThemeIDNormalizer.normalize(defaultLightThemeID)
        defaultDarkThemeID = ThemeIDNormalizer.normalize(defaultDarkThemeID)
        exportSettings.normalize()
    }

    private static func clamp(_ value: Int, to range: ClosedRange<Int>) -> Int {
        min(max(value, range.lowerBound), range.upperBound)
    }
}

final class SettingsService {
    static let shared = SettingsService()

    private(set) var settings: AppSettings = AppSettings()
    private(set) var loadedFromExistingSettingsFile = false
    private let applicationSupportRoot: URL

    convenience init() {
        self.init(environment: ProcessInfo.processInfo.environment)
    }

    init(environment: [String: String]) {
        if let override = environment["MARKLEAF_APP_SUPPORT_DIR"], !override.isEmpty {
            applicationSupportRoot = URL(fileURLWithPath: override, isDirectory: true)
        } else {
            applicationSupportRoot = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
                ?? FileManager.default.homeDirectoryForCurrentUser
        }
    }

    private var settingsURL: URL {
        let dir = applicationSupportRoot.appendingPathComponent("MarkLeaf", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("settings.json")
    }

    var onChange: (() -> Void)?

    func load() {
        let fileExists = FileManager.default.fileExists(atPath: settingsURL.path)
        loadedFromExistingSettingsFile = fileExists
        guard fileExists,
              let data = try? Data(contentsOf: settingsURL) else {
            AppLog.warning("设置加载失败: 文件不存在或不可读 (\(settingsURL.path), exists=\(fileExists))")
            settings = AppSettings()
            return
        }
        do {
            let decoded = try JSONDecoder().decode(AppSettings.self, from: data)
            settings = decoded
            AppLog.info("设置已加载: style=\(decoded.markdownStyle) theme=\(decoded.colorTheme) zoom=\(decoded.zoomPercent)")
        } catch {
            AppLog.warning("设置解码失败: \(error)")
            settings = AppSettings()
        }
    }

    func save(broadcasting: Bool = true) {
        settings.normalizeThemeIDs()
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(settings) else { return }
        // 原子写入
        let temp = settingsURL.appendingPathExtension("tmp")
        do {
            try data.write(to: temp, options: .atomic)
            if FileManager.default.fileExists(atPath: settingsURL.path) {
                _ = try FileManager.default.replaceItemAt(settingsURL, withItemAt: temp)
            } else {
                try FileManager.default.moveItem(at: temp, to: settingsURL)
            }
        } catch {
            AppLog.error("设置保存失败: \(error.localizedDescription)")
        }
        if broadcasting {
            onChange?()
        }
    }

    // MARK: - 便捷访问

    func update(_ mutate: (inout AppSettings) -> Void, broadcasting: Bool = true) {
        var updated = settings
        mutate(&updated)
        settings = updated
        save(broadcasting: broadcasting)
    }

    func addRecentFile(_ path: String) {
        guard settings.recordRecentFiles else { return }
        var files = settings.recentFiles.filter { $0 != path }
        files.insert(path, at: 0)
        settings.recentFiles = Array(files.prefix(10))
        save()
    }

    func addRecentFolder(_ path: String) {
        guard settings.recordRecentFolders else { return }
        var folders = settings.recentFolders.filter { $0 != path }
        folders.insert(path, at: 0)
        settings.recentFolders = Array(folders.prefix(10))
        save()
    }
}
