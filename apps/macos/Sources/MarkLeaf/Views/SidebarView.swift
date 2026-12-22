import AppKit

/// A compact AppKit overlay knob that deliberately does not draw the legacy
/// full-height scroller slot. This keeps native sidebar scrolling visually
/// closer to the WKWebView editor's overlay indicator.
/// 侧边栏：工作区文件树（对应 C# WorkspaceTreeView + SidebarTabBar）。
final class SidebarView: NSView {
    static let emptyStateIdentifier = NSUserInterfaceItemIdentifier("Sidebar.emptyState")

    private(set) var session: EditorSession
    private let localize: (String) -> String
    private let persistSidebarTab: (String) -> Void

    let tabControl: NSSegmentedControl
    let headerOpenFolderButton = NSButton()
    let emptyStateLabel: NSTextField
    let emptyStateOpenFolderButton: NSButton
    let emptyStateView: NSStackView
    private let containerView = NSView()
    private let workspaceTree = WorkspaceTreeView()
    private let outlineTree = OutlineTreeView()
    private let workspaceScroll = NSScrollView()
    private let outlineScroll = NSScrollView()
    private let searchField = NSSearchField()
    private let searchScroll = NSScrollView()
    private let searchResults = WorkspaceSearchResultsView()
    private let searchService = WorkspaceSearchService()
    private var isSearching = false
    private var tabTransitionGeneration = 0
    private func updateSearchAvailability() {
        let isEnabled = searchField.isEnabled
        let targetAlpha: CGFloat = isEnabled ? 1.0 : 0.38
        searchField.animator().alphaValue = targetAlpha
        searchField.textColor = isEnabled ? .labelColor : .secondaryLabelColor.withAlphaComponent(0.55)
    }

    /// Search availability is derived state. Editor callbacks can arrive after
    /// a tab switch or rebind, so every callback must use this single source.
    private func syncSearchAvailability() {
        let isOutlineTab = session.sidebarTabIndex == 1
        searchField.isEnabled = isOutlineTab || session.workspaceRoot != nil
        updateSearchAvailability()
    }

    /// Exposes the native search field to @testable layout regression tests.
    var searchFieldForTesting: NSSearchField { searchField }

    /// 「自动隐藏滚动条」偏好变更：作用于工作区/大纲/搜索滚动容器。
    func applyAutoHideScrollbars(_ enabled: Bool) {
        CompactOverlayScrollView.setAutoHide(enabled, for: workspaceScroll)
        CompactOverlayScrollView.setAutoHide(enabled, for: outlineScroll)
        CompactOverlayScrollView.setAutoHide(enabled, for: searchScroll)
    }

    init(
        session: EditorSession,
        persistSidebarTab: @escaping (String) -> Void = { tab in
            if SettingsService.shared.settings.sidebarTab != tab {
                SettingsService.shared.update { $0.sidebarTab = tab }
            }
        },
        localize: @escaping (String) -> String = { L10n.t($0) }
    ) {
        self.session = session
        self.localize = localize
        self.persistSidebarTab = persistSidebarTab
        tabControl = NSSegmentedControl(
            labels: [localize("工作区"), localize("大纲")],
            trackingMode: .selectOne,
            target: nil,
            action: nil
        )
        emptyStateLabel = NSTextField(labelWithString: localize("暂未打开工作区"))
        emptyStateOpenFolderButton = NSButton(
            title: localize("打开文件夹"),
            target: nil,
            action: nil
        )
        emptyStateView = NSStackView()
        super.init(frame: .zero)

        tabControl.selectedSegment = 0
        tabControl.controlSize = .regular
        tabControl.font = .systemFont(ofSize: 13)
        tabControl.segmentStyle = .automatic
        tabControl.translatesAutoresizingMaskIntoConstraints = false
        tabControl.target = self
        tabControl.action = #selector(tabChanged)

        headerOpenFolderButton.image = NSImage(
            systemSymbolName: "plus",
            accessibilityDescription: nil
        )
        headerOpenFolderButton.title = ""
        headerOpenFolderButton.imagePosition = .imageOnly
        headerOpenFolderButton.isBordered = true
        if #available(macOS 26.0, *) {
            headerOpenFolderButton.bezelStyle = .glass
        } else {
            headerOpenFolderButton.bezelStyle = .toolbar
        }
        headerOpenFolderButton.contentTintColor = .labelColor
        headerOpenFolderButton.controlSize = .regular
        headerOpenFolderButton.target = self
        headerOpenFolderButton.action = #selector(newMarkdownFileFromHeader)
        headerOpenFolderButton.translatesAutoresizingMaskIntoConstraints = false

        searchField.translatesAutoresizingMaskIntoConstraints = false
        searchField.isEditable = true
        searchField.isSelectable = true
        searchField.controlSize = .regular
        searchField.sendsSearchStringImmediately = true
        searchField.focusRingType = .none
        searchField.target = self
        searchField.action = #selector(searchChanged(_:))
        searchField.heightAnchor.constraint(equalToConstant: 28).isActive = true
        searchField.widthAnchor.constraint(greaterThanOrEqualToConstant: 72).isActive = true
        searchField.setAccessibilityLabel(localize("搜索"))
        let header = NSView()
        header.addSubview(tabControl)
        header.addSubview(headerOpenFolderButton)
        header.addSubview(searchField)
        header.translatesAutoresizingMaskIntoConstraints = false

        NSLayoutConstraint.activate([
            tabControl.leadingAnchor.constraint(equalTo: header.leadingAnchor),
            tabControl.topAnchor.constraint(equalTo: header.topAnchor),
            tabControl.widthAnchor.constraint(lessThanOrEqualToConstant: 180),
            headerOpenFolderButton.leadingAnchor.constraint(
                greaterThanOrEqualTo: tabControl.trailingAnchor,
                constant: 8
            ),
            headerOpenFolderButton.trailingAnchor.constraint(equalTo: header.trailingAnchor),
            headerOpenFolderButton.centerYAnchor.constraint(equalTo: tabControl.centerYAnchor),
            searchField.leadingAnchor.constraint(equalTo: header.leadingAnchor),
            searchField.trailingAnchor.constraint(equalTo: header.trailingAnchor),
            searchField.topAnchor.constraint(equalTo: tabControl.bottomAnchor, constant: 8),
            searchField.bottomAnchor.constraint(equalTo: header.bottomAnchor),
            tabControl.heightAnchor.constraint(equalToConstant: 28),
        ])

        emptyStateLabel.alignment = .center
        emptyStateLabel.textColor = .secondaryLabelColor
        emptyStateLabel.font = .systemFont(ofSize: 12)

        emptyStateOpenFolderButton.bezelStyle = .rounded
        emptyStateOpenFolderButton.controlSize = .regular
        emptyStateOpenFolderButton.target = self
        emptyStateOpenFolderButton.action = #selector(openFolder)

        emptyStateView.orientation = .vertical
        emptyStateView.alignment = .centerX
        emptyStateView.spacing = 10
        emptyStateView.identifier = Self.emptyStateIdentifier
        emptyStateView.addArrangedSubview(emptyStateLabel)
        emptyStateView.addArrangedSubview(emptyStateOpenFolderButton)
        emptyStateView.translatesAutoresizingMaskIntoConstraints = false

        containerView.translatesAutoresizingMaskIntoConstraints = false
        workspaceTree.configure(session: session)
        outlineTree.configure(session: session) { [weak session] heading in
            session?.scrollToPosition(heading.position, headingText: heading.text)
        }
        outlineTree.onClearSearch = { [weak self] in self?.endSearch() }

