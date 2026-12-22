import AppKit
import UniformTypeIdentifiers

struct PreferencesRestoration: Equatable {
    let selectedPageIndex: Int
    let frame: NSRect
}

/// 标签拖拽命中某个窗口标签栏的结果。
struct TabStripHit {
    let controller: EditorWindowController
    let tabBar: TabBarController
    let index: Int
}

struct PreferencesRefreshState {
    let selectedPageIndex: Int
    let frame: NSRect
    let wasVisible: Bool

    var restoration: PreferencesRestoration? {
        wasVisible ? PreferencesRestoration(selectedPageIndex: selectedPageIndex, frame: frame) : nil
    }
}

/// 多窗口管理器：持有所有编辑器窗口，广播偏好设置变更。
final class AppWindowManager {
    static let shared = AppWindowManager()

    private(set) var windowControllers: [EditorWindowController] = []
    private(set) var windowSessions: [EditorWindowController: WindowSession] = [:]
    private var preferencesController: PreferencesWindowController?
    private var recoveryController: RecoveryWindowController?
    private var shortcutController: ShortcutWindowController?
    private var themeSettingsController: ThemeSettingsWindowController?
    private var themeSettingsObservers: [NSObjectProtocol] = []
    private var optionalFontsController: OptionalFontsWindowController?
    private var codeFormatterManagerController: CodeFormatterManagerWindowController?
    private var findPanelController: FindPanelController?
    private var updateCheckController: UpdateCheckController?
    private var startupActionState = StartupActionState()
    private var bootstrapState = StartupBootstrapState()
    private var memoryPressureSource: DispatchSourceMemoryPressure?
    private(set) var isTerminationCommitted = false
    private lazy var sessionScheduler = SessionWriteScheduler(store: .shared)

    init() {
        for name in [NSWindow.didBecomeKeyNotification, NSWindow.didBecomeMainNotification,
                     NSWindow.didResignMainNotification, .themeSettingsDidChange] {
            themeSettingsObservers.append(NotificationCenter.default.addObserver(
                forName: name, object: nil, queue: .main
            ) { [weak self] _ in self?.refreshThemeSettings() })
        }
        themeSettingsObservers.append(NotificationCenter.default.addObserver(
            forName: NSWindow.willCloseNotification, object: nil, queue: .main
        ) { [weak self] _ in
            // Wait for the editor controller to leave windowControllers before resolving context.
            DispatchQueue.main.async { self?.refreshThemeSettings() }
        })
        sessionScheduler.onWriteFailure = { [weak self] tabID in
            self?.markRecoveryUnavailable(tabID: DocumentTabID(tabID))
        }
        sessionScheduler.onSnapshotWritten = { [weak self] tabID, fileName in
            self?.markRecoveryAvailable(tabID: DocumentTabID(tabID), snapshotFileName: fileName)
        }
    }

    deinit {
        themeSettingsObservers.forEach(NotificationCenter.default.removeObserver)
    }

    func markRecoveryUnavailable(tabID: DocumentTabID) {
        for (_, windowSession) in windowSessions {
            guard let tab = windowSession.tabStore.tab(withID: tabID) else { continue }
            tab.recoveryUnavailable = true
            windowSession.controller?.reloadTabBar()
            if let session = windowSession.activeTabSession, windowSession.tabStore.activeTabID == tabID {
                session.statusText = L10n.t("恢复保护暂时不可用")
            }
            return
        }
    }

    func markRecoveryAvailable(tabID: DocumentTabID, snapshotFileName: String? = nil) {
        for (_, windowSession) in windowSessions {
            guard let tab = windowSession.tabStore.tab(withID: tabID) else { continue }
            tab.recoveryUnavailable = false
            if let snapshotFileName { tab.snapshotFileName = snapshotFileName }
            windowSession.controller?.reloadTabBar()
            return
        }
    }

    func startMemoryPressureMonitoring() {
        guard memoryPressureSource == nil else { return }
        let source = DispatchSource.makeMemoryPressureSource(eventMask: [.warning, .critical], queue: .main)
        source.setEventHandler { [weak self] in self?.suspendBackgroundTabsUnderPressure() }
        source.setCancelHandler { }
        source.resume()
        memoryPressureSource = source
    }

    func suspendBackgroundTabsUnderPressure() {
        windowControllers.forEach { $0.suspendBackgroundTabsIfNeeded() }
    }

    /// 跨窗口标签拖拽的命中测试：光标落在哪个窗口的标签栏吸附区内。
    /// 只认仍可见、且开启了多标签栏的窗口，避免拖到隐藏条带上。
    func tabStripHit(globalPoint: NSPoint, excluding excluded: TabBarController? = nil) -> TabStripHit? {
        for controller in windowControllers {
            guard let tabBar = controller.tabBarController,
                  tabBar !== excluded,
                  let window = controller.window,
                  window.isVisible,
                  !tabBar.isHidden,
                  tabBar.alphaValue > 0 else { continue }
            let region = TabDetachPolicy.stripRegion(stripGlobalRect: tabBar.stripGlobalRect)
            guard region.contains(globalPoint) else { continue }
            return TabStripHit(
                controller: controller,
                tabBar: tabBar,
                index: tabBar.insertionIndex(forGlobalPoint: globalPoint)
            )
        }
        return nil
    }

