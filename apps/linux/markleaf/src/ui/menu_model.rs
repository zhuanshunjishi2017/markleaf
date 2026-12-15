// 主菜单的命令可用性:某个菜单命令此刻能不能点、该不该打勾。
// 对齐 macOS MenuRouter.validateMenuItem 的判断顺序:先看内核命令
// (commandStateChanged),再看标签/保存/重命名的专门规则(menu_policy),
// 最后是其余宿主命令。只读现状、不碰 GTK;现状由 ui::window 采集,菜单模型在 ui::menus。
use crate::bridge::command_state::CommandState;

use super::menu_policy::{self, MenuState};

/// 宿主自己记住的开关与外部事实(内核的命令状态里没有这些)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HostToggles {
    pub sidebar_visible: bool,
    pub status_bar_visible: bool,
    /// 主菜单显示成菜单栏(「显示菜单栏」的勾选);关着时是汉堡按钮。
    pub menu_bar_visible: bool,
    /// 最简模式(「最简模式」命令)。
    pub minimal_mode: bool,
    pub editor_focus_mode: bool,
    pub typewriter_mode: bool,
    /// 系统剪贴板有没有内容(粘贴类命令的前提)。
    pub clipboard_has_content: bool,
    /// 窗口此刻是全屏(「全屏幕模式」的勾选)。
    pub fullscreen: bool,
    /// 侧栏此刻显示的是哪一页(「侧栏设置」里「工作区 / 大纲」的勾选)。
    pub workspace_list_mode: bool,
    pub outline_detached: bool,
    pub sidebar_page: crate::ui::sidebar::SidebarPage,
}

/// 判定命令可用性时的窗口现状。
pub struct MenuContext<'a> {
    pub state: &'a MenuState,
    /// 活动标签的内核命令状态;没有活动标签时为 None。
    pub kernel: Option<&'a CommandState>,
    pub host: HostToggles,
}

/// 有勾选态的命令(开关型)。菜单项指向 `win.menu-<id>`(不带 target),动作是布尔有状态的,
/// 状态为 true 时打勾。内核命令的勾选看 commandStateChanged 的 checked;宿主开关看 [`checked`]。
pub const TOGGLE_COMMANDS: &[&str] = &[
    "toggleBold",
    "toggleItalic",
    "toggleUnderline",
    "toggleStrike",
    "toggleHighlight",
    "toggleCode",
    "toggleBulletList",
    "toggleOrderedList",
    "toggleTaskList",
    "toggleBlockquote",
    "toggleCodeBlock",
    "setParagraph",
    "setHeading1",
    "setHeading2",
    "setHeading3",
    "setHeading4",
    "setHeading5",
    "setHeading6",
    // 光标在链接里时打勾(内核的 setLink;与 macOS 相同)。
    "insertLink",
    // 表格当前的对齐方式(内核报 checked)。
    "alignTableLeft",
    "alignTableCenter",
    "alignTableRight",
    // 格式刷已拿起时打勾。
    "formatPainter",
    "toggleSidebar",
    "toggleStatusBar",
    // 主菜单的形态:菜单栏还是汉堡按钮(视图菜单里勾选)。
    "toggleMenuBar",
    "toggleReadOnlyMode",
    "toggleEditorFocusMode",
    "toggleTypewriterMode",
    "toggleFocusMode",
    "toggleFullScreen",
    "sourceMode",
    // 侧栏当前显示的是哪一页。
    "workspaceTab",
    "outlineTab",
    "treeView",
    "listView",
    "toggleDetachedOutline",
];

/// 「设置缩放」的某一档(`setZoom50`、`setZoom100`……):活动标签的缩放正好是这个百分比时打勾。
/// 档位是一串带编号的命令,不逐个列进 [`TOGGLE_COMMANDS`],按前缀认。
pub fn is_zoom_option(command: &str) -> bool {
    command.strip_prefix("setZoom").and_then(|digits| digits.parse::<i32>().ok()).is_some_and(|option| {
        menu_policy::ZOOM_OPTIONS.contains(&option)
    })
}

/// 某个命令是否有勾选态(见 [`TOGGLE_COMMANDS`];「设置缩放」的档位另算)。
pub fn is_toggle(command: &str) -> bool {
    TOGGLE_COMMANDS.contains(&command) || is_zoom_option(command)
}

