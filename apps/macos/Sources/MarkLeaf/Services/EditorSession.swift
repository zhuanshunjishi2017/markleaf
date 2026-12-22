import AppKit
import UniformTypeIdentifiers
import WebKit

struct PreparedDocument: Equatable {
    let url: URL
    let markdown: String
    let encoding: String
    var isReadOnly: Bool = false
    var isReadOnlyLocked: Bool? = nil

    init(url: URL, markdown: String, encoding: String = DocumentEncodingPolicy.utf8.rawValue, isReadOnly: Bool = false) {
        self.url = url
        self.markdown = markdown
        self.encoding = encoding
        self.isReadOnly = isReadOnly
    }

    static func read(from url: URL) throws -> PreparedDocument {
        let standardized = url.standardizedFileURL.resolvingSymlinksInPath()
        let data = try Data(contentsOf: standardized)
        let encoding = DocumentEncodingPolicy.detect(data: data)
        guard let markdown = DocumentEncodingPolicy.decode(data, using: encoding) else {
            throw CocoaError(.fileReadInapplicableStringEncoding)
        }
        return PreparedDocument(
            url: standardized,
            markdown: markdown,
            encoding: encoding.rawValue,
            isReadOnly: !FileManager.default.isWritableFile(atPath: standardized.path)
        )
    }
}

/// 初始装载时恢复的编辑器坐标；视觉与源码模式坐标系不同，必须分别保存。
struct PendingDocumentSelection {
    var visualFrom: Int?
    var visualTo: Int?
    var sourceFrom: Int?
    var sourceTo: Int?
}

/// 文档统计（对齐 Windows EditorStatus / DocumentStatisticsDialog 展示的字段）。
struct DocumentStatistics {
    var characterCount = 0
    var selectedCharacterCount = 0
    var totalCharacterCount = 0
    var nonWhitespaceCharacterCount = 0
    var cjkCharacterCount = 0
    var westernWordCount = 0
    var formulaCount = 0
    var codeLineCount = 0
    var paragraphCount = 0
    var blockType = "paragraph"
    var line = 1
    var column = 1
}

/// 编辑器宿主会话：对应 C# EditorHostController + 文档管理。
/// - 作为 WKScriptMessageHandler 接收编辑器发来的消息（ready/snapshot/dirtyChanged...）
/// - 通过 evaluateJavaScript 向编辑器发送宿主消息（applyStyles/loadDocument/command...）
final class EditorSession: NSObject, WKScriptMessageHandler, WKNavigationDelegate {
    static func cjkLanguageScript(for tag: CJKLanguageTag) -> String {
        let value = tag.rawValue
        return "document.documentElement.setAttribute('lang','\(value)');document.documentElement.style.setProperty('--ml-cjk-lang','\(value)');"
    }
    // MARK: 可观察状态（AppKit 通过 onStateChanged 刷新 UI）

    var statusText = L10n.t("就绪") {
        didSet { notify() }
    }
    private(set) var documentStatistics = DocumentStatistics() {
        didSet { notify() }
    }
    /// 文档当前是否有内容；空文档没有可复制的内容。
    var hasContent: Bool { documentStatistics.characterCount > 0 }
    /// 当前文档的换行风格（新文档使用设置中的 newLineStyle）。
    var documentNewLine = "LF" {
        didSet { notify() }
    }
    var documentEncoding = DocumentEncodingPolicy.utf8.rawValue {
        didSet { notify() }
    }
    private(set) var isDirty = false {
        didSet { notify() }
    }
    private(set) var documentURL: URL? {
        didSet { notify() }
    }
    private(set) var zoomPercent = 100 {
        didSet { notify() }
    }
    weak var windowSession: WindowSession?

    private(set) var styles: [StyleDefinition] = []
    private(set) var colorThemes: [ColorThemeInfo] = []
    private(set) var currentStyleId = "serif" {
        didSet { NotificationCenter.default.post(name: .themeSettingsDidChange, object: self) }
    }
    private(set) var currentThemeId: String? {
        didSet { NotificationCenter.default.post(name: .themeSettingsDidChange, object: self) }
    }
    private(set) var isSourceMode = false
    private(set) var isPlainText = false
    private(set) var hasSelection = false
    private(set) var visualSelectionFrom: Int?
    private(set) var visualSelectionTo: Int?
    private(set) var sourceSelectionFrom: Int?
    private(set) var sourceSelectionTo: Int?
    private(set) var scrollTop: Double = 0
    private(set) var readingAnchor: ReadingAnchor?
    private(set) var mathInline = false
    private(set) var mathBlock = false
    private(set) var mathLatex: String?
    private(set) var mathNumber: String?
    private(set) var isEditorFocusMode = false
    private(set) var isTypewriterMode = false
    private(set) var caption: String?
    private(set) var footnoteDefinitionLabel: String?
    private(set) var codeBlock = false
    private(set) var codeBlockLanguage: String?
    private(set) var codeBlockText: String?
    private(set) var frontMatterActive = false
    private(set) var expandedSourceActive = false
    private(set) var selectionScope: String?
    private(set) var linkHref: String?
    private(set) var footnoteReferenceLabel: String?
    private(set) var mermaidSelected = false
    private(set) var mermaidRendered = false
    private(set) var mermaidSource: String?
    private(set) var mermaidCount = 0
    private(set) var imageSelected = false
    private(set) var imageSource: String?
    private(set) var inTable = false
    private var newDocumentKind: NewDocumentKind = .markdown

    var documentKind: NewDocumentKind {
        newDocumentKind
    }
    private(set) var canUndo = false
    private(set) var canRedo = false
    private(set) var canStartFormatPainter = false
    private(set) var isFormatPainterArmed = false
    private(set) var headingLevel: Int?
    private(set) var isReadOnly = false
    /// File permissions / explicit Open Read Only cannot be undone by View.
    private(set) var isReadOnlyLocked = false
    private var hasUnsavedMetadataChanges = false
    private var fileOperationEpoch = UUID()
    private(set) var editorActions: [String: EditorActionState] = [:]
    private(set) var editorSemanticContext: EditorSemanticContext = .ordinaryBlock
    /// 当前右键菜单会话；由原生菜单跟踪循环统一协调浮动快捷条的预览与关闭。
    var activeNativeFormatMenuSession: NativeFormatMenuSession?

    /// 只读文档（如更新内容）下应禁用/拦截的菜单命令。
    static let readOnlyBlockedCommands: Set<String> = Set([
        "save", "undo", "redo", "cut", "paste", "pastePlainText", "replace",
        "replaceOne", "replaceAll", "pasteText", "deleteSelection",
        "setParagraph", "setHeading1", "setHeading2", "setHeading3",
        "setHeading4", "setHeading5", "setHeading6",
        "promoteHeading", "demoteHeading",
        "toggleBold", "toggleItalic", "toggleUnderline", "toggleStrike", "toggleCode", "toggleHighlight",
        "toggleBlockquote", "toggleCodeBlock", "toggleBulletList", "toggleOrderedList", "toggleTaskList",
        "indentListItem", "outdentListItem",
        "insertLink", "insertImage", "insertImageFromUrl", "insertHorizontalRule",
        "insertTable", "insertLineBefore", "insertLineAfter",
        "addRowBefore", "addRowAfter", "deleteRow",
        "addColumnBefore", "addColumnAfter", "deleteColumn", "deleteTable",
        "fitTableContents", "distributeTableColumns", "resetTableWidths",
        "alignTableLeft", "alignTableCenter", "alignTableRight",
        "rotateImage", "resizeImage", "resizeImage100", "resizeImage75", "resizeImage90", "resizeImage50",
        "changeImage", "clearFormat",
        "formatPainter", "formatPainterArm", "formatPainterApply",
        "formatCodeBlock",
        "normalizeInlineCode",
        "insertMathInline", "insertMathBlock", "editMath", "setMathNumber", "convertMath", "deleteMath", "exitCode",
        "insertAlertNote", "insertAlertTip", "insertAlertImportant",
        "insertAlertWarning", "insertAlertCaution", "showFrontMatter",
        "insertMermaid", "editMermaid", "deleteMermaid", "setCodeBlockLanguage", "setCodeBlockLanguageAt", "insertCodeBlockWithLanguage", "declareCodeLanguage",
        "editTableCaption", "editImageCaption", "insertFootnote", "resetFootnoteLabel",
        "clearFootnoteReferences", "deleteFootnote", "deleteFootnoteReference", "removeLink", "cancelAlert",
    ]).union(EditorPastePolicy.modifyingCommands)

    /// 切换当前标签页的只读模式。脏文档先复用统一的保存/放弃处置流程；
    /// 权限只读的磁盘文件不能仅靠菜单恢复可写。
    func toggleReadOnlyMode() {
        guard isReady, webView != nil else { return }
        let fileURLIsWritable = documentURL.map { url in
            FileManager.default.isWritableFile(atPath: url.path)
        } ?? true

        switch ReadOnlyModePolicy.action(
            currentReadOnly: isReadOnly,
            isDirty: isDirty,
            fileURLIsWritable: fileURLIsWritable && !isReadOnlyLocked
        ) {
        case .blockedFileNotWritable:
            statusText = L10n.t("文件系统权限为只读")
            return
        case .resolveUnsavedChanges:
            requestDisposition(for: .replaceDocument) { [weak self] result in
                guard result == .proceed, let self else { return }
                self.applyReadOnlyMode(true)
            }
        case .toggle:
            applyReadOnlyMode(!isReadOnly)
        }
    }

    private func applyReadOnlyMode(_ enabled: Bool) {
        execute("setReadOnly", text: enabled ? "1" : "0")
        isReadOnly = enabled
        statusText = L10n.t(enabled ? "只读模式已开启" : "只读模式已关闭")
        NativeMenuBuilder.refreshIfNeeded()
    }

    /// Called only after the host confirms conversion of an existing tab.
    /// No reload/disposition: its buffer, selection and dirty baseline survive.
    func enterExplicitReadOnlyMode() {
        isReadOnlyLocked = true
        applyReadOnlyMode(true)
    }

    // 工作区 / 大纲
    /// 窗口共享工作区（构造时注入；缺省自建，等价旧行为）。
    let workspace: WorkspaceContext
    var workspaceRoot: String? { workspace.root }
    var workspaceTree: [WorkspaceEntry] { workspace.tree }
    var workspaceDocuments: [WorkspaceEntry] { workspace.documents }
    var workspaceListMode: Bool {
        get { workspace.listMode }
        set { workspace.listMode = newValue }
    }
    var workspaceSortOrder: WorkspaceSortOrder {
        get { workspace.sortOrder }
        set { workspace.sortOrder = newValue }
    }
    var onWorkspaceChanged: (() -> Void)? {
        get { workspace.onChanged }
        set { workspace.onChanged = newValue }
    }
    var onWorkspaceEntryCreated: ((URL) -> Void)? {
        get { workspace.onEntryCreated }
        set { workspace.onEntryCreated = newValue }
    }

    private(set) var outlineHeadings: [OutlineHeading] = []
    private(set) var activeOutlinePosition: Int?
    var onOutlineChanged: (() -> Void)?
    var onOutlineSelectionChanged: (() -> Void)?
    var onThemeChanged: (() -> Void)?
    var onStylesReady: (() -> Void)?
    var onExportComplete: ((Bool) -> Void)?
    var onViewStateChanged: (() -> Void)?
    var onRecoveryWriteFailure: (() -> Void)?
    var onRecoveryWriteSuccess: (() -> Void)?
    var exportLeaseProvider: (() -> ExportSessionLease?)?

    // 视图状态（对应 Windows 视图菜单）
    var sidebarVisible = true
    var sidebarTabIndex = 0
    var outlineDetached = false
    var statusBarVisible = true

    /// UI 状态变化回调（主线程）
    var onStateChanged: (() -> Void)?
    /// 选区变化只同步轻量标签状态，不触发窗口/标签栏完整刷新。
    var onSelectionStateChanged: (() -> Void)?
    var snapshotModePath: String?

    weak var webView: WKWebView? {
        didSet {
            if oldValue !== webView { cancelPendingPasteCommands() }
        }
    }

    init(workspace: WorkspaceContext = WorkspaceContext()) {
        self.workspace = workspace
        super.init()
        // 主题设置是原生窗口，可能早于 WKWebView 的 ready 消息打开。
        // 在会话创建时先装载目录，使首次打开即可获得完整主题和排版列表。
        reloadStyleCatalog()
    }

    private var loadedTableLayoutDocumentID: String?
    private var pendingTableLayoutCleanupDocumentID: String?
    private var documentId = UUID().uuidString.lowercased()
    private var startupRecoveryNotice: (documentID: String, text: String)?
    private var revision: Int64 = 0
    private var fileMonitorSource: DispatchSourceFileSystemObject?
    private var monitoredFileDescriptor: Int32 = -1
    private var externalWatchGeneration = ExternalDocumentWatchGeneration()
    private let externalChangeTracker = ExternalDocumentChangeTracker()
    private var isPresentingExternalChange = false

    // 均匀 10% 步进（Windows 为 [50,75,90,100,110,125,150,175,200]，100→125→150 跨度 25% 偏大）
    // 缩放档位表（菜单/状态栏/吸附/步进单一来源，与 Windows ZoomPercentOptions 对齐）。
    static let zoomOptions = [50, 75, 90, 100, 110, 125, 150, 175, 200]
    /// WebKit 的捏合倍率以本次手势开始时的排版缩放为基准。
    private var pinchStartZoom: Int?
    /// Ctrl+滚轮设备的连续缩放值，手势结束（去抖）后写回设置。
    private var continuousZoom: Double = 100
    private var pinchPersistTimer: Timer?
    /// ⌘+滚轮：小 delta 事件累积到阈值（12）跳一档（一次滚轮格 ≈ 一档）。
    private var wheelZoomAccumulator: Double = 0
    /// 最近一次缩放手势中的屏幕指针位置；由 WebView 的 wheel 事件提供。
    private var pendingZoomAnchorPoint: (x: Double, y: Double)?
    /// 下次视觉变量更新是否应使用鼠标指针作为锚点（菜单/快捷键也使用前端记录的最近位置）。
    private var preservePointerAnchorForNextVisualUpdate = false
    private var recoveryTimer: Timer?

    private let snapshotRequests = SnapshotRequestQueue()
    private let writeCoordinator = SerialWriteCoordinator()
    var pendingExport = false
    var pendingSelectionExport: ((Result<EditorSelectionExport, Error>) -> Void)?
    private var mermaidExportRequests: [String: (MermaidExportIdentity, (Result<MermaidImageExportPayload, Error>) -> Void)] = [:]
    var pendingPasteCommands: [String: PendingPasteCommand] = [:]
    private var pendingCommandResults: [String: (Bool) -> Void] = [:]
    var pendingExportContext: ExportContext?
    /// 导出预览：请求时捕获文档 URL，避免异步返回前切换标签改变图片解析基准。
    var pendingExportHTMLRequest: PendingExportHTMLRequest?
    /// 导出预览对话框（需要强引用，否则创建后立即释放）。
    var exportController: ExportWindowController?
    /// 导出/打印互斥标志（internal：由 EditorSession+Export.swift 读写）；
    /// 流程（含打印面板）结束前忽略新的触发。
    var isExportingOrPrinting = false
    /// 无头打印（--print-pdf 自动化）：非 nil 时 PDF 直接保存到该路径，不弹系统打印面板。
    var headlessPrintURL: URL?
    private var didLoadInitialDocument = false
    private var didRunInitialLoad = false
    private var isWaitingForStylesAcknowledgement = false
    private var isRestartingEditor = false
    private var pendingInitialOpenPath: String?
    private var useStartupAction = false
    private let documentDisposition = DocumentDispositionCoordinator()
    private(set) var isReady = false
    /// 外部修改提示被用户忽略后保留标记，直到重新加载或自写完成。
    private(set) var hasPendingExternalChange = false {
        didSet {
            guard oldValue != hasPendingExternalChange else { return }
            notify()
        }
    }

    var windowTitle: String {
        DocumentWindowTitle.format(
            fileName: documentURL?.lastPathComponent,
            isDirty: isDirty,
            untitledLabel: L10n.t("未命名"),
            modifiedLabel: L10n.t("已修改")
        )
    }

    /// 供窗口会话同步标签模型使用的当前修订号。
    var currentRevision: Int64 { revision }

    var currentDocumentIdentifier: String { documentId }
    var pendingInitialDocumentPath: String? { pendingInitialOpenPath }
    var isDocumentDispositionInProgress: Bool { documentDisposition.isInProgress }
    private(set) var dispositionRequestCount = 0
    private var pendingInitialPreparedDocument: PreparedDocument?
    private var pendingInitialSelection: PendingDocumentSelection?
    private var pendingInitialDetachedDocument: RestartDocument?
    var pendingBufferMarkdown: String? {
        pendingInitialDetachedDocument?.markdown ?? pendingInitialPreparedDocument?.markdown ?? pendingRestartDocument?.markdown
    }
    var pendingRestoreScrollTop: Double?
    var pendingRestoreReadingAnchor: ReadingAnchor?
    private struct RestartDocument {
        let markdown: String
        let fileURL: URL?
        let readOnly: Bool
        let encoding: String?
        let kind: NewDocumentKind?
        let initialDirty: Bool
        var readOnlyLocked: Bool? = nil
        var newLine: String? = nil
    }
    private var pendingRestartDocument: RestartDocument?