    func newWindow(documentPath: String? = nil) -> EditorWindowController {
        let windowSession = WindowSession()
        let session = EditorSession(workspace: windowSession.workspace)
        let controller = EditorWindowController(session: session)
        windowSession.controller = controller
        let tab = DocumentTab(
            path: nil,
            title: L10n.t("未命名"),
            encoding: SettingsService.shared.settings.defaultEncoding,
            newLine: DocumentNewLinePolicy.style(from: SettingsService.shared.settings.newLineStyle).rawValue
        )
        tab.untitledSequence = windowSession.tabStore.nextUntitledSequence()
        windowSession.tabStore.append(tab)
        windowSession.attach(session: session, to: tab.tabID)
        controller.windowSession = windowSession
        session.openViaWindow = { [weak windowSession] url in
            windowSession?.requestOpenFile(url)
        }
        session.workspace.windowProvider = { [weak controller] in controller?.window }
        windowSession.onOpenFile = { [weak controller] resolution, url in
            controller?.handleOpenResolution(resolution, url: url)
        }
        windowControllers.append(controller)
        windowSessions[controller] = windowSession
        controller.onWindowClose = { [weak self] closed in
            self?.windowControllers.removeAll { $0 === closed }
            self?.windowSessions.removeValue(forKey: closed)
        }
        controller.showWindow(nil)
        switch NewWindowDocumentPolicy.intent(documentPath: documentPath) {
        case .blank:
            controller.openBlankDocument()
        case .open(let path):
            controller.openInitialDocument(path: path)
        }
        return controller
    }

    /// 为拖出的标签创建新窗口；新窗口装载快照前不创建占位空白文档。
    /// - Parameter windowOrigin: 撕下时新窗口的期望原点（屏幕坐标）；给出时窗口贴着光标出现。
    func newWindow(
        detachedDocument: DetachedTabDocument,
        at windowOrigin: NSPoint? = nil
    ) -> EditorWindowController {
        let windowSession = WindowSession()
        let session = EditorSession(workspace: windowSession.workspace)
        let controller = EditorWindowController(session: session)
        windowSession.controller = controller
        let tab = DocumentTab(
            path: detachedDocument.fileURL?.path,
            title: detachedDocument.title,
            encoding: detachedDocument.encoding,
            newLine: detachedDocument.newLine,
            untitledSequence: detachedDocument.untitledSequence
        )
        tab.isDirty = detachedDocument.isDirty
        tab.isReadOnly = detachedDocument.isReadOnly
        tab.isReadOnlyLocked = detachedDocument.isReadOnlyLocked ?? detachedDocument.isReadOnly
        tab.visualSelectionFrom = detachedDocument.selection?.visualFrom
        tab.visualSelectionTo = detachedDocument.selection?.visualTo
        tab.sourceSelectionFrom = detachedDocument.selection?.sourceFrom
        tab.sourceSelectionTo = detachedDocument.selection?.sourceTo
        windowSession.tabStore.append(tab)
        windowSession.attach(session: session, to: tab.tabID)
        controller.windowSession = windowSession
        session.openViaWindow = { [weak windowSession] url in
            windowSession?.requestOpenFile(url)
        }
        session.workspace.windowProvider = { [weak controller] in controller?.window }
        windowSession.onOpenFile = { [weak controller] resolution, url in
            controller?.handleOpenResolution(resolution, url: url)
        }
        windowControllers.append(controller)
        windowSessions[controller] = windowSession
        controller.onWindowClose = { [weak self] closed in
            self?.windowControllers.removeAll { $0 === closed }
            self?.windowSessions.removeValue(forKey: closed)
        }
        controller.showWindow(nil)
        session.openInitialDocument(
            markdown: detachedDocument.markdown,
            fileURL: detachedDocument.fileURL,
            readOnly: detachedDocument.isReadOnly,
            readOnlyLocked: detachedDocument.isReadOnlyLocked,
            encoding: detachedDocument.encoding,
            documentKind: detachedDocument.documentKind,
            initialDirty: detachedDocument.isDirty,
            selection: detachedDocument.selection
        )
        controller.activateTab(tab.tabID, animated: false)
        if let windowOrigin {
            controller.placeWindow(origin: windowOrigin)
        }
        return controller
    }

    func newWindow(preparedDocument: PreparedDocument) -> EditorWindowController {
        let windowSession = WindowSession()
        let session = EditorSession(workspace: windowSession.workspace)
        let controller = EditorWindowController(session: session)
        windowSession.controller = controller
        let tab = DocumentTab(
            path: nil,
            title: L10n.t("未命名"),
            encoding: SettingsService.shared.settings.defaultEncoding,
            newLine: DocumentNewLinePolicy.style(from: SettingsService.shared.settings.newLineStyle).rawValue
        )
        tab.untitledSequence = windowSession.tabStore.nextUntitledSequence()
        windowSession.tabStore.append(tab)
        windowSession.attach(session: session, to: tab.tabID)
        controller.windowSession = windowSession
        session.openViaWindow = { [weak windowSession] url in
            windowSession?.requestOpenFile(url)
        }
        session.workspace.windowProvider = { [weak controller] in controller?.window }
        windowSession.onOpenFile = { [weak controller] resolution, url in
            controller?.handleOpenResolution(resolution, url: url)
        }
        windowControllers.append(controller)
        windowSessions[controller] = windowSession
        controller.onWindowClose = { [weak self] closed in
            self?.windowControllers.removeAll { $0 === closed }
            self?.windowSessions.removeValue(forKey: closed)
        }
        controller.showWindow(nil)
        controller.openInitialDocument(prepared: preparedDocument)
        return controller
    }

    /// 顺序处理所有编辑器窗口的未保存文档后，回复 AppKit 是否允许退出。
    func requestApplicationTermination(completion: @escaping (Bool) -> Void) {
        let requests = windowControllers.map { controller in
            { (finish: @escaping (DocumentDispositionResult) -> Void) in
                let started = controller.session.requestDisposition(
                    for: .terminateApplication,
                    completion: finish
                )
                if !started { finish(.cancel) }
            }
        }
        SequentialDocumentDispositionQueue.run(requests) { [weak self] result in
            guard result == .proceed, let self else { completion(false); return }
            self.sessionScheduler.manifestProvider = { [weak self] in self?.buildSessionManifest() }
            self.sessionScheduler.flushNow(reason: .termination) { [weak self] _ in
                guard let self else { completion(true); return }
                do { try SessionStore.shared.commit(manifest: self.buildSessionManifest()) }
                catch { AppLog.error("退出会话提交失败: \(error.localizedDescription)") }
                self.isTerminationCommitted = true
                completion(true)
            }
        }
    }

