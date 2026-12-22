import AppKit

struct ThemeDefaultsSelectionModel {
    let lightThemes: [ColorThemeInfo]
    let darkThemes: [ColorThemeInfo]
    let selectedLightIndex: Int
    let selectedDarkIndex: Int

    init(themes: [ColorThemeInfo], selectedLightID: String, selectedDarkID: String) {
        lightThemes = themes.filter { !$0.isDark }
        darkThemes = themes.filter(\.isDark)
        selectedLightIndex = lightThemes.firstIndex(where: { $0.id == selectedLightID }) ?? 0
        selectedDarkIndex = darkThemes.firstIndex(where: { $0.id == selectedDarkID }) ?? 0
    }
}

/// 偏好设置窗口：LyricsX 式顶部标签页（NSTabViewController + 工具栏样式）。
/// 完整对应 Windows PreferencesDialog 的 5 个分类（文件/编辑器/外观/通用/图片），即时生效。
final class PreferencesWindowController: NSWindowController, NSWindowDelegate, NSTextFieldDelegate {
    /// KVO 上下文：用于区分标签页索引变化与其它 KVO 通知。
    private static var tabIndexContext = 0
    var onSettingsChanged: (() -> Void)?
    var onClose: (() -> Void)?
    private let displayLanguage: String
    private let layoutMetrics: PreferencesWindowLayout.Metrics
    private let tabViewController = NSTabViewController()
    private var preferencesKeyMonitor: Any?
    private var textFieldEditingOriginals: [NSTextField: String] = [:]
    private var numericFieldMonitors: [BoundedTextFieldMonitor] = []
    private var isInitializingControls = false

    var selectedPageIndex: Int {
        get { tabViewController.selectedTabViewItemIndex }
        set {
            let upper = max(0, tabViewController.tabViewItems.count - 1)
            tabViewController.selectedTabViewItemIndex = min(max(0, newValue), upper)
        }
    }

    // 文件
    private let startupPopup = NSPopUpButton()
    private let externalFileOpenModePopup = NSPopUpButton()
    private let workspaceOpenModePopup = NSPopUpButton()
    private let multiTabCheck = NSButton(checkboxWithTitle: L10n.t("启用多标签页"), target: nil, action: nil)
    private let autoSaveCheck = NSButton(checkboxWithTitle: L10n.t("自动保存文件"), target: nil, action: nil)
    private let saveOnSwitchCheck = NSButton(checkboxWithTitle: L10n.t("切换文档时自动保存"), target: nil, action: nil)
    private let snapshotIntervalField = NSTextField(string: "30")
    private let defaultEncodingPopup = NSPopUpButton()
    private let newLinePopup = NSPopUpButton()
    private let recordRecentFilesCheck = NSButton(checkboxWithTitle: L10n.t("记录最近文件"), target: nil, action: nil)
    private let recordRecentFoldersCheck = NSButton(checkboxWithTitle: L10n.t("记录最近文件夹"), target: nil, action: nil)
    private let autoUpdateCheck = NSButton(checkboxWithTitle: L10n.t("自动检查更新"), target: nil, action: nil)

    // 编辑器
    private let sourceFontSizeField = NSTextField(string: "14")
    private var sourceFontField: FontField!
    private var sourceCjkFontField: FontField!
    private let sourceIndentField = NSTextField(string: "2")
    private var cjkLanguageTag: CJKLanguageTag
    private let ignoreMaxWidthCheck = NSButton(checkboxWithTitle: L10n.t("无视最大宽度限制"), target: nil, action: nil)
    private let blockHandleCheck = NSButton(checkboxWithTitle: L10n.t("显示段落块句柄"), target: nil, action: nil)
    private let inlineCommonActionsCheck = NSButton(checkboxWithTitle: L10n.t("内联常见操作"), target: nil, action: nil)

    // 外观
    private let stylePopup = NSPopUpButton()
    private let themePopup = NSPopUpButton()
    private let restoreZoomCheck = NSButton(checkboxWithTitle: L10n.t("打开时还原上次的缩放比例"), target: nil, action: nil)
    // 触控板捏合始终可用；此开关仅控制 ⌘ + 滚轮缩放
    private let ctrlWheelZoomCheck = NSButton(checkboxWithTitle: L10n.t("使用 ⌘ + 滚轮进行缩放"), target: nil, action: nil)
    private let topMostCheck = NSButton(checkboxWithTitle: L10n.t("将窗口置于顶层"), target: nil, action: nil)
    private let autoHideScrollbarsCheck = NSButton(checkboxWithTitle: L10n.t("自动隐藏滚动条"), target: nil, action: nil)
    private let followSystemCheck = NSButton(checkboxWithTitle: L10n.t("与操作系统同步"), target: nil, action: nil)
    private let codeHighlightCheck = NSButton(checkboxWithTitle: L10n.t("显示代码高亮"), target: nil, action: nil)
    private let defaultLightThemePopup = NSPopUpButton()
    private let defaultDarkThemePopup = NSPopUpButton()

    // 通用
    private static let languageCodes = ["", "zh-Hans", "zh-Hant", "en", "ja"]
    private let languagePopup = NSPopUpButton()
    private let associateMDCheck = NSButton(checkboxWithTitle: L10n.t("Markdown 文件 (.md / .markdown)"), target: nil, action: nil)
    private let associateTextCheck = NSButton(checkboxWithTitle: L10n.t("纯文本文件 (.txt)"), target: nil, action: nil)

    // 图片
    private let clipboardImagePopup = NSPopUpButton()
    private let fileImagePopup = NSPopUpButton()
    private let imageDirectoryField = NSTextField(string: "")
    private let useRelativePathsCheck = NSButton(checkboxWithTitle: L10n.t("在可用时使用相对路径"), target: nil, action: nil)
    private let prefixDotSlashCheck = NSButton(checkboxWithTitle: L10n.t("相对路径前加 \"./\""), target: nil, action: nil)

    private var styleIDs: [String] = []
    private var themeIDs: [String] = []
    private var activeThemeID: String?
    private var defaultLightThemeIDs: [String] = []
    private var defaultDarkThemeIDs: [String] = []
    /// 所有使用勾选样式的按钮，用于布局时识别并统一宽度，让勾选框方块垂直对齐。
    private var checkboxButtons: Set<NSButton> = []


    /// 表单网格行：组标题 / 提示 / 标签+控件
    private enum FormRow {
        case header(String)
        case hint(String, CGFloat)
        case centeredHint(String)
        case field(String, NSView)
        case checkboxGroup([NSButton])
    }

