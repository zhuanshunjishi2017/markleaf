import AppKit
import Foundation
final class SettingsService {
    static let shared = SettingsService()
    // CompactOverlayScrollView 读取自动隐藏滚动条偏好。
    struct Settings { var resolvedDisplayLanguage = "zh-Hans"; var autoHideScrollbars = true }
    var settings = Settings()
}
func expect(_ value: @autoclosure () -> Bool, _ message: String) { if !value() { fputs("FAIL: \(message)\n", stderr); exit(1) } }
func descendants(_ view: NSView) -> [NSView] { view.subviews.flatMap { [$0] + descendants($0) } }
final class Session: ThemeSettingsSession {
    var styles = [StyleDefinition(id: "serif", displayName: "衬线", css: "", dependsOn: nil), StyleDefinition(id: "latex", displayName: "LaTeX", css: "", dependsOn: nil)]
    var colorThemes = [ColorThemeInfo(id: "colors-default-light", displayName: "浅色", css: "", isDark: false), ColorThemeInfo(id: "colors-dark", displayName: "深色", css: "", isDark: true)]
    var currentStyleId = "latex"
    var currentThemeId: String? = "colors-dark"
    var isFollowSystemTheme = false
    var defaultLightThemeID = "colors-default-light"
    var defaultDarkThemeID = "colors-dark"
    func setStyle(_ id: String) { currentStyleId = id }
    func setTheme(_ id: String) { currentThemeId = id }
    func setFollowSystemTheme(_ enabled: Bool) { isFollowSystemTheme = enabled }
    func setDefaultLightThemeID(_ id: String) { defaultLightThemeID = id }
    func setDefaultDarkThemeID(_ id: String) { defaultDarkThemeID = id }
}
_ = NSApplication.shared
for language in ["zh-Hans", "zh-Hant", "en", "ja"] {
SettingsService.shared.settings.resolvedDisplayLanguage = language
for appearance: NSAppearance.Name in [.aqua, .darkAqua] {
let first = Session(), second = Session()
second.currentStyleId = "serif"; second.currentThemeId = "colors-default-light"
var active: Session? = first
let controller = ThemeSettingsWindowController(sessionProvider: { active }, onOptionalFonts: {})
controller.refresh()
let window = controller.window!
expect(!window.canBecomeMain, "settings must preserve the active editor main window")
window.appearance = NSAppearance(named: appearance)
expect(window.styleMask.contains(.resizable), "theme window must resize")
expect(window.contentMinSize.width >= 620, "two lists remain usable at minimum size")
let tables = descendants(window.contentView!).compactMap { $0 as? NSTableView }
expect(tables.count == 2, "unified window shows color and typography lists")
let segmented = descendants(window.contentView!).compactMap { $0 as? NSSegmentedControl }.first
expect(segmented?.segmentCount == 2, "theme settings should separate colors and typography")
let buttons = descendants(window.contentView!).compactMap { $0 as? NSButton }
expect(buttons.contains { $0.title == L10n.t("与操作系统同步") }, "follow-system should be available inside the window")
let popups = descendants(window.contentView!).compactMap { $0 as? NSPopUpButton }
expect(popups.count >= 2, "default light and dark themes should be selectable inside the window")
expect(buttons.contains { $0.title == L10n.t("添加主题…") }, "add theme should be available")
expect(buttons.contains { $0.title == L10n.t("打开主题文件夹…") }, "open theme folder should be available")
let colors = tables.first { $0.identifier?.rawValue == "theme-colors" }!
let styles = tables.first { $0.identifier?.rawValue == "theme-styles" }!
// 颜色列表按“浅色 / 深色”分组：fixture 的主题为 [浅色, 深色]，
// 因此行序为 [分组“浅色”, 浅色, 分组“深色”, 深色]。
expect(colors.numberOfRows == 4, "color list shows both groups and their themes")
let colorDelegate = colors.delegate
expect(colorDelegate?.tableView?(colors, isGroupRow: 0) == true, "light group header row")
expect(colorDelegate?.tableView?(colors, isGroupRow: 1) == false, "theme row is selectable content")
expect(colorDelegate?.tableView?(colors, isGroupRow: 2) == true, "dark group header row")
expect(colorDelegate?.tableView?(colors, shouldSelectRow: 0) == false, "group headers are not selectable")
expect(colors.selectedRow == 3 && styles.selectedRow == 1, "opening highlights active selections")
expect(colors.accessibilityLabel() == L10n.t("颜色主题") && styles.accessibilityLabel() == L10n.t("排版样式"), "VoiceOver identifies each list")
styles.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false)
expect(first.currentStyleId == "serif", "row selection applies immediately")
colors.selectRowIndexes(IndexSet(integer: 1), byExtendingSelection: false)
expect(first.currentThemeId == "colors-default-light", "theme row maps through the grouped list")
active = second; controller.refresh()
expect(colors.selectedRow == 1 && styles.selectedRow == 0, "rebinding reflects new session")
expect(second.currentStyleId == "serif", "refresh does not apply old state")
second.isFollowSystemTheme = true; controller.refresh()
expect(!colors.isEnabled, "follow-system disables color selection")
for width in [620.0, 980.0] {
    window.setContentSize(NSSize(width: width, height: 440)); window.contentView!.layoutSubtreeIfNeeded()
    expect(colors.enclosingScrollView!.frame.width >= 270 && styles.enclosingScrollView!.frame.width >= 270, "columns remain readable when resized")
}
}
}
// 缺字样式必须出现可点击徽标；点击后打开可选字体窗口（注入固定的缺字结果，避免依赖本机字体）。
var optionalFontsRequested = false
let badgeSession = Session()
let badgeController = ThemeSettingsWindowController(
    sessionProvider: { badgeSession },
    onOptionalFonts: { optionalFontsRequested = true },
    missingPacksProvider: { $0 == "latex" ? [OptionalFontCatalog.packs[0]] : [] }
)
let badgeWindow = badgeController.window!
let badgeStyles = descendants(badgeWindow.contentView!)
    .compactMap { $0 as? NSTableView }
    .first { $0.identifier?.rawValue == "theme-styles" }!