    func buildSessionManifest() -> SessionManifest {
        let previous = SessionStore.shared.loadLatest().manifest
        let windows = windowControllers.compactMap { controller -> SessionWindowRecord? in
            guard let session = windowSessions[controller] else { return nil }
            let tabs = session.tabStore.tabs.map { tab in
                SessionTabRecord(tabID: tab.tabID.rawValue, path: tab.path, title: tab.title, untitledSequence: tab.untitledSequence, isDirty: tab.isDirty, revision: tab.contentRevision, encoding: tab.encoding, newLine: tab.newLine, fingerprintModificationSeconds: tab.fingerprintModificationSeconds, fingerprintSize: tab.fingerprintSize, cursorPosition: tab.cursorPosition, selectionAnchor: tab.selectionAnchor, selectionHead: tab.selectionHead, visualSelectionFrom: tab.visualSelectionFrom, visualSelectionTo: tab.visualSelectionTo, sourceSelectionFrom: tab.sourceSelectionFrom, sourceSelectionTo: tab.sourceSelectionTo, scrollTop: tab.scrollTop, readingAnchor: tab.readingAnchor, snapshotFileName: tab.snapshotFileName, isReadOnly: tab.isReadOnly, isReadOnlyLocked: tab.isReadOnlyLocked, detachedFileExtension: tab.detachedFileExtension)
            }
            let frame = controller.window?.frame
            return SessionWindowRecord(windowID: session.windowID, frameX: frame.map { Double($0.origin.x) }, frameY: frame.map { Double($0.origin.y) }, frameWidth: frame.map { Double($0.size.width) }, frameHeight: frame.map { Double($0.size.height) }, workspacePath: session.workspace.root, sidebarVisible: controller.session.sidebarVisible, sidebarTab: controller.session.sidebarTabIndex == 1 ? "outline" : "workspace", sidebarWidth: SettingsService.shared.settings.workspaceWidth, outlineDetached: controller.session.outlineDetached, outlineWidth: SettingsService.shared.settings.outlineWidth, statusBarVisible: controller.session.statusBarVisible, tabOrder: tabs.map(\.tabID), activeTabID: session.tabStore.activeTabID?.rawValue, tabs: tabs)
        }
        return SessionManifest(schemaVersion: SessionManifestCodec.currentSchemaVersion, generation: (previous?.generation ?? 0) + 1, savedAt: Date(), windows: windows)
    }

    /// 在设置、图标、文件关联和菜单完成配置后，建立唯一的初始窗口。
    func completeBootstrapAndEnsureInitialWindow() {
        switch bootstrapState.complete() {
        case .createInitialWindow(let documentPath, let additionalDocumentPaths):
            _ = startupActionState.consume()
            let initialController: EditorWindowController
            if let documentPath {
                do {
                    let prepared = try PreparedDocument.read(from: URL(fileURLWithPath: documentPath))
                    initialController = newWindow(preparedDocument: prepared)
                } catch {
                    AppLog.error("无法打开启动文档: \(documentPath) \(error.localizedDescription)")
                    initialController = newWindow()
                    initialController.session.presentError(L10n.f("无法打开文档：%@", error.localizedDescription))
                }
            } else {
                initialController = newWindow()
            }
            for path in additionalDocumentPaths {
                do {
                    let prepared = try PreparedDocument.read(from: URL(fileURLWithPath: path))
                    _ = newWindow(preparedDocument: prepared)
                } catch {
                    AppLog.error("无法打开外部文档: \(path) \(error.localizedDescription)")
                    initialController.session.presentError(L10n.f("无法打开文档：%@", error.localizedDescription))
                }
            }
        case .noOp:
            return
        }
    }

    @discardableResult
    func restoreFullSession(explicitFile: String?) -> Bool {
        guard explicitFile == nil, SettingsService.shared.settings.startupAction == .restoreSession else { return false }
        let loaded = SessionStore.shared.loadLatest()
        guard let manifest = loaded.manifest, !manifest.windows.isEmpty else { return false }
        _ = startupActionState.consume()
        let screens = NSScreen.screens.map(\.visibleFrame)
        let frames = WindowFrameRestorationPolicy.stagger(manifest.windows.map { record in
            let frame = CGRect(x: record.frameX ?? 100, y: record.frameY ?? 100, width: record.frameWidth ?? 1100, height: record.frameHeight ?? 760)
            return WindowFrameRestorationPolicy.constrain(frame, screens: screens)
        })
        for (index, record) in manifest.windows.enumerated() {
            let workspace = WorkspaceContext()
            if let path = record.workspacePath { workspace.load(path) }
            let windowSession = WindowSession(windowID: record.windowID, workspace: workspace)
            let ordered = record.tabOrder.compactMap { id in record.tabs.first { $0.tabID == id } } + record.tabs.filter { !record.tabOrder.contains($0.tabID) }
            for item in ordered {
                let tab = DocumentTab(tabID: DocumentTabID(item.tabID), path: item.path, title: item.title, encoding: item.encoding, newLine: item.newLine, untitledSequence: item.untitledSequence)
                tab.isDirty = item.isDirty; tab.contentRevision = item.revision
                tab.isReadOnly = item.isReadOnly ?? false
                tab.isReadOnlyLocked = item.isReadOnlyLocked ?? false
                tab.detachedFileExtension = item.detachedFileExtension
                tab.fingerprintModificationSeconds = item.fingerprintModificationSeconds; tab.fingerprintSize = item.fingerprintSize
                tab.cursorPosition = item.cursorPosition; tab.selectionAnchor = item.selectionAnchor; tab.selectionHead = item.selectionHead
                tab.visualSelectionFrom = item.visualSelectionFrom; tab.visualSelectionTo = item.visualSelectionTo
                tab.sourceSelectionFrom = item.sourceSelectionFrom; tab.sourceSelectionTo = item.sourceSelectionTo
                tab.scrollTop = item.scrollTop; tab.snapshotFileName = item.snapshotFileName
                tab.readingAnchor = item.readingAnchor
                windowSession.tabStore.append(tab, activate: false)
            }
            guard !windowSession.tabStore.tabs.isEmpty else { continue }
            windowSession.tabStore.activate(record.activeTabID.map(DocumentTabID.init) ?? windowSession.tabStore.tabs[0].tabID)
            let controller = EditorWindowController(session: EditorSession(workspace: workspace))
            windowSession.controller = controller
            workspace.windowProvider = { [weak controller] in controller?.window }
            windowSession.onOpenFile = { [weak controller] resolution, url in
                controller?.handleOpenResolution(resolution, url: url)
            }
            controller.windowSession = windowSession
            windowControllers.append(controller); windowSessions[controller] = windowSession
            controller.onWindowClose = { [weak self] closed in
                self?.windowControllers.removeAll { $0 === closed }; self?.windowSessions.removeValue(forKey: closed)
            }
            if index < frames.count { controller.window?.setFrame(frames[index], display: false) }
            controller.showWindow(nil); controller.restoreInitialTabIfNeeded()
        }
        return !windowControllers.isEmpty
    }