        // 树放入滚动容器，Auto Layout 固定填满；两棵常驻，用 isHidden 切换
        workspaceScroll.documentView = workspaceTree
        CompactOverlayScrollView.configure(workspaceScroll)
        workspaceScroll.drawsBackground = false
        workspaceScroll.translatesAutoresizingMaskIntoConstraints = false
        outlineScroll.documentView = outlineTree
        CompactOverlayScrollView.configure(outlineScroll)
        outlineScroll.drawsBackground = false
        outlineScroll.translatesAutoresizingMaskIntoConstraints = false
        searchResults.configure()
        searchResults.onActivate = { [weak self] result in
            guard let self else { return }
            // 对齐 Windows：先退出搜索模式，再打开文件，并在工作区树中定位到该文件。
            self.endSearch()
            let documentPath = self.session.documentURL?.standardizedFileURL.path
            let targetPath = URL(fileURLWithPath: result.entry.path).standardizedFileURL.path
            if result.isContentMatch {
                if documentPath == targetPath {
                    self.session.showFind()
                    self.session.execute("findText", text: "\(result.query)\t0\t0")
                } else {
                    self.session.pendingWorkspaceSearchQuery = result.query
                }
            }
            self.session.openWorkspaceEntry(result.entry)
            self.workspaceTree.revealPath(result.entry.path)
        }
        searchScroll.documentView = searchResults
        CompactOverlayScrollView.configure(searchScroll)
        searchScroll.drawsBackground = false
        searchScroll.translatesAutoresizingMaskIntoConstraints = false
        containerView.addSubview(workspaceScroll)
        containerView.addSubview(outlineScroll)
        containerView.addSubview(searchScroll)
        NSLayoutConstraint.activate([
            workspaceScroll.leadingAnchor.constraint(equalTo: containerView.leadingAnchor),
            workspaceScroll.trailingAnchor.constraint(equalTo: containerView.trailingAnchor),
            workspaceScroll.topAnchor.constraint(equalTo: containerView.topAnchor),
            workspaceScroll.bottomAnchor.constraint(equalTo: containerView.bottomAnchor),
            outlineScroll.leadingAnchor.constraint(equalTo: containerView.leadingAnchor),
            outlineScroll.trailingAnchor.constraint(equalTo: containerView.trailingAnchor),
            outlineScroll.topAnchor.constraint(equalTo: containerView.topAnchor),
            outlineScroll.bottomAnchor.constraint(equalTo: containerView.bottomAnchor),
            searchScroll.leadingAnchor.constraint(equalTo: containerView.leadingAnchor),
            searchScroll.trailingAnchor.constraint(equalTo: containerView.trailingAnchor),
            searchScroll.topAnchor.constraint(equalTo: containerView.topAnchor),
            searchScroll.bottomAnchor.constraint(equalTo: containerView.bottomAnchor),
        ])
        outlineScroll.isHidden = true
        searchScroll.isHidden = true

        addSubview(header)
        addSubview(containerView)
        addSubview(emptyStateView)
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: topAnchor, constant: 11),
            header.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 6),
            header.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -6),
            containerView.topAnchor.constraint(equalTo: header.bottomAnchor, constant: 4),
            containerView.leadingAnchor.constraint(equalTo: leadingAnchor),
            containerView.trailingAnchor.constraint(equalTo: trailingAnchor),
            containerView.bottomAnchor.constraint(equalTo: bottomAnchor),
            emptyStateView.centerXAnchor.constraint(equalTo: containerView.centerXAnchor),
            emptyStateView.centerYAnchor.constraint(equalTo: containerView.centerYAnchor),
        ])

        session.onWorkspaceChanged = { [weak self] in
            DispatchQueue.main.async { self?.workspaceChanged() }
        }
        session.onOutlineChanged = { [weak self] in
            DispatchQueue.main.async { self?.outlineChanged() }
        }
        session.onOutlineSelectionChanged = { [weak self] in
            DispatchQueue.main.async { self?.outlineSelectionChanged() }
        }
        applyLanguage()
        selectTab(session.sidebarTabIndex, persist: false)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    /// 界面语言切换：更新分段标签、打开文件夹控件与空状态文案。
    func applyLanguage() {
        tabControl.setLabel(localize("工作区"), forSegment: 0)
        tabControl.setLabel(localize("大纲"), forSegment: 1)
        let openFolderTitle = localize("打开文件夹")
        let newMarkdownTitle = localize("新建 Markdown 文件")
        headerOpenFolderButton.toolTip = newMarkdownTitle
        headerOpenFolderButton.setAccessibilityLabel(newMarkdownTitle)
        emptyStateLabel.stringValue = localize("暂未打开工作区")
        emptyStateOpenFolderButton.title = openFolderTitle
        searchField.placeholderString = localize(session.sidebarTabIndex == 1 ? "搜索大纲" : "搜索")
        searchField.setAccessibilityLabel(localize("搜索"))
    }

    @objc private func tabChanged() {
        endSearch()
        searchField.stringValue = ""
        showTab(tabControl.selectedSegment)
    }

    /// 外部（视图菜单）切换标签。
    /// 视图状态同步用——外部调用默认持久化；窗口布局同步（applyViewState）传 persist: false，
    /// 避免“写设置 → onChange → 再次 applyViewState”形成递归。
    func selectTab(_ index: Int, persist: Bool = true) {
        let effectiveIndex = session.outlineDetached ? 0 : index
        tabControl.setEnabled(!session.outlineDetached, forSegment: 1)
        tabControl.selectedSegment = effectiveIndex
        showTab(effectiveIndex, persist: persist, animate: persist)
    }

    /// 外部（视图菜单）切换树/列表模式。
    func setWorkspaceMode(listMode: Bool) {
        workspaceTree.setListMode(listMode)
        if session.workspaceListMode != listMode {
            session.setWorkspaceListMode(listMode)
        } else if listMode, session.workspaceRoot != nil, session.workspaceDocuments.isEmpty {
            // 启动时列表模式已持久化：确保文档列表完成首次扫描。
            session.scanWorkspaceDocuments()
        }
        updateEmptyStateVisibility(hasWorkspace: session.workspaceRoot != nil)
    }

    private func showTab(_ index: Int, persist: Bool = true, animate: Bool = true) {
        tabControl.selectedSegment = index
        // 先同步会话标签索引：workspaceChanged/outlineChanged 会读取它判断占位文案
        session.sidebarTabIndex = index
        if persist {
            let tab = index == 1 ? "outline" : "workspace"
            persistSidebarTab(tab)
        }
        let workspaceActive = index == 0
        if !workspaceActive {
            searchService.cancel()
        }
        if searchField.stringValue.isEmpty {
            endSearch()
        }
        headerOpenFolderButton.isHidden = !workspaceActive
        updateEmptyStateVisibility(hasWorkspace: session.workspaceRoot != nil)
        if workspaceActive {
            workspaceChanged()
        } else {
            // Outline search is local to the already loaded outline and does
            // not depend on a workspace root being present.
            searchField.isEnabled = true
            outlineChanged()
        }
        searchField.placeholderString = localize(workspaceActive ? "搜索" : "搜索大纲")
        updateSearchAvailability()
        // 交叉淡入淡出切换；快速反向切换时旧 completion 不得覆盖新状态。
        tabTransitionGeneration += 1
        let transition = tabTransitionGeneration
        workspaceScroll.isHidden = false
        outlineScroll.isHidden = false
        if window == nil || !animate {
            workspaceScroll.alphaValue = workspaceActive ? 1 : 0
            outlineScroll.alphaValue = workspaceActive ? 0 : 1
            workspaceScroll.isHidden = !workspaceActive
            outlineScroll.isHidden = workspaceActive
            searchScroll.isHidden = !isSearching || !workspaceActive
            return
        }
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0.18
            context.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
            workspaceScroll.animator().alphaValue = workspaceActive ? 1 : 0
            outlineScroll.animator().alphaValue = workspaceActive ? 0 : 1
        } completionHandler: { [weak self] in
            guard let self,
                  SidebarTabTransitionPolicy.shouldApplyCompletion(
                    transition: transition,
                    currentTransition: self.tabTransitionGeneration
                  ) else { return }
            self.workspaceScroll.isHidden = !workspaceActive
            self.outlineScroll.isHidden = workspaceActive
            self.searchScroll.isHidden = !self.isSearching || self.session.sidebarTabIndex == 1
        }
    }

    func revealWorkspacePath(_ filePath: String) {
        if session.sidebarTabIndex != 0 {
            session.showWorkspaceTab()
        }
        if session.workspaceListMode {
            session.setWorkspaceListMode(false)
        }
        session.onViewStateChanged?()
        workspaceTree.revealPath(filePath)
    }

    private func workspaceChanged() {
        updateEmptyStateVisibility(hasWorkspace: session.workspaceRoot != nil)
        workspaceTree.reloadData(activePath: session.documentURL?.path)
    }

    func focusWorkspace() {
        window?.makeFirstResponder(workspaceTree)
    }

    func focusMergedOutline() {
        window?.makeFirstResponder(outlineTree)
    }

    func updateEmptyStateVisibility(hasWorkspace: Bool) {
        let isWorkspaceTab = session.sidebarTabIndex == 0
        if !isWorkspaceTab {
            emptyStateView.isHidden = true
        } else if !hasWorkspace {
            emptyStateLabel.stringValue = localize("暂未打开工作区")
            emptyStateOpenFolderButton.title = localize("打开文件夹")
            emptyStateOpenFolderButton.target = self
            emptyStateOpenFolderButton.action = #selector(openFolder)
            emptyStateView.isHidden = false
        } else {
            let state = SidebarEmptyStatePolicy.state(
                hasWorkspace: true,
                treeCount: session.workspaceTree.count,
                documentCount: session.workspaceDocuments.count,
                listMode: session.workspaceListMode
            )
            guard case .noSupportedFiles = state else {
                emptyStateView.isHidden = true
                syncSearchAvailability()
                return
            }
            emptyStateLabel.stringValue = localize("当前工作区没有受支持的文件")
            emptyStateOpenFolderButton.title = localize("新建文件")
            emptyStateOpenFolderButton.target = self
            emptyStateOpenFolderButton.action = #selector(newMarkdownFileFromHeader)
            emptyStateView.isHidden = false
        }
        syncSearchAvailability()
        if !hasWorkspace && isWorkspaceTab && isSearching {
            endSearch()
        }
    }

    func outlineChanged() {
        syncSearchAvailability()
        outlineTree.reloadData(activePosition: session.activeOutlinePosition)
    }

    func outlineSelectionChanged() {
        outlineTree.synchronizeSelection(to: session.activeOutlinePosition)
    }

    @objc private func searchChanged(_ sender: NSControl) {
        let query = sender.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else {
            endSearch()
            return
        }
        isSearching = true
        // 搜索进行中先显示“搜索中…”，搜索完成后再按结果数量显示列表或“无搜索结果”。
        searchResults.setSearching()
        if session.sidebarTabIndex == 1 {
            workspaceScroll.isHidden = true
            outlineScroll.isHidden = false
            searchScroll.isHidden = true
            outlineTree.setFilter(query)
        } else if let root = session.workspaceRoot {
            workspaceScroll.isHidden = true
            outlineScroll.isHidden = true
            searchScroll.isHidden = false
            searchService.search(root: root, query: query) { [weak self] results in
                guard let self, self.searchField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines) == query else { return }
                self.searchResults.setResults(results)
            }
        } else {
            workspaceScroll.isHidden = true
            outlineScroll.isHidden = true
            searchScroll.isHidden = false
            searchResults.setResults([])
        }
    }

    private func endSearch() {
        searchService.cancel()
        isSearching = false
        // 对齐 Windows：退出搜索模式时清空搜索框文字。
        searchField.stringValue = ""
        searchResults.setResults([])
        outlineTree.setFilter("")
        searchScroll.isHidden = true
        let workspaceActive = session.sidebarTabIndex == 0
        workspaceScroll.isHidden = !workspaceActive
        outlineScroll.isHidden = workspaceActive
    }

    @objc private func openFolder() {
        let panel = NSOpenPanel()
        panel.title = localize("打开工作区文件夹")
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        guard let window = window else { return }
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            self?.session.loadWorkspace(url.path)
        }
    }

    @objc private func newMarkdownFileFromHeader() {
        guard let root = session.workspaceRoot else {
            openFolder()
            return
        }
        let directory: URL
        if let documentURL = session.documentURL,
           documentURL.path.hasPrefix(root + "/") {
            directory = documentURL.deletingLastPathComponent()
        } else {
            directory = URL(fileURLWithPath: root, isDirectory: true)
        }
        session.createWorkspaceFile(at: directory, kind: .markdown)
    }

    /// 多标签切换时改绑活动会话：工作区状态来自共享 WorkspaceContext，无需重建；
    /// 大纲与文档相关状态跟随新会话。
    func rebind(to session: EditorSession) {
        let previousRoot = self.session.workspaceRoot
        let previousPaths = self.session.workspaceTree.map(\.path)
        self.session = session
        outlineTree.rebind(to: session)
        session.onWorkspaceChanged = { [weak self] in self?.workspaceChanged() }
        session.onOutlineChanged = { [weak self] in self?.outlineChanged() }
        session.onOutlineSelectionChanged = { [weak self] in self?.outlineSelectionChanged() }
        let topologyUnchanged = previousRoot == session.workspaceRoot
            && previousPaths == session.workspaceTree.map(\.path)
        workspaceTree.rebind(to: session, preservingTopology: topologyUnchanged)
        if !topologyUnchanged {
            workspaceChanged()
        } else {
            updateEmptyStateVisibility(hasWorkspace: session.workspaceRoot != nil)
        }
        outlineChanged()
        outlineSelectionChanged()
        selectTab(session.sidebarTabIndex, persist: false)
    }
}