    private func notify() {
        DispatchQueue.main.async { [weak self] in
            self?.onStateChanged?()
        }
    }

    // MARK: - 初始化

    /// 是否已挂载过样式目录。首次挂载用目录默认值初始化当前选择；之后重新挂载
    /// （偏好变更、导入主题）保留仍然有效的选择。
    private var hasAttachedStyleCatalog = false

    func attachStyleManager(_ manager: StyleManager?) {
        guard let manager else { return }
        let isFirstAttach = !hasAttachedStyleCatalog
        hasAttachedStyleCatalog = true
        styles = manager.styles
        colorThemes = manager.colorThemes
        guard !isFirstAttach else {
            currentStyleId = manager.defaultStyleId
            currentThemeId = manager.defaultThemeId
            return
        }
        // 不能先重置成默认值再由调用方恢复：currentThemeId / currentStyleId 的 didSet
        // 同步通知观察者（主题设置窗口），中间那一拍的默认主题会被当成当前主题，
        // 列表随之滚走（点选主题后点击行“瞬移”到可视区边缘）。
        if !styles.contains(where: { $0.id == currentStyleId }) {
            currentStyleId = manager.defaultStyleId
        }
        if let themeID = currentThemeId, !colorThemes.contains(where: { $0.id == themeID }) {
            currentThemeId = manager.defaultThemeId
        }
    }

