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
    /// 最简模式(「最简模式」命令)。
    pub minimal_mode: bool,
    pub editor_focus_mode: bool,
    pub typewriter_mode: bool,
    /// 系统剪贴板有没有内容(粘贴类命令的前提)。
    pub clipboard_has_content: bool,
}

/// 判定命令可用性时的窗口现状。
pub struct MenuContext<'a> {
    pub state: &'a MenuState,
    /// 活动标签的内核命令状态;没有活动标签时为 None。
    pub kernel: Option<&'a CommandState>,
    pub host: HostToggles,
}

/// 有勾选态的命令(开关型)。菜单项写成 `win.menu-<id>(true)`,动作状态为 true 时打勾。
/// 内核命令的勾选看 commandStateChanged 的 checked;宿主开关看 [`checked`]。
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
    "toggleSidebar",
    "toggleStatusBar",
    "toggleReadOnlyMode",
    "toggleEditorFocusMode",
    "toggleTypewriterMode",
    "toggleFocusMode",
    "sourceMode",
];

/// 某个命令是否有勾选态(见 [`TOGGLE_COMMANDS`])。
pub fn is_toggle(command: &str) -> bool {
    TOGGLE_COMMANDS.contains(&command)
}

/// 勾选态:宿主开关取各自的现状,其余取内核报的 checked。
pub fn checked(command: &str, context: &MenuContext<'_>) -> bool {
    match command {
        "toggleSidebar" => context.host.sidebar_visible,
        "toggleStatusBar" => context.host.status_bar_visible,
        "toggleFocusMode" => context.host.minimal_mode,
        "toggleEditorFocusMode" => context.host.editor_focus_mode,
        "toggleTypewriterMode" => context.host.typewriter_mode,
        "toggleReadOnlyMode" => context.state.is_read_only,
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
/// 1. 内核 `actions` 表里有条目的命令(撤销、格式、插入、拷贝……)按内核报的状态,
///    粘贴另看系统剪贴板。拷贝与插入表格这类最终由宿主配合完成的命令也在其中——
///    内核照样报它们此刻成不成立。
/// 2. 没有活动标签(空窗口):只有白名单里的命令可用,其余全部置灰。
/// 3. 有活动标签:标签命令、保存、重命名各有前提;其余宿主命令(导出、打印、视图……)可用。
pub fn availability(command: &str, context: &MenuContext<'_>) -> bool {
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
            "recoverUnsavedFiles", "showPreferences", "showAbout", "toggleSidebar", "toggleStatusBar", "toggleFocusMode",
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
    fn checked_state_comes_from_the_kernel_or_from_the_host() {
        let state = open_document();
        let kernel = kernel();
        let mut context = menu_context(&state, Some(&kernel));
        // 段落里勾选的是「正文」;加粗没有勾选。
        assert!(checked("setParagraph", &context));
        assert!(!checked("toggleBold", &context));
        assert!(!checked("setHeading1", &context));
        // 宿主开关取宿主记住的现状:默认都关着。
        for command in ["toggleSidebar", "toggleStatusBar", "toggleFocusMode", "toggleEditorFocusMode", "toggleTypewriterMode"] {
            assert!(!checked(command, &context), "{command} 默认不勾选");
        }
        context.host.sidebar_visible = true;
        assert!(checked("toggleSidebar", &context));
        context.host.status_bar_visible = true;
        assert!(checked("toggleStatusBar", &context));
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
                || matches!(command, "toggleSidebar" | "toggleStatusBar" | "toggleFocusMode" | "toggleEditorFocusMode" | "toggleTypewriterMode" | "toggleReadOnlyMode" | "sourceMode");
            assert!(known, "{command} 既不在内核表里,也没有宿主分支");
        }
    }
}