/// 独立大纲：在编辑器右侧显示，与左侧工作区并存。
final class DetachedOutlineView: NSView, NSTextFieldDelegate {
    private(set) var session: EditorSession
    private let titleLabel = NSTextField(labelWithString: L10n.t("大纲"))
    private let searchField = NSSearchField()
    private let outlineTree = OutlineTreeView()

    func focusOutline() { window?.makeFirstResponder(outlineTree) }

    init(session: EditorSession) {
        self.session = session
        super.init(frame: .zero)

        titleLabel.font = .systemFont(ofSize: 13, weight: .semibold)
        searchField.isEditable = true
        searchField.isSelectable = true
        searchField.controlSize = .regular
        searchField.sendsSearchStringImmediately = true
        searchField.focusRingType = .none
        searchField.placeholderString = L10n.t("搜索大纲")
        searchField.translatesAutoresizingMaskIntoConstraints = false
        searchField.heightAnchor.constraint(equalToConstant: 28).isActive = true
        searchField.widthAnchor.constraint(greaterThanOrEqualToConstant: 72).isActive = true

        outlineTree.configure(session: session)
        outlineTree.onClearSearch = { [weak self] in self?.searchField.stringValue = "" }
        let scroll = NSScrollView()
        scroll.documentView = outlineTree
        CompactOverlayScrollView.configure(scroll)
        scroll.drawsBackground = false

        let header = NSStackView(views: [titleLabel, searchField])
        header.orientation = .vertical
        header.alignment = .width
        header.spacing = 7
        header.translatesAutoresizingMaskIntoConstraints = false
        scroll.translatesAutoresizingMaskIntoConstraints = false
        addSubview(header)
        addSubview(scroll)
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: topAnchor, constant: 11),
            header.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 6),
            header.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -6),
            scroll.topAnchor.constraint(equalTo: header.bottomAnchor, constant: 4),
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
        reload()
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    func reload() {
        outlineTree.reloadData(activePosition: session.activeOutlinePosition)
    }

    func synchronizeSelection() {
        outlineTree.synchronizeSelection(to: session.activeOutlinePosition)
    }

    /// 多标签切换时改绑活动会话并刷新大纲。
    func rebind(to session: EditorSession) {
        self.session = session
        outlineTree.rebind(to: session)
        reload()
        synchronizeSelection()
    }

    func applyLanguage() {
        titleLabel.stringValue = L10n.t("大纲")
        searchField.placeholderString = L10n.t("搜索大纲")
    }

    @objc private func searchChanged() {
        outlineTree.setFilter(searchField.stringValue)
    }

    func controlTextDidChange(_ obj: Notification) {
        outlineTree.setFilter(searchField.stringValue)
    }
}

// MARK: - 工作区文件树

final class FinderWorkspaceRowView: NSTableRowView {
    override var isEmphasized: Bool {
        get { false }
        set { super.isEmphasized = false }
    }
}

enum SidebarTreePresentation {
    static let rowFont = NSFont.systemFont(ofSize: 13, weight: .regular)
    static let selectedRowFont = NSFont.systemFont(ofSize: 13, weight: .bold)

    static func apply(to outlineView: NSOutlineView) {
        outlineView.rowSizeStyle = .medium
        outlineView.selectionHighlightStyle = .sourceList
        outlineView.rowHeight = 26
        outlineView.backgroundColor = .clear
        outlineView.intercellSpacing = NSSize(width: 0, height: 2)
        // 单列场景必须保证列宽吃满表格：uniform 模式初始化阶段可能留出
        // 尾部空白，把行内可用宽度挤窄；lastColumn 负责吸收全部剩余宽度。
        outlineView.columnAutoresizingStyle = .lastColumnOnlyAutoresizingStyle
    }
}

class WorkspaceTreeView: NSOutlineView, NSOutlineViewDataSource, NSOutlineViewDelegate {
    static let localDragPasteboardType = NSPasteboard.PasteboardType("com.markleaf.workspace-entry-path")
    private weak var session: EditorSession?
    private var childrenCache: [String: [WorkspaceEntry]] = [:]
    /// 进行中的子目录扫描（强引用，避免扫描器在异步任务执行前被释放导致子目录永远不加载）。
    private var activeScanners: [String: WorkspaceScanner] = [:]
    private var activeScannerTokens: [String: UUID] = [:]
    private let queue = DispatchQueue(label: "com.markleaf.tree")

    private var listMode = false
    private var loadedRoot: String?
    private var isRestoringBrowsingState = false
    private var pendingRevealPath: String?
    private var revealContinuationScheduled = false
    private var lastDirectoryNameClick: (path: String, timestamp: TimeInterval)?
    private var beganDraggingEntryDuringMouseDown = false
    private lazy var staleRowPlaceholder = WorkspaceEntry(name: "", path: "", isDirectory: false)
    func configure(session: EditorSession) {
        self.session = session
        let column = NSTableColumn(identifier: .init("name"))
        column.title = ""
        column.resizingMask = .autoresizingMask
        addTableColumn(column)
        outlineTableColumn = column
        headerView = nil
        dataSource = self
        delegate = self
        SidebarTreePresentation.apply(to: self)
        registerForDraggedTypes([.fileURL, Self.localDragPasteboardType])
        setDraggingSourceOperationMask(.move, forLocal: true)
        setDraggingSourceOperationMask(.copy, forLocal: false)
    }