    var primarySession: EditorSession? {
        windowControllers.first?.windowSession?.activeTabSession
    }

    /// 当前活跃（键窗口）会话 = 活动窗口的活动标签会话；无键窗口时退回第一个窗口。
    var activeSession: EditorSession? {
        // 当前键/主窗口存在但还没有活动标签时，不能借用其他窗口的文档会话；
        // 否则空窗口会启用并执行后台窗口的文档命令。
        if let activeController = windowControllers.first(where: { $0.window?.isKeyWindow == true })
            ?? windowControllers.first(where: { $0.window?.isMainWindow == true }) {
            return activeController.windowSession?.activeTabSession
        }
        return windowControllers.first?.windowSession?.activeTabSession
    }

    /// Window-level state (sidebar/status bar) must remain controllable even
    /// after the last document tab has been closed.
    var activeViewStateSession: EditorSession? {
        guard let controller = activeWindowController ?? windowControllers.first else { return nil }
        return windowSessions[controller]?.controller?.session ?? controller.session
    }

    /// 当前活跃窗口的会话边界。
    var activeWindowSession: WindowSession? {
        activeWindowController.flatMap { windowSessions[$0] }
    }

    /// 当前活动查找面板（供窗口层右键/菜单跟随活动标签使用）。
    var currentFindPanel: FindPanelController? {
        findPanelController
    }

    func closeFindPanelIfBound(to sessions: [EditorSession?]) {
        if findPanelController?.detachIfBound(to: sessions) == true {
            findPanelController = nil
        }
    }

    var canRestoreClosedTab: Bool {
        activeWindowSession?.closedTabHistory.hasRecords == true
    }

    /// Only preparation happens before Trash succeeds. A failure must leave all
    /// file identities and edit buffers untouched.
    func prepareWorkspaceDeletion(at url: URL, isDirectory: Bool) throws -> [DocumentTabID: String] {
        var snapshots: [DocumentTabID: String] = [:]
        for (_, window) in windowSessions {
            for tab in window.tabStore.tabs where WorkspaceDeletionPolicy.deletesOpenDocument(
                openDocument: tab.path.map { URL(fileURLWithPath: $0) }, deletedEntry: url, isDirectory: isDirectory
            ) {
                guard window.session(for: tab.tabID)?.isReady != true, let path = tab.path else { continue }
                // Prefer pending/restored buffers; disk may be older than an unsaved tab.
                let markdown: String
                if let pending = window.session(for: tab.tabID)?.pendingBufferMarkdown {
                    markdown = pending
                } else if let snapshot = tab.snapshotFileName, let content = SessionSnapshotIO.read(fileName: snapshot) {
                    markdown = content
                } else {
                    markdown = try PreparedDocument.read(from: URL(fileURLWithPath: path)).markdown
                }
                snapshots[tab.tabID] = try SessionStore.shared.writeSnapshot(
                    tabID: tab.tabID.rawValue, content: markdown,
                    revision: tab.contentRevision, encoding: tab.encoding, newLine: tab.newLine
                )
            }
        }
        return snapshots
    }

    func registerClosedTab(_ record: ClosedTabRecord) {
        activeWindowSession?.closedTabHistory.push(record)
        NativeMenuBuilder.refreshIfNeeded()
    }

    func takeLastClosedTab() -> ClosedTabRecord? {
        let record = activeWindowSession?.closedTabHistory.pop()
        NativeMenuBuilder.refreshIfNeeded()
        return record
    }

    /// 找到一个其标签身份命中指定文件的窗口；命中则激活对应标签并前置。
    private func controller(containing url: URL) -> EditorWindowController? {
        let identity = FileIdentityPolicy.identity(for: url)
        for (controller, windowSession) in windowSessions {
            if let tab = windowSession.tabStore.tab(withIdentity: identity) {
                if tab.tabID != windowSession.tabStore.activeTabID {
                    controller.activateTab(tab.tabID, animated: true)
                }
                return controller
            }
        }
        return nil
    }

    /// 当前活跃（键窗口）控制器；窗口级命令（如专注模式）使用它路由。
    var activeWindowController: EditorWindowController? {
        windowControllers.first { $0.window?.isKeyWindow == true }
            ?? windowControllers.first { $0.window?.isMainWindow == true }
            ?? windowControllers.first
    }