/// 子菜单的父项(`win.menu-<父项>`):本身不是命令,点它是展开子菜单;可不可点取组内一个
/// 代表命令的可点性(对齐 macOS MenuRouter.submenuParents 的 enablementCommand)——没有文档、
/// 光标不在表格里、没有选中的图片时,整个子菜单跟着置灰。
pub const SUBMENU_PARENTS: &[(&str, &str)] = &[
    ("copyAsParent", "copyPlain"),
    ("insertImageParent", "insertImage"),
    ("paragraphStyleParent", "setParagraph"),
    ("headingParent", "setHeading1"),
    ("listParent", "toggleBulletList"),
    ("alertParent", "insertAlertNote"),
    ("paragraphActionsParent", "insertLineBefore"),
    ("tableParent", "addRowAfter"),
    ("tableWidthsParent", "fitTableContents"),
    ("imageParent", "saveImageAs"),
    ("zoomParent", "zoomIn"),
];

/// 不跟某一个代表命令、而是有专门规则的子菜单父项(规则见 [`availability`]):
/// 「标签页管理」里的「重新打开关闭的标签」在没有标签时也能用,所以父项的可点性不是
/// 组里某一条命令能代表的。
pub const RULED_SUBMENU_PARENTS: &[&str] = &["tabManagementParent", "sidebarSettingsParent"];

/// 命令是不是子菜单的父项(两种都算):父项的动作不接处理,点它只是展开子菜单。
pub fn is_submenu_parent(command: &str) -> bool {
    submenu_parent(command).is_some() || RULED_SUBMENU_PARENTS.contains(&command)
}

/// 父项的可点性所取的代表命令;`command` 不是「跟代表命令」的父项时返回 None。
pub fn submenu_parent(command: &str) -> Option<&'static str> {
    SUBMENU_PARENTS.iter().find(|(parent, _)| *parent == command).map(|(_, representative)| *representative)
}

pub fn parent_checked(command: &str, kernel: Option<&crate::bridge::command_state::CommandState>) -> bool {
    let Some(kernel) = kernel else { return false };
    let checked = |id: &str| kernel.action(id).checked;
    match command {
        "paragraphStyleParent" | "headingParent" => {
            (command == "paragraphStyleParent" && checked("setParagraph"))
                || (1..=6).any(|level| checked(&format!("setHeading{level}")))
        }
        "listParent" => ["toggleBulletList", "toggleOrderedList", "toggleTaskList"].into_iter().any(checked),
        _ => false,
    }
}

/// 勾选态:宿主开关取各自的现状,其余取内核报的 checked。
pub fn checked(command: &str, context: &MenuContext<'_>) -> bool {
    match command {
        "toggleSidebar" => context.host.sidebar_visible,
        "toggleStatusBar" => context.host.status_bar_visible,
        "toggleMenuBar" => context.host.menu_bar_visible,
        "toggleFocusMode" => context.host.minimal_mode,
        "toggleEditorFocusMode" => context.host.editor_focus_mode,
        "toggleTypewriterMode" => context.host.typewriter_mode,
        "toggleFullScreen" => context.host.fullscreen,
        "workspaceTab" => context.host.sidebar_page == crate::ui::sidebar::SidebarPage::Workspace,
        "toggleDetachedOutline" => context.host.outline_detached,
        "treeView" => !context.host.workspace_list_mode,
        "listView" => context.host.workspace_list_mode,
        "outlineTab" => context.host.sidebar_page == crate::ui::sidebar::SidebarPage::Outline,
        "toggleReadOnlyMode" => context.state.is_read_only,
        // 「设置缩放」的某一档:活动标签的缩放正好是这个百分比时打勾。
        command if is_zoom_option(command) => menu_policy::zoom_option_checked(
            command.trim_start_matches("setZoom").parse::<i32>().expect("is_zoom_option 已确认档位是整数"),
            context.state.zoom_percent,
        ),
        // 源码模式的勾选看载荷顶层的 sourceMode 标志,不在 actions 表里。
        "sourceMode" => source_mode_checked(context),
        _ => context.kernel.map(|kernel| kernel.action(command).checked).unwrap_or(false),
    }
}

/// 源码模式的勾选:内核在 commandStateChanged 里报的 sourceMode 标志。
pub fn source_mode_checked(context: &MenuContext<'_>) -> bool {
    context.kernel.map(CommandState::source_mode).unwrap_or(false)
}

/// 标签与路径类命令:前提只看标签数与路径(见 [`menu_policy::is_tab_command_enabled`])。
fn is_tab_command(command: &str) -> bool {
    menu_policy::TAB_COMMANDS.contains(&command)
}