badgeController.refresh()
let latexIndex = badgeSession.styles.firstIndex { $0.id == "latex" }!
let latexCell = badgeStyles.view(atColumn: 0, row: latexIndex, makeIfNecessary: true)!
let badge = descendants(latexCell).compactMap { $0 as? NSButton }.first { $0.title == L10n.t("缺字体") }
expect(badge != nil, "styles missing font packs must show a badge")
let serifCell = badgeStyles.view(atColumn: 0, row: 0, makeIfNecessary: true)!
expect(
    descendants(serifCell).compactMap { $0 as? NSButton }.isEmpty,
    "styles without missing packs must not show the badge"
)
badge?.performClick(nil)
expect(optionalFontsRequested, "badge opens the optional fonts window")

// 点选主题/样式只切换选中：不重载表格、不改变列表的滚动位置。窗口焦点变化等
// 高频刷新同样不得让列表跳动；只有打开窗口或选中项被外部改动时才滚动定位。
do {
    let scrollSession = Session()
    scrollSession.colorThemes = (0..<40).map {
        ColorThemeInfo(id: "colors-scroll-\($0)", displayName: "主题 \($0)", css: "", isDark: $0.isMultiple(of: 2))
    }
    scrollSession.styles = (0..<30).map { StyleDefinition(id: "style-\($0)", displayName: "样式 \($0)", css: "", dependsOn: nil) }
    let scrollController = ThemeSettingsWindowController(sessionProvider: { scrollSession }, onOptionalFonts: {})
    let scrollWindow = scrollController.window!
    scrollWindow.setContentSize(NSSize(width: 700, height: 420))
    scrollController.refresh()
    scrollWindow.contentView!.layoutSubtreeIfNeeded()
    let scrollTables = descendants(scrollWindow.contentView!).compactMap { $0 as? NSTableView }
    let scrollColors = scrollTables.first { $0.identifier?.rawValue == "theme-colors" }!
    let scrollStyles = scrollTables.first { $0.identifier?.rawValue == "theme-styles" }!
    for table in [scrollColors, scrollStyles] { table.enclosingScrollView!.tile() }

    func themeID(atRow row: Int, in session: Session) -> String? {
        let rows = ThemeSettingsModel.colorRows(
            light: session.colorThemes.filter { !$0.isDark },
            dark: session.colorThemes.filter(\.isDark),
            themes: session.colorThemes
        )
        guard case .theme(let index)? = rows.indices.contains(row) ? rows[row] : nil else { return nil }
        return session.colorThemes[index].id
    }
    func scrollToBottom(_ table: NSTableView) -> NSPoint {
        let scrollView = table.enclosingScrollView!
        let maxOffset = max(0, table.frame.height - scrollView.contentView.bounds.height)
        scrollView.contentView.scroll(to: NSPoint(x: 0, y: maxOffset))
        scrollView.reflectScrolledClipView(scrollView.contentView)
        return scrollView.contentView.bounds.origin
    }
    // 完整落在滚动视口内的行：对这些行定位滚动才是“不该动”的。按视口而不是
    // visibleRect 计算——排版页此刻隐藏，它的 visibleRect 为零。
    func fullyVisibleRows(_ table: NSTableView) -> [Int] {
        let viewport = table.enclosingScrollView!.contentView.bounds
        return (0..<table.numberOfRows).filter { viewport.contains(table.rect(ofRow: $0)) }
    }

    let colorsScrolled = scrollToBottom(scrollColors)
    expect(colorsScrolled.y > 200, "color fixture must be long enough to scroll")
    // 点击视口中部的一个完整可见主题行：主题立即应用，滚动位置不变。（点最后一行
    // 区分不了“没动”和“滚走后又拉回”。）
    let visibleThemeRows = fullyVisibleRows(scrollColors)
    expect(visibleThemeRows.count >= 3, "color fixture must show several complete rows")
    let clickedThemeRow = visibleThemeRows[visibleThemeRows.count / 2]
    expect(scrollSession.currentThemeId != themeID(atRow: clickedThemeRow, in: scrollSession), "clicked theme must differ from the current one")
    scrollColors.selectRowIndexes(IndexSet(integer: clickedThemeRow), byExtendingSelection: false)
    expect(scrollSession.currentThemeId == themeID(atRow: clickedThemeRow, in: scrollSession), "clicking a visible theme applies it")
    expect(scrollColors.enclosingScrollView!.contentView.bounds.origin == colorsScrolled, "clicking a theme must not change the scroll position")
    // 会话的当前主题短暂指向另一个可见行又恢复（样式目录重新加载期间的中间态）：
    // 两者都在可视区内，列表不得移动。
    let flickerRow = visibleThemeRows.first { $0 != clickedThemeRow }!
    scrollSession.currentThemeId = themeID(atRow: flickerRow, in: scrollSession)
    scrollController.refresh()
    expect(scrollColors.enclosingScrollView!.contentView.bounds.origin == colorsScrolled, "a visible selection flicker must not move the list")
    scrollSession.currentThemeId = themeID(atRow: clickedThemeRow, in: scrollSession)
    scrollController.refresh()
    expect(scrollColors.selectedRow == clickedThemeRow, "selection returns to the clicked theme")
    expect(scrollColors.enclosingScrollView!.contentView.bounds.origin == colorsScrolled, "the list must stay put after the flicker")
    // 点选排版样式同样不改变样式列表的滚动位置。
    let stylesScrolled = scrollToBottom(scrollStyles)
    expect(stylesScrolled.y > 200, "style fixture must be long enough to scroll")
    let visibleStyleRows = fullyVisibleRows(scrollStyles)
    expect(visibleStyleRows.count >= 3, "style fixture must show several complete rows")
    let clickedStyleRow = visibleStyleRows[visibleStyleRows.count / 2]
    scrollStyles.selectRowIndexes(IndexSet(integer: clickedStyleRow), byExtendingSelection: false)
    expect(scrollSession.currentStyleId == "style-\(clickedStyleRow)", "clicking a visible style applies it")
    expect(scrollStyles.enclosingScrollView!.contentView.bounds.origin == stylesScrolled, "clicking a style must not change the scroll position")
    let flickerStyleRow = visibleStyleRows.first { $0 != clickedStyleRow }!
    scrollSession.currentStyleId = "style-\(flickerStyleRow)"
    scrollController.refresh()
    scrollSession.currentStyleId = "style-\(clickedStyleRow)"
    scrollController.refresh()
    expect(scrollStyles.selectedRow == clickedStyleRow, "style selection returns to the clicked style")
    expect(scrollStyles.enclosingScrollView!.contentView.bounds.origin == stylesScrolled, "a visible style flicker must not move the list")
    // 焦点变化等外部刷新：内容与选中项都没变，两张表都保持滚动位置。
    scrollController.refresh()
    expect(scrollColors.enclosingScrollView!.contentView.bounds.origin == colorsScrolled, "refreshing unchanged content must keep the color list scroll position")
    expect(scrollStyles.enclosingScrollView!.contentView.bounds.origin == stylesScrolled, "refreshing unchanged content must keep the style list scroll position")
    expect(scrollColors.selectedRow == clickedThemeRow && scrollStyles.selectedRow == clickedStyleRow, "refresh keeps the clicked selections")
    // 选中项在别处被改动（如偏好设置里切换了主题）：刷新后把它滚到可视区。
    let externalThemeID = scrollSession.colorThemes[0].id
    let externalRow = (0..<scrollColors.numberOfRows).first { themeID(atRow: $0, in: scrollSession) == externalThemeID }!
    scrollSession.currentThemeId = externalThemeID
    scrollController.refresh()
    let externalRect = scrollColors.rect(ofRow: externalRow)
    expect(scrollColors.selectedRow == externalRow, "refresh follows an external selection change")
    expect(scrollColors.visibleRect.contains(NSPoint(x: externalRect.midX, y: externalRect.midY)), "external selection change is scrolled into view")
    // 列表内容变化（例如导入主题）后仍然重载并与数据一致。
    scrollSession.colorThemes.insert(ColorThemeInfo(id: "colors-imported", displayName: "导入的主题", css: "", isDark: false), at: 0)
    scrollController.refresh()
    // 41 个主题 + 2 个分组标题。
    expect(scrollColors.numberOfRows == 43, "imported theme appears in the list")
    expect(themeID(atRow: scrollColors.selectedRow, in: scrollSession) == externalThemeID, "selection survives a list change")
}
print("Theme settings AppKit window tests passed")

enum AppLog { static func info(_ message: String) {}
static func warning(_ message: String) {}
static func error(_ message: String) {} }