    override func layout() {
        super.layout()
        // 列宽只在表格尺寸变化时自适应，初始布局可能错过；
        // 每次布局强制最后一列吃满，消除日期右侧的死宽度。
        sizeLastColumnToFit()
    }

    func rebind(to session: EditorSession, preservingTopology: Bool = false) {
        self.session = session
        if preservingTopology {
            setActivePath(session.documentURL?.path)
        } else {
            reloadData(activePath: session.documentURL?.path)
        }
    }

    func setActivePath(_ path: String?) {
        if let path {
            pendingRevealPath = path
            scheduleRevealContinuation()
        }
    }

    func setListMode(_ listMode: Bool) {
        guard self.listMode != listMode else { return }
        self.listMode = listMode
        rowHeight = listMode ? 70 : 26
        reloadData()
    }

    /// 树形模式：名称单击只选中，仅连续两次点击同一目录名称（双击）才切换展开/收起。
    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        let row = row(at: point)
        let fileToActivate: WorkspaceEntry?
        if event.clickCount == 1, row >= 0 {
            fileToActivate = item(atRow: row) as? WorkspaceEntry
        } else {
            fileToActivate = nil
        }
        beganDraggingEntryDuringMouseDown = false
        var directoryRowToToggle: Int?
        var clickedDirectoryName = false
        var shouldToggleSelectedDirectory = false
        if row >= 0, !listMode,
           let item = item(atRow: row),
           let entry = item as? WorkspaceEntry, entry.isDirectory {
            let outlineFrame = frameOfOutlineCell(atRow: row)
            // 名称单击只选择；只有连续两次点击同一目录（真双击）才切换展开状态。
            if !outlineFrame.contains(point) {
                clickedDirectoryName = true
                if let last = lastDirectoryNameClick,
                   last.path == entry.path,
                   event.timestamp >= last.timestamp,
                   event.timestamp - last.timestamp <= NSEvent.doubleClickInterval {
                    shouldToggleSelectedDirectory = true
                    lastDirectoryNameClick = nil
                } else {
                    lastDirectoryNameClick = (entry.path, event.timestamp)
                }
            }
        }
        if !clickedDirectoryName {
            lastDirectoryNameClick = nil
        }
        if row >= 0 {
            selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
        }
        super.mouseDown(with: event)
        if clickedDirectoryName, shouldToggleSelectedDirectory, row >= 0 {
            directoryRowToToggle = row
        }
        if let row = directoryRowToToggle {
            performNativeDisclosureClick(atRow: row)
        }
        guard !beganDraggingEntryDuringMouseDown,
              let entry = fileToActivate,
              !entry.isDirectory
        else { return }
        activateWorkspaceEntry(entry)
    }

    override func beginDraggingSession(
        with items: [NSDraggingItem],
        event: NSEvent,
        source: NSDraggingSource
    ) -> NSDraggingSession {
        beganDraggingEntryDuringMouseDown = true
        return super.beginDraggingSession(with: items, event: event, source: source)
    }

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 36 || event.keyCode == 76 { // Return / Enter
            guard selectedRow >= 0, let entry = item(atRow: selectedRow) as? WorkspaceEntry else {
                super.keyDown(with: event)
                return
            }
            if entry.isDirectory {
                if isItemExpanded(entry) {
                    collapseItem(entry)
                } else {
                    expandItem(entry)
                }
            } else {
                activateWorkspaceEntry(entry)
            }
            return
        }
        super.keyDown(with: event)
    }

    func activateWorkspaceEntry(_ entry: WorkspaceEntry) {
        session?.openWorkspaceEntry(entry)
    }

    /// 在工作区树中定位文件：逐级展开祖先目录（懒加载完成后继续），最后选中文件行。
    /// 对齐 Windows RevealPathInTreeAsync。
    func revealPath(_ filePath: String) {
        pendingRevealPath = filePath
        continuePendingReveal()
    }

    private func continuePendingReveal() {
        guard let targetPath = pendingRevealPath,
              let root = session?.workspaceRoot
        else { return }

        if listMode {
            guard let entry = session?.workspaceDocuments.first(where: {
                normalizedPath($0.path) == normalizedPath(targetPath)
            }) else { return }
            pendingRevealPath = nil
            selectEntry(entry)
            return
        }

        let rootEntries = (session?.workspaceTree ?? []).map {
            WorkspaceRevealEntry(path: $0.path, isDirectory: $0.isDirectory)
        }
        let cachedChildren = childrenCache.mapValues { entries in
            entries.map { WorkspaceRevealEntry(path: $0.path, isDirectory: $0.isDirectory) }
        }
        switch WorkspaceSearchPolicy.nextRevealStep(
            root: root,
            target: targetPath,
            rootEntries: rootEntries,
            childrenByDirectory: cachedChildren
        ) {
        case .waitingForRoot:
            return
        case .loadDirectory(let path, let expandedDirectories):
            guard prepareExpandedDirectories(expandedDirectories) else { return }
            guard let directoryEntry = cachedEntry(at: path) else { return }
            _ = children(for: directoryEntry)
        case .selectFile(let path, let expandedDirectories):
            guard prepareExpandedDirectories(expandedDirectories) else { return }
            guard let file = cachedEntry(at: path) else { return }
            if selectEntry(file) {
                pendingRevealPath = nil
            } else {
                scheduleRevealContinuation()
            }
        case .invalid:
            pendingRevealPath = nil
        }
    }

    private func prepareExpandedDirectories(_ paths: [String]) -> Bool {
        let entries = Dictionary(uniqueKeysWithValues: paths.compactMap { path in
            cachedEntry(at: path).map { (normalizedPath(path), $0) }
        })
        let visible = Set(entries.compactMap { path, entry in
            row(forItem: entry) >= 0 ? path : nil
        })
        let expanded = Set(entries.compactMap { path, entry in
            isItemExpanded(entry) ? path : nil
        })
        switch WorkspaceSearchPolicy.nextExpansionStep(
            directories: paths,
            visibleDirectories: visible,
            expandedDirectories: expanded
        ) {
        case .waitingForVisibleDirectory:
            scheduleRevealContinuation()
            return false
        case .expandDirectory(let path):
            guard let entry = entries[path] else {
                scheduleRevealContinuation()
                return false
            }
            expandItem(entry)
            scheduleRevealContinuation()
            return false
        case .ready:
            return true
        }
    }

    private func scheduleRevealContinuation() {
        guard !revealContinuationScheduled else { return }
        revealContinuationScheduled = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.revealContinuationScheduled = false
            self.continuePendingReveal()
        }
    }

    private func cachedEntry(at path: String) -> WorkspaceEntry? {
        let entries = (session?.workspaceTree ?? []) + childrenCache.values.flatMap { $0 }
        return entries.first(where: {
            WorkspaceTreeDataSourcePolicy.shouldRestoreSelection(
                activePath: path,
                entryPath: $0.path
            )
        })
    }

    private func normalizedPath(_ path: String) -> String {
        URL(fileURLWithPath: path).standardizedFileURL.path
    }

    @discardableResult
    private func selectEntry(_ entry: WorkspaceEntry) -> Bool {
        let row = row(forItem: entry)
        guard row >= 0 else { return false }
        selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
        scrollRowToVisible(row)
        return true
    }

    /// 将目录名称点击转发到系统 disclosure control，复用三角按钮原生展开/收起动画。
    private func performNativeDisclosureClick(atRow row: Int) {
        let outlineFrame = frameOfOutlineCell(atRow: row)
        guard !outlineFrame.isEmpty,
              let item = item(atRow: row)
        else { return }
        let wasExpanded = isItemExpanded(item)
        if let disclosureButton = hitTest(NSPoint(x: outlineFrame.midX, y: outlineFrame.midY)) as? NSButton {
            disclosureButton.state = wasExpanded ? .on : .off
            performNativeDisclosureClick(disclosureButton)
            if isItemExpanded(item) != wasExpanded { return }
        }
        if wasExpanded {
            collapseItem(item)
        } else {
            expandItem(item)
        }
    }

    func performNativeDisclosureClick(_ disclosureButton: NSButton) {
        disclosureButton.performClick(nil)
    }

    override func reloadData() {
        reloadData(activePath: nil)
    }

    /// 自动刷新沿用现有节点，保留用户浏览位置，并异步刷新已展开目录。
    func reloadData(activePath: String?) {
        if loadedRoot != session?.workspaceRoot {
            activeScanners.values.forEach { $0.cancel() }
            activeScanners.removeAll()
            activeScannerTokens.removeAll()
            childrenCache.removeAll()
            pendingRevealPath = nil
            loadedRoot = session?.workspaceRoot
            super.reloadData()
        } else {
            preservingBrowsingState { super.reloadData() }
        }
        if selectedRow < 0, pendingRevealPath == nil, let activePath {
            pendingRevealPath = activePath
        }
        let expanded = (0..<numberOfRows).compactMap { item(atRow: $0) as? WorkspaceEntry }
            .filter { $0.isDirectory && isItemExpanded($0) }
        for entry in expanded { _ = children(for: entry, refresh: true) }
        scheduleRevealContinuation()
    }

    private func preservingBrowsingState(_ update: () -> Void) {
        let wasRestoring = isRestoringBrowsingState
        isRestoringBrowsingState = true
        defer { isRestoringBrowsingState = wasRestoring }
        let selected = item(atRow: selectedRow) as? WorkspaceEntry
        let expanded = (0..<numberOfRows).compactMap { item(atRow: $0) as? WorkspaceEntry }
            .filter { $0.isDirectory && isItemExpanded($0) }
        let scrollView = enclosingScrollView
        let origin = scrollView?.contentView.bounds.origin
        update()
        for entry in expanded where row(forItem: entry) >= 0 && !isItemExpanded(entry) {
            expandItem(entry)
        }
        if let selected {
            let row = row(forItem: selected)
            if row >= 0 { selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false) }
        }
        if let origin, let scrollView {
            scrollView.contentView.scroll(to: origin)
            scrollView.reflectScrolledClipView(scrollView.contentView)
        }
    }

    func outlineViewItemDidExpand(_ notification: Notification) {
        // AppKit 重载空目录时也会发送展开通知；恢复状态不能反过来触发新扫描。
        guard !isRestoringBrowsingState else { return }
        guard let entry = notification.userInfo?["NSObject"] as? WorkspaceEntry else { return }
        _ = children(for: entry, refresh: true)
    }

    private func rootEntries() -> [WorkspaceEntry] {
        if listMode {
            return session?.workspaceDocuments ?? []
        }
        return session?.workspaceTree ?? []
    }

    // MARK: - DataSource

    func outlineView(_ outlineView: NSOutlineView, numberOfChildrenOfItem item: Any?) -> Int {
        if let entry = item as? WorkspaceEntry, entry.isDirectory {
            return children(for: entry).count
        }
        return item == nil ? rootEntries().count : 0
    }

    func outlineView(_ outlineView: NSOutlineView, child index: Int, ofItem item: Any?) -> Any {
        if let entry = item as? WorkspaceEntry {
            let entries = children(for: entry)
            guard let safeIndex = WorkspaceTreeDataSourcePolicy.safeIndex(index, count: entries.count) else {
                return staleRowPlaceholder
            }
            return entries[safeIndex]
        }
        let entries = rootEntries()
        guard let safeIndex = WorkspaceTreeDataSourcePolicy.safeIndex(index, count: entries.count) else {
            return staleRowPlaceholder
        }
        return entries[safeIndex]
    }

    func outlineView(_ outlineView: NSOutlineView, isItemExpandable item: Any) -> Bool {
        if listMode { return false }
        return (item as? WorkspaceEntry)?.isDirectory ?? false
    }

    func outlineView(_ outlineView: NSOutlineView, pasteboardWriterForItem item: Any) -> NSPasteboardWriting? {
        guard let entry = item as? WorkspaceEntry else { return nil }
        beganDraggingEntryDuringMouseDown = true
        let pasteboardItem = NSPasteboardItem()
        pasteboardItem.setString(URL(fileURLWithPath: entry.path).absoluteString, forType: .fileURL)
        pasteboardItem.setString(entry.path, forType: Self.localDragPasteboardType)
        return pasteboardItem
    }

    override func draggingSession(
        _ session: NSDraggingSession,
        sourceOperationMaskFor context: NSDraggingContext
    ) -> NSDragOperation {
        context == .withinApplication ? .move : .copy
    }

    func dropTargetDirectory(for item: Any?, workspaceRoot: String?) -> URL? {
        guard let workspaceRoot else { return nil }
        guard let item else { return URL(fileURLWithPath: workspaceRoot, isDirectory: true) }
        guard let entry = item as? WorkspaceEntry, entry.isDirectory else { return nil }
        return URL(fileURLWithPath: entry.path, isDirectory: true)
    }

    func outlineView(
        _ outlineView: NSOutlineView,
        validateDrop info: NSDraggingInfo,
        proposedItem item: Any?,
        proposedChildIndex index: Int
    ) -> NSDragOperation {
        let pasteboard = info.draggingPasteboard
        let isInternal = pasteboard.string(forType: Self.localDragPasteboardType) != nil
        let isExternalFile = pasteboard.availableType(from: [.fileURL]) != nil
        guard (isInternal || isExternalFile),
              dropTargetDirectory(for: item, workspaceRoot: session?.workspaceRoot) != nil
        else { return [] }
        setDropItem(item, dropChildIndex: NSOutlineViewDropOnItemIndex)
        return isInternal ? .move : .copy
    }

    func outlineView(
        _ outlineView: NSOutlineView,
        acceptDrop info: NSDraggingInfo,
        item: Any?,
        childIndex index: Int
    ) -> Bool {
        let pasteboard = info.draggingPasteboard
        guard let target = dropTargetDirectory(for: item, workspaceRoot: session?.workspaceRoot) else { return false }
        if let sourcePath = pasteboard.string(forType: Self.localDragPasteboardType) {
            do {
                try session?.moveWorkspaceEntry(from: URL(fileURLWithPath: sourcePath), toDirectory: target)
                return true
            } catch {
                session?.presentError(L10n.f("无法移动工作区项目：%@", error.localizedDescription))
                return false
            }
        }
        if pasteboard.availableType(from: [.fileURL]) != nil,
           let urls = pasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] {
            session?.importFiles(from: urls, to: target)
            return true
        }
        return false
    }

    // MARK: - Delegate

    func outlineView(_ outlineView: NSOutlineView, rowViewForItem item: Any) -> NSTableRowView? {
        FinderWorkspaceRowView()
    }

    func outlineView(_ outlineView: NSOutlineView, viewFor tableColumn: NSTableColumn?, item: Any) -> NSView? {
        guard let entry = item as? WorkspaceEntry else { return nil }
        if listMode {
            return listCell(outlineView, entry: entry)
        }
        let id = NSUserInterfaceItemIdentifier("cell")
        let cell = (outlineView.makeView(withIdentifier: id, owner: self) as? NSTableCellView) ?? {
            let cell = NSTableCellView()
            cell.identifier = id
            let imageView = NSImageView()
            imageView.translatesAutoresizingMaskIntoConstraints = false
            let textField = NSTextField(labelWithString: "")
            textField.translatesAutoresizingMaskIntoConstraints = false
            textField.lineBreakMode = .byTruncatingTail
            cell.addSubview(imageView)
            cell.addSubview(textField)
            cell.imageView = imageView
            cell.textField = textField
            NSLayoutConstraint.activate([
                imageView.leadingAnchor.constraint(equalTo: cell.leadingAnchor, constant: 6),
                imageView.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
                imageView.widthAnchor.constraint(equalToConstant: 16),
                imageView.heightAnchor.constraint(equalToConstant: 16),
                textField.leadingAnchor.constraint(equalTo: imageView.trailingAnchor, constant: 4),
                textField.trailingAnchor.constraint(equalTo: cell.trailingAnchor, constant: -2),
                textField.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
            ])
            return cell
        }()
        cell.textField?.stringValue = entry.name
        let isSelected = outlineView.row(forItem: entry) == outlineView.selectedRow
        cell.textField?.font = isSelected
            ? SidebarTreePresentation.selectedRowFont
            : SidebarTreePresentation.rowFont
        cell.imageView?.image = NSWorkspace.shared.icon(forFile: entry.path)
        return cell
    }

    private func listCell(_ outlineView: NSOutlineView, entry: WorkspaceEntry) -> NSView? {
        let id = NSUserInterfaceItemIdentifier("listCell")
        let cell = (outlineView.makeView(withIdentifier: id, owner: self) as? WorkspaceListCellView) ?? {
            let cell = WorkspaceListCellView()
            cell.identifier = id
            return cell
        }()
        cell.nameLabel.stringValue = entry.name
        let isSelected = outlineView.row(forItem: entry) == outlineView.selectedRow
        cell.nameLabel.font = isSelected
            ? SidebarTreePresentation.selectedRowFont
            : NSFont.systemFont(ofSize: 13, weight: .medium)
        cell.folderLabel.stringValue = Self.folderName(for: entry, root: session?.workspaceRoot)
        cell.timeLabel.stringValue = WorkspaceDocumentTimeFormatter.format(
            Self.modificationDate(of: entry.path)
        )
        cell.previewLabel.stringValue = entry.preview ?? ""
        cell.previewLabel.isHidden = (entry.preview ?? "").isEmpty
        cell.imageView?.image = NSWorkspace.shared.icon(forFile: entry.path)
        return cell
    }

    private static func folderName(for entry: WorkspaceEntry, root: String?) -> String {
        guard let root else { return "" }
        let rootPath = URL(fileURLWithPath: root).standardizedFileURL.path
        let parent = URL(fileURLWithPath: entry.path).deletingLastPathComponent().path
        if parent == rootPath {
            return URL(fileURLWithPath: root).lastPathComponent
        }
        guard parent.hasPrefix(rootPath + "/") else { return parent }
        return String(parent.dropFirst(rootPath.count + 1))
    }

    private static func modificationDate(of path: String) -> Date {
        (try? FileManager.default.attributesOfItem(atPath: path)[.modificationDate] as? Date) ?? .distantPast
    }

    func outlineView(_ outlineView: NSOutlineView, shouldSelectItem item: Any) -> Bool {
        return item is WorkspaceEntry
    }

    func outlineViewSelectionDidChange(_ notification: Notification) {
        for row in 0..<numberOfRows {
            guard let cell = view(atColumn: 0, row: row, makeIfNecessary: false) else { continue }
            let selected = row == selectedRow
            if let listCell = cell as? WorkspaceListCellView {
                listCell.nameLabel.font = selected
                    ? SidebarTreePresentation.selectedRowFont
                    : NSFont.systemFont(ofSize: 13, weight: .medium)
            } else if let tableCell = cell as? NSTableCellView {
                tableCell.textField?.font = selected
                    ? SidebarTreePresentation.selectedRowFont
                    : SidebarTreePresentation.rowFont
            }
        }
    }

    override func rightMouseDown(with event: NSEvent) {
        guard let menu = contextMenu(for: event) else {
            super.rightMouseDown(with: event)
            return
        }
        NSMenu.popUpContextMenu(menu, with: event, for: self)
    }

    func outlineView(_ outlineView: NSOutlineView, menuFor event: NSEvent) -> NSMenu? {
        contextMenu(for: event)
    }

    private func contextMenu(for event: NSEvent) -> NSMenu? {
        let point = convert(event.locationInWindow, from: nil)
        let row = row(at: point)
        guard let root = session?.workspaceRoot else { return nil }
        let menu = NSMenu()
        // 可用性由本文件显式计算，禁止 AppKit 再用 responder chain 覆盖 isEnabled。
        menu.autoenablesItems = false
        guard row >= 0, let entry = item(atRow: row) as? WorkspaceEntry else {
            return backgroundMenu(in: URL(fileURLWithPath: root, isDirectory: true))
        }
        selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)

        let isRoot = session?.workspaceRoot == entry.path
        let pathTitle = entry.isDirectory ? L10n.t("复制文件夹路径") : L10n.t("复制文件路径")
        if isRoot {
            return backgroundMenu(in: URL(fileURLWithPath: entry.path, isDirectory: true))
        }

        if entry.isDirectory {
            let expanded = isItemExpanded(entry)
            menu.addItem(item(L10n.t(expanded ? "折叠" : "展开"), #selector(openFolderEntry(_:)), entry))
            menu.addItem(item(L10n.t("在新窗口中打开"), #selector(openInNewWindowEntry(_:)), entry))
            menu.addItem(.separator())
            let targetDirectory = URL(fileURLWithPath: entry.path, isDirectory: true)
            menu.addItem(popupItem(L10n.t("新建文件"), newFileMenu(in: targetDirectory)))
            menu.addItem(item(L10n.t("新建文件夹"), #selector(newFolder(_:)), entry.path))
            menu.addItem(.separator())
            menu.addItem(item(pathTitle, #selector(copyPath(_:)), entry))
            menu.addItem(item(L10n.t("在 Finder 中显示"), #selector(openLocation(_:)), entry))
            menu.addItem(.separator())
            menu.addItem(item(L10n.t("重命名"), #selector(renameEntry(_:)), entry))
            menu.addItem(item(L10n.t("删除"), #selector(deleteEntry(_:)), entry))
            return menu
        }

        menu.addItem(item(L10n.t("打开"), #selector(openEntry(_:)), entry))
        menu.addItem(item(L10n.t("在新窗口中打开"), #selector(openInNewWindowEntry(_:)), entry))
        menu.addItem(.separator())
        menu.addItem(item(pathTitle, #selector(copyPath(_:)), entry))
        let copyContent = item(L10n.t("复制文件内容"), #selector(copyContent(_:)), entry)
        copyContent.isEnabled = hasCopyableContent(entry)
        menu.addItem(copyContent)
        menu.addItem(item(L10n.t("在 Finder 中显示"), #selector(openLocation(_:)), entry))
        menu.addItem(.separator())
        menu.addItem(item(L10n.t("重命名"), #selector(renameEntry(_:)), entry))
        menu.addItem(item(L10n.t("删除"), #selector(deleteEntry(_:)), entry))
        menu.addItem(.separator())
        menu.addItem(item(L10n.t("分享"), #selector(shareEntry(_:)), entry))
        return menu
    }

    private func backgroundMenu(in directory: URL) -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        menu.addItem(popupItem(L10n.t("新建文件"), newFileMenu(in: directory)))
        menu.addItem(item(L10n.t("新建文件夹"), #selector(newFolder(_:)), directory.path))
        menu.addItem(.separator())
        menu.addItem(item(L10n.t("树状视图"), #selector(switchTreeView(_:)), nil))
        menu.addItem(item(L10n.t("列表视图"), #selector(switchListView(_:)), nil))
        menu.addItem(popupItem(L10n.t("排序"), sortMenu()))
        menu.addItem(.separator())
        menu.addItem(item(L10n.t("复制工作区路径"), #selector(copyPath(_:)), WorkspaceEntry(name: "", path: directory.path, isDirectory: true)))
        menu.addItem(item(L10n.t("在 Finder 中显示"), #selector(openLocation(_:)), WorkspaceEntry(name: "", path: directory.path, isDirectory: true)))
        menu.addItem(.separator())
        menu.addItem(item(L10n.t("刷新工作区"), #selector(refreshWorkspace(_:)), nil))
        menu.addItem(item(L10n.t("关闭工作区"), #selector(closeWorkspace(_:)), nil))
        return menu
    }

    /// 工作区文件是否有可复制的内容：只支持文本文档，且内容不能为空。
    /// 当前打开的就是该文件时以编辑器内容为准（可能尚未保存）。
    private func hasCopyableContent(_ entry: WorkspaceEntry) -> Bool {
        guard !entry.isDirectory else { return false }
        let ext = (entry.path as NSString).pathExtension.lowercased()
        guard ["md", "txt", "markdown"].contains(ext) else { return false }
        if let session {
            let owner = AppWindowManager.shared.windowSessions.values.first { $0.workspace === session.workspace }
            let identity = FileIdentityPolicy.identity(forPath: entry.path)
            if let tab = owner?.tabStore.tab(withIdentity: identity), let opened = owner?.session(for: tab.tabID), opened.isReady {
                return opened.hasContent
            }
        }
        let attributes = try? FileManager.default.attributesOfItem(atPath: entry.path)
        let size = (attributes?[.size] as? NSNumber)?.intValue ?? 0
        return size > 0
    }

    private func sortMenu() -> NSMenu {
        let menu = NSMenu(title: L10n.t("排序"))
        let order = session?.workspaceSortOrder ?? .modifiedTimeDescending
        let byName = item(L10n.t("按文件名"), #selector(sortByName(_:)), nil)
        byName.state = order == .fileNameAscending || order == .fileNameDescending ? .on : .off
        let byTime = item(L10n.t("按修改时间"), #selector(sortByModifiedTime(_:)), nil)
        byTime.state = order == .modifiedTimeAscending || order == .modifiedTimeDescending ? .on : .off
        let ascending = item(L10n.t("升序"), #selector(sortAscending(_:)), nil)
        ascending.state = order == .fileNameAscending || order == .modifiedTimeAscending ? .on : .off
        let descending = item(L10n.t("降序"), #selector(sortDescending(_:)), nil)
        descending.state = order == .fileNameDescending || order == .modifiedTimeDescending ? .on : .off
        menu.addItem(byName)
        menu.addItem(byTime)
        menu.addItem(.separator())
        menu.addItem(ascending)
        menu.addItem(descending)
        return menu
    }

    private func popupItem(_ title: String, _ submenu: NSMenu) -> NSMenuItem {
        let menuItem = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        menuItem.submenu = submenu
        return menuItem
    }

    private func newFileMenu(in directory: URL) -> NSMenu {
        let menu = NSMenu(title: L10n.t("新建文件"))
        menu.addItem(item(L10n.t("Markdown 文件"), #selector(newMarkdownFile(_:)), directory.path))
        menu.addItem(item(L10n.t("文本文件"), #selector(newPlainTextFile(_:)), directory.path))
        return menu
    }

    @objc private func openEntry(_ sender: NSMenuItem) {
        if let entry = sender.representedObject as? WorkspaceEntry {
            session?.openWorkspaceEntry(entry)
        }
    }

    @objc private func openInNewWindowEntry(_ sender: NSMenuItem) {
        if let entry = sender.representedObject as? WorkspaceEntry {
            session?.openWorkspaceEntryInNewWindow(entry)
        }
    }

    @objc private func newMarkdownFile(_ sender: NSMenuItem) {
        if let path = sender.representedObject as? String {
            session?.createWorkspaceFile(at: URL(fileURLWithPath: path, isDirectory: true), kind: .markdown)
        }
    }

    @objc private func newPlainTextFile(_ sender: NSMenuItem) {
        if let path = sender.representedObject as? String {
            session?.createWorkspaceFile(at: URL(fileURLWithPath: path, isDirectory: true), kind: .plainText)
        }
    }

    @objc private func newFolder(_ sender: NSMenuItem) {
        if let path = sender.representedObject as? String {
            session?.createWorkspaceFolder(at: URL(fileURLWithPath: path, isDirectory: true))
        }
    }

    @objc private func copyPath(_ sender: NSMenuItem) {
        if let entry = sender.representedObject as? WorkspaceEntry {
            session?.copyWorkspaceEntryPath(entry)
        }
    }

    @objc private func copyContent(_ sender: NSMenuItem) {
        if let entry = sender.representedObject as? WorkspaceEntry {
            session?.copyWorkspaceEntryContent(entry)
        }
    }

    @objc private func openLocation(_ sender: NSMenuItem) {
        if let entry = sender.representedObject as? WorkspaceEntry {
            session?.openWorkspaceEntryInFinder(entry)
        }
    }

    @objc private func openFolderEntry(_ sender: NSMenuItem) {
        if let entry = sender.representedObject as? WorkspaceEntry {
            if isItemExpanded(entry) {
                collapseItem(entry)
            } else {
                expandItem(entry)
            }
        }
    }

    @objc private func shareEntry(_ sender: NSMenuItem) {
        if let entry = sender.representedObject as? WorkspaceEntry {
            let row = row(forItem: entry)
            let rect = row >= 0 ? rect(ofRow: row) : bounds
            session?.shareWorkspaceEntry(entry, sourceView: self, sourceRect: rect)
        }
    }

    @objc private func renameEntry(_ sender: NSMenuItem) {
        if let entry = sender.representedObject as? WorkspaceEntry {
            session?.renameWorkspaceEntry(entry)
        }
    }

    @objc private func deleteEntry(_ sender: NSMenuItem) {
        if let entry = sender.representedObject as? WorkspaceEntry {
            session?.deleteWorkspaceEntry(entry)
        }
    }

    @objc private func switchTreeView(_ sender: NSMenuItem) {
        session?.setWorkspaceListMode(false)
    }

    @objc private func switchListView(_ sender: NSMenuItem) {
        session?.setWorkspaceListMode(true)
    }

    @objc private func sortByName(_ sender: NSMenuItem) {
        let descending = session?.workspaceSortOrder == .fileNameDescending
        session?.setWorkspaceSortOrder(descending ? .fileNameAscending : .fileNameDescending)
    }

    @objc private func sortByModifiedTime(_ sender: NSMenuItem) {
        let descending = session?.workspaceSortOrder == .modifiedTimeDescending
        session?.setWorkspaceSortOrder(descending ? .modifiedTimeAscending : .modifiedTimeDescending)
    }

    @objc private func sortAscending(_ sender: NSMenuItem) {
        let order = session?.workspaceSortOrder ?? .modifiedTimeDescending
        switch order {
        case .fileNameAscending, .fileNameDescending:
            session?.setWorkspaceSortOrder(.fileNameAscending)
        case .modifiedTimeAscending, .modifiedTimeDescending:
            session?.setWorkspaceSortOrder(.modifiedTimeAscending)
        }
    }

    @objc private func sortDescending(_ sender: NSMenuItem) {
        let order = session?.workspaceSortOrder ?? .modifiedTimeDescending
        switch order {
        case .fileNameAscending, .fileNameDescending:
            session?.setWorkspaceSortOrder(.fileNameDescending)
        case .modifiedTimeAscending, .modifiedTimeDescending:
            session?.setWorkspaceSortOrder(.modifiedTimeDescending)
        }
    }

    @objc private func refreshWorkspace(_ sender: NSMenuItem) {
        if let root = session?.workspaceRoot {
            session?.loadWorkspace(root)
        }
    }

    @objc private func closeWorkspace(_ sender: NSMenuItem) {
        session?.closeWorkspace()
    }

    private func item(_ title: String, _ action: Selector, _ object: Any?) -> NSMenuItem {
        let menuItem = NSMenuItem(title: title, action: action, keyEquivalent: "")
        menuItem.target = self
        menuItem.representedObject = object
        return menuItem
    }

    func reloadDirectoryChildren(_ entry: WorkspaceEntry) {
        reloadItem(entry, reloadChildren: true)
    }

    // MARK: - 懒加载子目录

    private func children(for entry: WorkspaceEntry, refresh: Bool = false) -> [WorkspaceEntry] {
        if !refresh, let cached = childrenCache[entry.path] {
            return cached
        }
        if activeScanners[entry.path] != nil {
            return childrenCache[entry.path] ?? []
        }
        let token = UUID()
        let scanner = WorkspaceScanner(root: entry.path) { [weak self] entries in
            DispatchQueue.main.async {
                guard let self, self.activeScannerTokens[entry.path] == token else { return }
                self.activeScanners[entry.path] = nil
                self.activeScannerTokens[entry.path] = nil
                self.preservingBrowsingState {
                    self.childrenCache[entry.path] = WorkspaceEntry.retainingIdentity(entries, from: self.childrenCache[entry.path] ?? [])
                    self.reloadDirectoryChildren(entry)
                }
                self.scheduleRevealContinuation()
            }
        }
        activeScanners[entry.path] = scanner
        activeScannerTokens[entry.path] = token
        scanner.scan()
        return childrenCache[entry.path] ?? []
    }
}

/// 文档列表模式单元格：图标 + 文件名 / 所在文件夹 / 修改时间（对齐 Windows WorkspaceDocumentListView）。
final class WorkspaceListCellView: NSTableCellView {
    let nameLabel = NSTextField(labelWithString: "")
    let folderLabel = NSTextField(labelWithString: "")
    let timeLabel = NSTextField(labelWithString: "")
    let previewLabel = NSTextField(labelWithString: "")

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        build()
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    private func build() {
        let imageView = NSImageView()
        imageView.translatesAutoresizingMaskIntoConstraints = false
        imageView.imageScaling = .scaleProportionallyDown
        for label in [nameLabel, folderLabel, timeLabel, previewLabel] {
            label.translatesAutoresizingMaskIntoConstraints = false
            label.lineBreakMode = .byTruncatingTail
            label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        }
        nameLabel.font = .systemFont(ofSize: 13, weight: .medium)
        folderLabel.font = .systemFont(ofSize: 11)
        folderLabel.textColor = .secondaryLabelColor
        timeLabel.font = .systemFont(ofSize: 11)
        timeLabel.textColor = .secondaryLabelColor
        timeLabel.alignment = .right
        timeLabel.setContentCompressionResistancePriority(.required, for: .horizontal)
        previewLabel.font = .systemFont(ofSize: 11)
        previewLabel.textColor = .secondaryLabelColor
        previewLabel.lineBreakMode = .byTruncatingTail
        previewLabel.cell?.truncatesLastVisibleLine = true
        previewLabel.isHidden = true
        addSubview(imageView)
        addSubview(nameLabel)
        addSubview(folderLabel)
        addSubview(timeLabel)
        addSubview(previewLabel)
        self.imageView = imageView
        textField = nameLabel
        NSLayoutConstraint.activate([
            imageView.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 6),
            imageView.centerYAnchor.constraint(equalTo: centerYAnchor),
            imageView.widthAnchor.constraint(equalToConstant: 18),
            imageView.heightAnchor.constraint(equalToConstant: 18),
            nameLabel.leadingAnchor.constraint(equalTo: imageView.trailingAnchor, constant: 4),
            nameLabel.topAnchor.constraint(equalTo: topAnchor, constant: 6),
            nameLabel.trailingAnchor.constraint(lessThanOrEqualTo: timeLabel.leadingAnchor, constant: -6),
            folderLabel.leadingAnchor.constraint(equalTo: imageView.trailingAnchor, constant: 4),
            folderLabel.topAnchor.constraint(equalTo: nameLabel.bottomAnchor, constant: 1),
            folderLabel.trailingAnchor.constraint(lessThanOrEqualTo: timeLabel.leadingAnchor, constant: -6),
            timeLabel.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
            timeLabel.centerYAnchor.constraint(equalTo: nameLabel.centerYAnchor),
            previewLabel.leadingAnchor.constraint(equalTo: imageView.trailingAnchor, constant: 4),
            previewLabel.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
            previewLabel.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -7),
        ])
    }
}

// MARK: - 大纲树

final class OutlineTreeView: NSOutlineView, NSOutlineViewDataSource, NSOutlineViewDelegate, NSMenuDelegate {
    static let headingLeadingConstraintIdentifier = "OutlineHeadingLeading"
    private weak var session: EditorSession?
    private var onHeadingActivated: ((OutlineHeading) -> Void)?
    private var isSynchronizingSelection = false
    private var suppressScrollSyncUntil: Date?
    private var filter = ""
    private var roots: [OutlineNode] = []
    private struct HeadingKey: Hashable {
        let level: Int
        let text: String
        let occurrence: Int
    }
    private var expansionByHeading: [HeadingKey: Bool] = [:]
    private var filteredRoots: [OutlineNode] = []
    var onClearSearch: (() -> Void)?

    func setFilter(_ value: String) {
        rememberExpansion()
        filter = value.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        reloadData(activePosition: session?.activeOutlinePosition, captureExpansion: false)
    }

    private var visibleRoots: [OutlineNode] {
        guard !filter.isEmpty else { return roots }
        return filteredRoots
    }

    func rebind(to session: EditorSession) {
        if self.session !== session { roots = []; expansionByHeading = [:] }
        self.session = session
        onHeadingActivated = { [weak session] heading in
            session?.scrollToPosition(heading.position, headingText: heading.text)
        }
        reloadData(activePosition: session.activeOutlinePosition)
    }

    func configure(
        session: EditorSession,
        onHeadingActivated: ((OutlineHeading) -> Void)? = nil
    ) {
        self.session = session
        self.onHeadingActivated = onHeadingActivated ?? { [weak session] heading in
            session?.scrollToPosition(heading.position, headingText: heading.text)
        }
        let column = NSTableColumn(identifier: .init("heading"))
        column.title = ""
        addTableColumn(column)
        outlineTableColumn = column
        headerView = nil
        dataSource = self
        delegate = self
        SidebarTreePresentation.apply(to: self)
        let menu = NSMenu()
        menu.addItem(NSMenuItem(title: L10n.t("全部展开"), action: #selector(expandAllHeadings), keyEquivalent: ""))
        menu.addItem(NSMenuItem(title: L10n.t("全部折叠"), action: #selector(collapseAllHeadings), keyEquivalent: ""))
        menu.addItem(.separator())
        let locateItem = NSMenuItem(title: L10n.t("定位当前标题"), action: #selector(locateCurrentHeading), keyEquivalent: "")
        locateItem.isEnabled = session.activeOutlinePosition != nil
        menu.addItem(locateItem)
        for item in menu.items { item.target = self }
        menu.delegate = self
        self.menu = menu
    }

    func synchronizeSelection(to position: Int?) {
        if let until = suppressScrollSyncUntil, Date() < until {
            return
        }
        suppressScrollSyncUntil = nil
        isSynchronizingSelection = true
        defer { isSynchronizingSelection = false }
        guard let position,
              let row = (0..<numberOfRows).first(where: {
                  (item(atRow: $0) as? OutlineNode)?.heading.position == position
              })
        else {
            deselectAll(nil)
            return
        }
        selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
        scrollRowToVisible(row)
    }

    private func keyedNodes() -> [(OutlineNode, HeadingKey)] {
        var counts: [String: Int] = [:]
        return OutlineHierarchy.flatten(roots).map { node in
            let base = "\(node.heading.level):\(node.heading.text)"
            let ordinal = counts[base, default: 0]
            counts[base] = ordinal + 1
            return (node, HeadingKey(level: node.heading.level, text: node.heading.text, occurrence: ordinal))
        }
    }

    private func rememberExpansion() {
        guard filter.isEmpty, !roots.isEmpty else { return }
        expansionByHeading = Dictionary(uniqueKeysWithValues: keyedNodes().map { ($1, isItemExpanded($0)) })
    }

    func reloadData(activePosition: Int?, captureExpansion: Bool = true) {
        if captureExpansion { rememberExpansion() }
        roots = OutlineHierarchy.makeNodes(session?.outlineHeadings ?? [])
        filteredRoots = OutlineHierarchy.flatten(roots)
            .filter { $0.heading.text.lowercased().contains(filter) }
            .map { OutlineNode(heading: $0.heading) }
        super.reloadData()
        if filter.isEmpty {
            for (node, key) in keyedNodes() where expansionByHeading[key] ?? true {
                expandItem(node)
            }
        }
        synchronizeSelection(to: activePosition)
    }

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        let row = row(at: point)
        if row >= 0, !frameOfOutlineCell(atRow: row).contains(point) {
            if selectedRow != row {
                selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
            } else if event.clickCount == 1, let node = item(atRow: row) as? OutlineNode {
                // AppKit does not send a selection change for the already selected row.
                activateHeading(node.heading)
            }
        }
        super.mouseDown(with: event)
    }

    func outlineView(_ outlineView: NSOutlineView, numberOfChildrenOfItem item: Any?) -> Int {
        (item as? OutlineNode)?.children.count ?? visibleRoots.count
    }

    func outlineView(_ outlineView: NSOutlineView, child index: Int, ofItem item: Any?) -> Any {
        (item as? OutlineNode)?.children[index] ?? visibleRoots[index]
    }

    func outlineView(_ outlineView: NSOutlineView, isItemExpandable item: Any) -> Bool {
        (item as? OutlineNode)?.children.isEmpty == false
    }

    func outlineView(_ outlineView: NSOutlineView, viewFor tableColumn: NSTableColumn?, item: Any) -> NSView? {
        guard let heading = (item as? OutlineNode)?.heading else { return nil }
        let id = NSUserInterfaceItemIdentifier("heading")
        let cell = (outlineView.makeView(withIdentifier: id, owner: self) as? NSTableCellView) ?? {
            let cell = NSTableCellView()
            cell.identifier = id
            let textField = NSTextField(labelWithString: "")
            textField.translatesAutoresizingMaskIntoConstraints = false
            textField.lineBreakMode = .byTruncatingTail
            cell.addSubview(textField)
            cell.textField = textField
            let leading = textField.leadingAnchor.constraint(equalTo: cell.leadingAnchor, constant: 2)
            leading.identifier = Self.headingLeadingConstraintIdentifier
            NSLayoutConstraint.activate([
                leading,
                textField.trailingAnchor.constraint(equalTo: cell.trailingAnchor, constant: -2),
                textField.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
            ])
            return cell
        }()
        cell.textField?.stringValue = heading.text
        cell.textField?.font = .systemFont(ofSize: 13, weight: heading.level <= 2 ? .semibold : .regular)
        let indent = CGFloat(max(0, heading.level - 1)) * 12
        cell.constraints.first {
            $0.identifier == Self.headingLeadingConstraintIdentifier
        }?.constant = 2 + indent
        return cell
    }

    /// 与 Workspace 共用非强调的 source-list 选中样式，呈现系统灰色阴影而非蓝色高亮。
    func outlineView(_ outlineView: NSOutlineView, rowViewForItem item: Any) -> NSTableRowView? {
        FinderWorkspaceRowView()
    }

    func outlineView(_ outlineView: NSOutlineView, shouldSelectItem item: Any) -> Bool {
        item is OutlineNode
    }

    func outlineViewSelectionDidChange(_ notification: Notification) {
        guard !isSynchronizingSelection,
              selectedRow >= 0,
              let heading = (item(atRow: selectedRow) as? OutlineNode)?.heading
        else { return }
        activateHeading(heading)
    }

    private func activateHeading(_ heading: OutlineHeading) {
        // 点击标题会滚动编辑器，随后滚动位置会回同步一次；短暂抑制以避免覆盖本次高亮。
        suppressScrollSyncUntil = Date().addingTimeInterval(0.25)
        DispatchQueue.main.async { [weak self] in
            self?.onHeadingActivated?(heading)
        }
    }

    @objc private func expandAllHeadings() {
        clearSearchForHierarchyCommand()
        expandItem(nil, expandChildren: true)
    }

    @objc private func collapseAllHeadings() {
        clearSearchForHierarchyCommand()
        collapseItem(nil, collapseChildren: true)
    }

    @objc private func locateCurrentHeading() {
        clearSearchForHierarchyCommand()
        guard let position = session?.activeOutlinePosition else { return }
        func reveal(_ nodes: [OutlineNode]) -> Bool {
            for node in nodes {
                if node.heading.position == position { return true }
                if reveal(node.children) { expandItem(node); return true }
            }
            return false
        }
        _ = reveal(roots)
        suppressScrollSyncUntil = nil
        synchronizeSelection(to: session?.activeOutlinePosition)
    }

    private func clearSearchForHierarchyCommand() {
        guard !filter.isEmpty else { return }
        onClearSearch?()
        setFilter("")
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        let hasHierarchy = !sessionOutlineNodes().allSatisfy { $0.children.isEmpty }
        menu.items.prefix(2).forEach { $0.isEnabled = hasHierarchy }
        menu.items.last?.isEnabled = session?.activeOutlinePosition != nil
    }

    private func sessionOutlineNodes() -> [OutlineNode] {
        OutlineHierarchy.makeNodes(session?.outlineHeadings ?? [])
    }

}

extension SidebarView: NSTextFieldDelegate {
    func controlTextDidChange(_ obj: Notification) {
        searchChanged(searchField)
    }
}