/// 命令此刻是否可用。判断顺序对齐 macOS 的 validateMenuItem:
///
/// 0. 子菜单的父项跟随组内的代表命令([`SUBMENU_PARENTS`])。
/// 1. 内核 `actions` 表里有条目的命令(撤销、格式、插入、拷贝……)按内核报的状态,
///    粘贴另看系统剪贴板。拷贝与插入表格这类最终由宿主配合完成的命令也在其中——
///    内核照样报它们此刻成不成立。
/// 2. 没有活动标签(空窗口):只有白名单里的命令可用,其余全部置灰。
/// 3. 有活动标签:标签命令、保存、重命名各有前提;其余宿主命令(导出、打印、视图……)可用。
pub fn availability(command: &str, context: &MenuContext<'_>) -> bool {
    if let Some(representative) = submenu_parent(command) {
        return availability(representative, context);
    }
    // 「标签页管理」的父项不跟某一个代表命令:里面的「重新打开关闭的标签」在没有标签时
    // 也能用,所以有标签或有关闭记录就可点(与 macOS 相同)。
    if command == "tabManagementParent" {
        return menu_policy::is_tab_management_enabled(context.state);
    }
    // 「侧栏设置」与文档无关:空窗口里也能切侧栏的页(与 macOS 相同,那边的父项不要求有文档)。
    if command == "sidebarSettingsParent" {
        return true;
    }
    // 往后加有专门规则的父项时,在 RULED_SUBMENU_PARENTS 里登记,并在上面接上规则。
    if let Some(kernel) = context.kernel.filter(|_| context.state.has_document) {
        if kernel.has_action(command) {
            return kernel.command_enabled(command, context.host.clipboard_has_content);
        }
    }
    if !context.state.has_document {
        return menu_policy::is_empty_window_command_enabled(
            command,
            context.state.has_workspace,
            context.state.has_closed_tabs,
        );
    }
    if is_tab_command(command) {
        return menu_policy::is_tab_command_enabled(command, context.state);
    }
    match command {
        "closeFolder" => context.state.has_workspace,
        "save" => menu_policy::is_save_enabled(context.state),
        "saveAs" => menu_policy::is_save_as_enabled(context.state),
        "saveAll" => menu_policy::is_save_all_enabled(context.state),
        "renameActiveTab" => menu_policy::can_rename_active_document(context.state),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::command_state::CommandState;
    use std::path::PathBuf;

    /// 从运行中的内核取到的真实载荷:光标在普通段落里,没有选区。
    fn kernel() -> CommandState {
        let json = include_str!("../../tests/fixtures/command_state/paragraph.json");
        CommandState::new(Some(&serde_json::from_str(json).expect("夹具是合法 JSON")))
    }

    /// 内核表里改几个动作的状态(载荷的其余部分照旧)。
    fn kernel_with(actions: serde_json::Value) -> CommandState {
        let mut payload: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/command_state/paragraph.json")).expect("夹具是合法 JSON");
        for (name, state) in actions.as_object().expect("动作表是对象") {
            payload["actions"][name] = state.clone();
        }
        CommandState::new(Some(&payload))
    }

    /// 改动载荷的顶层字段(`sourceMode` 这类标志不在 `actions` 表里)。
    fn kernel_with_flags(flags: serde_json::Value) -> CommandState {
        let mut payload: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/command_state/paragraph.json")).expect("夹具是合法 JSON");
        for (key, value) in flags.as_object().expect("标志是对象") {
            payload[key] = value.clone();
        }
        CommandState::new(Some(&payload))
    }

    fn open_document() -> MenuState {
        MenuState {
            has_document: true,
            tab_count: 1,
            active_path: Some(PathBuf::from("/docs/a.md")),
            ..MenuState::default()
        }
    }

    fn menu_context<'a>(state: &'a MenuState, kernel: Option<&'a CommandState>) -> MenuContext<'a> {
        MenuContext { state, kernel, host: HostToggles::default() }
    }

    #[test]
    fn kernel_commands_follow_the_kernel_even_when_the_host_carries_them_out() {
        let state = open_document();
        let kernel = kernel();
        let context = menu_context(&state, Some(&kernel));
        // 透传给内核的命令。
        for enabled in ["undo", "toggleBold", "insertMathInline", "showFrontMatter", "selectAll"] {
            assert!(availability(enabled, &context), "{enabled} 在段落里应可用");
        }
        assert!(!availability("redo", &context), "没有可重做的操作");
        // 最终由宿主配合完成的命令也按内核报的状态:光标在段落里、没有选区,
        // 拷贝与剪切不可用;插入表格、脚注可以。
        for disabled in ["copy", "cut", "copyPlain", "copyMarkdown", "copyHtml"] {
            assert!(!availability(disabled, &context), "{disabled} 没有选区时应置灰");
        }
        for enabled in ["insertTable", "insertFootnote"] {
            assert!(availability(enabled, &context), "{enabled} 在段落里应可用");
        }
        // 有选区时内核报它们可用,菜单随之可点。
        let selected = kernel_with(serde_json::json!({
            "copy": { "enabled": true, "checked": false },
            "cut": { "enabled": true, "checked": false },
            "copyPlainText": { "enabled": true, "checked": false },
        }));
        let context = menu_context(&state, Some(&selected));
        for enabled in ["copy", "cut", "copyPlain"] {
            assert!(availability(enabled, &context), "{enabled} 有选区时应可用");
        }
        // 补进菜单的插入与格式命令同理:插入图片、超链接、段落操作、格式刷在段落里可用;
        // 标题升降级要光标在标题里,列表缩进要在列表里,表格与图片命令要在表格里、选中图片。
        let context = menu_context(&state, Some(&kernel));
        for enabled in [
            "insertImage", "insertImageFromUrl", "insertLink", "insertLineBefore", "duplicateParagraph", "deleteParagraph", "formatPainter",
        ] {
            assert!(availability(enabled, &context), "{enabled} 在段落里应可用");
        }
        for disabled in [
            "promoteHeading", "demoteHeading", "indentListItem", "outdentListItem", "addRowBefore", "deleteTable", "fitTableContents", "changeImage",
            "resizeImage50", "rotateImage", "saveImageAs",
        ] {
            assert!(!availability(disabled, &context), "{disabled} 在段落里应置灰");
        }
        // 「应用格式刷」要先把格式刷拿起来。
        assert!(!availability("formatPainterApply", &context));
        let armed = kernel_with(serde_json::json!({ "formatPainterApply": { "enabled": true, "checked": false } }));
        assert!(availability("formatPainterApply", &menu_context(&state, Some(&armed))));
    }

    #[test]
    fn tab_commands_follow_the_tab_count() {
        let kernel = kernel();
        // 只有一个标签:上一个 / 下一个 / 关闭其他没有可去、可关的地方,置灰;关闭当前标签可点。
        let single = open_document();
        let context = menu_context(&single, Some(&kernel));
        for disabled in ["tabPrevious", "tabNext", "closeOtherTabs"] {
            assert!(!availability(disabled, &context), "{disabled} 只有一个标签时应置灰");
        }
        assert!(availability("closeCurrentTab", &context));
        // Alt+1 指向仅有的那个标签,可点;Alt+2 起没有对应的标签。
        assert!(availability("switchToTab1", &context));
        assert!(!availability("switchToTab2", &context));
        assert!(!availability("switchToTab9", &context));

        // 三个标签:切换类的全部可点,Alt+1–3 可点、Alt+4 起置灰。
        let mut three = open_document();
        three.tab_count = 3;
        let context = menu_context(&three, Some(&kernel));
        for enabled in ["tabPrevious", "tabNext", "closeOtherTabs", "closeCurrentTab", "switchToTab1", "switchToTab2", "switchToTab3"] {
            assert!(availability(enabled, &context), "{enabled} 有三个标签时应可点");
        }
        for disabled in ["switchToTab4", "switchToTab5", "switchToTab6", "switchToTab7", "switchToTab8", "switchToTab9"] {
            assert!(!availability(disabled, &context), "{disabled} 只有三个标签时应置灰");
        }

        // 空窗口:标签命令全部置灰。
        let empty = MenuState::default();
        let context = menu_context(&empty, None);
        for disabled in [
            "tabPrevious",
            "tabNext",
            "closeOtherTabs",
            "closeCurrentTab",
            "switchToTab1",
            "switchToTab9",
        ] {
            assert!(!availability(disabled, &context), "{disabled} 在空窗口里应置灰");
        }
    }

    #[test]
    fn tab_management_opens_while_there_is_something_to_switch_to_or_reopen() {
        let kernel = kernel();
        // 有标签:可点。
        assert!(availability("tabManagementParent", &menu_context(&open_document(), Some(&kernel))));
        // 空窗口、没有关闭记录:置灰。
        let mut empty = MenuState::default();
        assert!(!availability("tabManagementParent", &menu_context(&empty, None)));
        // 空窗口、但关过的标签还能重新打开:可点(与 macOS 相同)。
        empty.has_closed_tabs = true;
        assert!(availability("tabManagementParent", &menu_context(&empty, None)));
    }

    #[test]
    fn submenu_parents_follow_their_representative_command() {
        // 光标在段落里,没有选区:复制为、表格、调整列宽、图片这几组里没有一条可用,父项跟着置灰;
        // 段落样式、标题、列表、提示框、段落操作、插入图片照常可点。
        let state = open_document();
        let kernel = kernel();
        let context = menu_context(&state, Some(&kernel));
        for disabled in ["copyAsParent", "tableParent", "tableWidthsParent", "imageParent"] {
            assert!(!availability(disabled, &context), "{disabled} 此刻应置灰");
        }
        for enabled in [
            "insertImageParent", "paragraphStyleParent", "headingParent", "listParent", "alertParent", "paragraphActionsParent",
        ] {
            assert!(availability(enabled, &context), "{enabled} 此刻应可点");
        }
        // 有选区:「复制为」可点。
        let selected = kernel_with(serde_json::json!({ "copyPlainText": { "enabled": true, "checked": false } }));
        assert!(availability("copyAsParent", &menu_context(&state, Some(&selected))));
        // 光标进了表格、并选中了图片(载荷里把这几条报成可用):三组都可点。
        let inside = kernel_with(serde_json::json!({
            "addRowAfter": { "enabled": true, "checked": false },
            "fitTableContents": { "enabled": true, "checked": false },
            "saveImageAs": { "enabled": true, "checked": false },
        }));
        let context = menu_context(&state, Some(&inside));
        for enabled in ["tableParent", "tableWidthsParent", "imageParent"] {
            assert!(availability(enabled, &context), "{enabled} 此刻应可点");
        }
        // 空窗口:所有父项都置灰。
        let empty = MenuState::default();
        let context = menu_context(&empty, None);
        for (parent, _) in SUBMENU_PARENTS {
            assert!(!availability(parent, &context), "{parent} 在空窗口里应置灰");
        }
    }

    #[test]
    fn submenu_parents_are_unique_and_stand_for_known_commands() {
        // 父项不重复;代表命令要么是宿主命令、要么在内核表里,而且不能又是开关、又是另一个父项。
        let kernel = kernel();
        let mut seen = std::collections::BTreeSet::new();
        for (parent, representative) in SUBMENU_PARENTS {
            assert!(seen.insert(*parent), "{parent} 出现两次");
            assert!(!is_toggle(parent), "{parent} 不能既是子菜单父项,又是开关");
            assert!(submenu_parent(representative).is_none(), "{parent} 指向了另一个父项 {representative}");
            let known = kernel.has_action(representative)
                || matches!(
                    crate::bridge::command_router::route(representative),
                    crate::bridge::command_router::CommandRoute::Host(_)
                );
            assert!(known, "{parent} 的代表命令 {representative} 既不是宿主命令,也不在内核表里");
        }
    }

    #[test]
    fn pasting_depends_on_the_clipboard() {
        let state = open_document();
        let kernel = kernel();
        let mut context = menu_context(&state, Some(&kernel));
        // 内核在段落里报粘贴可用;真正能不能粘看系统剪贴板。
        assert!(!availability("paste", &context));
        assert!(!availability("pastePlainText", &context));
        context.host.clipboard_has_content = true;
        assert!(availability("paste", &context));
        assert!(availability("pastePlainText", &context));
    }

    #[test]
    fn close_folder_depends_on_workspace_even_with_a_document() {
        for has_workspace in [false, true] {
            let state = MenuState { has_document: true, has_workspace, ..MenuState::default() };
            assert_eq!(availability("closeFolder", &menu_context(&state, None)), has_workspace);
        }
    }

    #[test]
    fn an_empty_window_keeps_only_the_whitelisted_commands() {
        let state = MenuState::default();
        let context = menu_context(&state, None);
        // 内核表里的命令与需要文档的宿主命令都置灰。
        for disabled in [
            "undo", "toggleBold", "insertTable", "copy", "save", "saveAs", "saveAll", "export", "print", "find",
            "zoomIn", "sourceMode", "toggleReadOnlyMode", "renameActiveTab", "copyActiveTabPath", "closeCurrentTab",
        ] {
            assert!(!availability(disabled, &context), "{disabled} 在空窗口里应置灰");
        }
        // 白名单里的照常可用。
        for enabled in [
            "new", "newPlainText", "newWindow", "open", "openReadOnly", "openInNewWindow", "openFolder",
            "recoverUnsavedFiles", "showPreferences", "showAbout", "toggleSidebar", "toggleStatusBar", "toggleFocusMode", "toggleMenuBar",
        ] {
            assert!(availability(enabled, &context), "{enabled} 在空窗口里应可用");
        }
        assert!(!availability("closeFolder", &context));
        assert!(!availability("restoreClosedTab", &context));
        // 有工作区、有已关闭的标签之后才可用。
        let state = MenuState { has_workspace: true, has_closed_tabs: true, ..MenuState::default() };
        let context = menu_context(&state, None);
        assert!(availability("closeFolder", &context));
        assert!(availability("restoreClosedTab", &context));
    }

    #[test]
    fn save_rename_and_tab_commands_keep_their_own_conditions() {
        // 有文件、没修改、没选区:保存不可用,另存为可用;标签类命令看标签数与路径。
        let state = open_document();
        let kernel = kernel();
        let context = menu_context(&state, Some(&kernel));
        assert!(!availability("save", &context));
        assert!(availability("saveAs", &context));
        assert!(!availability("saveAll", &context));
        assert!(availability("renameActiveTab", &context));
        assert!(availability("closeCurrentTab", &context));
        assert!(!availability("tabNext", &context));
        assert!(availability("copyActiveTabPath", &context));
        // 其余宿主命令有文档就可用。
        for enabled in ["export", "print", "find", "zoomIn", "zoomOut", "resetZoom", "sourceMode", "toggleReadOnlyMode"] {
            assert!(availability(enabled, &context), "{enabled} 有文档时应可用");
        }
        // 未命名的新文档:保存可以(要选落点),复制路径、重命名不行。
        let state = MenuState { active_path: None, ..open_document() };
        let context = menu_context(&state, Some(&kernel));
        assert!(availability("save", &context));
        assert!(!availability("copyActiveTabPath", &context));
        assert!(!availability("renameActiveTab", &context));
        // 只读文档:保存、重命名置灰,另存为照常。
        let state = MenuState { is_read_only: true, is_dirty: true, ..open_document() };
        let context = menu_context(&state, Some(&kernel));
        assert!(!availability("save", &context));
        assert!(!availability("renameActiveTab", &context));
        assert!(availability("saveAs", &context));
        assert!(availability("toggleReadOnlyMode", &context));
    }

    #[test]
    fn parent_marks_follow_the_active_block() {
        assert!(!parent_checked("paragraphStyleParent", None));
        for (name, expected) in [
            ("setParagraph", [true, false, false]),
            ("setHeading2", [true, true, false]),
            ("setHeading6", [true, true, false]),
            ("toggleBulletList", [false, false, true]),
            ("toggleOrderedList", [false, false, true]),
            ("toggleTaskList", [false, false, true]),
        ] {
            let state = CommandState::new(Some(&serde_json::json!({
                "actions": { (name): { "enabled": false, "checked": true } }
            })));
            assert_eq!(["paragraphStyleParent", "headingParent", "listParent"]
                .map(|id| parent_checked(id, Some(&state))), expected, "{name}");
        }
    }

    #[test]
    fn checked_state_comes_from_the_kernel_or_from_the_host() {
        let state = open_document();
        let kernel = kernel();
        let mut context = menu_context(&state, Some(&kernel));
        // 段落里勾选的是「正文」;加粗没有勾选。
        assert!(checked("setParagraph", &context));
        assert!(!checked("toggleBold", &context));
        assert!(!checked("setHeading1", &context));
        assert!(!checked("insertLink", &context));
        assert!(!checked("formatPainter", &context));
        // 链接、表格对齐、格式刷的勾选同样取内核的 checked(菜单 id 经别名表对上动作名);
        // 置灰的条目照样带勾(只读的表格里对齐方式仍显示出来)。
        let marked = kernel_with(serde_json::json!({
            "setLink": { "enabled": true, "checked": true },
            "alignTableLeft": { "enabled": false, "checked": true },
            "formatPainter": { "enabled": true, "checked": true },
        }));
        let marked = menu_context(&state, Some(&marked));
        assert!(checked("insertLink", &marked));
        assert!(checked("alignTableLeft", &marked));
        assert!(!checked("alignTableRight", &marked));
        assert!(!availability("alignTableLeft", &marked));
        assert!(checked("formatPainter", &marked));
        // 宿主开关取宿主记住的现状:默认都关着。
        for command in ["toggleSidebar", "toggleStatusBar", "toggleFocusMode", "toggleEditorFocusMode", "toggleTypewriterMode", "toggleMenuBar"] {
            assert!(!checked(command, &context), "{command} 默认不勾选");
        }
        context.host.sidebar_visible = true;
        assert!(checked("toggleSidebar", &context));
        context.host.status_bar_visible = true;
        assert!(checked("toggleStatusBar", &context));
        context.host.menu_bar_visible = true;
        assert!(checked("toggleMenuBar", &context));
        context.host.minimal_mode = true;
        assert!(checked("toggleFocusMode", &context));
        context.host.editor_focus_mode = true;
        assert!(checked("toggleEditorFocusMode", &context));
        context.host.typewriter_mode = true;
        assert!(checked("toggleTypewriterMode", &context));
        // 开关只影响自己那一项。
        assert!(!checked("toggleBold", &context));
        // 只读模式看文档。
        assert!(!checked("toggleReadOnlyMode", &context));
        let state = MenuState { is_read_only: true, ..open_document() };
        let context = menu_context(&state, Some(&kernel));
        assert!(checked("toggleReadOnlyMode", &context));
        // 没有活动标签时没有勾选。
        let empty = MenuState::default();
        let context = menu_context(&empty, None);
        assert!(!checked("toggleBold", &context));
        assert!(!source_mode_checked(&context));
    }

    #[test]
    fn source_mode_is_checked_from_the_kernel_flag() {
        let state = open_document();
        let kernel = kernel();
        let context = menu_context(&state, Some(&kernel));
        assert!(!source_mode_checked(&context));
        let source = kernel_with_flags(serde_json::json!({ "sourceMode": true }));
        let context = menu_context(&state, Some(&source));
        assert!(source_mode_checked(&context));
    }

    #[test]
    fn toggle_commands_are_known_to_the_kernel_or_the_host() {
        // 表里不能有重复……
        for (index, command) in TOGGLE_COMMANDS.iter().enumerate() {
            assert!(!TOGGLE_COMMANDS[..index].contains(command), "{command} 出现两次");
        }
        for command in TOGGLE_COMMANDS {
            let command = *command;
            // ……每一项都要么是内核表里的命令(取 checked),要么是上面 checked 里有专门分支的宿主开关。
            let kernel = kernel();
            let known = kernel.has_action(command)
                || matches!(
                    command,
                    "toggleSidebar" | "toggleStatusBar" | "toggleFocusMode" | "toggleEditorFocusMode" | "toggleTypewriterMode" | "toggleReadOnlyMode"
                        | "toggleMenuBar"
                        | "toggleFullScreen" | "workspaceTab" | "outlineTab" | "treeView" | "listView" | "toggleDetachedOutline" | "sourceMode"
                );
            assert!(known, "{command} 既不在内核表里,也没有宿主分支");
        }
    }

    #[test]
    fn fullscreen_and_sidebar_pages_are_checked_from_the_host() {
        // 「全屏幕模式」看窗口此刻是不是全屏;「侧栏设置 › 工作区 / 大纲」看侧栏此刻显示的是哪一页,
        // 同一时刻只勾其中一项。三者都与文档无关:没有活动标签时照样有勾选态。
        let state = MenuState::default();
        let kernel = kernel();
        let mut context = menu_context(&state, Some(&kernel));
        // 侧栏默认显示工作区:默认勾的是「工作区」;全屏默认关。
        for command in ["toggleFullScreen", "outlineTab"] {
            assert!(!checked(command, &context), "{command} 默认不勾选");
        }
        assert!(checked("workspaceTab", &context));
        for list in [false, true] {
            context.host.workspace_list_mode = list;
            assert_eq!(checked("treeView", &context), !list);
            assert_eq!(checked("listView", &context), list);
        }
        context.host.fullscreen = true;
        assert!(checked("toggleFullScreen", &context));
        // 全屏只影响自己那一项。
        assert!(!checked("toggleFocusMode", &context));
        assert!(checked("workspaceTab", &context));
        context.host.sidebar_page = crate::ui::sidebar::SidebarPage::Workspace;
        assert!(checked("workspaceTab", &context));
        assert!(!checked("outlineTab", &context));
        context.host.sidebar_page = crate::ui::sidebar::SidebarPage::Outline;
        assert!(!checked("workspaceTab", &context));
        assert!(checked("outlineTab", &context));
        // 没有活动标签:勾选照样取宿主的现状(侧栏的页在空窗口里也能切)。
        context.kernel = None;
        assert!(checked("toggleFullScreen", &context));
        assert!(checked("outlineTab", &context));
    }

    #[test]
    fn the_zoom_submenu_checks_the_active_tabs_zoom() {
        let state = open_document();
        let kernel = kernel();
        // 「设置缩放」的父项跟随「放大」:与 macOS 的 zoomParent 相同,需要文档。
        assert!(availability("zoomParent", &menu_context(&state, Some(&kernel))));
        assert!(!availability("zoomParent", &menu_context(&MenuState::default(), None)));
        let mut at_100 = open_document();
        at_100.zoom_percent = 100;
        let context = menu_context(&at_100, Some(&kernel));
        assert!(checked("setZoom100", &context));
        for option in menu_policy::ZOOM_OPTIONS {
            let command = format!("setZoom{option}");
            assert_eq!(checked(&command, &context), *option == 100, "{command} 只在缩放为 {option}% 时勾选");
        }
        let mut at_150 = open_document();
        at_150.zoom_percent = 150;
        let context = menu_context(&at_150, Some(&kernel));
        assert!(checked("setZoom150", &context));
        assert!(!checked("setZoom100", &context));
        // 滚轮缩放到列表之外的值:哪一档都不勾。
        let mut at_83 = open_document();
        at_83.zoom_percent = 83;
        let context = menu_context(&at_83, Some(&kernel));
        for option in menu_policy::ZOOM_OPTIONS {
            assert!(!checked(&format!("setZoom{option}"), &context));
        }
        // 每一档都是宿主命令,置灰与否与「放大」相同(需要文档)。
        for option in menu_policy::ZOOM_OPTIONS {
            let command = format!("setZoom{option}");
            assert!(availability(&command, &context), "{command} 有文档时应可用");
            assert!(
                matches!(crate::bridge::command_router::route(&command), crate::bridge::command_router::CommandRoute::Host(_)),
                "{command} 应由宿主处理"
            );
        }
        assert!(!availability("setZoom100", &menu_context(&MenuState::default(), None)));
    }

    #[test]
    fn zoom_options_are_toggles() {
        // 「设置缩放」的九档要有勾选态:动作得建成有状态的(is_toggle),勾选才写得进去。
        // 只测 checked() 抓不到这一截——checked 有分支、动作却不是开关的话,条目永远不打勾。
        for option in menu_policy::ZOOM_OPTIONS {
            let command = format!("setZoom{option}");
            assert!(is_toggle(&command), "{command} 应有勾选态");
            let mut at = open_document();
            at.zoom_percent = *option;
            assert!(checked(&command, &menu_context(&at, None)), "{command} 在缩放为 {option}% 时应勾选");
        }
        // 不在列表里的编号不是档位,也不该有勾选态。
        assert!(!is_toggle("setZoom83"));
        assert!(!is_toggle("setZoom"));
        assert!(!is_toggle("zoomIn"));
    }

    #[test]
    fn restarting_the_editor_needs_a_document() {
        // 重启的是活动标签的编辑器:没有文档就没有可重启的东西(与 macOS 相同,那边要有
        // 文档会话才可点)。有文档就可点——页面卡住、渲染出错时正是要用它。
        assert!(!availability("restartEditor", &menu_context(&MenuState::default(), None)));
        let state = open_document();
        assert!(availability("restartEditor", &menu_context(&state, None)));
        // 只读文档照样能重启。
        let state = MenuState { is_read_only: true, ..open_document() };
        assert!(availability("restartEditor", &menu_context(&state, None)));
    }

    #[test]
    fn the_sidebar_settings_submenu_is_always_available() {
        // 「侧栏设置」与文档无关:空窗口里也能切侧栏的页(与 macOS 相同,那边的父项不要求有文档)。
        // 它不跟代表命令,有专门的规则,所以要登记在 RULED_SUBMENU_PARENTS 里。
        let empty = MenuState::default();
        let context = menu_context(&empty, None);
        assert!(availability("sidebarSettingsParent", &context));
        assert!(availability("workspaceTab", &context));
        assert!(availability("outlineTab", &context));
        assert!(availability("toggleFullScreen", &context));
        assert!(is_submenu_parent("sidebarSettingsParent"));
        assert!(submenu_parent("sidebarSettingsParent").is_none(), "侧栏设置不跟代表命令");
        assert!(RULED_SUBMENU_PARENTS.contains(&"sidebarSettingsParent"));
        // 「主题设置」是应用级的,空窗口里照常可点;需要文档的视图命令照旧置灰。
        assert!(availability("showThemeSettings", &context));
        for disabled in ["zoomIn", "zoomOut", "resetZoom", "setZoom100", "rerenderAllMermaid"] {
            assert!(!availability(disabled, &context), "{disabled} 在空窗口里应置灰");
        }
    }
}