    // MARK: - WKScriptMessageHandler（编辑器 -> 宿主）

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.name == "markleaf" else { return }
        guard let body = message.body as? [String: Any] else { return }
        DispatchQueue.main.async { [weak self] in
            self?.handleEditorMessage(body)
        }
    }

    func handleEditorMessage(_ message: [String: Any]) {
        guard let type = message["type"] as? String else { return }
        if type == "mermaidImageExport" {
            guard let requestID = message["requestId"] as? String,
                  let (identity, completion) = mermaidExportRequests.removeValue(forKey: requestID) else { return }
            guard identity.matches(requestID: requestID, documentID: message["documentId"] as? String,
                revision: (message["revision"] as? NSNumber)?.int64Value,
                currentDocumentID: documentId, currentRevision: revision) else {
                completion(.failure(CocoaError(.userCancelled))); return
            }
            completion(Result { try MermaidImageExportPayload.decode(message["payload"] as? [String: Any] ?? [:]) })
            return
        }
        // 只有本会话尚在等待的粘贴回执才能更新状态或修订号。
        if type == "commandResult" {
            if handlePasteResult(message) { return }
            if let requestID = message["requestId"] as? String,
               let completion = pendingCommandResults.removeValue(forKey: requestID) {
                let payload = message["payload"] as? [String: Any]
                completion(payload?["success"] as? Bool ?? false)
                return
            }
            return
        }
        let payload = message["payload"] as? [String: Any]
        let messageRevision: Int64?
        if let value = message["revision"] as? NSNumber {
            messageRevision = value.int64Value
        } else if let value = message["revision"] as? Int64 {
            messageRevision = value
        } else if let value = message["revision"] as? Int {
            messageRevision = Int64(value)
        } else {
            messageRevision = nil
        }
        if let messageRevision {
            revision = max(revision, messageRevision)
        }

        switch type {
        case "ready":
            AppLog.info("编辑器就绪 (protocol v1)")
            isReady = true
            #if DEBUG
            startMathDisplayDiagnostics()
            #endif
            // applyStyles 经 postMessage 异步派发；揭示必须等前端确认 CSS 已落地。
            isWaitingForStylesAcknowledgement = true
            applyStyles()
            // 揭示前同步打好主题底色；applySystemAppearance 里的调用是异步的，
            // 不能覆盖 ready → reveal 之间的首帧。
            applyScrollbarAppearance(dark: currentThemeIsDark)
            // 「显示段落块句柄」也必须在揭示前生效：前端默认可见，若等到
            // documentLoaded 才下发，ready → documentLoaded 之间鼠标悬停会让
            // 操作柄闪一下（对齐 Windows 在 Ready 阶段下发的时序）。
            applyBlockHandleVisibility(SettingsService.shared.settings.showParagraphBlockHandle)
            // 「显示代码高亮」同理：关闭时若晚下发，首帧会先渲染高亮再褪掉。
            setCodeHighlightVisible(SettingsService.shared.settings.showCodeHighlight)
            if !didLoadInitialDocument {
                didLoadInitialDocument = true
                loadInitialDocument()
            } else if let restart = pendingRestartDocument {
                pendingRestartDocument = nil
                loadDocument(
                    markdown: restart.markdown,
                    fileURL: restart.fileURL,
                    readOnly: restart.readOnly,
                    readOnlyLocked: restart.readOnlyLocked,
                    encoding: restart.encoding,
                    documentKind: restart.kind,
                    initialDirty: restart.initialDirty
                )
                statusText = L10n.t("编辑器已重启")
            }

        case "stylesApplied":
            guard isWaitingForStylesAcknowledgement else { break }
            isWaitingForStylesAcknowledgement = false
            // Do not reveal here. A blank document can acknowledge styles before
            // its ProseMirror document commit; revealing at this boundary leaves a
            // one-frame window where WebKit can present an unprepared surface.

        case "documentLoaded":
            loadedTableLayoutDocumentID = documentId
            if let cleanupID = pendingTableLayoutCleanupDocumentID {
                pendingTableLayoutCleanupDocumentID = nil
                clearTableLayouts(forDocumentID: cleanupID)
            }
            AppLog.info("文档加载完成")
            statusText = L10n.t("已加载")
            applyPostLoadSettings()
            if let scrollTop = pendingRestoreScrollTop {
                pendingRestoreScrollTop = nil
                DispatchQueue.main.async { [weak self] in
                    self?.sendRestoreViewport(scrollTop: scrollTop, selectionFrom: nil, selectionTo: nil)
                }
            }
            if let readingAnchor = pendingRestoreReadingAnchor {
                pendingRestoreReadingAnchor = nil
                DispatchQueue.main.async { [weak self] in
                    self?.send("restoreViewport", payload: ["readingAnchor": readingAnchor.jsonValue])
                }
            }
            if let query = pendingWorkspaceSearchQuery {
                pendingWorkspaceSearchQuery = nil
                DispatchQueue.main.async { [weak self] in
                    self?.showFind()
                    self?.execute("findText", text: "\(query)\t0\t0")
                }
            }
            if let notice = startupRecoveryNotice(for: message) {
                statusText = notice
            }
            isRestartingEditor = false
            (webView?.superview as? EditorWebContainerView)?.revealEditorAfterScreenUpdate()

        case "snapshot":
            let markdown = payload?["markdown"] as? String ?? ""
            let snapshot = EditorSnapshot(
                markdown: markdown,
                revision: messageRevision ?? revision,
                scrollTop: EditorScrollSnapshotPolicy.restoreValue(rawValue: payload?["scrollTop"]),
                readingAnchor: ReadingAnchor.from(json: payload?["readingAnchor"])
            )
            scrollTop = snapshot.scrollTop
            readingAnchor = snapshot.readingAnchor
            if snapshotRequests.completeNext(.success(snapshot)) {
                send("requestSnapshot")
            }

        case "dirtyChanged":
            let dirty = payload?["dirty"] as? Bool ?? false
            isDirty = dirty || hasUnsavedMetadataChanges
            if dirty {
                clearStartupRecoveryNotice(for: message)
                statusText = L10n.t("已修改")
            } else if startupRecoveryNotice(for: message) == nil {
                statusText = L10n.t("已保存")
            }

        case "editorStatusChanged":
            if startupRecoveryNotice(for: message) == nil {
                updateStatus(from: payload)
            }

        case "commandStateChanged":
            editorActions = EditorActionState.decode(payload?["actions"])
            editorSemanticContext = EditorSemanticContext(rawValue: payload?["semanticContext"] as? String ?? "") ?? .ordinaryBlock
            let decoded = EditorCommandStatePayload.decode(payload)
            isSourceMode = decoded.sourceMode
            hasSelection = payload?["hasSelection"] as? Bool ?? false
            imageSelected = payload?["imageSelected"] as? Bool ?? false
            inTable = payload?["inTable"] as? Bool ?? false
            mathInline = payload?["mathInline"] as? Bool ?? false
            mathBlock = payload?["mathBlock"] as? Bool ?? false
            mathLatex = payload?["mathLatex"] as? String
            mathNumber = payload?["mathNumber"] as? String
            caption = payload?["caption"] as? String
            imageSource = payload?["imageSource"] as? String
            footnoteDefinitionLabel = payload?["footnoteDefinitionLabel"] as? String
            codeBlock = decoded.codeBlock
            codeBlockLanguage = decoded.codeBlockLanguage
            codeBlockText = decoded.codeBlockText
            frontMatterActive = decoded.frontMatter
            expandedSourceActive = decoded.expandedSource
            selectionScope = decoded.selectionScope
            linkHref = decoded.linkHref
            footnoteReferenceLabel = decoded.footnoteReferenceLabel
            mermaidSelected = decoded.mermaidSelected
            mermaidRendered = payload?["mermaidRendered"] as? Bool ?? false
            mermaidSource = decoded.mermaidSource
            mermaidCount = decoded.mermaidCount
            isReadOnly = decoded.readOnly
            canUndo = (payload?["canUndo"] as? Bool ?? false) && !isReadOnly
            canRedo = (payload?["canRedo"] as? Bool ?? false) && !isReadOnly
            canStartFormatPainter = (payload?["canStartFormatPainter"] as? Bool ?? false) && !isReadOnly
            isFormatPainterArmed = (payload?["formatPainterArmed"] as? Bool ?? false) && !isReadOnly
            headingLevel = payload?["headingLevel"] as? Int
            notify()

        case "outlineChanged":
            let headings = (payload?["headings"] as? [[String: Any]]) ?? []
            outlineHeadings = headings.compactMap { dict -> OutlineHeading? in
                guard let level = dict["level"] as? Int,
                      let text = dict["text"] as? String,
                      let position = dict["position"] as? Int else { return nil }
                return OutlineHeading(level: level, text: text, position: position)
            }
            if startupRecoveryNotice(for: message) == nil {
                let outlineStatus = L10n.f("大纲 %d 项", outlineHeadings.count)
                if StatusBarStatusUpdatePolicy.shouldReplace(current: statusText, incoming: outlineStatus) {
                    statusText = outlineStatus
                }
            }
            onOutlineChanged?()

        case "openLink":
            guard let urlString = payload?["url"] as? String else { break }
            if let url = URL(string: urlString), let scheme = url.scheme?.lowercased(),
               ["http", "https", "mailto"].contains(scheme) {
                NSWorkspace.shared.open(url)
            } else if let localPath = LocalLinkPolicy.resolve(urlString, documentPath: documentURL?.path),
                      LocalLinkPolicy.isOpenableItem(localPath) {
                NSWorkspace.shared.open(URL(fileURLWithPath: localPath))
            }

        case "requestSave":
            saveDocument()

        case "exportContent":
            let html = payload?["html"] as? String ?? ""
            pendingExport = false
            handleExportedContent(html)

        case "typographyTrace", "typographyProjectionChanged":
            if ProcessInfo.processInfo.environment["MARKLEAF_TYPOGRAPHY_TRACE"] == "1",
               let payload, let data = try? JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys]),
               let detail = String(data: data, encoding: .utf8) {
                AppLog.info("TypographyTrace \(type): \(detail)")
            }

        case "error":
            let detail = payload?["message"] as? String ?? L10n.t("未知错误")
            AppLog.warning("编辑器前端错误: \(detail)")
            statusText = L10n.t("前端错误")

        case "selectionExport":
            handleSelectionExport(payload)

        case "outlineSelectionChanged":
            if let position = payload?["position"] as? Int {
                activeOutlinePosition = position
            } else {
                activeOutlinePosition = nil
            }
            onOutlineSelectionChanged?()

        case "contextMenuRequested":
            if let payload, let x = payload["clientX"] as? Double, let y = payload["clientY"] as? Double {
                let requestedDocument = documentId
                // NSMenu.popUp 是同步跟踪循环。不能在 WebKit 消息回调或主队列
                // block 内进入它，否则菜单悬停期间的 WebKit 消息可能一直排队到
                // 菜单关闭。让当前桥接回调返回，在默认 RunLoop 中单独开启菜单。
                RunLoop.main.perform(inModes: [.default]) { [weak self] in
                    guard let self, self.documentId == requestedDocument,
                          self.webView?.window?.isVisible == true else { return }
                    self.showEditorContextMenu(
                        clientX: x,
                        clientY: y,
                        canStartFormatPainter: payload["canStartFormatPainter"] as? Bool,
                        formatPainterArmed: payload["formatPainterArmed"] as? Bool
                    )
                }
            }

        case "blockMenuRequested":
            if let payload,
               let x = payload["clientX"] as? Double,
               let y = payload["clientY"] as? Double,
               let position = payload["position"] as? Int {
                showBlockMenu(clientX: x, clientY: y, position: position)
            }

        case "codeBlockLanguageRequested":
            if let payload,
               let position = payload["position"] as? Int,
               let language = payload["language"] as? String {
                showCodeBlockLanguagePicker(initialLanguage: language) { [weak self] selected in
                    guard let self, let selected else { return }
                    self.setCodeBlockLanguageAt(position: position, language: selected)
                }
            }

        case "copyCodeBlockRequested":
            if let text = payload?["text"] as? String {
                copyCodeBlockText(text)
            }

        case "codeFormatRequested":
            guard let payload,
                  let code = payload["code"] as? String,
                  let language = payload["language"] as? String else { break }
            let selectionStartLine = payload["selectionStartLine"] as? Int
            let selectionEndLine = payload["selectionEndLine"] as? Int
            let selectionLineRange: ClosedRange<Int>?
            if let selectionStartLine, let selectionEndLine,
               selectionStartLine >= 1, selectionEndLine >= selectionStartLine {
                selectionLineRange = selectionStartLine...selectionEndLine
            } else {
                selectionLineRange = nil
            }
            let formatterRequestId = message["requestId"] as? String
            statusText = L10n.t("正在格式化代码…")
            ExternalCodeFormatterService.shared.format(
                ExternalCodeFormatterRequest(
                    code: code,
                    language: language,
                    selectionLineRange: selectionLineRange
                )
            ) { [weak self] outcome in
                DispatchQueue.main.async {
                    guard let self else { return }
                    let result: [String: Any]
                    switch outcome {
                    case .formatted(let formatted):
                        result = ["status": "formatted", "code": formatted]
                        self.statusText = L10n.t("已格式化")
                    case .unchanged:
                        result = ["status": "unchanged"]
                        self.statusText = L10n.t("代码格式已是最新")
                    case .failed(let message):
                        result = ["status": "failed", "message": message]
                        self.statusText = L10n.t("格式化失败")
                    }
                    self.send("codeFormatResult", payload: result, requestId: formatterRequestId)
                }
            }

        case "pasteImage":
            pasteFromClipboard()

        #if DEBUG
        case "debugLog":
            if let text = payload?["text"] as? String {
                AppLog.info("FE \(text)")
            }
        #endif

        case "zoomWheel":
            handleZoomWheel(
                deltaY: payload?["deltaY"] as? Double ?? 0,
                source: payload?["source"] as? String ?? "pinch",
                clientX: payload?["clientX"] as? Double,
                clientY: payload?["clientY"] as? Double
            )

        case "pinchZoom":
            guard message["documentId"] as? String == documentId, let payload else { break }
            handlePinchZoom(payload)

        case "unsafeEmphasisRequested":
            guard let requestID = message["requestId"] as? String, !requestID.isEmpty else { break }
            let prompt = UnsafeEmphasisPolicy.prompt(for: payload?["kind"] as? String ?? "bold")
            let settings = SettingsService.shared.settings
            let action: UnsafeEmphasisAction
            if let saved = UnsafeEmphasisPolicy.savedAction(
                value: settings.unsafeEmphasisAction,
                suppressPrompt: settings.suppressUnsafeEmphasisPrompt
            ) {
                action = saved
            } else {
                let result = UnsafeEmphasisDialog.resolve(prompt: prompt)
                action = result.action
                if result.suppressPrompt {
                    SettingsService.shared.update {
                        $0.suppressUnsafeEmphasisPrompt = true
                        $0.unsafeEmphasisAction = result.action.rawValue
                    }
                }
            }
            let response = UnsafeEmphasisPolicy.response(requestID: requestID, action: action)
            send(
                "unsafeEmphasisResponse",
                payload: ["action": response.action.rawValue],
                requestId: response.requestID
            )

        case "footnoteDefinitionMissing":
            presentFootnoteDefinitionMissingAlert()

        case "footnoteReferenceMissing":
            presentFootnoteReferenceMissingAlert()

        case "mermaidEditRequested":
            execute("editMermaid")

        case "findResult":
            if let payload, let current = payload["current"] as? Int, let total = payload["total"] as? Int {
                AppLog.info("findResult: current=\(current) total=\(total)")
                onFindResult?(current, total)
            }

        case "selectionChanged":
            guard let from = payload?["from"] as? Int, let to = payload?["to"] as? Int else { break }
            let isSourceMode = payload?["sourceMode"] as? Bool == true
            let oldFrom = isSourceMode ? sourceSelectionFrom : visualSelectionFrom
            let oldTo = isSourceMode ? sourceSelectionTo : visualSelectionTo
            if oldFrom == from && oldTo == to { break }
            if isSourceMode {
                sourceSelectionFrom = from
                sourceSelectionTo = to
            } else {
                visualSelectionFrom = from
                visualSelectionTo = to
            }
            onSelectionStateChanged?()

        case "dropFiles", "commandResult":
            break

        default:
            AppLog.warning("未识别消息类型: \(type)")
        }
    }

    private func updateStatus(from payload: [String: Any]?) {
        guard let payload else { return }
        documentStatistics = DocumentStatistics(
            characterCount: payload["characterCount"] as? Int ?? 0,
            selectedCharacterCount: payload["selectedCharacterCount"] as? Int ?? 0,
            totalCharacterCount: payload["totalCharacterCount"] as? Int ?? 0,
            nonWhitespaceCharacterCount: payload["nonWhitespaceCharacterCount"] as? Int ?? 0,
            cjkCharacterCount: payload["cjkCharacterCount"] as? Int ?? 0,
            westernWordCount: payload["westernWordCount"] as? Int ?? 0,
            formulaCount: payload["formulaCount"] as? Int ?? 0,
            codeLineCount: payload["codeLineCount"] as? Int ?? 0,
            paragraphCount: payload["paragraphCount"] as? Int ?? 0,
            blockType: payload["blockType"] as? String ?? "paragraph",
            line: payload["line"] as? Int ?? 1,
            column: payload["column"] as? Int ?? 1
        )
    }

    func preserveStartupRecoveryNoticeForCurrentDocumentLoad(_ text: String) {
        startupRecoveryNotice = (documentId, text)
    }

    private func startupRecoveryNotice(for message: [String: Any]) -> String? {
        guard let notice = startupRecoveryNotice,
              message["documentId"] as? String == notice.documentID else { return nil }
        return notice.text
    }

    private func clearStartupRecoveryNotice(for message: [String: Any]) {
        guard startupRecoveryNotice(for: message) != nil else { return }
        startupRecoveryNotice = nil
    }

    static func blockTypeDisplayName(_ blockType: String) -> String {
        switch blockType {
        case "paragraph": return L10n.t("正文")
        case "heading1": return L10n.t("标题 1")
        case "heading2": return L10n.t("标题 2")
        case "heading3": return L10n.t("标题 3")
        case "heading4": return L10n.t("标题 4")
        case "heading5": return L10n.t("标题 5")
        case "heading6": return L10n.t("标题 6")
        case "blockquote": return L10n.t("引用")
        case "codeBlock": return L10n.t("代码块")
        case "bulletList": return L10n.t("无序列表")
        case "orderedList": return L10n.t("有序列表")
        case "taskList": return L10n.t("任务列表")
        case "table": return L10n.t("表格")
        case "image": return L10n.t("图片")
        case "footnoteDefinition": return L10n.t("脚注")
        default: return blockType
        }
    }

    // MARK: - 宿主 -> 编辑器

    func requestMermaidImageExport(format: String, completion: @escaping (Result<MermaidImageExportPayload, Error>) -> Void) {
        guard isReady, ["png", "svg"].contains(format) else { completion(.failure(CocoaError(.fileReadCorruptFile))); return }
        let requestID = UUID().uuidString
        let identity = MermaidExportIdentity(requestID: requestID, documentID: documentId, revision: revision)
        mermaidExportRequests[requestID] = (identity, completion)
        send("command", payload: ["command": "exportMermaidImage", "text": format], requestId: requestID, onFailure: { [weak self] in
            self?.mermaidExportRequests.removeValue(forKey: requestID)?.1(.failure(CocoaError(.fileReadUnknown)))
        })
        DispatchQueue.main.asyncAfter(deadline: .now() + 30) { [weak self] in
            self?.mermaidExportRequests.removeValue(forKey: requestID)?.1(.failure(URLError(.timedOut)))
        }
    }

    private func send(_ type: String, payload: [String: Any]? = nil, requestId: String? = nil,
                      onFailure: (() -> Void)? = nil) {
        guard let webView else { onFailure?(); return }
        var dict: [String: Any] = [
            "protocolVersion": 1,
            "type": type,
            "documentId": documentId,
            "revision": revision,
        ]
        if let payload {
            dict["payload"] = payload
        }
        if let requestId {
            dict["requestId"] = requestId
        }
        guard let jsonData = try? JSONSerialization.data(withJSONObject: dict),
              let json = String(data: jsonData, encoding: .utf8) else {
            AppLog.error("消息序列化失败: \(type)")
            onFailure?()
            return
        }
        // 用数组包裹字符串得到转义后的 JS 字符串字面量（裸 String 不能作为
        // NSJSONSerialization 顶层类型，会抛 ObjC 异常）。
        guard let literalData = try? JSONSerialization.data(withJSONObject: [json]),
              var literal = String(data: literalData, encoding: .utf8) else {
            AppLog.error("消息字面量序列化失败: \(type)")
            onFailure?()
            return
        }
        literal.removeFirst() // [" 
        literal.removeLast()  // "]
        let script = "window.postMessage(JSON.parse(\(literal)), '*')"
        webView.evaluateJavaScript(script) { _, error in
            if let error {
                AppLog.warning("发送 \(type) 失败: \(error.localizedDescription)")
                onFailure?()
            }
        }
    }

    /// 样式目录：内置 + 用户主题目录（后者覆盖前者）。
    private var styleDirectories: [URL] {
        var dirs: [URL] = []
        if let builtIn = ResourceLocator.stylesDirectory { dirs.append(builtIn) }
        if let user = ResourceLocator.userThemesDirectory { dirs.append(user) }
        return dirs
    }

    /// 从磁盘刷新原生可见的样式目录，并恢复设置中的当前选择。
    /// Web 编辑器就绪前也可调用；这里只更新会话状态，不发送桥接消息。
    @discardableResult
    private func reloadStyleCatalog() -> StyleManager? {
        guard !styleDirectories.isEmpty else {
            AppLog.error("样式资源缺失，跳过样式目录加载")
            return nil
        }
        let manager = StyleManager(directories: styleDirectories)
        attachStyleManager(manager)
        guard let manager else { return nil }

        let saved = SettingsService.shared.settings
        if styles.contains(where: { $0.id == saved.markdownStyle }) {
            currentStyleId = saved.markdownStyle
        }
        if !saved.followSystemTheme,
           colorThemes.contains(where: { $0.id == saved.colorTheme }) {
            currentThemeId = saved.colorTheme
        } else {
            let dark = NSApp?.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            currentThemeId = manager.defaultThemeID(
                forDark: dark,
                preferredLight: saved.defaultLightThemeID,
                preferredDark: saved.defaultDarkThemeID
            ) ?? manager.defaultThemeId
        }
        return manager
    }

    func applyStyles() {
        guard let manager = reloadStyleCatalog() else { return }

        var payload = manager.applyStylesPayload()
        let saved = SettingsService.shared.settings

        // 应用已保存的颜色主题；开启「与操作系统同步」时改用系统外观对应的默认主题
        if !saved.followSystemTheme, let theme = colorThemes.first(where: { $0.id == saved.colorTheme }) {
            payload["colorThemeCss"] = theme.css
            currentThemeId = theme.id
            applySystemAppearance(for: theme)
        } else {
            let dark = NSApp.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            let id = manager.defaultThemeID(
                forDark: dark,
                preferredLight: saved.defaultLightThemeID,
                preferredDark: saved.defaultDarkThemeID
            ) ?? manager.defaultThemeId
            currentThemeId = id
            if let theme = colorThemes.first(where: { $0.id == id }) {
                payload["colorThemeCss"] = theme.css
                applySystemAppearance(for: theme)
            }
        }
        // 应用已保存的排版样式
        if styles.contains(where: { $0.id == saved.markdownStyle }) {
            payload["activeStyle"] = saved.markdownStyle
            currentStyleId = saved.markdownStyle
        }
        payload["visualCjkAutoSpacing"] = saved.visualCjkAutoSpacing
        send("applyStyles", payload: payload)
        applyMarkdownEditingSettings()
        applyCodeFormatterSettings()
        // 下发界面语言（前端查找栏等文案本地化）
        execute("setLanguage", text: SettingsService.shared.settings.resolvedDisplayLanguage)
        onStylesReady?()
    }

    /// 偏好设置变更后应用到当前文档（不重复持久化）。
    func applyPreferences() {
        let settings = SettingsService.shared.settings
        applyStyles()
        applyVisualVariables(fontSize: nil, maxWidth: nil)
        applySourceIndent()
        applyMarkdownEditingSettings()
        applyCodeFormatterSettings()
        applyBlockHandleVisibility(settings.showParagraphBlockHandle)
        setCodeHighlightVisible(settings.showCodeHighlight)
        if windowSession == nil && settings.restoreZoomOnOpen {
            applyZoom(settings.zoomPercent)
        }
        setAutoHideScrollbar(settings.autoHideScrollbars)
        applyScrollbarAppearance(dark: currentThemeIsDark)
    }

    /// 将 Markdown 编辑行为设置同步到共享 Web 编辑器。
    private func applyMarkdownEditingSettings() {
        var settings = SettingsService.shared.settings
        settings.clampSettingRanges()
        execute("setMarkdownEditingSettings", text: """
        {"exitBlockOnEmptyEnter":\(settings.exitBlockOnEmptyEnter ? "true" : "false"),"useShiftEnterHardBreak":\(settings.useShiftEnterHardBreak ? "true" : "false"),"codeFence":"\(settings.markdownCodeFence)","emphasisMarker":"\(settings.markdownEmphasisMarker)","bulletMarker":"\(settings.markdownBulletMarker)","escapeLiteralSymbols":\(settings.escapeLiteralSymbols ? "true" : "false"),"escapeMarkdownLiteralSymbols":\(settings.escapeMarkdownLiteralSymbols ? "true" : "false"),"codeBlockSpellcheck":\(settings.codeBlockSpellcheck ? "true" : "false")}
        """)
    }

    /// 通知前端当前机器可用的可选代码格式化语言。
    private func applyCodeFormatterSettings() {
        let languages = ExternalCodeFormatterCatalog.availableLanguages(
            configuredPaths: SettingsService.shared.settings.codeFormatterPaths
        )
        send("setCodeFormatterSettings", payload: ["languages": languages])
    }

    var currentThemeIsDark: Bool {
        guard let themeID = currentThemeId,
              let theme = colorThemes.first(where: { $0.id == themeID }) else { return false }
        return theme.isDark
    }

    /// 当前主题的 --bg-primary 背景色（用于加载期打底，对齐 Windows DefaultBackgroundColor）。
    var themeBackgroundColor: NSColor? {
        guard let id = currentThemeId,
              let theme = colorThemes.first(where: { $0.id == id }),
              let hex = StyleManager.parseColorVariable("--bg-primary", in: theme.css) else { return nil }
        return NSColor(hexString: hex)
    }

    var themeAccentColor: NSColor? {
        themeColor(variable: "--theme-light")
    }

    var themeSelectedTextColor: NSColor? {
        themeColor(variable: "--text-selected")
    }

    private func themeColor(variable: String) -> NSColor? {
        guard let id = currentThemeId,
              let theme = colorThemes.first(where: { $0.id == id }),
              let hex = StyleManager.parseColorVariable(variable, in: theme.css) else { return nil }
        return NSColor(hexString: hex)
    }

    func loadDocument(
        markdown: String,
        fileURL: URL?,
        readOnly: Bool = false,
        readOnlyLocked: Bool? = nil,
        encoding: String? = nil,
        documentKind: NewDocumentKind? = nil,
        initialDirty: Bool = false,
        scrollTop: Double = 0,
        readingAnchor: ReadingAnchor? = nil,
        restoreViewState: Bool = true,
        visualSelectionFrom: Int? = nil,
        visualSelectionTo: Int? = nil,
        sourceSelectionFrom: Int? = nil,
        sourceSelectionTo: Int? = nil,
        newLine: String? = nil
    ) {
        // 替换文档时清理上一个文档的快照
        cancelPendingPasteCommands()
        RecoveryService.shared.delete(documentId: documentId)
        startupRecoveryNotice = nil
        pinchStartZoom = nil
        documentId = UUID().uuidString.lowercased()
        fileOperationEpoch = UUID()
        hasUnsavedMetadataChanges = false
        revision = 0
        isDirty = initialDirty
        hasPendingExternalChange = false
        documentURL = fileURL
        isReadOnly = readOnly || fileURL.map { !FileManager.default.isWritableFile(atPath: $0.path) } == true
        isReadOnlyLocked = (readOnlyLocked ?? readOnly)
            || fileURL.map { !FileManager.default.isWritableFile(atPath: $0.path) } == true
        newDocumentKind = fileURL.map { NewDocumentKind.from(fileExtension: $0.pathExtension) }
            ?? documentKind
            ?? .markdown
        documentNewLine = newLine ?? (fileURL == nil
            ? DocumentNewLinePolicy.style(from: SettingsService.shared.settings.newLineStyle).rawValue
            : DocumentNewLinePolicy.detect(markdown).rawValue)
        hasUnsavedMetadataChanges = initialDirty && newLine != nil
        documentEncoding = DocumentEncodingPolicy.defaultEncoding(
            rawValue: encoding ?? (fileURL == nil
                ? SettingsService.shared.settings.defaultEncoding
                : DocumentEncodingPolicy.utf8.rawValue)
        ).rawValue
        editorActions = [:]
        editorSemanticContext = .ordinaryBlock
        documentStatistics = DocumentStatistics()
        self.visualSelectionFrom = visualSelectionFrom
        self.visualSelectionTo = visualSelectionTo
        self.sourceSelectionFrom = sourceSelectionFrom
        self.sourceSelectionTo = sourceSelectionTo
        self.scrollTop = scrollTop
        self.readingAnchor = readingAnchor
        statusText = fileURL?.lastPathComponent ?? L10n.t("未命名")
        if isReadOnly {
            stopExternalChangeWatch()
        } else if let fileURL {
            startExternalChangeWatch(for: fileURL)
        } else {
            stopExternalChangeWatch()
        }
        if !isReadOnly || initialDirty {
            startRecoveryTimer()
        }
        isPlainText = newDocumentKind == .plainText
        var loadPayload: [String: Any] = [
            "markdown": markdown,
            "documentType": newDocumentKind.editorDocumentType,
            "readOnly": isReadOnly,
            "initialDirty": initialDirty,
            "scrollTop": scrollTop,
            "restoreViewState": restoreViewState,
        ]
        if let readingAnchor { loadPayload["readingAnchor"] = readingAnchor.jsonValue }
        if let visualSelectionFrom {
            loadPayload["visualSelection"] = ["from": visualSelectionFrom, "to": visualSelectionTo ?? visualSelectionFrom]
        }
        if let sourceSelectionFrom {
            loadPayload["sourceSelection"] = ["from": sourceSelectionFrom, "to": sourceSelectionTo ?? sourceSelectionFrom]
        }
        send("loadDocument", payload: loadPayload)
    }

    func sendRestoreViewport(scrollTop: Double?, selectionFrom: Int?, selectionTo: Int?, readingAnchor: ReadingAnchor? = nil) {
        var payload: [String: Any] = [:]
        if let scrollTop { payload["scrollTop"] = scrollTop }
        if let from = selectionFrom, let to = selectionTo { payload["selection"] = ["from": from, "to": to] }
        if let readingAnchor { payload["readingAnchor"] = readingAnchor.jsonValue }
        guard !payload.isEmpty else { return }
        send("restoreViewport", payload: payload)
    }

    /// 从状态栏切换当前文档的换行风格；只读文档只允许查看，不允许转换。
    func setDocumentNewLine(_ style: DocumentNewLineStyle) {
        guard DocumentNewLinePolicy.canSelect(style, isReadOnly: isReadOnly), style.rawValue != documentNewLine else { return }
        documentNewLine = style.rawValue
        hasUnsavedMetadataChanges = true
        isDirty = true
        statusText = L10n.t("已修改")
    }

    /// 状态栏切换当前文档编码。磁盘重读与当前内容转码是两条明确分离的路径。
    func requestDocumentEncodingChange(_ rawValue: String) {
        let target = DocumentEncodingPolicy.defaultEncoding(rawValue: rawValue)
        let current = DocumentEncodingPolicy.defaultEncoding(rawValue: documentEncoding)
        switch DocumentEncodingChangePolicy.action(
            current: current,
            target: target,
            hasFileURL: documentURL != nil,
            isDirty: isDirty,
            isReadOnly: isReadOnly
        ) {
        case .noOp, .rejectReadOnly:
            return
        case .updateUnsavedDocumentEncoding:
            documentEncoding = target.rawValue
            hasUnsavedMetadataChanges = true
            isDirty = true
            statusText = L10n.t("已修改")
        case .prompt(_, let warnsAboutUnsavedChanges):
            presentEncodingChangeSheet(
                target: target,
                warnsAboutUnsavedChanges: warnsAboutUnsavedChanges
            )
        }
    }

    private func presentEncodingChangeSheet(
        target: DocumentEncodingPolicy,
        warnsAboutUnsavedChanges: Bool
    ) {
        guard let window = webView?.window else { return }
        let targetDocumentID = documentId
        let operationEpoch = fileOperationEpoch
        let message = warnsAboutUnsavedChanges
            ? L10n.f("请选择直接使用 %@ 重新读取磁盘文件，或将当前编辑内容转换并保存为该编码。直接读取会丢弃当前未保存的修改。", target.rawValue)
            : L10n.f("请选择直接使用 %@ 重新读取磁盘文件，或将当前编辑内容转换并保存为该编码。", target.rawValue)
        EncodingChangeSheetPresenter.present(
            for: window,
            strings: EncodingChangeSheetStrings(
                title: L10n.t("更改文档编码"),
                message: message,
                directReadButton: L10n.t("按此编码重新打开"),
                convertEncodingButton: L10n.t("转换并保存为此编码"),
                cancelButton: L10n.t("取消")
            )
        ) { [weak self] choice in
            guard let self, self.documentId == targetDocumentID,
                  self.fileOperationEpoch == operationEpoch else { return }
            switch choice {
            case .directRead:
                self.directlyReadDocument(using: target)
            case .convertEncoding:
                self.convertDocumentEncoding(to: target)
            case .cancel:
                break
            }
        }
    }

    func directlyReadDocument(
        using target: DocumentEncodingPolicy,
        allowingGarblingRisk: Bool = false
    ) {
        guard !isReadOnly, let url = documentURL else { return }
        do {
            let snapshot = try EncodingConversionTransaction.directlyRead(from: url, using: target)
            if !allowingGarblingRisk,
               DocumentEncodingPolicy.reloadWouldRiskGarbling(data: snapshot.data, using: target) {
                presentDirectReadWarning(for: target)
                return
            }
            loadDocument(
                markdown: snapshot.markdown,
                fileURL: url,
                readOnly: false,
                encoding: target.rawValue
            )
            statusText = L10n.t("已重新加载")
        } catch {
            presentError(L10n.t("无法使用此编码读取文件。"))
        }
    }

    private func presentDirectReadWarning(for target: DocumentEncodingPolicy) {
        guard let window = webView?.window else { return }
        let targetDocumentID = documentId
        let operationEpoch = fileOperationEpoch
        let alert = NSAlert()
        alert.messageText = L10n.t("编码可能导致乱码")
        alert.informativeText = L10n.f(
            "使用 %@ 重新加载当前文件可能导致乱码。",
            target.rawValue
        )
        alert.alertStyle = .warning
        alert.addButton(withTitle: L10n.t("继续重新加载"))
        alert.addButton(withTitle: L10n.t("取消"))
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn, let self,
                  self.documentId == targetDocumentID, self.fileOperationEpoch == operationEpoch else { return }
            self.directlyReadDocument(using: target, allowingGarblingRisk: true)
        }
    }

    func convertDocumentEncoding(to target: DocumentEncodingPolicy) {
        guard !isReadOnly, let url = documentURL else { return }
        let targetDocumentID = documentId
        let operationEpoch = fileOperationEpoch
        writeCoordinator.enqueue { [weak self] finish in
            guard let self, self.documentId == targetDocumentID,
                  self.fileOperationEpoch == operationEpoch, !self.isReadOnly else {
                finish()
                return
            }
            self.requestVersionedSnapshot { [weak self] result in
                DispatchQueue.main.async {
                    guard let self, self.documentId == targetDocumentID,
                          self.fileOperationEpoch == operationEpoch, !self.isReadOnly else {
                        finish()
                        return
                    }
                    switch result {
                    case .success(let editorSnapshot):
                        let markdown = DocumentNewLinePolicy.normalize(
                            editorSnapshot.markdown,
                            to: DocumentNewLinePolicy.style(from: self.documentNewLine)
                        )
                        let conversionSnapshot = EncodingConversionSnapshot(
                            markdown: markdown,
                            encoding: DocumentEncodingPolicy.defaultEncoding(rawValue: self.documentEncoding),
                            isDirty: self.isDirty
                        )
                        do {
                            self.stopExternalChangeWatch()
                            self.externalChangeTracker.beginSelfWrite()
                            let completed = try EncodingConversionTransaction.convert(
                                snapshot: conversionSnapshot,
                                target: target,
                                destination: url
                            )
                            do {
                                try self.externalChangeTracker.finishSelfWrite(at: url)
                            } catch {
                                self.externalChangeTracker.cancelSelfWrite()
                                AppLog.warning("更新编码转换后的文件监控基线失败: \(error.localizedDescription)")
                            }
                            self.startExternalChangeWatch(for: url, acceptingCurrentVersion: true)
                            self.documentEncoding = completed.encoding.rawValue
                            self.hasUnsavedMetadataChanges = false
                            self.isDirty = DocumentSaveRevisionPolicy.isDirty(
                                savedRevision: editorSnapshot.revision,
                                currentRevision: self.revision
                            )
                            if !self.isDirty {
                                self.send("markSaved", payload: ["markdown": markdown])
                            }
                            self.statusText = self.isDirty ? L10n.t("已修改") : L10n.t("已保存")
                            AppLog.info("文档编码已转换为 \(target.rawValue): \(url.path)")
                        } catch {
                            self.externalChangeTracker.cancelSelfWrite()
                            self.startExternalChangeWatch(for: url, acceptingCurrentVersion: true)
                            let message = error is EncodingConversionTransactionError
                                ? L10n.f("当前内容无法无损转换为 %@。", target.rawValue)
                                : L10n.f("转换编码失败：%@", error.localizedDescription)
                            self.presentError(message)
                        }
                    case .failure(let error):
                        self.presentError(L10n.f("获取文档内容失败：%@", error.localizedDescription))
                    }
                    finish()
                }
            }
        }
    }

    // MARK: - 状态栏 / 文档统计

    /// 点击状态栏字符数按钮：展示详细文档统计（对齐 Windows ShowDocumentStatisticsDialog）。
    func showDocumentStatistics() {
        guard webView?.window != nil else { return }
        let controller = DocumentStatisticsWindowController(session: self)
        controller.runModal()
    }

    // MARK: - 崩溃恢复 / 自动保存（对应 C# RecoveryService + OnRecoveryTimerTick + OnAutoSaveTimerTick）

    private func startRecoveryTimer() {
        recoveryTimer?.invalidate()
        let interval = max(5, SettingsService.shared.settings.snapshotIntervalSeconds)
        let timer = Timer(timeInterval: TimeInterval(interval), repeats: true) { [weak self] _ in
            self?.recoveryTick()
        }
        RunLoop.main.add(timer, forMode: .common)
        recoveryTimer = timer
    }

    private func recoveryTick() {
        guard isReady, isDirty else { return }
        let settings = SettingsService.shared.settings
        if settings.autoSaveEnabled, documentURL != nil, !isReadOnly {
            // 自动保存：直接写回原文件
            writeCurrentDocument(to: documentURL!)
            return
        }
        // 恢复快照：把当前内容写入 Recovery 目录
        requestSnapshot { [weak self] result in
            guard let self, case .success(let markdown) = result else { return }
            let written = RecoveryService.shared.writeSnapshot(
                documentId: self.documentId,
                path: self.documentURL?.path,
                markdown: markdown,
                revision: self.revision,
                displayName: self.documentURL?.lastPathComponent)
            written ? self.onRecoveryWriteSuccess?() : self.onRecoveryWriteFailure?()
        }
    }

    /// 窗口关闭时清理：删除当前文档快照、停止定时器（对应 C# DeleteOwnFiles 的一部分）。
    func cleanupForClose() {
        let exports = mermaidExportRequests.values.map { $0.1 }
        mermaidExportRequests.removeAll()
        exports.forEach { $0(.failure(CocoaError(.userCancelled))) }
        cancelPendingPasteCommands()
        recoveryTimer?.invalidate()
        recoveryTimer = nil
        stopExternalChangeWatch()
        RecoveryService.shared.delete(documentId: documentId)
        // Invalidate pending dialogs and snapshots owned by the closing tab.
        documentId = UUID().uuidString.lowercased()
    }

    // MARK: - 外部文件变更监控（对应 C# FileSystemWatcher + ExternalChangeDialog）

    private func startExternalChangeWatch(for url: URL, acceptingCurrentVersion: Bool = true) {
        stopExternalChangeWatch()
        let generation = externalWatchGeneration.beginWatch()
        let normalizedURL = url.standardizedFileURL.resolvingSymlinksInPath()
        if acceptingCurrentVersion {
            try? externalChangeTracker.acceptCurrentVersion(at: normalizedURL)
        }
        let fd = open(normalizedURL.path, O_EVTONLY)
        guard fd >= 0 else { return }
        monitoredFileDescriptor = fd
        let source = DispatchSource.makeFileSystemObjectSource(
            fileDescriptor: fd,
            eventMask: [.write, .delete, .rename, .extend],
            queue: .main)
        fileMonitorSource = source
        source.setEventHandler { [weak self] in
            guard let self, self.externalWatchGeneration.isCurrent(generation) else { return }
            self.handleExternalChangeEvent(for: normalizedURL)
        }
        source.setCancelHandler {
            close(fd)
        }
        source.resume()
    }

    private func stopExternalChangeWatch() {
        externalWatchGeneration.invalidate()
        fileMonitorSource?.cancel()
        fileMonitorSource = nil
        monitoredFileDescriptor = -1
    }

    private func handleExternalChange(_ url: URL) {
        let fileExists = FileManager.default.fileExists(atPath: url.path)
        let fingerprintChanged: Bool
        if let current = try? DocumentFileVersion.read(from: url) {
            fingerprintChanged = externalChangeTracker.hasAcceptedVersionDifferent(from: current)
        } else {
            fingerprintChanged = true
        }
        switch TabExternalChangePolicy.action(isDirty: isDirty, fileExists: fileExists, fingerprintChanged: fingerprintChanged) {
        case .ignore:
            return
        case .keepPending, .showMissing, .reloadPreservingPosition, .presentConflict:
            hasPendingExternalChange = true
        }
        switch TabExternalChangePolicy.action(isDirty: isDirty, fileExists: fileExists, fingerprintChanged: fingerprintChanged) {
        case .ignore:
            return
        case .keepPending:
            statusText = L10n.t("文件已被外部删除，当前内容未保存")
            return
        case .showMissing:
            statusText = L10n.t("文件已被外部删除")
            return
        case .reloadPreservingPosition, .presentConflict:
            break
        }
        guard let window = webView?.window else { return }
        guard !isPresentingExternalChange else { return }
        isPresentingExternalChange = true
        let alert = NSAlert()
        alert.messageText = L10n.t("文件已在外部修改")
        alert.informativeText = isDirty
            ? L10n.f("%@ 已被其他程序修改。重新加载将丢失当前未保存的更改。", url.lastPathComponent)
            : L10n.f("%@ 已被其他程序修改，是否重新加载？", url.lastPathComponent)
        alert.alertStyle = .warning
        alert.addButton(withTitle: L10n.t("重新加载"))
        alert.addButton(withTitle: L10n.t("忽略"))
        alert.beginSheetModal(for: window) { [weak self] response in
            guard let self else { return }
            self.isPresentingExternalChange = false
            if response == .alertFirstButtonReturn {
                do {
                    let prepared = try PreparedDocument.read(from: url)
                    self.loadDocument(
                        markdown: prepared.markdown,
                        fileURL: url,
                        encoding: prepared.encoding
                    )
                    self.statusText = L10n.t("已重新加载外部更改")
                } catch {
                    self.statusText = L10n.t("外部文件读取失败")
                }
            } else {
                try? self.externalChangeTracker.acceptCurrentVersion(at: url)
                self.hasPendingExternalChange = false
            }
        }
    }

    private func handleExternalChangeEvent(for url: URL) {
        do {
            switch try externalChangeTracker.decision(forEventAt: url) {
            case .ignore:
                return
            case .missing:
                statusText = L10n.t("文件已被外部删除")
            case .rebindAndRecheck:
                startExternalChangeWatch(for: url, acceptingCurrentVersion: false)
                handleExternalChangeEvent(for: url)
            case .presentExternalChange:
                handleExternalChange(url)
            }
        } catch {
            AppLog.warning("检查外部文件变化失败: \(url.path) \(error.localizedDescription)")
        }
    }

    // MARK: - 命令

    static func tableCommandText(rows: Int, columns: Int) -> String {
        guard rows > 0, columns > 0,
              rows <= TableSizePickerModel.maxCustomSize,
              columns <= TableSizePickerModel.maxCustomSize else {
            let fallback = TableSizePickerModel.defaultSize
            return "\(fallback.rows),\(fallback.columns)"
        }
        return "\(rows),\(columns)"
    }

    func insertTable(rows: Int, columns: Int) {
        execute("insertTable", text: Self.tableCommandText(rows: rows, columns: columns))
    }

    /// Only an explicit preference transition may request cleanup, never a
    /// normal preference broadcast. Bind deferred delivery to this document.
    func clearTableLayouts(forDocumentID expected: String) {
        guard documentId == expected, !isReadOnly else { return }
        guard loadedTableLayoutDocumentID == expected else {
            pendingTableLayoutCleanupDocumentID = expected
            return
        }
        pendingTableLayoutCleanupDocumentID = nil
        execute("clearAllTableLayouts", text: expected)
    }

    func execute(_ command: String, text: String? = nil, html: String? = nil,
                 requestId: String? = nil, onFailure: (() -> Void)? = nil,
                 completion: ((Bool) -> Void)? = nil) {
        if isReadOnly && Self.readOnlyBlockedCommands.contains(command) {
            onFailure?()
            completion?(false)
            return
        }
        let payload = EditorPastePolicy.payload(command: command, text: text, html: html)
        var requestID = requestId
        if let completion, requestID == nil {
            requestID = UUID().uuidString.lowercased()
            pendingCommandResults[requestID!] = completion
        }
        send("command", payload: payload, requestId: requestID) { [weak self] in
            if let requestID, let pending = self?.pendingCommandResults.removeValue(forKey: requestID) {
                pending(false)
            }
            onFailure?()
        }
    }

    func requestSnapshot(completion: @escaping (Result<String, Error>) -> Void) {
        requestVersionedSnapshot { result in
            completion(result.map(\.markdown))
        }
    }

    /// 侧边栏显隐后重新同步大纲列表与“大纲 N 项”状态。
    func requestOutlineRefresh() {
        send("refreshOutline")
    }

    /// 请求当前内容与滚动偏移，用于标签切换/会话同步。
    func requestScrollStateSnapshot(completion: @escaping (Result<EditorSnapshot, Error>) -> Void = { _ in }) {
        requestVersionedSnapshot(completion: completion)
    }

    /// 立即补写一次恢复快照（切换无路径脏标签等场景）。
    func flushRecoverySnapshotNow(completion: ((Bool) -> Void)? = nil) {
        guard isReady, isDirty else { completion?(false); return }
        requestVersionedSnapshot { [weak self] result in
            guard let self, case .success(let snapshot) = result else { completion?(false); return }
            let written = RecoveryService.shared.writeSnapshot(
                documentId: self.documentId,
                path: self.documentURL?.path,
                markdown: snapshot.markdown,
                revision: self.revision,
                displayName: self.documentURL?.lastPathComponent ?? self.windowTitle
            )
            if written {
                self.onRecoveryWriteSuccess?()
            } else {
                self.onRecoveryWriteFailure?()
            }
            completion?(written)
        }
    }

    private func requestVersionedSnapshot(
        completion: @escaping (Result<EditorSnapshot, Error>) -> Void
    ) {
        if snapshotRequests.enqueue(completion) {
            send("requestSnapshot")
        }
    }

    /// 是否开启「与操作系统同步」（读取当前设置）。
    var isFollowSystemTheme: Bool {
        SettingsService.shared.settings.followSystemTheme
    }

    private var systemThemeObserver: NSObjectProtocol?

    /// 注册系统外观变化监听（浅色/深色切换时重新解析默认主题）。
    /// 主路径是编辑器视图的 viewDidChangeEffectiveAppearance（外观解析后
    /// 精确触发）；此分布式通知仅作兜底——它送达早于外观解析时采样到
    /// 旧值，本次换肤等于重放旧主题，真正的刷新由视图回调补上。
    private func startFollowingSystemAppearance() {
        guard systemThemeObserver == nil else { return }
        systemThemeObserver = DistributedNotificationCenter.default().addObserver(
            forName: Notification.Name("AppleInterfaceThemeChangedNotification"),
            object: nil, queue: .main) { [weak self] _ in
            self?.applyFollowSystemTheme()
        }
    }

    /// 编辑器宿主视图上报 effectiveAppearance 已解析变化（跟随系统时换肤）。
    func systemEffectiveAppearanceDidChange() {
        guard isFollowSystemTheme else { return }
        applyFollowSystemTheme()
    }

    /// 跟随系统外观：重新解析默认主题并换肤（开关切换或系统外观变化时调用）。
    func applyFollowSystemTheme() {
        guard isFollowSystemTheme else { return }
        // A manual theme installs NSApp.appearance. Clear it before sampling,
        // otherwise "sync with system" reads the previous manual appearance.
        // This also handles macOS Auto mode, whose resolved value is not stored
        // as a static AppleInterfaceStyle value.
        if NSApp.appearance != nil { NSApp.appearance = nil }
        let dark = NSApp.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        let settings = SettingsService.shared.settings
        guard let manager = StyleManager(directories: styleDirectories),
              let id = manager.defaultThemeID(
                forDark: dark,
                preferredLight: settings.defaultLightThemeID,
                preferredDark: settings.defaultDarkThemeID
              ) else { return }
        currentThemeId = id
        guard let theme = colorThemes.first(where: { $0.id == id }) else { return }
        applySystemAppearance(for: theme)
        var payload = manager.applyStylesPayload()
        payload["colorThemeCss"] = theme.css
        payload["activeStyle"] = currentStyleId
        send("applyStyles", payload: payload)
        onThemeChanged?()
    }

    func setStyle(_ id: String) {
        currentStyleId = id
        SettingsService.shared.update { $0.markdownStyle = id }
        execute("setStyle", text: id)
    }

    func setTheme(_ id: String) {
        // 跟随系统外观时忽略手动主题选择（偏好设置与菜单均已禁用）
        guard !isFollowSystemTheme else { return }
        currentThemeId = id
        SettingsService.shared.update { $0.colorTheme = id }
        guard let theme = colorThemes.first(where: { $0.id == id }) else { return }
        applySystemAppearance(for: theme)
        // 颜色主题通过 applyStyles 中的 colorThemeCss 注入；重发 applyStyles 即可换肤。
        if let manager = StyleManager(directories: styleDirectories) {
            var payload = manager.applyStylesPayload()
            payload["colorThemeCss"] = theme.css
            payload["activeStyle"] = currentStyleId
            send("applyStyles", payload: payload)
        }
        onThemeChanged?()
    }

    private func applySystemAppearance(for theme: ColorThemeInfo) {
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            let dark = theme.isDark
            let appearanceName = AppAppearancePolicy.appearanceName(
                themeIsDark: dark,
                followsSystem: self.isFollowSystemTheme
            )
            if let appearanceName {
                NSApp.appearance = NSAppearance(named: appearanceName)
            } else {
                NSApp.appearance = nil
            }
            if let window = self.webView?.window {
                // 跟随系统时不钉住窗口外观：钉住会让 effectiveAppearance 不再
                // 跟踪系统解析，编辑器视图的 viewDidChangeEffectiveAppearance
                // （跟随模式的主换肤信号）在后续系统切换时不再触发。
                window.appearance = self.isFollowSystemTheme
                    ? nil
                    : NSAppearance(named: dark ? .darkAqua : .aqua)
                window.backgroundColor = self.themeBackgroundColor ?? .windowBackgroundColor
                window.isOpaque = true
            }
            // During an NSSplitView resize, a one-frame gap can expose the
            // native column backing before WKWebView repaints. Keep both the
            // editor column and split surfaces on the same theme color.
            if let controller = self.webView?.window?.windowController as? EditorWindowController,
               let background = self.themeBackgroundColor {
                controller.applySurfaceBackground(background)
            }
            FloatingWindowChrome.refreshAll(dark: dark)
            // AppKit propagates appearance changes on the next layout pass.
            // Refreshing synchronously samples the previous effective
            // appearance and leaves Liquid Glass panes stuck on the old mode.
            let reason: LiquidGlassRefreshReason = self.isFollowSystemTheme
                ? .followSystem
                : .explicitTheme
            DispatchQueue.main.async {
                LiquidGlassThemeCoordinator.shared.refreshAll(reason: reason, forceDark: dark)
            }
            self.applyScrollbarAppearance(dark: dark)
        }
    }

    /// 滚动条外观：autoHideScrollbars 关 → 常显滚动条（跟随主题明暗）；开 → 系统 overlay。
    func applyScrollbarAppearance(dark: Bool) {
        (webView?.superview as? EditorWebContainerView)?.applyThemeAppearance(
            dark: dark,
            autoHide: SettingsService.shared.settings.autoHideScrollbars)
    }

    #if DEBUG
    /// 临时诊断（公式右键后渲染成空白框）：公式被选中或源码浮层打开期间，
    /// 周期性把公式的 DOM/计算样式/::highlight 注册表状态写入 app 日志。
    private var mathDiagnosticTimer: Timer?
    func startMathDisplayDiagnostics() {
        guard mathDiagnosticTimer == nil else { return }
        var lastSignature = ""
        mathDiagnosticTimer = Timer.scheduledTimer(withTimeInterval: 1.2, repeats: true) { [weak self] _ in
            guard let self, let webView else { return }
            let script = """
            (() => {
              const span = document.querySelector('.ProseMirror-selectednode.markleaf-math, .markleaf-math.ProseMirror-selectednode');
              const anyMath = document.querySelector('.markleaf-document .markleaf-math');
              const target = span ?? anyMath;
              if (!target) return null;
              const katex = target.querySelector('.katex');
              const cs = getComputedStyle(target);
              const hl = window.CSS && CSS.highlights ? CSS.highlights.get('markleaf-selection') : null;
              let hlInfo = 'none';
              if (hl) {
                const ranges = [];
                hl.forEach(r => ranges.push(JSON.stringify(r.toString().slice(0, 40))));
                hlInfo = ranges.join(';;') || 'empty-instance';
              }
              const sel = document.getSelection();
              // 白闪取证：html 类 + 选中首字的实际绘制色（::selection 无法直接
              // 计算，用 CSS.highlights 与变量回退链定位）
              const probeSpan = document.querySelector('.markleaf-document p, .markleaf-document h1, .markleaf-document h2, .markleaf-document li');
              const probeRange = document.createRange();
              probeRange.selectNodeContents(probeSpan || target);
              const probeEl = document.createElement('span');
              probeEl.appendChild(probeRange.cloneContents());
              const probeChild = probeEl.firstElementChild;
              const probeCs = getComputedStyle(probeChild instanceof Element ? probeChild : document.body);
              probeEl.remove();
              return JSON.stringify({
                selected: !!span,
                htmlClasses: document.documentElement.className.split(' ').filter(c => c.includes('markleaf')).join(','),
                selBgVar: getComputedStyle(document.documentElement).getPropertyValue('--ml-selection-bg') || '(unset)',
                themeLightVar: getComputedStyle(document.documentElement).getPropertyValue('--theme-light') || '(unset)',
                textSelVar: getComputedStyle(document.documentElement).getPropertyValue('--text-selected') || '(unset)',
                probeColor: probeCs.color,
                probeFill: probeCs.webkitTextFillColor,
                htmlHead: target.innerHTML.replace(/\\s+/g, ' ').slice(0, 60),
                hl: hlInfo,
                domSel: sel && sel.rangeCount > 0 && !sel.isCollapsed ? sel.toString().slice(0, 30) : 'collapsed',
              });
            })()
            """
            webView.evaluateJavaScript(script) { [weak self] result, _ in
                guard let self, let value = result as? String, value != "null", value != lastSignature else { return }
                lastSignature = value
                AppLog.info("MATH-DIAG \(value)")
            }
        }
    }
    #endif

    func toggleSourceMode() { execute("toggleSourceMode") }
    var onFindResult: ((Int, Int) -> Void)?
    /// 搜索结果打开新文档后，等待 documentLoaded 再自动打开查找。
    var pendingWorkspaceSearchQuery: String?

    func showFind() {
        AppWindowManager.shared.showFindPanel(for: self, showingReplace: false)
    }

    /// 行内格式命令：空选区只设置后续输入样式。
    func executeInlineFormat(_ command: String) {
        execute(command)
    }

    /// 文档加载完成后应用持久化设置（缩放/自动隐藏滚动条）。
    func applyPostLoadSettings() {
        let settings = SettingsService.shared.settings
        if let windowSession {
            applyZoom(windowSession.zoomPercent)
        } else if settings.restoreZoomOnOpen {
            setZoom(settings.zoomPercent)
        }
        setAutoHideScrollbar(settings.autoHideScrollbars)
        applySourceIndent()
        applyBlockHandleVisibility(settings.showParagraphBlockHandle)
        setCodeHighlightVisible(settings.showCodeHighlight)
        if isEditorFocusMode {
            execute("setEditorFocusMode", text: "1")
        }
        if isTypewriterMode {
            execute("setEditorTypewriterMode", text: "1")
        }
        // Reapply after document replacement even when zoom restoration is off.
        applyVisualVariables(fontSize: nil, maxWidth: nil)
    }

    /// 源码模式缩进宽度（对应偏好设置「源码模式 > 默认缩进宽度」，前端 CodeMirror indentUnit/tabSize）。
    /// 界面语言切换：重译当前状态文案并下发前端。
    func applyLanguage() {
        statusText = L10n.t(L10n.canonicalize(statusText))
        execute("setLanguage", text: SettingsService.shared.settings.resolvedDisplayLanguage)
    }

    func applySourceIndent() {
        let width = max(1, min(8, SettingsService.shared.settings.sourceIndentWidth))
        execute("setSourceIndent", text: "\(width)")
    }

    static func blockHandleVisibilityCommandText(for settings: AppSettings) -> String {
        settings.showParagraphBlockHandle ? "1" : "0"
    }

    func applyBlockHandleVisibility(_ enabled: Bool) {
        var settings = AppSettings()
        settings.showParagraphBlockHandle = enabled
        execute("setBlockHandleVisible", text: Self.blockHandleVisibilityCommandText(for: settings))
    }

    func setCodeHighlightVisible(_ visible: Bool) {
        execute("setCodeHighlightVisible", text: visible ? "1" : "0")
    }

    func setAutoHideScrollbar(_ enabled: Bool) {
        execute("setAutoHideScrollbar", text: enabled ? "1" : "0")
    }

    // MARK: - 缩放（对应 Windows 的 WebView2.ZoomFactor）

    /// 处理宿主层传入的修饰键滚轮。macOS 直接由 WKWebView 子类调用，Windows
    /// 仍可通过前端 `zoomWheel` 消息复用同一套缩放与设置门控逻辑。
    func handleZoomWheel(
        deltaY: Double,
        source: String,
        clientX: Double? = nil,
        clientY: Double? = nil
    ) {
        if source == "wheel" {
            // ⌘+滚轮：由「使用 ⌘ + 滚轮进行缩放」设置单独控制；未开启则忽略。
            guard SettingsService.shared.settings.ctrlWheelZoom else { return }
            if let clientX, let clientY {
                pendingZoomAnchorPoint = (x: clientX, y: clientY)
            }
            // 累积小 delta 到阈值才跳档（一次滚轮格 ≈ 一档）。
            if (wheelZoomAccumulator < 0 && deltaY > 0)
                || (wheelZoomAccumulator > 0 && deltaY < 0) {
                wheelZoomAccumulator = 0
            }
            wheelZoomAccumulator += deltaY
            if abs(wheelZoomAccumulator) >= 12 {
                if wheelZoomAccumulator < 0 {
                    zoomIn()
                } else {
                    zoomOut()
                }
                continuousZoom = Double(zoomPercent)
                wheelZoomAccumulator = 0
            }
            return
        }

        // 为以 Ctrl+滚轮上报手势的设备保留排版缩放通道。
        if let clientX, let clientY {
            pendingZoomAnchorPoint = (x: clientX, y: clientY)
        }
        continuousZoom = min(200, max(50, continuousZoom - deltaY * 0.25))
        applyZoomPercent(continuousZoom, persist: false, preservePointerAnchor: true)
        schedulePinchPersist(now: false)
    }

    func zoomIn() { nextZoom(delta: 1) }
    func zoomOut() { nextZoom(delta: -1) }
    func resetZoom() { setZoom(100) }

    private func handlePinchZoom(_ payload: [String: Any]) {
        guard let phase = payload["phase"] as? String,
              let scale = payload["scale"] as? Double, scale.isFinite, scale > 0 else { return }
        if phase == "began" {
            pinchStartZoom = zoomPercent
            return
        }
        guard phase == "changed" || phase == "ended", let startZoom = pinchStartZoom else { return }
        let target = EditorGestureZoomPolicy.pinchZoom(startPercent: startZoom, scale: scale)
        if target != zoomPercent {
            if let x = payload["clientX"] as? Double, let y = payload["clientY"] as? Double, x.isFinite, y.isFinite {
                pendingZoomAnchorPoint = (x, y)
            }
            applyZoomPercent(Double(target), persist: false, synchronizeWindow: false)
        }
        if phase == "ended" {
            pinchStartZoom = nil
            continuousZoom = Double(zoomPercent)
            if zoomPercent != startZoom {
                windowSession?.updateViewState(from: self)
                SettingsService.shared.update({ $0.zoomPercent = zoomPercent }, broadcasting: false)
            }
        }
    }

    func setZoom(_ percent: Int) {
        pinchStartZoom = nil
        let target = Self.nearestZoom(percent)
        applyZoomPercent(Double(target), persist: true, preservePointerAnchor: true)
        continuousZoom = Double(target)
    }

    /// 仅应用缩放，不持久化（供偏好设置批量应用）。
    func applyZoom(_ percent: Int) {
        pinchStartZoom = nil
        applyZoomPercent(Double(percent), persist: false, preservePointerAnchor: false)
        continuousZoom = Double(zoomPercent)
    }

    /// 应用缩放（支持连续值），可选持久化。
    private func applyZoomPercent(
        _ percent: Double,
        persist: Bool,
        preservePointerAnchor: Bool = true,
        synchronizeWindow: Bool = true
    ) {
        let clamped = min(200, max(50, percent))
        zoomPercent = Int(clamped.rounded())
        if synchronizeWindow { windowSession?.updateViewState(from: self) }
        preservePointerAnchorForNextVisualUpdate = preservePointerAnchor
        applyVisualVariables(fontSize: nil, maxWidth: nil)
        statusText = L10n.f("缩放 %d%%", zoomPercent)
        if persist {
            SettingsService.shared.update({ $0.zoomPercent = zoomPercent }, broadcasting: false)
        }
    }

    /// 捏合手势结束（300ms 无事件）后把连续值写回设置。
    private func schedulePinchPersist(now: Bool) {
        pinchPersistTimer?.invalidate()
        if now {
            SettingsService.shared.update { $0.zoomPercent = zoomPercent }
            return
        }
        let percent = zoomPercent
        let timer = Timer(timeInterval: 0.3, repeats: false) { [weak self] _ in
            guard let self, self.zoomPercent == percent else { return }
            SettingsService.shared.update { $0.zoomPercent = percent }
        }
        RunLoop.main.add(timer, forMode: .common)
        pinchPersistTimer = timer
    }

    /// 应用视觉设置基准变量（对应 C# ApplyCssVariables），随后叠加缩放。
    func applyVisualVariables(fontSize: Int?, maxWidth: Int?) {
        let settings = SettingsService.shared.settings
        let baseFont = Double(fontSize ?? settings.visualFontSize)
        let baseWidth = Double(maxWidth ?? settings.visualMaxContentWidth)
        let factor = Double(zoomPercent) / 100.0
        let targetFont = baseFont * factor
        let targetWidth = baseWidth * factor
        // 源码模式字号同样随缩放（--ml-source-font-size 基准值 × 缩放系数）
        let sourceFont = Double(settings.sourceFontSize) * factor
        // 源码字体：西文 + 中文独立选择（对齐 Windows fccc7ad）
        let sourceFontFamily = Self.quoteFont(settings.sourceFontFamily) + ", " + Self.quoteFont(settings.sourceCjkFontFamily) + ", monospace"
        let lineHeight = String(format: "%.2f", settings.visualLineHeight)
        let ignoreMaxWidth = settings.visualIgnoreMaxWidth
        let fontSize = String(format: "%.2f", targetFont)
        let maxWidth = String(format: "%.2f", targetWidth)
        let sourceFontSize = String(format: "%.2f", sourceFont)
        let cjkLanguage = settings.cjkLanguageTag.rawValue
        let usePointerAnchor = preservePointerAnchorForNextVisualUpdate
        let anchorX = pendingZoomAnchorPoint.map { String(format: "%.2f", $0.x) } ?? "null"
        let anchorY = pendingZoomAnchorPoint.map { String(format: "%.2f", $0.y) } ?? "null"
        pendingZoomAnchorPoint = nil
        preservePointerAnchorForNextVisualUpdate = false
        let script = """
        (() => {
          const payload = {
            lineHeight: '\(lineHeight)',
            visualScale: \(factor),
            fontSize: '\(fontSize)px',
            maxWidth: '\(maxWidth)px',
            sourceFontSize: '\(sourceFontSize)px',
            sourceFontFamily: '\(sourceFontFamily)',
            cjkLanguage: '\(cjkLanguage)',
            visualCjkAutoSpacing: \(settings.visualCjkAutoSpacing ? "true" : "false"),
            allowTableColumnResize: \(settings.allowTableColumnResize ? "true" : "false"),
            visualAdaptiveJustification: \(settings.visualAdaptiveJustification ? "true" : "false"),
            ignoreMaxWidth: \(ignoreMaxWidth ? "true" : "false"),
            usePointerAnchor: \(usePointerAnchor ? "true" : "false"),
            anchorX: \(anchorX),
            anchorY: \(anchorY)
          };
          if (typeof window.__markleafApplyVisualVariables === 'function') {
            window.__markleafApplyVisualVariables(payload);
          } else {
            document.documentElement.style.setProperty('--ml-line-height', payload.lineHeight);
            document.documentElement.style.setProperty('--ml-font-size', payload.fontSize);
            document.documentElement.style.setProperty('--ml-max-width', payload.maxWidth);
            document.documentElement.style.setProperty('--ml-source-font-size', payload.sourceFontSize);
            document.documentElement.style.setProperty('--ml-source-font-family', payload.sourceFontFamily);
            document.documentElement.setAttribute('lang', payload.cjkLanguage);
            document.documentElement.style.setProperty('--ml-cjk-lang', payload.cjkLanguage);
          }
        })();
        """
        webView?.evaluateJavaScript(script)
    }

    /// 将字体名转为 CSS 引号包裹的字符串（含空格名必须引号）。
    private static func quoteFont(_ name: String) -> String {
        let trimmed = name.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return "monospace" }
        let escaped = trimmed.replacingOccurrences(of: "\"", with: "\\\"")
        return "\"\(escaped)\""
    }

    /// 对齐 C# NextZoom：在缩放档位中前后移动。
    /// 当前值不在档位（如捏合停在 125）时先吸附到最近档，避免误跳到 50%。
    func nextZoom(delta: Int) {
        let options = Self.zoomOptions
        let snapped = Self.nearestZoom(zoomPercent)
        guard let index = options.firstIndex(of: snapped) else {
            setZoom(options.first ?? 100)
            return
        }
        setZoom(options[max(0, min(options.count - 1, index + delta))])
    }

    /// 对齐 C# NearestZoom：吸附到最近缩放档位。
    private static func nearestZoom(_ percent: Int) -> Int {
        zoomOptions.min { abs($0 - percent) < abs($1 - percent) } ?? 100
    }

    // MARK: - 文档（新建/打开/保存/导出）

    func newDocument(kind: NewDocumentKind = .markdown) {
        loadDocument(markdown: "", fileURL: nil, documentKind: kind)
    }

    func openDocument() {
        let panel = NSOpenPanel()
        panel.title = L10n.t("打开 Markdown 文档")
        panel.allowedContentTypes = [.plainText, (UTType(filenameExtension: "md") ?? .plainText)]
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        guard let window = webView?.window else { return }
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            self?.openDocument(at: url)
        }
    }

    /// 以只读方式打开文档（对应 Windows 文件 → 以只读方式打开）。
    func openDocumentReadOnly() {
        let panel = NSOpenPanel()
        panel.title = L10n.t("以只读方式打开")
        panel.allowedContentTypes = [.plainText, (UTType(filenameExtension: "md") ?? .plainText)]
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        guard let window = webView?.window else { return }
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url, let self else { return }
            if let hook = self.openReadOnlyViaWindow { hook(url) }
            else { self.openDocumentBypassingRouter(at: url, readOnly: true) }
        }
    }

    func openDocument(at url: URL) {
        if let hook = openViaWindow {
            hook(url)
            return
        }
        openDocumentBypassingRouter(at: url)
    }

    /// 打开文档的原始加载逻辑，绕过窗口路由（供窗口去重后的真实加载复用）。
    func openDocumentBypassingRouter(at url: URL, readOnly: Bool = false) {
        do {
            var prepared = try PreparedDocument.read(from: url)
            prepared.isReadOnly = prepared.isReadOnly || readOnly
            requestDisposition(for: .replaceDocument) { [weak self] result in
                guard result == .proceed, let self else { return }
                self.loadPreparedDocument(prepared)
            }
        } catch {
            AppLog.error("打开文档失败: \(url.path) \(error.localizedDescription)")
            presentError(L10n.f("无法打开文档：%@", error.localizedDescription))
        }
    }

    /// 多标签路由：非 nil 时打开文件交由窗口去重处理。
    var openViaWindow: ((URL) -> Void)?
    var openReadOnlyViaWindow: ((URL) -> Void)?

    /// 多标签窗口中，“新建文档”菜单命令交由窗口创建一个新标签。
    var newTabRequest: ((NewDocumentKind) -> Void)?

    /// 无标题标签首次保存成功后，将获得的文件 URL 交给窗口层同步标签身份。
    var onAcquiredFileURL: ((URL) -> Void)?

    /// “保存全部”菜单命令交由窗口层遍历所有标签。
    var saveAllRequest: (() -> Void)?

    private func loadPreparedDocument(_ prepared: PreparedDocument, selection: PendingDocumentSelection? = nil) {
        loadDocument(
            markdown: prepared.markdown,
            fileURL: prepared.url,
            readOnly: prepared.isReadOnly,
            readOnlyLocked: prepared.isReadOnlyLocked,
            encoding: prepared.encoding,
            visualSelectionFrom: selection?.visualFrom,
            visualSelectionTo: selection?.visualTo,
            sourceSelectionFrom: selection?.sourceFrom,
            sourceSelectionTo: selection?.sourceTo
        )
        guard !prepared.isReadOnly else { return }
        SettingsService.shared.addRecentFile(prepared.url.path)
        SettingsService.shared.update { $0.lastFile = prepared.url.path }
    }

    /// 统一未保存文档处置：关闭/替换/退出共用同一协调器。
    @discardableResult
    func requestDisposition(
        for reason: DocumentDispositionReason,
        completion: @escaping (DocumentDispositionResult) -> Void
    ) -> Bool {
        if isReadOnly && !isDirty {
            completion(.proceed)
            return true
        }
        dispositionRequestCount += 1
        return documentDisposition.request(
            isDirty: isDirty,
            hasFileURL: documentURL != nil && !isReadOnly,
            reason: reason,
            settings: SettingsService.shared.settings,
            saveExisting: { [weak self] finish in
                guard let self, let fileURL = self.documentURL else {
                    finish(false)
                    return
                }
                self.writeCurrentDocument(to: fileURL, completion: finish)
            },
            saveAs: { [weak self] finish in
                self?.saveDocumentAs(completion: finish)
            },
            presentSavedPrompt: { [weak self] finish in
                guard let self, let window = self.webView?.window else {
                    finish(.cancel)
                    return
                }
                DocumentDispositionSheetPresenter.presentSaved(
                    for: window,
                    filename: self.documentURL?.lastPathComponent ?? self.windowTitle,
                    completion: finish
                )
            },
            presentUntitledPrompt: { [weak self] finish in
                guard let self, let window = self.webView?.window else {
                    finish(.cancel)
                    return
                }
                DocumentDispositionSheetPresenter.presentUntitled(
                    for: window,
                    completion: finish
                )
            },
            completion: completion
        )
    }

    func saveDocument(completion: ((Bool) -> Void)? = nil) {
        guard !isReadOnly else { completion?(false); return }
        if let url = documentURL {
            writeCurrentDocument(to: url, completion: completion)
        } else {
            saveDocumentAs(completion: completion)
        }
    }

    func saveDocumentAs(completion: ((Bool) -> Void)? = nil) {
        let targetDocumentID = documentId
        let operationEpoch = fileOperationEpoch
        let panel = NSSavePanel()
        panel.title = L10n.t("保存")
        panel.allowedContentTypes = [.plainText, (UTType(filenameExtension: "md") ?? .plainText)]
        panel.nameFieldStringValue = documentURL?.lastPathComponent ?? L10n.t(newDocumentKind.defaultFileName)
        guard let window = webView?.window else { completion?(false); return }
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url, let self,
                  self.documentId == targetDocumentID,
                  self.fileOperationEpoch == operationEpoch else { completion?(false); return }
            self.writeCurrentDocument(to: url, completion: completion)
        }
    }

    private func writeCurrentDocument(to url: URL, completion: ((Bool) -> Void)? = nil) {
        let targetDocumentID = documentId
        let operationEpoch = fileOperationEpoch
        writeCoordinator.enqueue { [weak self] finish in
            guard let self, self.documentId == targetDocumentID, self.fileOperationEpoch == operationEpoch else {
                completion?(false)
                finish()
                return
            }
            let previousDocumentURL = self.documentURL
            self.requestVersionedSnapshot { [weak self] result in
                DispatchQueue.main.async {
                    guard let self, self.documentId == targetDocumentID, self.fileOperationEpoch == operationEpoch else {
                        completion?(false)
                        finish()
                        return
                    }
                    switch result {
                    case .success(let snapshot):
                        do {
                            if self.isReadOnly, let source = self.documentURL,
                               FileIdentityPolicy.identity(for: source) == FileIdentityPolicy.identity(for: url) {
                                self.presentError(L10n.t("只读文档只能另存为不同的文件"))
                                completion?(false)
                                finish()
                                return
                            }
                            // 保存时统一按当前文档的换行风格写入；状态栏切换对新建和已打开文件均生效。
                            let markdown = DocumentNewLinePolicy.normalize(
                                snapshot.markdown,
                                to: DocumentNewLinePolicy.style(from: self.documentNewLine)
                            )
                            self.stopExternalChangeWatch()
                            self.externalChangeTracker.beginSelfWrite()
                            guard let data = DocumentEncodingPolicy.encode(
                                markdown,
                                using: DocumentEncodingPolicy.defaultEncoding(rawValue: self.documentEncoding)
                            ) else {
                                throw CocoaError(.fileWriteInapplicableStringEncoding)
                            }
                            try data.write(to: url, options: .atomic)
                            try self.externalChangeTracker.finishSelfWrite(at: url)
                            self.hasUnsavedMetadataChanges = false
                            if self.isReadOnly {
                                self.isReadOnlyLocked = false
                                self.applyReadOnlyMode(false)
                            }
                            self.documentURL = url
                            self.newDocumentKind = NewDocumentKind.from(fileExtension: url.pathExtension)
                            self.isPlainText = self.newDocumentKind == .plainText
                            self.send("setDocumentType", payload: ["documentType": self.newDocumentKind.editorDocumentType])
                            self.startExternalChangeWatch(for: url, acceptingCurrentVersion: false)
                            SettingsService.shared.update { $0.lastFile = url.path }
                            self.isDirty = DocumentSaveRevisionPolicy.isDirty(
                                savedRevision: snapshot.revision,
                                currentRevision: self.revision
                            )
                            self.statusText = self.isDirty ? L10n.t("已修改") : L10n.t("已保存")
                            if snapshot.revision == self.revision {
                                // 建立前端撤销对比基线；并发编辑时保持 revision 判脏，避免误清状态。
                                self.send("markSaved", payload: ["markdown": snapshot.markdown])
                            }
                            AppLog.info("文档已保存: \(url.path)")
                            if previousDocumentURL?.standardizedFileURL.path != url.standardizedFileURL.path {
                                self.onAcquiredFileURL?(url)
                            }
                            completion?(true)
                        } catch {
                            self.externalChangeTracker.cancelSelfWrite()
                            if let restoreURL = DocumentWriteWatchPolicy.originalDocumentURL(
                                previousDocumentURL: previousDocumentURL
                            ) {
                                self.startExternalChangeWatch(
                                    for: restoreURL,
                                    acceptingCurrentVersion: false
                                )
                                self.handleExternalChangeEvent(for: restoreURL)
                            }
                            self.presentError(L10n.f("保存失败：%@", error.localizedDescription))
                            completion?(false)
                        }
                    case .failure(let error):
                        self.presentError(L10n.f("获取文档内容失败：%@", error.localizedDescription))
                        completion?(false)
                    }
                    finish()
                }
            }
        }
    }


    func presentError(_ message: String) {
        AppLog.error(message)
        statusText = L10n.t("出错")
        if let window = webView?.window {
            let alert = NSAlert()
            alert.messageText = message
            alert.alertStyle = .warning
            alert.beginSheetModal(for: window)
        }
    }

    // MARK: - 工作区（对应 C# MainForm.Workspace）

    func loadWorkspace(_ path: String) {
        let hadWorkspace = workspace.root != nil
        let sidebarWasVisible = sidebarVisible
        workspace.load(path)
        guard workspace.root != nil else { return }
        if WorkspaceOpenRoutingPolicy.shouldRevealSidebarOnWorkspaceOpen(
            hadWorkspace: hadWorkspace,
            sidebarWasVisible: sidebarWasVisible
        ) {
            sidebarVisible = true
            sidebarTabIndex = 0
            SettingsService.shared.update {
                $0.sidebarVisible = true
                $0.sidebarTab = "workspace"
            }
            onViewStateChanged?()
        }
        SettingsService.shared.addRecentFolder(path)
        SettingsService.shared.update { $0.lastFolder = path }
        AppLog.info("打开工作区: \(path)")
    }

    /// 重新扫描当前工作区（自动刷新 / 手动刷新共用）。
    func rescanWorkspace() {
        workspace.rescan()
    }

    func closeWorkspace() {
        workspace.close()
    }

    func openWorkspaceEntry(_ entry: WorkspaceEntry) {
        if entry.isDirectory {
            return // 由侧边栏展开处理
        }
        let url = URL(fileURLWithPath: entry.path)
        if let hook = workspace.openDocumentRequest {
            // 由窗口层统一处理偏好；空标签窗口也能为“当前标签”模式恢复新标签。
            hook(url)
        } else {
            // 当前标签模式：绕过窗口级路由，原位替换当前标签文档（含保存确认）。
            openDocumentBypassingRouter(at: url)
        }
    }

    @discardableResult
    func moveWorkspaceEntry(from sourceURL: URL, toDirectory targetDirectory: URL) throws -> URL {
        guard let workspaceRoot else { throw WorkspaceMoveError.outsideWorkspace }
        let disposition = try WorkspaceMovePolicy.disposition(
            source: sourceURL,
            targetDirectory: targetDirectory,
            workspaceRoot: URL(fileURLWithPath: workspaceRoot, isDirectory: true)
        )
        guard case .move(let destination) = disposition else {
            return sourceURL.standardizedFileURL.resolvingSymlinksInPath()
        }
        let movesOpenDocument = documentURL?.standardizedFileURL == sourceURL.standardizedFileURL
        if movesOpenDocument { stopExternalChangeWatch() }
        do {
            try FileManager.default.moveItem(at: sourceURL, to: destination)
        } catch {
            if movesOpenDocument, let documentURL { startExternalChangeWatch(for: documentURL) }
            throw error
        }
        if movesOpenDocument {
            documentURL = destination
            statusText = destination.lastPathComponent
            startExternalChangeWatch(for: destination)
            SettingsService.shared.update { $0.lastFile = destination.path }
        }
        workspace.onEntryMoved?(sourceURL.path, destination.path)
        rescanWorkspace()
        return destination
    }

    func scrollToPosition(_ position: Int, headingText: String? = nil) {
        if isSourceMode, let headingText {
            // Positions can become stale when the source editor has been
            // rebuilt or when line wrapping/normalization changed the text.
            // Carry the visible heading as the authoritative source anchor;
            // the offset remains a tie-breaker for duplicate headings.
            execute("scrollToSourceHeading", text: "\(position)\t\(headingText)")
        } else {
            var commandText = "\(position)"
            if let headingText {
                commandText += "\t\(headingText)"
            }
            execute("scrollToPosition", text: commandText)
        }
    }

    // MARK: - 视图状态（对应 Windows 视图菜单）

    func toggleSidebar() {
        if windowSession?.controller?.isFocusMode == true, !sidebarVisible {
            windowSession?.controller?.exitFocusMode()
            sidebarVisible = true
            SettingsService.shared.update({ $0.sidebarVisible = true }, broadcasting: false)
            onViewStateChanged?()
            return
        }
        sidebarVisible.toggle()
        // Visibility changes already drive this window's animation callback.
        // Broadcasting here would run every window's full preference pass during
        // the split-view transition and can expose an unpainted layout frame.
        SettingsService.shared.update(
            { $0.sidebarVisible = sidebarVisible },
            broadcasting: false
        )
        onViewStateChanged?()
    }

    func showWorkspaceTab() {
        windowSession?.controller?.exitFocusMode()
        sidebarVisible = true
        sidebarTabIndex = 0
        SettingsService.shared.update({ $0.sidebarTab = "workspace"; $0.sidebarVisible = true }, broadcasting: false)
        windowSession?.controller?.requestSidebarFocus(.workspace)
        onViewStateChanged?()
    }

    func showWorkspaceView(listMode: Bool) {
        showWorkspaceTab()
        setWorkspaceListMode(listMode)
    }

    func showOutlineTab() {
        windowSession?.controller?.exitFocusMode()
        if outlineDetached {
            windowSession?.controller?.requestSidebarFocus(.detachedOutline)
            return
        }
        sidebarVisible = true
        sidebarTabIndex = 1
        SettingsService.shared.update({ $0.sidebarTab = "outline"; $0.sidebarVisible = true }, broadcasting: false)
        windowSession?.controller?.requestSidebarFocus(.outline)
        onViewStateChanged?()
    }

    func toggleDetachedOutline() {
        if windowSession?.controller?.isFocusMode == true, !outlineDetached {
            windowSession?.controller?.exitFocusMode()
            outlineDetached = true
            SettingsService.shared.update { $0.outlineDetached = true }
            onViewStateChanged?()
            return
        }
        outlineDetached.toggle()
        if outlineDetached, sidebarTabIndex == 1 {
            sidebarTabIndex = 0
            SettingsService.shared.update { $0.sidebarTab = "workspace" }
        }
        SettingsService.shared.update { $0.outlineDetached = outlineDetached }
        onViewStateChanged?()
    }

    func setWorkspaceListMode(_ listMode: Bool) {
        guard workspace.listMode != listMode else { return }
        workspace.setListMode(listMode)
        SettingsService.shared.update { $0.workspaceListMode = listMode }
        onViewStateChanged?()
    }

    func toggleStatusBar() {
        if windowSession?.controller?.isFocusMode == true, !statusBarVisible {
            windowSession?.controller?.exitFocusMode()
            statusBarVisible = true
            SettingsService.shared.update { $0.statusBarVisible = true }
            onViewStateChanged?()
            return
        }
        statusBarVisible.toggle()
        SettingsService.shared.update { $0.statusBarVisible = statusBarVisible }
    }

    func scanWorkspaceDocuments() {
        workspace.scanDocuments()
    }

    func setWorkspaceSortOrder(_ order: WorkspaceSortOrder) {
        guard workspace.sortOrder != order else { return }
        workspace.setSortOrder(order)
        SettingsService.shared.update { $0.workspaceSortOrder = order }
    }

    // MARK: - 工作区条目操作（对应 C# MainForm.Workspace.Entries / Menus）

    func createWorkspaceFile(at directory: URL, kind: NewDocumentKind = .markdown) {
        let suggestedName = Self.availableWorkspaceName(base: L10n.t(kind.defaultFileName), directory: directory)
        presentWorkspaceNameDialog(
            title: L10n.t("新建文件"),
            message: L10n.t("输入文件名："),
            initialValue: suggestedName
        ) { [weak self] requestedName in
            guard let self, let requestedName else { return }
            self.createWorkspaceFile(
                named: Self.workspaceFileName(requestedName, kind: kind),
                at: directory
            )
        }
    }

    private func createWorkspaceFile(named fileName: String, at directory: URL) {
        let url = directory.appendingPathComponent(fileName)
        guard !FileManager.default.fileExists(atPath: url.path) else {
            presentError(L10n.t("同名文件或文件夹已存在。"))
            return
        }
        do {
            try Data().write(to: url)
            openDocument(at: url)
            onWorkspaceEntryCreated?(url)
            rescanWorkspace()
            statusText = L10n.f("已创建文件 %@", fileName)
        } catch {
            presentError(L10n.f("创建文件失败：%@", error.localizedDescription))
        }
    }

    private static func workspaceFileName(_ name: String, kind: NewDocumentKind) -> String {
        let ext = URL(fileURLWithPath: name).pathExtension.lowercased()
        guard ext == "md" || ext == "markdown" || ext == "txt" else {
            return name + ".\(kind.fileExtension)"
        }
        return name
    }

    func createWorkspaceFolder(at directory: URL) {
        let folderName = Self.availableWorkspaceName(base: L10n.t("新建文件夹"), directory: directory)
        let url = directory.appendingPathComponent(folderName)
        do {
            try FileManager.default.createDirectory(at: url, withIntermediateDirectories: false)
            onWorkspaceEntryCreated?(url)
            rescanWorkspace()
            statusText = L10n.f("已创建文件夹 %@", folderName)
            renameWorkspaceEntry(
                WorkspaceEntry(name: folderName, path: url.path, isDirectory: true),
                initialValue: folderName,
                dialogTitle: L10n.t("新建文件夹"),
                dialogMessage: L10n.t("输入新名称：")
            )
        } catch {
            presentError(L10n.f("创建文件夹失败：%@", error.localizedDescription))
        }
    }

    func renameWorkspaceEntry(
        _ entry: WorkspaceEntry,
        initialValue: String? = nil,
        dialogTitle: String = L10n.t("重命名"),
        dialogMessage: String = L10n.t("输入新名称：")
    ) {
        presentWorkspaceNameDialog(
            title: dialogTitle,
            message: dialogMessage,
            initialValue: initialValue ?? entry.name
        ) { [weak self] name in
            guard let self, let name, !name.isEmpty, name != entry.name else { return }
            self.renameWorkspaceEntry(entry, to: name)
        }
    }

    func renameWorkspaceEntry(_ entry: WorkspaceEntry, to requestedName: String) {
        guard workspace.root.map({ FileIdentityPolicy.identity(forPath: $0) != FileIdentityPolicy.identity(forPath: entry.path) }) ?? true else { return }
        let trimmed = requestedName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed != entry.name else { return }
        let source = URL(fileURLWithPath: entry.path)
        let name: String
        if entry.isDirectory || source.pathExtension.isEmpty {
            name = trimmed
        } else {
            let base = URL(fileURLWithPath: trimmed).deletingPathExtension().lastPathComponent
            name = base + "." + source.pathExtension
        }
        let destination = source.deletingLastPathComponent().appendingPathComponent(name)
        guard !FileManager.default.fileExists(atPath: destination.path) else {
            presentError(L10n.t("同名文件或文件夹已存在。"))
            return
        }
        do {
            try FileManager.default.moveItem(at: source, to: destination)
            workspace.onEntryMoved?(source.path, destination.path)
            rescanWorkspace()
            statusText = L10n.f("已重命名为 %@", name)
        } catch {
            presentError(L10n.f("重命名失败：%@", error.localizedDescription))
        }
    }

    func adoptRenamedFile(from oldURL: String, to newURL: String) {
        guard let current = (documentURL ?? pendingInitialPreparedDocument?.url ?? pendingInitialDetachedDocument?.fileURL)?.standardizedFileURL.path,
              current == oldURL || current.hasPrefix(oldURL + "/") else { return }
        stopExternalChangeWatch()
        fileOperationEpoch = UUID()
        documentURL = URL(fileURLWithPath: newURL + String(current.dropFirst(oldURL.count)))
        if let prepared = pendingInitialPreparedDocument {
            var moved = PreparedDocument(url: documentURL!, markdown: prepared.markdown,
                                         encoding: prepared.encoding, isReadOnly: prepared.isReadOnly)
            moved.isReadOnlyLocked = prepared.isReadOnlyLocked
            pendingInitialPreparedDocument = moved
        }
        if let pending = pendingInitialDetachedDocument {
            pendingInitialDetachedDocument = RestartDocument(markdown: pending.markdown, fileURL: documentURL,
                readOnly: pending.readOnly, encoding: pending.encoding, kind: pending.kind,
                initialDirty: pending.initialDirty, readOnlyLocked: pending.readOnlyLocked)
        }
        statusText = documentURL?.lastPathComponent ?? statusText
        startExternalChangeWatch(for: documentURL!)
    }

    func deleteWorkspaceEntry(_ entry: WorkspaceEntry) {
        guard workspace.root.map({ FileIdentityPolicy.identity(forPath: $0) != FileIdentityPolicy.identity(forPath: entry.path) }) ?? true else { return }
        guard let window = webView?.window else { return }
        let alert = NSAlert()
        alert.messageText = L10n.f("确定要删除“%@”吗？", entry.name)
        alert.alertStyle = .warning
        alert.addButton(withTitle: L10n.t("删除"))
        alert.addButton(withTitle: L10n.t("取消"))
        alert.buttons.first?.hasDestructiveAction = true
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn, let self else { return }
            let url = URL(fileURLWithPath: entry.path)
            do {
                // Capture suspended buffers before the only copy on disk moves
                // to Trash. Live editors are retained, never reloaded/cleared.
                let snapshots = try AppWindowManager.shared.prepareWorkspaceDeletion(at: url, isDirectory: entry.isDirectory)
                try FileManager.default.trashItem(at: url, resultingItemURL: nil)
                for controller in AppWindowManager.shared.windowControllers {
                    controller.detachDeletedWorkspaceDocuments(at: url, isDirectory: entry.isDirectory, snapshots: snapshots)
                }
                self.rescanWorkspace()
                self.statusText = L10n.f("已删除 %@", entry.name)
            } catch {
                self.presentError(L10n.f("删除失败：%@", error.localizedDescription))
            }
        }
    }

    /// A deleted backing file becomes an editable, unsaved copy in the same
    /// editor. Do not reload: that would discard selection and undo history.
    func detachDeletedBackingFile(preservedMarkdown: String? = nil) {
        stopExternalChangeWatch()
        fileOperationEpoch = UUID()
        if !isReady, let markdown = preservedMarkdown {
            let encoding = pendingInitialPreparedDocument?.encoding ?? pendingInitialDetachedDocument?.encoding ?? documentEncoding
            let kind = pendingInitialDetachedDocument?.kind ?? documentURL.map { NewDocumentKind.from(fileExtension: $0.pathExtension) } ?? newDocumentKind
            pendingInitialPreparedDocument = nil
            pendingInitialDetachedDocument = RestartDocument(
                markdown: markdown, fileURL: nil, readOnly: false, encoding: encoding,
                kind: kind, initialDirty: true, readOnlyLocked: false
            )
        }
        documentURL = nil
        isReadOnlyLocked = false
        applyReadOnlyMode(false)
        hasUnsavedMetadataChanges = true
        isDirty = true
        startRecoveryTimer()
        flushRecoverySnapshotNow()
    }

    func copyWorkspaceEntryPath(_ entry: WorkspaceEntry) {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(entry.path, forType: .string)
        statusText = L10n.t("路径已复制")
    }

    /// 复制受支持文本文件的内容到剪贴板（仅 md/txt/markdown）。
    func copyWorkspaceEntryContent(_ entry: WorkspaceEntry) {
        guard !entry.isDirectory else { return }
        let ext = (entry.path as NSString).pathExtension.lowercased()
        guard ["md", "txt", "markdown"].contains(ext) else {
            statusText = L10n.t("无法复制该文件内容")
            return
        }
        let identity = FileIdentityPolicy.identity(forPath: entry.path)
        let owner = AppWindowManager.shared.windowSessions.values.first { $0.workspace === workspace }
        if let tab = owner?.tabStore.tab(withIdentity: identity), let editor = owner?.session(for: tab.tabID), editor.isReady {
            editor.requestSnapshot { [weak self] result in
                guard case .success(let text) = result else { self?.statusText = L10n.t("无法复制该文件内容"); return }
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(text, forType: .string)
                self?.statusText = L10n.f("已复制内容 %@", entry.name)
            }
            return
        }
        if let tab = owner?.tabStore.tab(withIdentity: identity),
           let snapshotFileName = tab.snapshotFileName,
           let markdown = SessionSnapshotIO.read(fileName: snapshotFileName) {
            let pasteboard = NSPasteboard.general
            pasteboard.clearContents()
            pasteboard.setString(markdown, forType: .string)
            statusText = L10n.f("已复制内容 %@", entry.name)
            return
        }
        guard let text = try? PreparedDocument.read(from: URL(fileURLWithPath: entry.path)).markdown else {
            statusText = L10n.t("无法复制该文件内容")
            return
        }
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(text, forType: .string)
        statusText = L10n.f("已复制内容 %@", entry.name)
    }

    func openWorkspaceEntryInNewWindow(_ entry: WorkspaceEntry) {
        if entry.isDirectory {
            let controller = AppWindowManager.shared.newWindow()
            controller.session.loadWorkspace(entry.path)
            return
        }
        _ = AppWindowManager.shared.newWindow(documentPath: entry.path)
    }

    /// 用系统共享面板分享文件（AirDrop/邮件/信息等）。
    func shareWorkspaceEntry(
        _ entry: WorkspaceEntry,
        sourceView: NSView? = nil,
        sourceRect: NSRect? = nil
    ) {
        guard !entry.isDirectory else { return }
        guard let anchorView = sourceView ?? webView?.window?.contentView else { return }
        let anchorRect = sourceRect ?? anchorView.bounds
        let picker = NSSharingServicePicker(items: [URL(fileURLWithPath: entry.path)])
        picker.show(relativeTo: anchorRect, of: anchorView, preferredEdge: .maxX)
    }

    func openWorkspaceEntryInFinder(_ entry: WorkspaceEntry) {
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: entry.path)])
    }

    /// 从 Finder 拖入文件：把支持的文件复制到目标目录（对齐 Windows Workspace DropFiles）。
    func importFiles(from urls: [URL], to directory: URL) {
        guard let root = workspaceRoot else { return }
        let rootURL = URL(fileURLWithPath: root, isDirectory: true).standardizedFileURL
        let target = directory.standardizedFileURL
        guard target == rootURL || target.path.hasPrefix(rootURL.path + "/") else {
            presentError(L10n.t("无法导入到工作区之外"))
            return
        }
        var importedCount = 0
        for url in urls {
            let ext = url.pathExtension.lowercased()
            guard ["md", "txt", "markdown"].contains(ext) else { continue }
            let fileName = Self.availableWorkspaceName(base: url.lastPathComponent, directory: target)
            do {
                try FileManager.default.copyItem(at: url, to: target.appendingPathComponent(fileName))
                importedCount += 1
            } catch {
                presentError(L10n.f("导入失败：%@", error.localizedDescription))
            }
        }
        if importedCount > 0 {
            rescanWorkspace()
            statusText = L10n.f("已导入 %d 个文件", importedCount)
        }
    }

    private func presentWorkspaceNameDialog(
        title: String,
        message: String,
        initialValue: String,
        completion: @escaping (String?) -> Void
    ) {
        guard let window = workspace.windowProvider() ?? webView?.window else {
            completion(nil)
            return
        }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = message
        alert.alertStyle = .informational
        alert.addButton(withTitle: L10n.t("确定"))
        alert.addButton(withTitle: L10n.t("取消"))
        let field = NSTextField(string: initialValue)
        field.frame = NSRect(x: 0, y: 0, width: 340, height: 24)
        alert.accessoryView = field
        alert.window.initialFirstResponder = field
        let okButton = alert.buttons.first
        okButton?.isEnabled = false
        var validationToken: NSObjectProtocol?
        validationToken = bindAlertInputValidation(field: field, button: okButton) {
            !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        }
        alert.beginSheetModal(for: window) { response in
            if let token = validationToken {
                NotificationCenter.default.removeObserver(token)
            }
            guard response == .alertFirstButtonReturn else {
                completion(nil)
                return
            }
            completion(field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines))
        }
    }

    private static func availableWorkspaceName(base: String, directory: URL) -> String {
        let fm = FileManager.default
        if !fm.fileExists(atPath: directory.appendingPathComponent(base).path) {
            return base
        }
        let ext = (base as NSString).pathExtension
        let stem = (base as NSString).deletingPathExtension
        var index = 2
        while true {
            let candidate = ext.isEmpty ? "\(stem) \(index)" : "\(stem) \(index).\(ext)"
            if !fm.fileExists(atPath: directory.appendingPathComponent(candidate).path) {
                return candidate
            }
            index += 1
        }
    }

    // MARK: - 数学公式（对应 Windows InsertMath / EditMath）

    /// 行内代码使用共享标记切换；空选区不弹窗、不修改已有内容。
    func insertInlineCode() {
        executeInlineFormat("toggleCode")
    }

    /// 插入数学公式：交给共享编辑器创建节点并直接打开浮层。
    func insertMath(isBlock: Bool) {
        let command = isBlock ? "insertMathBlock" : "insertMathInline"
        execute(command)
        statusText = isBlock ? L10n.t("已插入段间公式") : L10n.t("已插入行内公式")
    }

    /// 编辑选中的公式：复用共享编辑器的节点浮层。
    func editMath() {
        execute("editMath")
        statusText = L10n.t("公式浮层已打开")
    }

    /// 只修改段间公式编号，不重新编辑 LaTeX（对应 Windows SetMathNumber）。
    func setMathNumber() {
        guard mathBlock, !isSourceMode, !isReadOnly, let window = webView?.window else { return }
        let alert = NSAlert()
        alert.messageText = L10n.t("公式编号")
        alert.addButton(withTitle: L10n.t("确定"))
        alert.addButton(withTitle: L10n.t("取消"))
        let numberField = NSTextField(string: mathNumber ?? "")
        numberField.placeholderString = "1 或 1.1"
        numberField.bezelStyle = .roundedBezel
        DialogTextFieldStyle.apply(to: numberField)
        alert.accessoryView = numberField
        alert.window.initialFirstResponder = numberField
        let okButton = alert.buttons.first
        okButton?.isEnabled = false
        let validationToken = bindAlertInputValidation(field: numberField, button: okButton) {
            Self.isValidMathNumberTag($0)
        }
        alert.beginSheetModal(for: window) { [weak self] response in
            NotificationCenter.default.removeObserver(validationToken)
            guard response == .alertFirstButtonReturn, let self else { return }
            let number = numberField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            guard Self.isValidMathNumberTag(number) else {
                self.statusText = L10n.t("公式编号必须是 1 或 1.1 格式")
                return
            }
            self.execute("setMathNumber", text: number)
            self.statusText = L10n.t("公式编号已更新")
        }
    }

    /// 重新加载共享编辑器 WebView，并回放快照中的当前 Markdown。
    func restartEditor() {
        guard isReady, webView != nil else { return }
        requestSnapshot { [weak self] result in
            guard let self else { return }
            guard case .success(let markdown) = result else {
                self.statusText = L10n.t("编辑器重启失败")
                return
            }
            self.pendingRestartDocument = RestartDocument(
                markdown: markdown,
                fileURL: self.documentURL,
                readOnly: self.isReadOnly,
                encoding: self.documentEncoding,
                kind: self.newDocumentKind,
                initialDirty: self.isDirty,
                readOnlyLocked: self.isReadOnlyLocked
            )
            self.isReady = false
            self.cancelPendingPasteCommands()
            self.isRestartingEditor = true
            // 保持“初始文档已处理”状态，让 ready 后进入快照回放分支，
            // 而不是把重启误解为一次新的启动动作。
            self.didLoadInitialDocument = true
            (self.webView?.superview as? EditorWebContainerView)?.prepareForReload()
            self.webView?.reload()
        }
    }

    func toggleEditorFocusMode() {
        guard !isPlainText else { return }
        isEditorFocusMode.toggle()
        windowSession?.updateViewState(from: self)
        execute("setEditorFocusMode", text: isEditorFocusMode ? "1" : "0")
        statusText = L10n.t(isEditorFocusMode ? "段落专注模式已开启" : "段落专注模式已关闭")
        NativeMenuBuilder.refreshIfNeeded()
    }

    func toggleTypewriterMode() {
        guard !isPlainText else { return }
        isTypewriterMode.toggle()
        windowSession?.updateViewState(from: self)
        execute("setEditorTypewriterMode", text: isTypewriterMode ? "1" : "0")
        statusText = L10n.t(isTypewriterMode ? "打字机模式已开启" : "打字机模式已关闭")
        NativeMenuBuilder.refreshIfNeeded()
    }

    func applyWindowViewState(zoom: Int, focus: Bool, typewriter: Bool) {
        if zoomPercent != zoom { applyZoom(zoom) }
        isEditorFocusMode = focus
        isTypewriterMode = typewriter
        execute("setEditorFocusMode", text: focus ? "1" : "0")
        execute("setEditorTypewriterMode", text: typewriter ? "1" : "0")
        notify()
    }

    /// 公式编号合法性：留空合法；否则必须是 1 / 1.1 式的分级 ASCII 数字编号。
    static func isValidMathNumberTag(_ value: String) -> Bool {
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return true }
        let parts = trimmed.split(separator: ".", omittingEmptySubsequences: false)
        return !parts.isEmpty && parts.allSatisfy { part in
            !part.isEmpty && part.allSatisfy { $0.isASCII && $0.isNumber }
        }
    }

    /// 编辑表格标题（对应 Windows EditTableCaption）。
    func editTableCaption() {
        presentCaptionDialog(title: L10n.t("编辑表格标题"), command: "setTableCaption")
    }

    /// 编辑图片标题（对应 Windows EditImageCaption）。
    func editImageCaption() {
        presentCaptionDialog(title: L10n.t("编辑图片标题"), command: "setImageCaption")
    }

    private func presentCaptionDialog(title: String, command: String) {
        guard let window = webView?.window else { return }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = L10n.t("输入标题：")
        alert.alertStyle = .informational
        alert.addButton(withTitle: L10n.t("确定"))
        alert.addButton(withTitle: L10n.t("取消"))
        let field = NSTextField(string: caption ?? "")
        field.frame = NSRect(x: 0, y: 0, width: 340, height: 24)
        field.placeholderString = L10n.t("标题")
        alert.accessoryView = field
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn, let self else { return }
            let text = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            self.execute(command, text: text)
            self.statusText = L10n.t("标题已更新")
        }
    }

    // MARK: - 插入链接 / 图片（对应 Windows LinkInputDialog / InsertImage）

    func insertLink(initialAddress: String? = nil) {
        guard let window = webView?.window else { return }
        let alert = NSAlert()
        alert.messageText = L10n.t("插入超链接")
        alert.informativeText = L10n.t("输入链接地址：")
        alert.alertStyle = .informational
        alert.addButton(withTitle: L10n.t("确定"))
        alert.addButton(withTitle: L10n.t("取消"))
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 280, height: 24))
        field.stringValue = initialAddress ?? ""
        field.placeholderString = "https://example.com"
        alert.accessoryView = field
        alert.window.initialFirstResponder = field
        let okButton = alert.buttons.first
        okButton?.isEnabled = false
        var validationToken: NSObjectProtocol?
        validationToken = bindAlertInputValidation(field: field, button: okButton) { text in
            LocalLinkPolicy.isAllowedAddress(text)
        }
        alert.beginSheetModal(for: window) { [weak self] response in
            if let token = validationToken {
                NotificationCenter.default.removeObserver(token)
            }
            guard response == .alertFirstButtonReturn else { return }
            let text = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            self?.execute("setLink", text: text)
        }
    }

    func insertImageFromPicker() {
        guard let window = webView?.window else { return }
        let panel = NSOpenPanel()
        panel.title = L10n.t("插入图片")
        panel.allowedContentTypes = ImageImportPolicy.contentTypes
        panel.allowsMultipleSelection = false
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            self?.insertImageFile(at: url)
        }
    }

    private var insertUrlObserver: NSObjectProtocol?

    /// 插入来自互联网的图片（对应 Windows InsertImageFromUrlAsync）：
    /// 直接以 Markdown 图片语法插入 URL（不下载），由前端渲染在线图片。
    func insertImageFromUrl() {
        guard let window = webView?.window else { return }
        let alert = NSAlert()
        alert.messageText = L10n.t("插入来自互联网的图片")
        alert.informativeText = L10n.t("请输入图片URL：")
        alert.alertStyle = .informational
        alert.addButton(withTitle: L10n.t("插入"))
        alert.addButton(withTitle: L10n.t("取消"))

        // 注意：NSAlert 的 accessoryView 需用显式 frame（Auto Layout 的 NSStackView 会塌陷为 0 高，输入框不可见）
        let accessory = NSView(frame: NSRect(x: 0, y: 0, width: 380, height: 28))
        let urlField = NSTextField(string: "")
        urlField.frame = NSRect(x: 0, y: 0, width: 380, height: 24)
        urlField.placeholderString = "https://example.com/image.png"
        accessory.addSubview(urlField)

        alert.accessoryView = accessory
        alert.window.initialFirstResponder = urlField

        let insertButton = alert.buttons.first
        insertUrlObserver = bindAlertInputValidation(field: urlField, button: insertButton) { text in
            let text = text.trimmingCharacters(in: .whitespaces)
            let valid = URL(string: text).map { $0.scheme == "http" || $0.scheme == "https" } ?? false
            return valid
        }

        alert.beginSheetModal(for: window) { [weak self] response in
            if let token = self?.insertUrlObserver {
                NotificationCenter.default.removeObserver(token)
                self?.insertUrlObserver = nil
            }
            guard response == .alertFirstButtonReturn else { return }
            let url = urlField.stringValue.trimmingCharacters(in: .whitespaces)
            guard URL(string: url).map({ $0.scheme == "http" || $0.scheme == "https" }) ?? false else {
                self?.presentError(L10n.t("仅支持 http/https 图片地址"))
                return
            }
            self?.execute("insertImage", text: url + "\n图片")
            self?.statusText = L10n.t("图片已插入文档")
        }
    }

    /// 让对话框的确认按钮随输入有效性启用/禁用（空值、非法值一律不可确认）。
    func bindAlertInputValidation(
        field: NSTextField,
        button: NSButton?,
        validate: @escaping (String) -> Bool
    ) -> NSObjectProtocol {
        let token = NotificationCenter.default.addObserver(
            forName: NSControl.textDidChangeNotification,
            object: field,
            queue: .main
        ) { [weak button] _ in
            button?.isEnabled = validate(field.stringValue)
        }
        button?.isEnabled = validate(field.stringValue)
        return token
    }

    func openRecentFile(_ path: String) {
        let url = URL(fileURLWithPath: path)
        if SettingsService.shared.settings.externalFileOpenMode == .currentWindow {
            openDocumentBypassingRouter(at: url)
        } else {
            openDocument(at: url)
        }
    }

    func openRecentFolder(_ path: String) {
        loadWorkspace(path)
    }

    /// 文件菜单中的“重命名”复用侧栏工作区条目的重命名对话框和移动规则。
    func renameActiveDocument() {
        guard DocumentRenamePolicy.canRenameActiveDocument(
            hasFileURL: documentURL != nil,
            isReadOnly: isReadOnly
        ), let url = documentURL else { return }
        renameWorkspaceEntry(
            WorkspaceEntry(name: url.lastPathComponent, path: url.path, isDirectory: false)
        )
    }

    /// 导入主题（对齐 Windows AddThemeFromFile）：选择 CSS 复制到用户主题目录，并刷新样式。
    func importTheme() {
        guard let window = webView?.window else { return }
        guard let dir = ResourceLocator.userThemesDirectory else {
            presentError(L10n.t("未找到主题样式文件夹"))
            return
        }
        let panel = NSOpenPanel()
        panel.title = L10n.t("选择主题 CSS 文件")
        if let cssType = UTType(filenameExtension: "css") {
            panel.allowedContentTypes = [cssType]
        }
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let source = panel.url else { return }
            self?.validateAndImportTheme(from: source, to: dir, window: window)
        }
    }

    /// 校验主题文件名与内容后导入；不合格时弹窗提示、不复制。
    private func validateAndImportTheme(from source: URL, to dir: URL, window: NSWindow) {
        let fileName = source.lastPathComponent
        guard StyleManager.isThemeFileName(fileName),
              let css = try? String(contentsOf: source, encoding: .utf8),
              StyleManager.isValidThemeContent(css) else {
            let alert = NSAlert()
            alert.messageText = L10n.t("不是有效的主题文件")
            alert.informativeText = L10n.t("请选择 colors-*.css 文件，且内容需包含 @type: color-theme 标记或至少一个可解析的颜色变量。")
            alert.alertStyle = .warning
            alert.beginSheetModal(for: window)
            return
        }
        let dest = dir.appendingPathComponent(fileName)
        if FileManager.default.fileExists(atPath: dest.path) {
            let alert = NSAlert()
            alert.messageText = L10n.f("主题文件“%@”已存在，是否覆盖？", dest.lastPathComponent)
            alert.alertStyle = .warning
            alert.addButton(withTitle: L10n.t("覆盖"))
            alert.addButton(withTitle: L10n.t("取消"))
            alert.buttons.first?.hasDestructiveAction = true
            alert.beginSheetModal(for: window) { resp in
                guard resp == .alertFirstButtonReturn else { return }
                self.copyThemeFile(from: source, to: dest)
            }
        } else {
            copyThemeFile(from: source, to: dest)
        }
    }

    private func copyThemeFile(from source: URL, to dest: URL) {
        do {
            try? FileManager.default.removeItem(at: dest)
            try FileManager.default.copyItem(at: source, to: dest)
            statusText = L10n.f("已添加主题：%@", dest.lastPathComponent)
            AppWindowManager.shared.reloadStyles()
        } catch {
            presentError(L10n.f("无法复制主题文件：%@", error.localizedDescription))
        }
    }

    /// 打开用户主题目录（可写，可放入自定义 colors-*.css，重启后生效）。
    func revealThemeFolder() {
        guard let dir = ResourceLocator.userThemesDirectory else { return }
        NSWorkspace.shared.open(dir)
    }

    func showShortcuts() {
        AppWindowManager.shared.showShortcuts()
    }

    // MARK: - 初始文档

    /// 供窗口控制器在展示后调用：记录初始加载意图，编辑器就绪后真正执行。
    func openInitialDocument(path: String? = nil) {
        startFollowingSystemAppearance()
        if let path {
            pendingInitialOpenPath = path
        } else {
            useStartupAction = true
        }
        if isReady {
            runInitialLoad()
        }
    }

    /// 手动新建窗口使用的空白文档意图；不参与启动动作或会话恢复。
    func openBlankDocument() {
        startFollowingSystemAppearance()
        pendingInitialOpenPath = nil
        pendingInitialPreparedDocument = nil
        pendingInitialSelection = nil
        pendingInitialDetachedDocument = nil
        useStartupAction = false
        if isReady {
            newDocument()
        }
    }

    /// 供窗口控制器在展示后调用：直接装载已预读的文档（绕过一次性启动解析器）。
    func openInitialDocument(prepared: PreparedDocument, selection: PendingDocumentSelection? = nil) {
        startFollowingSystemAppearance()
        pendingInitialPreparedDocument = prepared
        pendingInitialSelection = selection
        if isReady {
            runInitialLoad()
        }
    }

    /// 标签拖出新窗口时使用：保留未保存内容、脏状态、只读状态和双模式选区。
    func openInitialDocument(
        markdown: String,
        fileURL: URL?,
        readOnly: Bool,
        readOnlyLocked: Bool? = nil,
        encoding: String?,
        documentKind: NewDocumentKind?,
        initialDirty: Bool,
        selection: PendingDocumentSelection?,
        newLine: String? = nil
    ) {
        startFollowingSystemAppearance()
        pendingInitialDetachedDocument = RestartDocument(
            markdown: markdown,
            fileURL: fileURL,
            readOnly: readOnly,
            encoding: encoding,
            kind: documentKind,
            initialDirty: initialDirty,
            readOnlyLocked: readOnlyLocked,
            newLine: newLine
        )
        pendingInitialSelection = selection
        if isReady {
            runInitialLoad()
        }
    }

    private func loadInitialDocument() {
        runInitialLoad()
    }

    private func runInitialLoad() {
        guard !didRunInitialLoad else { return }
        didRunInitialLoad = true

        if let prepared = pendingInitialPreparedDocument {
            loadPreparedDocument(prepared, selection: pendingInitialSelection)
            return
        }

        if let detached = pendingInitialDetachedDocument {
            pendingInitialDetachedDocument = nil
            loadDocument(
                markdown: detached.markdown,
                fileURL: detached.fileURL,
                readOnly: detached.readOnly,
                readOnlyLocked: detached.readOnlyLocked,
                encoding: detached.encoding,
                documentKind: detached.kind,
                initialDirty: detached.initialDirty,
                visualSelectionFrom: pendingInitialSelection?.visualFrom,
                visualSelectionTo: pendingInitialSelection?.visualTo,
                sourceSelectionFrom: pendingInitialSelection?.sourceFrom,
                sourceSelectionTo: pendingInitialSelection?.sourceTo,
                newLine: detached.newLine
            )
            return
        }

        let explicitPath = pendingInitialOpenPath ?? Self.argumentValue("--open")
        if useStartupAction || explicitPath != nil {
            if !AppWindowManager.shared.performStartupAction(for: self, explicitFile: explicitPath) {
                newDocument()
            }
            return
        }
        newDocument()
    }

    static func argumentValue(_ name: String) -> String? {
        let arguments = CommandLine.arguments
        guard let index = arguments.firstIndex(of: name), index + 1 < arguments.count else {
            return nil
        }
        return arguments[index + 1]
    }

}

extension EditorSession: ThemeSettingsSession {
    var defaultLightThemeID: String {
        SettingsService.shared.settings.defaultLightThemeID
    }

    var defaultDarkThemeID: String {
        SettingsService.shared.settings.defaultDarkThemeID
    }

    func setFollowSystemTheme(_ enabled: Bool) {
        guard isFollowSystemTheme != enabled else { return }
        let rendered = currentThemeId
        SettingsService.shared.update {
            if !enabled, let rendered, !rendered.isEmpty { $0.colorTheme = rendered }
            $0.followSystemTheme = enabled
        }
        AppWindowManager.shared.applyThemeModeToAll()
        NativeMenuBuilder.refreshIfNeeded()
    }

    func setDefaultLightThemeID(_ id: String) {
        SettingsService.shared.update { $0.defaultLightThemeID = id }
        if isFollowSystemTheme {
            AppWindowManager.shared.applyThemeModeToAll()
        }
    }

    func setDefaultDarkThemeID(_ id: String) {
        SettingsService.shared.update { $0.defaultDarkThemeID = id }
        if isFollowSystemTheme {
            AppWindowManager.shared.applyThemeModeToAll()
        }
    }
}