    init(
        styles: [StyleDefinition],
        themes: [ColorThemeInfo],
        currentThemeID: String? = nil,
        initialSelectedPageIndex: Int = 0
    ) {
        let settings = SettingsService.shared.settings
        displayLanguage = settings.resolvedDisplayLanguage
        layoutMetrics = PreferencesWindowLayout.metrics(for: settings.resolvedDisplayLanguage)
        cjkLanguageTag = settings.cjkLanguageTag
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 640, height: 590),
            styleMask: [.titled, .closable],
            backing: .buffered,
            defer: false)
        window.title = L10n.t("偏好设置")
        window.isReleasedWhenClosed = false
        // Finder Settings layering: AppKit's preference toolbar owns the
        // centered icon/title tabs and their native Liquid Glass selection
        // capsule on macOS 26/27. Keep the form body a separate opaque
        // surface below the toolbar.
        window.toolbarStyle = .preference
        window.titleVisibility = .visible
        window.titlebarSeparatorStyle = .line
        // Finder Settings keeps its window backing opaque. Only the selected
        // toolbar tab is Liquid Glass; a clear backing would let editor
        // windows bleed through the preference titlebar.
        window.isOpaque = true
        window.backgroundColor = .windowBackgroundColor
        FloatingWindowChrome.configure(window, classification: .navigation)
        window.center()
        super.init(window: window)

        styleIDs = styles.map(\.id)
        themeIDs = themes.map(\.id)

        // ---- 控件初值 ----
        isInitializingControls = true
        startupPopup.addItems(withTitles: [L10n.t("新建空白文档"), L10n.t("恢复最后工作区"), L10n.t("恢复完整会话")])
        startupPopup.selectItem(at: settings.startupAction == .newDocument ? 0
                                : settings.startupAction == .openLastWorkspace ? 1 : 2)
        externalFileOpenModePopup.addItems(withTitles: ExternalFileOpenPreferenceModel.titles(language: settings.resolvedDisplayLanguage))
        externalFileOpenModePopup.autoenablesItems = false
        externalFileOpenModePopup.selectItem(at: ExternalFileOpenPreferenceModel.selectedIndex(for: settings.externalFileOpenMode))
        workspaceOpenModePopup.addItems(withTitles: WorkspaceFileOpenPreferenceModel.titles(language: settings.resolvedDisplayLanguage))
        workspaceOpenModePopup.selectItem(at: WorkspaceFileOpenPreferenceModel.selectedIndex(opensInNewTab: settings.workspaceOpenInNewTab))
        multiTabCheck.state = settings.multiTabEnabled ? .on : .off
        autoSaveCheck.state = settings.autoSaveEnabled ? .on : .off
        saveOnSwitchCheck.state = settings.saveOnDocumentSwitch ? .on : .off
        snapshotIntervalField.stringValue = "\(settings.snapshotIntervalSeconds)"
        defaultEncodingPopup.addItems(withTitles: DocumentEncodingPolicy.orderedRawValues)
        defaultEncodingPopup.selectItem(at: DocumentEncodingPolicy.allCases.firstIndex(
            of: DocumentEncodingPolicy.defaultEncoding(rawValue: settings.defaultEncoding)
        ) ?? 0)
        newLinePopup.addItems(withTitles: ["CRLF", "LF"])
        newLinePopup.selectItem(at: settings.newLineStyle == "crlf" ? 0 : 1)
        recordRecentFilesCheck.state = settings.recordRecentFiles ? .on : .off
        recordRecentFoldersCheck.state = settings.recordRecentFolders ? .on : .off
        autoUpdateCheck.state = settings.autoCheckForUpdates ? .on : .off

        sourceFontSizeField.stringValue = "\(settings.sourceFontSize)"
        sourceFontField = FontField(fontName: settings.sourceFontFamily) { [weak self] _ in
            self?.controlChanged()
        }
        sourceCjkFontField = FontField(fontName: settings.sourceCjkFontFamily) { [weak self] _ in
            self?.controlChanged()
        }
        sourceIndentField.stringValue = "\(settings.sourceIndentWidth)"
        ignoreMaxWidthCheck.state = settings.visualIgnoreMaxWidth ? .on : .off
        blockHandleCheck.state = settings.showParagraphBlockHandle ? .on : .off
        // The persisted flag describes quick-row visibility, while the checkbox
        // means moving those actions into the ordinary text menu.
        inlineCommonActionsCheck.state = settings.inlineCommonActions ? .off : .on
        inlineCommonActionsCheck.toolTip = L10n.t("将常见格式操作收进右键菜单，不显示顶部快捷按钮。")
        stylePopup.addItems(withTitles: styles.map { L10n.t($0.displayName) })
        if let idx = styles.firstIndex(where: { $0.id == settings.markdownStyle }) {
            stylePopup.selectItem(at: idx)
        }
        themePopup.addItems(withTitles: themes.map { L10n.t($0.displayName) })
        activeThemeID = settings.followSystemTheme
            ? (currentThemeID ?? settings.colorTheme)
            : settings.colorTheme
        if let idx = themes.firstIndex(where: { $0.id == activeThemeID }) {
            themePopup.selectItem(at: idx)
        }
        restoreZoomCheck.state = settings.restoreZoomOnOpen ? .on : .off
        ctrlWheelZoomCheck.state = settings.ctrlWheelZoom ? .on : .off
        topMostCheck.state = settings.topMostWindow ? .on : .off
        autoHideScrollbarsCheck.state = settings.autoHideScrollbars ? .on : .off
        followSystemCheck.state = settings.followSystemTheme ? .on : .off
        codeHighlightCheck.state = settings.showCodeHighlight ? .on : .off
        themePopup.isEnabled = !settings.followSystemTheme
        let themeDefaults = ThemeDefaultsSelectionModel(
            themes: themes,
            selectedLightID: settings.defaultLightThemeID,
            selectedDarkID: settings.defaultDarkThemeID
        )
        defaultLightThemeIDs = themeDefaults.lightThemes.map(\.id)
        defaultDarkThemeIDs = themeDefaults.darkThemes.map(\.id)
        defaultLightThemePopup.addItems(withTitles: themeDefaults.lightThemes.map { L10n.t($0.displayName) })
        defaultDarkThemePopup.addItems(withTitles: themeDefaults.darkThemes.map { L10n.t($0.displayName) })
        if !defaultLightThemeIDs.isEmpty { defaultLightThemePopup.selectItem(at: themeDefaults.selectedLightIndex) }
        if !defaultDarkThemeIDs.isEmpty { defaultDarkThemePopup.selectItem(at: themeDefaults.selectedDarkIndex) }
        defaultLightThemePopup.isEnabled = settings.followSystemTheme
        defaultDarkThemePopup.isEnabled = settings.followSystemTheme

        // i18n：简体中文 / 繁體中文 / English
        let currentLang = settings.resolvedDisplayLanguage
        let languageCodes = Self.languageCodes
        languagePopup.removeAllItems()
        for code in languageCodes {
            languagePopup.addItem(withTitle: L10n.langDisplayName(code, currentLang: currentLang))
        }
        if let idx = languageCodes.firstIndex(of: settings.displayLanguage) {
            languagePopup.selectItem(at: idx)
        }
        associateMDCheck.state = settings.associateMarkdownFiles ? .on : .off
        associateTextCheck.state = settings.associateTextFiles ? .on : .off

        // 与 Windows 版一致：「上传图片」未实现，从列表移除
        clipboardImagePopup.addItems(withTitles: [L10n.t("保存到默认目录"), L10n.t("复制到文档资源")])
        clipboardImagePopup.selectItem(at: settings.clipboardImageHandling == "copyToAssets" ? 1 : 0)
        fileImagePopup.addItems(withTitles: [L10n.t("引用原位置"), L10n.t("复制到文档资源")])
        fileImagePopup.selectItem(at: settings.fileImageHandling == "copyToAssets" ? 1 : 0)
        imageDirectoryField.stringValue = settings.imageDefaultDirectory
        imageDirectoryField.placeholderString = L10n.t("默认 ~/Pictures/MarkLeaf")
        useRelativePathsCheck.state = settings.useRelativePaths ? .on : .off
        prefixDotSlashCheck.state = settings.prefixRelativeWithDotSlash ? .on : .off

        // 控件样式：文本框圆角，数字框居中
        for field in [snapshotIntervalField,
                       sourceFontSizeField, sourceIndentField] {
            field.bezelStyle = .roundedBezel
            field.alignment = .center
            field.widthAnchor.constraint(equalToConstant: PreferencesWindowLayout.numericFieldWidth).isActive = true
        }
        // 与导出「自定义边距」一致：输入即过滤非法字符、超上限整串回退；
        // 不做任何回显归一化——用户输入的 “1.60” 原样保留（不用会改写内容的 NumberFormatter）。
        // 允许清空与低于下限的中间值：非法值不会立即提交，失焦还原并弹窗提示。
        numericFieldMonitors = [
            BoundedTextFieldMonitor(
                field: snapshotIntervalField, fractionDigits: 0,
                upperBound: Double(AppSettings.snapshotIntervalRange.upperBound)),
            BoundedTextFieldMonitor(
                field: sourceFontSizeField, fractionDigits: 0,
                upperBound: Double(AppSettings.sourceFontSizeRange.upperBound)),
            BoundedTextFieldMonitor(
                field: sourceIndentField, fractionDigits: 0,
                upperBound: Double(AppSettings.sourceIndentWidthRange.upperBound)),
        ]
        imageDirectoryField.bezelStyle = .roundedBezel
        imageDirectoryField.widthAnchor.constraint(equalToConstant: 260).isActive = true
        checkboxButtons = [
            multiTabCheck, autoSaveCheck, saveOnSwitchCheck, autoUpdateCheck, recordRecentFilesCheck, recordRecentFoldersCheck,
                      blockHandleCheck, inlineCommonActionsCheck, restoreZoomCheck, ctrlWheelZoomCheck, topMostCheck,
            autoHideScrollbarsCheck, followSystemCheck, codeHighlightCheck, associateMDCheck, associateTextCheck,
            useRelativePathsCheck, prefixDotSlashCheck,
        ]

        // ---- 标签页（LyricsX 式：NSTabViewController + 工具栏样式） ----
        tabViewController.tabStyle = .toolbar
        let tabs: [(String, String, NSView)] = [
            (L10n.t("文件"), "doc.text", filePage()),
            (L10n.t("编辑器"), "textformat", editorPage()),
            (L10n.t("外观"), "paintbrush", appearancePage()),
            (L10n.t("通用"), "gearshape", generalPage()),
            (L10n.t("图片"), "photo", imagePage()),
        ]
        for (title, icon, view) in tabs {
            let page = NSViewController()
            page.title = title
            page.view = view
            let item = NSTabViewItem(viewController: page)
            item.image = NSImage(systemSymbolName: icon, accessibilityDescription: title)
            tabViewController.addTabViewItem(item)
        }
        selectedPageIndex = initialSelectedPageIndex
        buildBottomBar(in: window)
        // 切换标签页时按新页内容自适应窗口高度（首次尺寸已在 buildBottomBar 里确定）。
        tabViewController.addObserver(
            self,
            forKeyPath: "selectedTabViewItemIndex",
            options: [.new],
            context: &Self.tabIndexContext
        )

        // 绑定
        let controls: [NSControl] = [startupPopup, externalFileOpenModePopup, workspaceOpenModePopup, multiTabCheck, autoSaveCheck, saveOnSwitchCheck, defaultEncodingPopup, newLinePopup, recordRecentFilesCheck,
                                     recordRecentFoldersCheck, stylePopup, themePopup,
                                     defaultLightThemePopup, defaultDarkThemePopup,
                                     restoreZoomCheck, ctrlWheelZoomCheck, blockHandleCheck, inlineCommonActionsCheck, topMostCheck, autoHideScrollbarsCheck,
                                     followSystemCheck, languagePopup,
                                     associateMDCheck, associateTextCheck, clipboardImagePopup, fileImagePopup,
                                     useRelativePathsCheck, prefixDotSlashCheck]
        for control in controls {
            control.target = self
            control.action = #selector(controlChanged)
        }
        for field in [snapshotIntervalField,
                      sourceFontSizeField, sourceIndentField, imageDirectoryField] {
            field.target = self
            field.action = #selector(controlChanged)
            field.delegate = self
        }
        window.delegate = self
        isInitializingControls = false
        controlChanged()
    }

    deinit {
        if let preferencesKeyMonitor {
            NSEvent.removeMonitor(preferencesKeyMonitor)
        }
        tabViewController.removeObserver(self, forKeyPath: "selectedTabViewItemIndex", context: &Self.tabIndexContext)
    }

    override func observeValue(
        forKeyPath keyPath: String?,
        of object: Any?,
        change: [NSKeyValueChangeKey: Any]?,
        context: UnsafeMutableRawPointer?
    ) {
        if context == &Self.tabIndexContext {
            resizeWindowForCurrentTab(animated: true)
        } else {
            super.observeValue(forKeyPath: keyPath, of: object, change: change, context: context)
        }
    }

    /// 按当前标签页内容调整高度；宽度由当前语言固定，切换页面时不会横向跳动。
    private func resizeWindowForCurrentTab(animated: Bool) {
        guard let window else { return }
        // 等标签页切换后的布局就绪再计算，避免拿到旧页尺寸导致动画不触发。
        DispatchQueue.main.async {
            self.tabViewController.view.layoutSubtreeIfNeeded()
            let tabSize = self.tabViewController.view.fittingSize
            let page = PreferencesWindowLayout.Page(
                rawValue: self.tabViewController.selectedTabViewItemIndex
            ) ?? .file
            let contentSize = PreferencesWindowLayout.windowContentSize(
                for: tabSize,
                metrics: self.layoutMetrics,
                page: page
            )
            let frameSize = window.frameRect(forContentRect: NSRect(origin: .zero, size: contentSize)).size
            // frame.origin 是左下角（屏幕坐标系 y 向上）；固定顶边，让标题栏不动、只动下边。
            let current = window.frame
            let topY = current.origin.y + current.size.height
            var target = current
            target.origin.x = current.origin.x
            target.size = frameSize
            target.origin.y = topY - frameSize.height
            if animated {
                NSAnimationContext.runAnimationGroup { context in
                    context.duration = 0.25
                    context.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
                    window.animator().setFrame(target, display: true)
                }
            } else {
                window.setFrame(target, display: true)
            }
        }
    }

    /// 底部操作栏：恢复默认设置。其余设置项在合法编辑结束时立即生效。
    private func buildBottomBar(in window: NSWindow) {
        let root = NSView()
        let tabView = tabViewController.view
        tabView.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(tabView)

        let resetButton = NSButton(title: L10n.t("恢复默认设置"), target: self, action: #selector(resetAll))
        resetButton.bezelStyle = .rounded
        let bottom = NSStackView(views: [resetButton, NSView()])
        bottom.orientation = .horizontal
        bottom.spacing = 10
        bottom.edgeInsets = NSEdgeInsets(top: layoutMetrics.bottomBarTopInset,
                                         left: layoutMetrics.contentColumnMinimumMargin,
                                         bottom: 0,
                                         right: layoutMetrics.contentColumnMinimumMargin)
        bottom.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(bottom)
        NSLayoutConstraint.activate([
            tabView.topAnchor.constraint(equalTo: root.topAnchor),
            tabView.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            tabView.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            bottom.topAnchor.constraint(equalTo: tabView.bottomAnchor),
            bottom.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            bottom.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            bottom.bottomAnchor.constraint(equalTo: root.bottomAnchor,
                                           constant: -layoutMetrics.bottomBarBottomInset),
        ])
        window.contentView = root
        // 高度按当前标签页内容自适应；宽度由语言布局策略固定。
        root.layoutSubtreeIfNeeded()
        let tabSize = tabViewController.view.fittingSize
        let page = PreferencesWindowLayout.Page(
            rawValue: tabViewController.selectedTabViewItemIndex
        ) ?? .file
        window.setContentSize(PreferencesWindowLayout.windowContentSize(
            for: tabSize,
            metrics: layoutMetrics,
            page: page
        ))
        window.center()
        resizeWindowForCurrentTab(animated: false)

        preferencesKeyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self, event.window === self.window, event.keyCode == 53 else { return event }
            // 焦点在文本框内时，Esc 交给字段编辑器处理：仅取消当前输入并还原原值，不关闭窗口。
            if let field = self.editingTextField {
                if let original = self.textFieldEditingOriginals[field] {
                    field.stringValue = original
                }
                self.textFieldEditingOriginals.removeValue(forKey: field)
                self.window?.makeFirstResponder(nil)
                return nil
            }
            self.window?.close()
            return nil
        }
    }

    /// 当前正在编辑的文本框（含字段编辑器场景）。
    private var editingTextField: NSTextField? {
        guard let responder = window?.firstResponder else { return nil }
        if let field = responder as? NSTextField {
            return field
        }
        if let editor = responder as? NSTextView {
            return editor.delegate as? NSTextField
        }
        return nil
    }

    func windowWillClose(_ notification: Notification) {
        onClose?()
    }

    func controlTextDidBeginEditing(_ notification: Notification) {
        guard let field = notification.object as? NSTextField else { return }
        textFieldEditingOriginals[field] = field.stringValue
    }

    func controlTextDidChange(_ notification: Notification) {
        // 数值输入过程中允许暂态空值/中间值；等编辑结束再校验并提交。
    }

    func controlTextDidEndEditing(_ notification: Notification) {
        guard let field = notification.object as? NSTextField else { return }
        let original = textFieldEditingOriginals.removeValue(forKey: field)
        // 焦点离开时立即校验：无效值弹窗提示并还原为编辑前的有效值。
        if let message = invalidMessage(for: field) {
            if let original {
                field.stringValue = original
            }
            let alert = NSAlert()
            alert.messageText = message
            alert.alertStyle = .warning
            alert.addButton(withTitle: L10n.t("好"))
            if let window {
                alert.beginSheetModal(for: window)
            }
            return
        }
        commitControlChanges()
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    // MARK: - 分类页（NSGridView 网格排布）

    private func filePage() -> NSView {
        formPage(rows: [
            .header(L10n.t("启动")),
            .field(L10n.t("启动操作"), startupPopup),
            .field(L10n.t("外部文件打开方式"), externalFileOpenModePopup),
            .field(L10n.t("工作区文件打开方式"), workspaceOpenModePopup),
            .field("", autoUpdateCheck),
            .header(L10n.t("保存选项")),
            .field("", autoSaveCheck),
            .field("", saveOnSwitchCheck),
            .field(L10n.t("快照保存间隔"), fieldRow(snapshotIntervalField, unit: L10n.t("秒"))),
            .field("", linkButton(L10n.t("恢复未保存的文档…"), #selector(recoverUnsavedFiles))),
            .header(L10n.t("文本格式")),
            .field(L10n.t("新建文件默认编码"), defaultEncodingPopup),
            .field(L10n.t("新建文件默认换行符"), newLinePopup),
            .header(L10n.t("历史记录")),
            .field("", recordRecentFilesCheck),
            .field("", recordRecentFoldersCheck),
            .field("", linkButton(L10n.t("清除历史记录…"), #selector(clearHistory))),
        ])
    }

    private func editorPage() -> NSView {
        let editorCenteredCheckboxes: Set<NSButton> = []
        let editorAlignedCheckboxes: Set<NSButton> = [restoreZoomCheck, ctrlWheelZoomCheck]
        let primaryLabelWidth = ceil((L10n.t("默认缩进宽度") as NSString).size(
            withAttributes: [.font: NSFont.systemFont(ofSize: 13)]
        ).width)
        let labeledFieldLeadingInset = displayLanguage == "zh-Hans"
            ? PreferencesWindowLayout.editorLabeledFieldLeadingInset(
                for: displayLanguage,
                primaryLabelWidth: primaryLabelWidth,
                metrics: layoutMetrics
            )
            : nil
        return formPage(rows: [
            .header(L10n.t("文档与标签")),
            .checkboxGroup([multiTabCheck, ignoreMaxWidthCheck, blockHandleCheck, inlineCommonActionsCheck]),
            .header(L10n.t("可视化")),
            .field("", linkButton(L10n.t("可视化设置…"), #selector(openVisualSettings))),
            .header(L10n.t("源码模式")),
            .field("", linkButton(L10n.t("字体设置…"), #selector(openFontSettings))),
            .field(L10n.t("默认缩进宽度"), sourceIndentField),
            .header(L10n.t("Markdown 行为")),
            .field("", linkButton(L10n.t("Markdown 行为…"), #selector(openMarkdownBehaviorSettings))),
            .header(L10n.t("缩放视图")),
            .field("", restoreZoomCheck),
            .field("", ctrlWheelZoomCheck),
            .centeredHint(L10n.t("部分排版设置可能由当前的排版样式接管，可到「外观」更改。")),
        ], labeledFieldLeadingInset: labeledFieldLeadingInset,
           intrinsicallyCenteredCheckboxes: editorCenteredCheckboxes,
           checkboxAlignmentControls: editorAlignedCheckboxes)
    }

    private func appearancePage() -> NSView {
        // 主题相关下拉框统一为最大宽度，让它们的左右两端都与其它下拉框对齐。
        let themePopups = [stylePopup, themePopup, defaultLightThemePopup, defaultDarkThemePopup]
        let themePopupWidth = themePopups.map { $0.fittingSize.width }.max() ?? 0
        for popup in themePopups {
            popup.widthAnchor.constraint(equalToConstant: themePopupWidth).isActive = true
        }
        var centeredCheckboxes: Set<NSButton> = []
        if PreferencesWindowLayout.appearanceCentersCodeHighlightCheckbox(for: displayLanguage) {
            centeredCheckboxes.insert(codeHighlightCheck)
        }
        if PreferencesWindowLayout.appearanceCentersFollowSystemCheckbox(for: displayLanguage) {
            centeredCheckboxes.insert(followSystemCheck)
        }
        return formPage(rows: [
            .header(L10n.t("文档外观")),
            .field(L10n.t("排版样式"), stylePopup),
            .field(L10n.t("颜色主题"), themePopup),
            .field(L10n.t("默认浅色主题"), defaultLightThemePopup),
            .field(L10n.t("默认深色主题"), defaultDarkThemePopup),
            .field("", followSystemCheck),
            .field("", codeHighlightCheck),
            .field("", linkButton(L10n.t("添加主题…"), #selector(importTheme))),
            .field("", linkButton(L10n.t("打开主题文件夹…"), #selector(openThemeFolder))),
            .header(L10n.t("窗口设置")),
            .field("", topMostCheck),
            .field("", autoHideScrollbarsCheck),
            .header(L10n.t("状态栏")),
            .field("", linkButton(L10n.t("自定义状态栏…"), #selector(customizeStatusBar))),
        ], intrinsicallyCenteredCheckboxes: centeredCheckboxes)
    }

    private func generalPage() -> NSView {
        formPage(rows: [
            .header(L10n.t("显示")),
            .field(L10n.t("显示语言"), languagePopup),
            .header(L10n.t("文件关联")),
            .field("", associateMDCheck),
            .field("", associateTextCheck),
            .header(L10n.t("储存管理")),
            .field("", linkButton(L10n.t("打开设置/缓存目录…"), #selector(openSettingsFolder))),
            .header(L10n.t("日志管理")),
            .field("", linkButton(L10n.t("打开日志目录…"), #selector(openLogFolder))),
            .field("", linkButton(L10n.t("清除日志"), #selector(clearLogs))),
            .header(L10n.t("高级")),
            .field("", linkButton(L10n.t("配置 JSON 文件…"), #selector(revealSettingsJSON))),
        ], labelColumnMode: .pageContent)
    }

    private func imagePage() -> NSView {
        formPage(rows: [
            .header(L10n.t("剪贴板图片")),
            .field(L10n.t("处理方式"), clipboardImagePopup),
            .header(L10n.t("文件图片")),
            .field(L10n.t("处理方式"), fileImagePopup),
            .header(L10n.t("默认目录")),
            .field("", NSStackView(views: [imageDirectoryField, linkButton(L10n.t("浏览…"), #selector(browseImageDirectory))])),
            .field("", useRelativePathsCheck),
            .field("", prefixDotSlashCheck),
            .centeredHint(L10n.t("相对路径仅在文档已保存到本地时生效。")),
        ], labelColumnMode: .pageContent)
    }

    // MARK: - Actions

    /// 同步「与操作系统同步」开关状态（外观菜单切换后保持偏好设置一致）。
    func syncFollowSystemThemeState() {
        followSystemCheck.state = SettingsService.shared.settings.followSystemTheme ? .on : .off
        themePopup.isEnabled = !SettingsService.shared.settings.followSystemTheme
        if let activeThemeID,
           let idx = themeIDs.firstIndex(where: { $0 == activeThemeID }) {
            themePopup.selectItem(at: idx)
        }
        defaultLightThemePopup.isEnabled = SettingsService.shared.settings.followSystemTheme
        defaultDarkThemePopup.isEnabled = SettingsService.shared.settings.followSystemTheme
    }

    func syncActiveTheme(_ themeID: String?) {
        guard let themeID,
              let idx = themeIDs.firstIndex(of: themeID) else { return }
        activeThemeID = themeID
        themePopup.selectItem(at: idx)
    }

    @objc private func controlChanged() {
        // 先同步依赖控件的可用状态，再把当前合法控件值立即提交。
        syncOpenModeControlStates()
        commitControlChanges()
        themePopup.isEnabled = followSystemCheck.state != .on
        defaultLightThemePopup.isEnabled = followSystemCheck.state == .on
        defaultDarkThemePopup.isEnabled = followSystemCheck.state == .on
    }

    private func commitControlChanges() {
        guard !isInitializingControls, invalidNumericFieldLabel() == nil else {
            return
        }
        let oldLanguage = SettingsService.shared.settings.displayLanguage
        let oldFollowSystemTheme = SettingsService.shared.settings.followSystemTheme
        var collected = SettingsService.shared.settings
        collectSettings(into: &collected)
        let disabledSystemSync = oldFollowSystemTheme && !collected.followSystemTheme

        // 关闭同步只是解除系统联动；当前看到的主题应保持不变，直到用户显式选择另一个主题。
        if disabledSystemSync,
           let renderedThemeID = AppWindowManager.shared.activeSession?.currentThemeId,
           let renderedIndex = themeIDs.firstIndex(of: renderedThemeID) {
            collected.colorTheme = renderedThemeID
            activeThemeID = renderedThemeID
            themePopup.selectItem(at: renderedIndex)
        }

        SettingsService.shared.update { $0 = collected }
        AppWindowManager.shared.applyThemeModeToAll(preservesRenderedTheme: disabledSystemSync)
        onSettingsChanged?()
        FileAssociationService.shared.apply(settings: collected)
        if collected.displayLanguage != oldLanguage {
            DispatchQueue.main.async {
                AppWindowManager.shared.applyLanguage()
            }
        }
    }

    /// 关闭多标签页时，禁用依赖新标签页的选项；工作区方式整体保持默认展示。
    private func syncOpenModeControlStates() {
        let multiTabEnabled = multiTabCheck.state == .on
        let externalNewTabIndex = ExternalFileOpenPreferenceModel.selectedIndex(for: .newTab)
        let externalCurrentTabIndex = ExternalFileOpenPreferenceModel.selectedIndex(for: .currentWindow)

        externalFileOpenModePopup.autoenablesItems = false
        if let items = externalFileOpenModePopup.menu?.items,
           externalNewTabIndex < items.count {
            items[externalNewTabIndex].isEnabled = MultiTabModePolicy.externalNewTabItemEnabled(multiTabEnabled: multiTabEnabled)
        }
        if !multiTabEnabled,
           externalFileOpenModePopup.indexOfSelectedItem == externalNewTabIndex {
            externalFileOpenModePopup.selectItem(at: externalCurrentTabIndex)
        }

        workspaceOpenModePopup.isEnabled = MultiTabModePolicy.workspaceControlsEnabled(
            multiTabEnabled: multiTabEnabled
        )
        let savedWorkspaceOpensInNewTab = SettingsService.shared.settings.workspaceOpenInNewTab
        let displayedWorkspaceOpensInNewTab = MultiTabModePolicy.workspaceDisplayPrefersNewTab(
            saved: savedWorkspaceOpensInNewTab,
            multiTabEnabled: multiTabEnabled
        )
        workspaceOpenModePopup.selectItem(at: WorkspaceFileOpenPreferenceModel.selectedIndex(
            opensInNewTab: displayedWorkspaceOpensInNewTab
        ))
    }

    /// 从当前控件收集设置（不写盘）。
    private func collectSettings(into settings: inout AppSettings) {
        if startupPopup.indexOfSelectedItem >= 0 {
            settings.startupAction = switch startupPopup.indexOfSelectedItem {
            case 1: .openLastWorkspace
            case 2: .restoreSession
            default: .newDocument
            }
        }
        settings.autoSaveEnabled = autoSaveCheck.state == .on
        settings.saveOnDocumentSwitch = saveOnSwitchCheck.state == .on
        let multiTabEnabled = multiTabCheck.state == .on
        let selectedExternalFileOpenMode = ExternalFileOpenPreferenceModel.mode(
            at: externalFileOpenModePopup.indexOfSelectedItem
        )
        let savedExternalFileOpenMode = MultiTabModePolicy.externalFileMode(
            selectedExternalFileOpenMode,
            multiTabEnabled: multiTabEnabled
        )
        settings.multiTabEnabled = multiTabEnabled
        settings.externalFileOpenMode = savedExternalFileOpenMode
        let selectedWorkspaceOpensInNewTab = WorkspaceFileOpenPreferenceModel.opensInNewTab(
            at: workspaceOpenModePopup.indexOfSelectedItem
        )
        let displayedWorkspaceOpensInNewTab = MultiTabModePolicy.workspaceDisplayPrefersNewTab(
            saved: selectedWorkspaceOpensInNewTab,
            multiTabEnabled: multiTabEnabled
        )
        settings.workspaceOpenInNewTab = displayedWorkspaceOpensInNewTab
        settings.snapshotIntervalSeconds = Int(snapshotIntervalField.stringValue) ?? 30
        settings.defaultEncoding = DocumentEncodingPolicy.defaultEncoding(
            rawValue: defaultEncodingPopup.titleOfSelectedItem ?? DocumentEncodingPolicy.utf8.rawValue
        ).rawValue
        settings.newLineStyle = newLinePopup.indexOfSelectedItem == 0 ? "crlf" : "lf"
        settings.recordRecentFiles = recordRecentFilesCheck.state == .on
        settings.recordRecentFolders = recordRecentFoldersCheck.state == .on
        settings.autoCheckForUpdates = autoUpdateCheck.state == .on

        settings.sourceFontSize = Int(sourceFontSizeField.stringValue) ?? 14
        settings.sourceFontFamily = sourceFontField.fontName
        settings.sourceCjkFontFamily = sourceCjkFontField.fontName
        settings.cjkLanguageTag = cjkLanguageTag
        settings.visualIgnoreMaxWidth = ignoreMaxWidthCheck.state == .on
        settings.sourceIndentWidth = Int(sourceIndentField.stringValue) ?? 2
        settings.showParagraphBlockHandle = blockHandleCheck.state == .on
        settings.inlineCommonActions = inlineCommonActionsCheck.state == .off

        if stylePopup.indexOfSelectedItem >= 0, stylePopup.indexOfSelectedItem < styleIDs.count {
            settings.markdownStyle = styleIDs[stylePopup.indexOfSelectedItem]
        }
        if !settings.followSystemTheme,
           themePopup.indexOfSelectedItem >= 0, themePopup.indexOfSelectedItem < themeIDs.count {
            settings.colorTheme = themeIDs[themePopup.indexOfSelectedItem]
        }
        settings.restoreZoomOnOpen = restoreZoomCheck.state == .on
        settings.ctrlWheelZoom = ctrlWheelZoomCheck.state == .on
        settings.topMostWindow = topMostCheck.state == .on
        settings.autoHideScrollbars = autoHideScrollbarsCheck.state == .on
        settings.followSystemTheme = followSystemCheck.state == .on
        settings.showCodeHighlight = codeHighlightCheck.state == .on
        if defaultLightThemePopup.indexOfSelectedItem >= 0,
           defaultLightThemePopup.indexOfSelectedItem < defaultLightThemeIDs.count {
            settings.defaultLightThemeID = defaultLightThemeIDs[defaultLightThemePopup.indexOfSelectedItem]
        }
        if defaultDarkThemePopup.indexOfSelectedItem >= 0,
           defaultDarkThemePopup.indexOfSelectedItem < defaultDarkThemeIDs.count {
            settings.defaultDarkThemeID = defaultDarkThemeIDs[defaultDarkThemePopup.indexOfSelectedItem]
        }

        settings.associateMarkdownFiles = associateMDCheck.state == .on
        settings.associateTextFiles = associateTextCheck.state == .on

        settings.clipboardImageHandling = clipboardImagePopup.indexOfSelectedItem == 1 ? "copyToAssets" : "saveToDefault"
        settings.fileImageHandling = fileImagePopup.indexOfSelectedItem == 1 ? "copyToAssets" : "referenceOriginal"
        settings.imageDefaultDirectory = imageDirectoryField.stringValue.trimmingCharacters(in: .whitespaces)
        settings.useRelativePaths = useRelativePathsCheck.state == .on
        settings.prefixRelativeWithDotSlash = prefixDotSlashCheck.state == .on

        // 显示语言（i18n）
        let languageCodes = Self.languageCodes
        if languagePopup.indexOfSelectedItem >= 0, languagePopup.indexOfSelectedItem < languageCodes.count {
            settings.displayLanguage = languageCodes[languagePopup.indexOfSelectedItem]
        }
        settings.clampSettingRanges()
    }

    /// 数值字段校验：返回第一个无效字段的错误文案（nil 表示全部有效）。
    private func invalidNumericFieldLabel() -> String? {
        for field in [snapshotIntervalField,
                      sourceFontSizeField, sourceIndentField] {
            if let message = invalidMessage(for: field) {
                return message
            }
        }
        return nil
    }

    /// 单个数值字段的校验文案（nil 表示有效）。
    private func invalidMessage(for field: NSTextField) -> String? {
        func intMessage(_ range: ClosedRange<Int>, _ label: String) -> String? {
            guard let value = Int(field.stringValue.trimmingCharacters(in: .whitespaces)),
                  range.contains(value) else {
                return L10n.f("“%@”需要填写有效的数值（%@）", label, "\(range.lowerBound)–\(range.upperBound)")
            }
            return nil
        }
        func doubleMessage(_ range: ClosedRange<Double>, _ label: String) -> String? {
            guard let value = Double(field.stringValue.trimmingCharacters(in: .whitespaces)),
                  range.contains(value) else {
                return L10n.f("“%@”需要填写有效的数值（%@）", label, "\(range.lowerBound)–\(range.upperBound)")
            }
            return nil
        }
        switch field {
        case snapshotIntervalField:
            return intMessage(AppSettings.snapshotIntervalRange, L10n.t("快照保存间隔"))
        case sourceFontSizeField:
            return intMessage(AppSettings.sourceFontSizeRange, L10n.t("源码字号"))
        case sourceIndentField:
            return intMessage(AppSettings.sourceIndentWidthRange, L10n.t("默认缩进宽度"))
        default:
            return nil
        }
    }

    @objc private func importTheme() {
        AppWindowManager.shared.activeSession?.importTheme()
    }

    @objc private func openFontSettings() {
        let dialog = FontSettingsWindowController(
            cjkFontFamily: sourceCjkFontField.fontName,
            westernFontFamily: sourceFontField.fontName,
            fontSize: Int(sourceFontSizeField.stringValue) ?? 14,
            cjkLanguageTag: cjkLanguageTag
        )
        guard dialog.runModal() else { return }
        sourceCjkFontField = FontField(fontName: dialog.cjkFontFamily) { _ in }
        sourceFontField = FontField(fontName: dialog.westernFontFamily) { _ in }
        sourceFontSizeField.stringValue = "\(dialog.fontSize)"
        cjkLanguageTag = dialog.cjkLanguageTag
        controlChanged()
    }

    @objc private func openVisualSettings() {
        let target = AppWindowManager.shared.activeSession
        let targetID = target?.currentDocumentIdentifier
        let settings = SettingsService.shared.settings
        let dialog = VisualSettingsWindowController(
            lineHeight: settings.visualLineHeight,
            fontSize: settings.visualFontSize,
            maxContentWidth: settings.visualMaxContentWidth,
            visualCjkAutoSpacing: settings.visualCjkAutoSpacing,
            visualAdaptiveJustification: settings.visualAdaptiveJustification,
            allowTableColumnResize: settings.allowTableColumnResize
        )
        guard dialog.runModal() else { return }
        SettingsService.shared.update { settings in
            settings.visualLineHeight = dialog.lineHeight
            settings.visualFontSize = dialog.fontSize
            settings.visualMaxContentWidth = dialog.maxContentWidth
            settings.visualCjkAutoSpacing = dialog.visualCjkAutoSpacing
            settings.allowTableColumnResize = dialog.allowTableColumnResize
            settings.visualAdaptiveJustification = dialog.visualAdaptiveJustification
        }
        AppWindowManager.shared.applyPreferencesToAll()
        if settings.allowTableColumnResize && !dialog.allowTableColumnResize, let targetID {
            target?.clearTableLayouts(forDocumentID: targetID)
        }
    }

    @objc private func openMarkdownBehaviorSettings() {
        let dialog = MarkdownBehaviorSettingsWindowController(settings: SettingsService.shared.settings)
        guard dialog.runModal(), dialog.accepted else { return }
        SettingsService.shared.update { dialog.model.apply(to: &$0) }
        AppWindowManager.shared.applyPreferencesToAll()
    }

    /// 打开独立的「自定义状态栏」窗口（对齐 Windows StatusBarSettingsDialog）。
    @objc private func customizeStatusBar() {
        let controller = StatusBarSettingsWindowController()
        guard controller.runModal() else { return }
        onSettingsChanged?()
    }

    @objc private func recoverUnsavedFiles() {
        AppWindowManager.shared.showRecoveryDialog()
    }

    @objc private func clearHistory() {
        let alert = NSAlert()
        alert.messageText = L10n.t("确定要清除历史记录吗？")
        alert.informativeText = L10n.t("此操作会删除最近的文件和文件夹记录。")
        alert.alertStyle = .warning
        alert.addButton(withTitle: L10n.t("清除"))
        alert.addButton(withTitle: L10n.t("取消"))
        // 清除历史同样是不可恢复的数据删除：确认按钮标红。
        alert.buttons.first?.hasDestructiveAction = true
        alert.beginSheetModal(for: window!) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            SettingsService.shared.update {
                $0.recentFiles = []
                $0.recentFolders = []
                $0.lastFile = nil
                $0.lastFolder = nil
            }
            self?.infoAlert(L10n.t("历史记录已清除"))
        }
    }

    @objc private func openThemeFolder() {
        // 打开用户主题目录（可写，放入自定义 colors-*.css 后重启生效）
        if let dir = ResourceLocator.userThemesDirectory {
            NSWorkspace.shared.open(dir)
        }
    }

    @objc private func openSettingsFolder() {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser
        let dir = base.appendingPathComponent("MarkLeaf", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        NSWorkspace.shared.activateFileViewerSelecting([dir])
    }

    @objc private func openLogFolder() {
        let logURL = URL(fileURLWithPath: "/tmp/markleaf-app.log")
        if FileManager.default.fileExists(atPath: logURL.path) {
            NSWorkspace.shared.activateFileViewerSelecting([logURL])
        } else {
            infoAlert(L10n.t("尚未产生日志文件"))
        }
    }

    @objc private func clearLogs() {
        let alert = NSAlert()
        alert.messageText = L10n.t("确定要清除日志吗？")
        alert.informativeText = L10n.t("此操作会删除日志文件。")
        alert.alertStyle = .warning
        alert.addButton(withTitle: L10n.t("清除"))
        alert.addButton(withTitle: L10n.t("取消"))
        // 清除日志为破坏性操作：确认按钮标红（macOS 11+）
        alert.buttons.first?.hasDestructiveAction = true
        alert.beginSheetModal(for: window!) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            try? FileManager.default.removeItem(atPath: "/tmp/markleaf-app.log")
            self?.infoAlert(L10n.t("日志已清除"))
        }
    }

    @objc private func revealSettingsJSON() {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser
        let url = base.appendingPathComponent("MarkLeaf/settings.json")
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }

    @objc private func browseImageDirectory() {
        let panel = NSOpenPanel()
        panel.title = L10n.t("选择图片默认目录")
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.beginSheetModal(for: window!) { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            self?.imageDirectoryField.stringValue = url.path
            self?.controlChanged()
        }
    }

    @objc private func resetAll() {
        let alert = NSAlert()
        alert.messageText = L10n.t("重置所有设置为默认值？")
        alert.informativeText = L10n.t("此操作会恢复默认设置，包括外观、缩放与图片设置。")
        alert.alertStyle = .warning
        alert.addButton(withTitle: L10n.t("重置"))
        alert.addButton(withTitle: L10n.t("取消"))
        // 重置为破坏性操作：按钮标红（macOS 11+）
        alert.buttons.first?.hasDestructiveAction = true
        alert.beginSheetModal(for: window!) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            SettingsService.shared.update { $0 = AppSettings() }
            self?.onSettingsChanged?()
            self?.window?.close()
        }
    }

    // MARK: - UI helpers

    private func infoAlert(_ message: String) {
        let alert = NSAlert()
        alert.messageText = message
        alert.alertStyle = .informational
        alert.addButton(withTitle: L10n.t("好"))
        alert.beginSheetModal(for: window!)
    }

    private func formPage(
        rows: [FormRow],
        horizontalOffset: CGFloat? = nil,
        labelColumnMode: PreferencesWindowLayout.FieldLabelColumnMode = .languageMaximum,
        labeledFieldLeadingInset: CGFloat? = nil,
        intrinsicallyCenteredCheckboxes: Set<NSButton> = [],
        checkboxAlignmentControls: Set<NSButton>? = nil
    ) -> NSView {
        let stack = NSStackView()
        stack.orientation = .vertical
        // 标签行保持左对齐，标签列与控件起始位置才能跨行一致。
        stack.alignment = .leading
        stack.spacing = 10
        stack.edgeInsets = NSEdgeInsets(
            top: 20,
            left: PreferencesWindowLayout.formHorizontalInset,
            bottom: 20,
            right: PreferencesWindowLayout.formHorizontalInset
        )
        stack.translatesAutoresizingMaskIntoConstraints = false

        // 取本页所有勾选框按钮的固有宽度最大值，让各行的勾选框方块垂直对齐。
        let checkboxWidth: CGFloat? = rows.compactMap { row -> CGFloat? in
            guard case .field(let title, let control) = row,
                  title.isEmpty,
                  let button = control as? NSButton,
                  checkboxButtons.contains(button),
                  checkboxAlignmentControls?.contains(button) != false else { return nil }
            return button.fittingSize.width
        }.max()
        let fieldLabelFont = NSFont.systemFont(ofSize: 13)
        let fieldLabelColumnWidth = PreferencesWindowLayout.resolvedFieldLabelColumnWidth(
            fittingWidths: rows.compactMap { row -> CGFloat? in
                guard case .field(let title, _) = row, !title.isEmpty else { return nil }
                return (title as NSString).size(withAttributes: [.font: fieldLabelFont]).width
            },
            metrics: layoutMetrics,
            mode: labelColumnMode
        )
        let maximumLabeledControlWidth: CGFloat? = rows.compactMap { row -> CGFloat? in
            guard case .field(let title, let control) = row, !title.isEmpty else { return nil }
            return ceil(control.fittingSize.width)
        }.max()
        for row in rows {
            switch row {
            case .header(let title):
                stack.addArrangedSubview(paddedHeader(title))
            case .hint(let text, let indentation):
                let hint = indentedHintLabel(text, indentation: indentation)
                stack.addArrangedSubview(hint)
                hint.widthAnchor.constraint(
                    equalTo: stack.widthAnchor,
                    constant: -(stack.edgeInsets.left + stack.edgeInsets.right)
                ).isActive = true
            case .centeredHint(let text):
                let hint = centeredHintLabel(text)
                stack.addArrangedSubview(hint)
                hint.widthAnchor.constraint(
                    equalTo: stack.widthAnchor,
                    constant: -(stack.edgeInsets.left + stack.edgeInsets.right)
                ).isActive = true
            case .field(let title, let control):
                let row = fieldRow(
                    title,
                    control,
                    checkboxWidth: checkboxWidth,
                    labelColumnWidth: fieldLabelColumnWidth,
                    usesIntrinsicCheckboxWidth: (control as? NSButton).map {
                        intrinsicallyCenteredCheckboxes.contains($0)
                    } ?? false
                )
                if title.isEmpty {
                    stack.addArrangedSubview(row)
                    // 无标签行铺满内容列，其内部用等宽占位把控件水平居中。
                    row.widthAnchor.constraint(
                        equalTo: stack.widthAnchor,
                        constant: -(stack.edgeInsets.left + stack.edgeInsets.right)
                    ).isActive = true
                } else if let labeledFieldLeadingInset {
                    let wrapper = leadingFieldRow(row, inset: labeledFieldLeadingInset)
                    stack.addArrangedSubview(wrapper)
                    wrapper.widthAnchor.constraint(
                        equalTo: stack.widthAnchor,
                        constant: -(stack.edgeInsets.left + stack.edgeInsets.right)
                    ).isActive = true
                } else if labelColumnMode == .pageContent,
                          let maximumLabeledControlWidth {
                    // General / Images 的短标签字段作为等宽整体居中；标题和其它页面不参与偏移。
                    control.widthAnchor.constraint(equalToConstant: maximumLabeledControlWidth).isActive = true
                    let availableWidth = layoutMetrics.formContentColumnWidth
                        - stack.edgeInsets.left - stack.edgeInsets.right
                    row.widthAnchor.constraint(equalToConstant: PreferencesWindowLayout.centeredFieldRowWidth(
                        labelColumnWidth: fieldLabelColumnWidth,
                        maximumControlWidth: maximumLabeledControlWidth,
                        availableWidth: availableWidth
                    )).isActive = true
                    let wrapper = centeredFieldRow(row)
                    stack.addArrangedSubview(wrapper)
                    wrapper.widthAnchor.constraint(
                        equalTo: stack.widthAnchor,
                        constant: -(stack.edgeInsets.left + stack.edgeInsets.right)
                    ).isActive = true
                } else {
                    stack.addArrangedSubview(row)
                }
            case .checkboxGroup(let checkboxes):
                let group = NSStackView(views: checkboxes)
                group.orientation = .vertical
                group.alignment = .leading
                group.spacing = 10
                let wrapper = centeredFieldRow(group)
                stack.addArrangedSubview(wrapper)
                wrapper.widthAnchor.constraint(
                    equalTo: stack.widthAnchor,
                    constant: -(stack.edgeInsets.left + stack.edgeInsets.right)
                ).isActive = true
            }
        }

        let container = NSView()
        container.addSubview(stack)
        let resolvedHorizontalOffset = horizontalOffset ?? layoutMetrics.contentHorizontalOffset
        let bottomConstraint = stack.bottomAnchor.constraint(lessThanOrEqualTo: container.bottomAnchor)
        // 低优先级：窗口动画过渡时若内容暂高于容器，不强制压缩内容，避免内容抖动。
        bottomConstraint.priority = NSLayoutConstraint.Priority(250)
        NSLayoutConstraint.activate([
            stack.centerXAnchor.constraint(equalTo: container.centerXAnchor, constant: resolvedHorizontalOffset),
            stack.widthAnchor.constraint(equalToConstant: layoutMetrics.formContentColumnWidth),
            stack.leadingAnchor.constraint(greaterThanOrEqualTo: container.leadingAnchor,
                                           constant: layoutMetrics.contentColumnMinimumMargin),
            stack.trailingAnchor.constraint(lessThanOrEqualTo: container.trailingAnchor,
                                            constant: -layoutMetrics.contentColumnMinimumMargin),
            stack.topAnchor.constraint(equalTo: container.topAnchor),
            bottomConstraint,
        ])
        return container
    }

    private func centeredFieldRow(_ row: NSView) -> NSView {
        let wrapper = NSView()
        row.translatesAutoresizingMaskIntoConstraints = false
        wrapper.addSubview(row)
        NSLayoutConstraint.activate([
            row.centerXAnchor.constraint(equalTo: wrapper.centerXAnchor),
            row.leadingAnchor.constraint(greaterThanOrEqualTo: wrapper.leadingAnchor),
            row.trailingAnchor.constraint(lessThanOrEqualTo: wrapper.trailingAnchor),
            row.topAnchor.constraint(equalTo: wrapper.topAnchor),
            row.bottomAnchor.constraint(equalTo: wrapper.bottomAnchor),
        ])
        return wrapper
    }

    private func leadingFieldRow(_ row: NSView, inset: CGFloat) -> NSView {
        let wrapper = NSView()
        row.translatesAutoresizingMaskIntoConstraints = false
        wrapper.addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: wrapper.leadingAnchor, constant: inset),
            row.trailingAnchor.constraint(lessThanOrEqualTo: wrapper.trailingAnchor),
            row.topAnchor.constraint(equalTo: wrapper.topAnchor),
            row.bottomAnchor.constraint(equalTo: wrapper.bottomAnchor),
        ])
        return wrapper
    }

    private func fieldRow(
        _ title: String,
        _ control: NSView,
        checkboxWidth: CGFloat? = nil,
        labelColumnWidth: CGFloat,
        usesIntrinsicCheckboxWidth: Bool = false
    ) -> NSView {
        let row = NSStackView()
        row.orientation = .horizontal
        row.alignment = .centerY
        row.spacing = PreferencesWindowLayout.fieldRowSpacing

        if title.isEmpty {
            // 无标签的行（复选框 / 按钮）：在内容列中水平居中。
            let leading = NSView()
            let trailing = NSView()
            for spacer in [leading, trailing] {
                spacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
                spacer.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
            }
            // 勾选框统一为最大宽度，保证各行的勾选框方块垂直对齐；按钮保持自适应大小。
            if let checkboxWidth,
               let button = control as? NSButton,
               checkboxButtons.contains(button) {
                button.widthAnchor.constraint(equalToConstant: PreferencesWindowLayout.centeredCheckboxControlWidth(
                    intrinsicWidth: button.fittingSize.width,
                    alignedWidth: checkboxWidth,
                    usesIntrinsicWidth: usesIntrinsicCheckboxWidth
                )).isActive = true
            }
            row.addArrangedSubview(leading)
            row.addArrangedSubview(control)
            row.addArrangedSubview(trailing)
            leading.widthAnchor.constraint(equalTo: trailing.widthAnchor).isActive = true
            return row
        }

        let label = NSTextField(labelWithString: title)
        label.font = .systemFont(ofSize: 13)
        label.alignment = .right
        label.textColor = .labelColor
        label.focusRingType = .none
        label.widthAnchor.constraint(equalToConstant: labelColumnWidth).isActive = true
        row.addArrangedSubview(label)

        row.addArrangedSubview(control)
        return row
    }

    private func sectionHeader(_ title: String) -> NSTextField {
        let label = NSTextField(labelWithString: title)
        label.font = .boldSystemFont(ofSize: 12)
        label.textColor = .secondaryLabelColor
        return label
    }

    /// 组标题：上方加内边距，与上一组分隔。
    private func paddedHeader(_ title: String) -> NSView {
        let wrapper = NSView()
        let header = sectionHeader(title)
        header.translatesAutoresizingMaskIntoConstraints = false
        wrapper.addSubview(header)
        NSLayoutConstraint.activate([
            header.leadingAnchor.constraint(equalTo: wrapper.leadingAnchor),
            header.trailingAnchor.constraint(lessThanOrEqualTo: wrapper.trailingAnchor),
            header.topAnchor.constraint(equalTo: wrapper.topAnchor, constant: 14),
            header.bottomAnchor.constraint(equalTo: wrapper.bottomAnchor),
        ])
        return wrapper
    }

    private func hintLabel(_ text: String) -> NSTextField {
        let label = NSTextField(wrappingLabelWithString: text)
        label.font = .systemFont(ofSize: 11)
        label.textColor = .tertiaryLabelColor
        label.maximumNumberOfLines = 2
        label.preferredMaxLayoutWidth = layoutMetrics.formContentColumnWidth - 96
        return label
    }

    private func indentedHintLabel(_ text: String, indentation: CGFloat) -> NSView {
        let wrapper = NSView()
        let label = hintLabel(text)
        label.translatesAutoresizingMaskIntoConstraints = false
        wrapper.addSubview(label)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: wrapper.leadingAnchor, constant: indentation),
            label.topAnchor.constraint(equalTo: wrapper.topAnchor),
            label.bottomAnchor.constraint(equalTo: wrapper.bottomAnchor),
            label.trailingAnchor.constraint(lessThanOrEqualTo: wrapper.trailingAnchor),
        ])
        return wrapper
    }

    private func centeredHintLabel(_ text: String) -> NSView {
        let wrapper = NSView()
        let label = hintLabel(text)
        label.translatesAutoresizingMaskIntoConstraints = false
        wrapper.addSubview(label)
        NSLayoutConstraint.activate([
            label.centerXAnchor.constraint(equalTo: wrapper.centerXAnchor),
            label.topAnchor.constraint(equalTo: wrapper.topAnchor),
            label.bottomAnchor.constraint(equalTo: wrapper.bottomAnchor),
            label.leadingAnchor.constraint(greaterThanOrEqualTo: wrapper.leadingAnchor),
            label.trailingAnchor.constraint(lessThanOrEqualTo: wrapper.trailingAnchor),
        ])
        return wrapper
    }

    private func fieldLabel(_ title: String) -> NSTextField {
        guard !title.isEmpty else {
            return NSTextField(labelWithString: "")
        }
        let label = NSTextField(labelWithString: title)
        label.font = .systemFont(ofSize: 13)
        label.alignment = .right
        label.textColor = .labelColor
        return label
    }

    private func linkButton(_ title: String, _ action: Selector) -> NSButton {
        let button = NSButton(title: title, target: self, action: action)
        button.bezelStyle = .rounded
        return button
    }

    private func fieldRow(_ field: NSTextField, unit: String) -> NSView {
        let stack = NSStackView()
        stack.orientation = .horizontal
        stack.spacing = 6
        stack.alignment = .centerY
        stack.addArrangedSubview(field)
        let unitLabel = NSTextField(labelWithString: unit)
        unitLabel.font = .systemFont(ofSize: 12)
        unitLabel.textColor = .secondaryLabelColor
        stack.addArrangedSubview(unitLabel)
        return stack
    }
}