    /// 响应 Dock 图标重开：前置已有编辑窗口，否则创建一个新的空白编辑窗口。
    func handleApplicationReopen(hasVisibleWindows: Bool) {
        let action = ApplicationLifecyclePolicy.reopenAction(
            hasVisibleWindows: hasVisibleWindows,
            hasEditorWindow: !windowControllers.isEmpty
        )
        switch action {
        case .none:
            return
        case .showExistingWindow:
            guard let controller = activeWindowController ?? windowControllers.first else { return }
            controller.showWindow(nil)
            controller.window?.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
        case .createNewWindow:
            _ = newWindow()
            NSApp.activate(ignoringOtherApps: true)
        }
    }

    /// 文件 > 在新窗口中打开…（对应 Windows AppCommand.OpenDocumentInNewWindow）。
    func openDocumentInNewWindow() {
        // 打开新窗口本身是窗口级动作；空标签窗口也应能选择要打开的文档。
        guard let window = activeWindowController?.window else { return }
        let panel = NSOpenPanel()
        panel.title = L10n.t("在新窗口中打开")
        panel.allowedContentTypes = [.plainText, (UTType(filenameExtension: "md") ?? .plainText)]
        panel.allowsMultipleSelection = false
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url, let self else { return }
            do {
                let prepared = try PreparedDocument.read(from: url)
                _ = self.newWindow(preparedDocument: prepared)
            } catch {
                AppLog.error("无法打开文档: \(url.path) \(error.localizedDescription)")
                let alert = NSAlert()
                alert.alertStyle = .critical
                alert.messageText = L10n.f("无法打开文档：%@", error.localizedDescription)
                alert.addButton(withTitle: L10n.t("好"))
                alert.beginSheetModal(for: window, completionHandler: nil)
            }
        }
    }

    /// 打开偏好设置窗口（单例）。
    func showPreferences() {
        if preferencesController == nil {
            preferencesController = makePreferences()
        }
        preferencesController?.showWindow(nil)
        preferencesController?.window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    /// 界面语言切换：重建菜单、重建偏好设置窗口、刷新所有编辑器窗口与前端。
    func applyLanguage() {
        NativeMenuBuilder.refreshIfNeeded()

        let refreshState = preferencesController.flatMap { controller -> PreferencesRefreshState? in
            guard let window = controller.window else { return nil }
            return PreferencesRefreshState(
                selectedPageIndex: controller.selectedPageIndex,
                frame: window.frame,
                wasVisible: window.isVisible
            )
        }

        preferencesController?.window?.close()
        preferencesController = nil

        for controller in windowControllers {
            controller.applyLanguage()
        }
        findPanelController?.applyLanguage()

        guard let restoration = refreshState?.restoration,
              let controller = makePreferences(restoration: restoration)
        else { return }
        preferencesController = controller
        controller.showWindow(nil)
        controller.window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    private func makePreferences(
        restoration: PreferencesRestoration? = nil
    ) -> PreferencesWindowController? {
        guard let session = activeViewStateSession else { return nil }
        let controller = PreferencesWindowController(
            styles: session.styles,
            themes: session.colorThemes,
            currentThemeID: session.currentThemeId,
            initialSelectedPageIndex: restoration?.selectedPageIndex ?? 0
        )
        if let frame = restoration?.frame {
            controller.window?.setFrame(frame, display: false)
        }
        controller.onSettingsChanged = { [weak self] in
            self?.applyPreferencesToAll()
        }
        // 窗口关闭（取消/应用/重设）后丢弃实例，下次打开重建，避免残留未提交的控件值。
        controller.onClose = { [weak self] in
            self?.preferencesController = nil
        }
        return controller
    }

    func applyPreferencesToAll() {
        let topMost = SettingsService.shared.settings.topMostWindow
        for controller in windowControllers {
            (controller.windowSession?.activeTabSession ?? controller.session).applyPreferences()
            controller.window?.level = topMost ? .floating : .normal
            controller.applyMultiTabMode(animated: true)
            controller.applyViewState()
        }
    }

    /// 样式/主题变更（如导入主题）后：重新发送样式到各窗口、重建偏好设置与菜单。
    func reloadStyles() {
        // 先应用样式（applyPreferences -> applyStyles 会刷新各会话的 styles/colorThemes）
        applyPreferencesToAll()
        NativeMenuBuilder.refreshIfNeeded()
        // 重建偏好设置（以显示新导入的主题）
        if let prefs = preferencesController {
            prefs.window?.close()
            preferencesController = nil
        }
    }

    /// 启动行为：将设置解析为一次性的加载计划，并在指定会话中执行。
    @discardableResult
    func performStartupAction(for session: EditorSession, explicitFile: String? = nil) -> Bool {
        guard startupActionState.consume() else { return false }
        let settings = SettingsService.shared.settings
        let fileManager = FileManager.default
        let plan = StartupActionResolver.resolve(
            action: settings.startupAction,
            lastFolder: settings.lastFolder,
            lastFile: settings.lastFile,
            explicitFile: explicitFile,
            isDirectory: { path in
                var isDirectory: ObjCBool = false
                return fileManager.fileExists(atPath: path, isDirectory: &isDirectory) && isDirectory.boolValue
            },
            isFile: { path in
                var isDirectory: ObjCBool = false
                return fileManager.fileExists(atPath: path, isDirectory: &isDirectory) && !isDirectory.boolValue
            })
        AppLog.info("执行启动计划: \(plan)")

        switch plan.operation {
        case .newDocument:
            session.newDocument()
        case .openExplicitFile(let path), .openFile(let path):
            session.openDocument(at: URL(fileURLWithPath: path))
        case .openWorkspace(let path):
            session.loadWorkspace(path)
            session.newDocument()
        case .openWorkspaceAndFile(let workspace, let file):
            session.loadWorkspace(workspace)
            session.openDocument(at: URL(fileURLWithPath: file))
        }

        if let notice = plan.notice {
            let status: String
            switch notice {
            case .missingWorkspace:
                status = L10n.t("上次工作区不可用，已打开可用内容")
            case .missingFile:
                status = L10n.t("上次文件不可用，已打开可用内容")
            case .missingWorkspaceAndFile:
                status = L10n.t("上次工作区和文件均不可用，已新建文档")
            }
            session.preserveStartupRecoveryNoticeForCurrentDocumentLoad(status)
        }
        return true
    }

    /// 关于 MarkLeaf：所有语言统一使用英文版本格式。
    func showAbout() {
        let options = AboutPanel.standardOptions(
            infoDictionary: Bundle.main.infoDictionary,
            descriptionText: "Markdown without Distraction",
            repositoryTitle: L10n.t("GitHub 仓库")
        )
        NSApp.orderFrontStandardAboutPanel(options: options)
        NSApp.activate(ignoringOtherApps: true)
    }

    /// 查找与替换面板（原生弹出窗口）。
    func showFindPanel(for session: EditorSession, showingReplace: Bool = false) {
        let controller: FindPanelController
        if let existing = findPanelController {
            existing.updateSession(session)
            controller = existing
        } else {
            controller = FindPanelController(session: session)
            findPanelController = controller
        }
        session.onFindResult = { [weak controller] current, total in
            DispatchQueue.main.async { controller?.updateResult(current: current, total: total) }
        }
        controller.showPanel(showingReplace: showingReplace)
    }

    /// 快捷键参考窗口。
    /// 跟随系统开关变化后刷新主题。关闭同步时可保留当前已渲染主题，等待用户显式切换。
    func applyThemeModeToAll(preservesRenderedTheme: Bool = false) {
        let follow = SettingsService.shared.settings.followSystemTheme
        for controller in windowControllers {
            if follow {
                (controller.windowSession?.activeTabSession ?? controller.session).applyFollowSystemTheme()
            } else if !preservesRenderedTheme {
                (controller.windowSession?.activeTabSession ?? controller.session).setTheme(SettingsService.shared.settings.colorTheme)
            }
        }
        refreshThemeSettings()
        preferencesController?.syncActiveTheme(
            activeWindowController?.windowSession?.activeTabSession?.currentThemeId
                ?? activeSession?.currentThemeId
        )
        preferencesController?.syncFollowSystemThemeState()
    }

    /// 打开「更新内容」（对应 Windows ShowChangelog：按语言复制到可写缓存目录后在当前窗口打开）。
    func openChangelog() {
        guard let source = ChangelogResource.bundledURL(
            in: Bundle.main,
            displayLanguage: SettingsService.shared.settings.resolvedDisplayLanguage
        ) else {
            activeSession?.statusText = L10n.t("无法打开更新内容")
            return
        }
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser
        let cacheDir = base.appendingPathComponent("MarkLeaf/Cache", isDirectory: true)
        try? FileManager.default.createDirectory(at: cacheDir, withIntermediateDirectories: true)
        let target = ChangelogResource.cachedURL(for: source, cacheDirectory: cacheDir)
        do {
            try? FileManager.default.removeItem(at: target)
            try FileManager.default.copyItem(at: source, to: target)
        } catch {
            activeSession?.statusText = L10n.t("无法打开更新内容")
            return
        }

        do {
            let markdown = try String(contentsOf: target, encoding: .utf8)
            let prepared = PreparedDocument(url: target, markdown: markdown, isReadOnly: true)
            // 菜单跟踪期间新窗口无法成为 key window，等跟踪结束后再创建并激活，
            // 避免只读窗口虽然打开却仍停留在旧窗口焦点上。
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in
                guard let self else { return }
                if let existing = self.controller(containing: target) {
                    existing.window?.makeKeyAndOrderFront(nil)
                    NSApp.activate(ignoringOtherApps: true)
                    return
                }
                if ChangelogOpenPolicy.destination(
                    multiTabEnabled: SettingsService.shared.settings.multiTabEnabled
                ) == .currentTab {
                    let controller = self.activeWindowController ?? self.newWindow()
                    controller.openFileInTab(target, readOnly: true)
                    controller.window?.makeKeyAndOrderFront(nil)
                    NSApp.activate(ignoringOtherApps: true)
                    return
                }
                let controller = self.newWindow(preparedDocument: prepared)
                controller.window?.makeKeyAndOrderFront(nil)
                NSApp.activate(ignoringOtherApps: true)
            }
        } catch {
            activeSession?.statusText = L10n.t("无法打开更新内容")
        }
    }

    /// 打开欢迎文档：以只读方式打开，与 Windows 一致（可编辑的练习文档是「示例文档」）。
    /// 每次从应用资源刷新缓存副本，避免修改内置资源。
    func openWelcome() {
        guard let source = WelcomeResource.bundledURL(
            in: Bundle.main,
            displayLanguage: SettingsService.shared.settings.resolvedDisplayLanguage
        ) else {
            activeSession?.statusText = L10n.t("未找到欢迎文档")
            return
        }
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser
        let cacheDir = base.appendingPathComponent("MarkLeaf/Cache", isDirectory: true)
        let target = WelcomeResource.cachedURL(cacheDirectory: cacheDir)
        if let existing = controller(containing: target) {
            existing.window?.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            return
        }
        do {
            try FileManager.default.createDirectory(at: cacheDir, withIntermediateDirectories: true)
            if FileManager.default.fileExists(atPath: target.path) {
                try FileManager.default.removeItem(at: target)
            }
            try FileManager.default.copyItem(at: source, to: target)
            let markdown = try String(contentsOf: target, encoding: .utf8)
            let prepared = PreparedDocument(url: target, markdown: markdown, isReadOnly: true)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in
                guard let self else { return }
                let controller = self.newWindow(preparedDocument: prepared)
                controller.window?.makeKeyAndOrderFront(nil)
                NSApp.activate(ignoringOtherApps: true)
            }
        } catch {
            activeSession?.statusText = L10n.t("无法打开欢迎文档")
        }
    }

    /// 打开内置示例文档：从 bundle 刷新缓存副本后按文件打开，标签显示示例自己的文件名。
    /// 示例是可编辑的练习文档，改动只落在缓存副本上，不会污染 bundle 里的资源；
    /// 缓存文件就地覆盖而不是删除重建，所以标签的文件身份稳定，去重靠路径就能命中。
    func openSample(_ sample: SampleDocumentResource) {
        guard let source = sample.bundledURL(in: Bundle.main) else {
            activeSession?.statusText = L10n.t("未找到示例文档")
            return
        }
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser
        let cacheDir = base.appendingPathComponent("MarkLeaf/Cache", isDirectory: true)
        let target = sample.cachedURL(cacheDirectory: cacheDir)
        // 示例已经开在某个标签里就只激活它：缓存文件每次都会被替换，重建后文件身份
        // 变了，再去重会认不出它而开出第二个标签。
        if let existing = controller(containing: target) {
            existing.window?.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            return
        }
        do {
            try FileManager.default.createDirectory(at: cacheDir, withIntermediateDirectories: true)
            // 就地覆盖：标签里的文件身份不变，示例开着时再点一次也只会激活同一个标签。
            try Data(contentsOf: source).write(to: target)
        } catch {
            activeSession?.statusText = L10n.t("无法打开示例文档")
            return
        }
        // 菜单跟踪期间新窗口无法成为 key window，等跟踪结束再打开并激活。
        // openFileInTab 自己处理去重：示例已在某个标签里就激活那个标签。
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in
            guard let self else { return }
            let controller = self.activeWindowController ?? self.newWindow()
            controller.openFileInTab(target)
            controller.window?.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
        }
    }

    func showShortcuts() {
        let controller = ShortcutWindowController()
        shortcutController = controller
        controller.showWindow(nil)
        controller.window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    func showThemeSettings() {
        if themeSettingsController == nil {
            let controller = ThemeSettingsWindowController(
                sessionProvider: { [weak self] in self?.activeSession },
                onOptionalFonts: { [weak self] in self?.showOptionalFonts() },
                onAddTheme: { [weak self] in self?.activeSession?.importTheme() },
                onOpenThemeFolder: { [weak self] in self?.activeSession?.revealThemeFolder() })
            themeSettingsController = controller
            controller.onClose = { [weak self, weak controller] in
                guard let self, self.themeSettingsController === controller else { return }
                self.themeSettingsController = nil
            }
        }
        refreshThemeSettings()
        themeSettingsController?.showWindow(nil)
        themeSettingsController?.window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    func refreshThemeSettings() {
        themeSettingsController?.refresh()
        optionalFontsController?.refreshCurrentStyleNotice()
    }

    func syncPreferencesActiveTheme(_ themeID: String?) {
        preferencesController?.syncActiveTheme(themeID)
    }

    func showOptionalFonts() {
        if let controller = optionalFontsController {
            controller.showWindow(nil)
            controller.refreshCurrentStyleNotice(focusMissingPack: true)
            controller.window?.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            return
        }
        let controller = OptionalFontsWindowController(currentStyleProvider: { [weak self] in
            guard let session = self?.activeSession else { return nil }
            let id = session.currentStyleId
            let name = session.styles.first(where: { $0.id == id })?.displayName ?? id
            return (id: id, displayName: L10n.t(name))
        })
        optionalFontsController = controller
        controller.onClose = { [weak self, weak controller] in
            guard let self, self.optionalFontsController === controller else { return }
            self.optionalFontsController = nil
        }
        controller.showWindow(nil)
        controller.refreshCurrentStyleNotice(focusMissingPack: true)
        controller.window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    func showCodeFormatterManager() {
        if codeFormatterManagerController == nil {
            let controller = CodeFormatterManagerWindowController()
            codeFormatterManagerController = controller
            controller.onClose = { [weak self, weak controller] in
                guard let self, self.codeFormatterManagerController === controller else { return }
                self.codeFormatterManagerController = nil
            }
            controller.onDidChange = { [weak self] in
                self?.applyPreferencesToAll()
            }
        }
        codeFormatterManagerController?.refresh()
        codeFormatterManagerController?.showWindow(nil)
        // A GUI app may not see tools installed from a terminal while it was
        // inactive. Re-send the current catalog so existing webviews enable
        // newly available languages immediately; formatters are spawned fresh
        // for every request, so a full editor restart is not required.
        applyPreferencesToAll()
        codeFormatterManagerController?.window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    /// 检查 GitHub 是否有新版本。
    func checkForUpdates(automatic: Bool = false) {
        let controller = UpdateCheckController()
        updateCheckController = controller
        controller.begin(automatic: automatic)
    }

    /// 恢复未保存的文件（对应 C# RecoverUnsavedFiles）。
    func showRecoveryDialog() {
        let pending = RecoveryService.pendingRecoveries()
        if pending.isEmpty {
            let alert = NSAlert()
            alert.messageText = L10n.t("未发现需要恢复的文件。")
            alert.alertStyle = .informational
            alert.addButton(withTitle: L10n.t("好"))
            if let window = activeSession?.webView?.window {
                alert.beginSheetModal(for: window)
            } else {
                alert.runModal()
            }
            return
        }
        let controller = RecoveryWindowController(snapshots: pending)
        controller.onOpen = { [weak self] snapshot in
            self?.openRecoverySnapshot(snapshot)
        }
        recoveryController = controller // 持有，避免按钮 target 失效
        controller.showWindow(nil)
        controller.window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    func openRecoverySnapshot(_ snapshot: RecoverySnapshot) {
        let fileURL = snapshot.documentPath.map(URL.init(fileURLWithPath:))
        let title = snapshot.displayName
            ?? fileURL?.lastPathComponent
            ?? L10n.t("未命名文档")
        let documentKind = NewDocumentKind.from(fileExtension: fileURL?.pathExtension)

        switch RecoveryOpenPolicy.destination(
            hasActiveWindow: activeWindowController != nil,
            multiTabEnabled: SettingsService.shared.settings.multiTabEnabled
        ) {
        case .currentTab:
            if let controller = activeWindowController,
               controller.openRecoverySnapshot(snapshot) {
                break
            }
            _ = newWindow(recoverySnapshot: snapshot, title: title, documentKind: documentKind)
        case .newWindow:
            _ = newWindow(recoverySnapshot: snapshot, title: title, documentKind: documentKind)
        }
        NSApp.activate(ignoringOtherApps: true)
    }

    private func newWindow(
        recoverySnapshot: RecoverySnapshot,
        title: String,
        documentKind: NewDocumentKind
    ) -> EditorWindowController {
        newWindow(detachedDocument: DetachedTabDocument(
            markdown: recoverySnapshot.markdown,
            fileURL: recoverySnapshot.documentPath.map(URL.init(fileURLWithPath:)),
            title: title,
            encoding: SettingsService.shared.settings.defaultEncoding,
            newLine: SettingsService.shared.settings.newLineStyle,
            isDirty: true,
            isReadOnly: false,
            untitledSequence: recoverySnapshot.documentPath == nil
                ? activeWindowController?.windowSession?.tabStore.nextUntitledSequence()
                : nil,
            documentKind: documentKind,
            selection: nil
        ))
    }

    /// 打开外部文件（Finder 关联 / Open With / Dock / 命令行），支持多文件与去重。
    func openExternalDocuments(_ urls: [URL]) {
        let paths = urls.filter(\.isFileURL).map { IncomingFileRouter.normalized($0).path }
        guard !paths.isEmpty else { return }
        if bootstrapState.cacheIncomingDocumentsIfNeeded(paths) {
            AppLog.info("外部打开请求早于启动完成，先缓存: \(paths)")
            return
        }

        // 去重覆盖所有窗口的所有标签：后台标签中的重复文件也应激活而非二次打开。
        let openDocuments = windowControllers.flatMap { controller -> [URL] in
            guard let windowSession = controller.windowSession else { return [] }
            return windowSession.tabStore.tabs.compactMap { tab in
                windowSession.session(for: tab.tabID)?.documentURL
            }
        }
        IncomingFileRouter.route(
            urls: urls,
            mode: MultiTabModePolicy.externalFileMode(
                SettingsService.shared.settings.externalFileOpenMode,
                multiTabEnabled: SettingsService.shared.settings.multiTabEnabled
            ),
            activeEditor: activeWindowController != nil,
            openDocuments: openDocuments,
            activateExisting: { [weak self] url in
                guard let self else { return }
                for controller in self.windowControllers {
                    guard let windowSession = controller.windowSession else { continue }
                    if let tab = windowSession.tabStore.tabs.first(where: { tab in
                        guard let documentURL = windowSession.session(for: tab.tabID)?.documentURL else { return false }
                        return IncomingFileRouter.normalized(documentURL) == url
                    }) {
                        AppLog.info("外部打开：激活已打开的标签 \(url.path)")
                        controller.window?.makeKeyAndOrderFront(nil)
                        controller.activateTab(tab.tabID, animated: true)
                        break
                    }
                }
                NSApp.activate(ignoringOtherApps: true)
            },
            replaceActive: { [weak self] url in
                AppLog.info("外部打开：在当前标签中打开 \(url.path)")
                self?.activeWindowController?.windowSession?.activeTabSession?.openDocumentBypassingRouter(at: url)
            },
            newTabInActiveWindow: { [weak self] url in
                guard let self, let controller = self.activeWindowController else { return }
                AppLog.info("外部打开：在当前窗口新建标签 \(url.path)")
                controller.window?.makeKeyAndOrderFront(nil)
                controller.windowSession?.requestOpenFile(url)
            },
            createWindow: { [weak self] url in
                guard let self else { return }
                AppLog.info("外部打开：新建窗口 \(url.path)")
                do {
                    let prepared = try PreparedDocument.read(from: url)
                    _ = self.newWindow(preparedDocument: prepared)
                } catch {
                    AppLog.error("无法打开外部文档: \(url.path) \(error.localizedDescription)")
                    self.activeWindowController?.windowSession?.activeTabSession?
                        .presentError(L10n.f("无法打开文档：%@", error.localizedDescription))
                }
            }
        )
    }

    /// 启动以「恢复上次会话」结束时调用。还原出来的窗口不能代替用户通过双击或
    /// 「打开方式」明确要求打开的文件：把启动阶段缓存的请求交给常规外部文件路由，
    /// 按「外部文件打开方式」设置在恢复出的窗口里打开并前置。
    func openPendingLaunchDocuments() {
        let paths = bootstrapState.completeByRestoringSession()
        guard !paths.isEmpty else { return }
        AppLog.info("恢复上次会话后打开启动时请求的文档: \(paths)")
        openExternalDocuments(paths.map { URL(fileURLWithPath: $0) })
    }

    /// 将 Finder 文件意图路由到已有会话；内部可见以覆盖冷启动关联文件路径。
    func routeIncomingDocument(_ url: URL, to session: EditorSession) {
        switch startupActionState.disposition(forIncomingFile: url.path) {
        case .pendingInitialIntent(let path):
            session.openInitialDocument(path: path)
        case .openImmediately(let path):
            session.openDocument(at: URL(fileURLWithPath: path))
        }
    }
}
