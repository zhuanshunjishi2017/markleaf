// 菜单命令的可用性规则:哪些命令在没有打开文档时仍可用、标签命令的前提、
// 保存与重命名的条件、文档是否在工作区里。对齐 macOS 的
// MenuCommandAvailabilityPolicy / SaveMenuPolicy / DocumentRenamePolicy
// 与 MenuRouter.validateMenuItem 里那几条宿主命令的判断。
// 只做决定,不碰文件系统与 GTK;接线在 ui::menus(建模型)与 ui::window(采集状态)。
use std::path::{Component, Path, PathBuf};

/// 判定菜单命令时窗口的现状。由宿主在每次重建菜单模型前采集。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuState {
    /// 有活动标签(打开了文档,包括未命名的新文档)。
    pub has_document: bool,
    /// 窗口里打开的标签总数。
    pub tab_count: usize,
    /// 关闭过的标签里还有可重新打开的(「重新打开关闭的标签」的前提)。
    pub has_closed_tabs: bool,
    /// 打开了工作区文件夹。
    pub has_workspace: bool,
    /// 活动标签的文件路径(未命名文档没有)。
    pub active_path: Option<PathBuf>,
    /// 活动标签有未保存的修改。
    pub is_dirty: bool,
    /// 活动标签是只读的(用户要求的,或文件系统权限)。
    pub is_read_only: bool,
    /// 活动标签有内容(空文档没有可复制的东西)。
    pub has_content: bool,
    /// 窗口里有需要保存的标签(「保存全部」的前提)。
    pub has_savable_target: bool,
    /// 工作区根。
    pub workspace_root: Option<PathBuf>,
    /// 活动标签的缩放百分比(「设置缩放」里哪一档打勾);没有活动标签时为 0。
    pub zoom_percent: i32,
}

/// 空窗口(关闭了全部标签)时仍可用、与文档无关的应用级命令。
const EMPTY_WINDOW_APP_COMMANDS: &[&str] = &[
    "recoverUnsavedFiles",
    "showPreferences",
    "showAbout",
    "openWelcome",
    "openChangelog",
    "showShortcuts",
    "installOptionalFonts",
    "codeFormatterManager",
    "checkForUpdates",
    "openHelp",
    "learnMarkdown",
    "openSampleAlert",
    "openSampleYamlBasic",
    "openSampleYamlAdvanced",
    "openSampleMarkdownBasics",
    "openSampleListsAndTasks",
    "openSampleTables",
    "openSampleCodeBlocks",
    "openSampleMathFormulas",
    "openSampleMermaidDiagrams",
    "openSampleFootnotesAndLinks",
    "openSampleImages",
    "openSampleTypography",
    "toggleFollowSystemTheme",
    "toggleCodeHighlight",
    "showThemeSettings",
];

/// 空窗口时仍可用、需要有一个窗口的命令。
const EMPTY_WINDOW_WINDOW_COMMANDS: &[&str] = &[
    "new",
    "newPlainText",
    "newWindow",
    "open",
    "openReadOnly",
    "openInNewWindow",
    "openFolder",
    "toggleFocusMode",
    "toggleFullScreen",
    "toggleSidebar",
    "toggleStatusBar",
    "toggleMenuBar",
    "sidebarSettingsParent",
    "workspaceTab",
    "outlineTab",
    "treeView",
    "listView",
    "toggleDetachedOutline",
];

/// 空窗口里某个命令是否仍可用。不在两张表里、也没有专门分支的命令一律不可用
/// (保存、导出、编辑、插入、格式……都需要文档)。
///
/// 蓝本的 `tabManagementParent`(「文档标签」子菜单的父项)是「有标签或有关闭记录时可用」;
/// 空窗口下没有标签,所以只看关闭记录。
pub fn is_empty_window_command_enabled(command: &str, has_workspace: bool, has_closed_tabs: bool) -> bool {
    match command {
        "closeFolder" => has_workspace,
        "restoreClosedTab" | "tabManagementParent" => has_closed_tabs,
        _ => EMPTY_WINDOW_APP_COMMANDS.contains(&command) || EMPTY_WINDOW_WINDOW_COMMANDS.contains(&command),
    }
}

/// 标签命令:前提只看标签数与路径,与文档内容无关。
pub const TAB_COMMANDS: &[&str] = &[
    "tabNext",
    "tabPrevious",
    "closeOtherTabs",
    "closeCurrentTab",
    "switchToTab1",
    "switchToTab2",
    "switchToTab3",
    "switchToTab4",
    "switchToTab5",
    "switchToTab6",
    "switchToTab7",
    "switchToTab8",
    "switchToTab9",
    "copyActiveTabPath",
    "revealActiveTabInFinder",
    "shareActiveTab",
    "copyActiveFileContents",
    "revealActiveTabInWorkspace",
];

/// 「切换到标签页 N」此刻可不可用:与真正切换时的判断([`tab_at_position`])是同一条,
/// 菜单上可点就一定切得过去。
fn numbered_tab_enabled(position: usize, state: &MenuState) -> bool {
    tab_at_position(position, state.tab_count).is_some()
}

/// 「关闭右侧标签」的前提:针对的那个标签右边还有标签。它是标签右键菜单里的命令
/// (两端都不在主菜单里),针对的是被右键的标签而不是活动标签,所以条件由 ui::tab_menu
/// 按那个标签的序号来问,不进 [`TAB_COMMANDS`]。
pub fn has_tabs_to_the_right(position: usize, tab_count: usize) -> bool {
    position + 1 < tab_count
}

/// 标签命令的前提(与文档内容无关,只看标签数与路径)。不在 [`TAB_COMMANDS`] 里的命令恒可用。
pub fn is_tab_command_enabled(command: &str, state: &MenuState) -> bool {
    match command {
        "tabNext" | "tabPrevious" | "closeOtherTabs" => state.tab_count > 1,
        "closeCurrentTab" => state.tab_count > 0,
        // 切换到标签页 N:第 N 个标签存在才可用(取自 Windows)。
        "switchToTab1" => numbered_tab_enabled(1, state),
        "switchToTab2" => numbered_tab_enabled(2, state),
        "switchToTab3" => numbered_tab_enabled(3, state),
        "switchToTab4" => numbered_tab_enabled(4, state),
        "switchToTab5" => numbered_tab_enabled(5, state),
        "switchToTab6" => numbered_tab_enabled(6, state),
        "switchToTab7" => numbered_tab_enabled(7, state),
        "switchToTab8" => numbered_tab_enabled(8, state),
        "switchToTab9" => numbered_tab_enabled(9, state),
        "copyActiveTabPath" | "revealActiveTabInFinder" | "shareActiveTab" => state.active_path.is_some(),
        // 复制的是编辑器当前内容(含未保存的修改):有活动标签且文档非空即可用。
        "copyActiveFileContents" => state.has_document && state.has_content,
        "revealActiveTabInWorkspace" => match (&state.active_path, &state.workspace_root) {
            (Some(path), Some(root)) => is_path_inside(path, root),
            _ => false,
        },
        _ => true,
    }
}

/// 「下一个 / 上一个标签」的目标序号:到头绕回另一头(与 Windows 的 SwitchToNext /
/// SwitchToPreviousDocumentTab 同一个算式)。只有一个标签或没有标签时无处可去,返回 None
/// (菜单上这两个命令本来就要两个以上标签才可点,这里只是兜底)。
pub fn neighbor_tab(current: usize, tab_count: usize, backwards: bool) -> Option<usize> {
    if tab_count < 2 || current >= tab_count {
        return None;
    }
    if backwards {
        // 0 的上一个绕到最后一个:usize 不能减到负数,先加一个 tab_count。
        Some((current + tab_count - 1) % tab_count)
    } else {
        Some((current + 1) % tab_count)
    }
}

/// 「切换到标签页 N」(Alt+N,取自 Windows)的目标序号。N 从 1 起;超出标签数时不动,
/// 返回 None——与 Windows 的 Alt+N 只在标签存在时切换一致。
pub fn tab_at_position(position: usize, tab_count: usize) -> Option<usize> {
    if position == 0 || position > tab_count {
        return None;
    }
    Some(position - 1)
}

/// 「设置缩放」子菜单里的百分比(与 macOS EditorSession.zoomOptions 相同)。
pub const ZOOM_OPTIONS: &[i32] = &[50, 75, 90, 100, 110, 125, 150, 175, 200];

/// 「设置缩放」里哪一项打勾:活动标签的缩放正好是这个百分比时才勾。
/// 用户用 Ctrl+滚轮或捏合缩放到列表之外的值(比如 83%)时,哪一项都不勾。
pub fn zoom_option_checked(option: i32, zoom_percent: i32) -> bool {
    option == zoom_percent
}

/// 活动标签此刻的缩放百分比(zoom 是 1.0 = 100% 的倍率,四舍五入到整数)。
pub fn zoom_percent_of(zoom: f64) -> i32 {
    (zoom * 100.0).round() as i32
}

/// 「视图 › 标签页管理」的父项:有标签,或者关掉的标签里还有可重新打开的(空窗口里
/// 还能从这里「重新打开关闭的标签」)。与 macOS validateMenuItem 的 tabManagementParent 相同。
pub fn is_tab_management_enabled(state: &MenuState) -> bool {
    state.tab_count > 0 || state.has_closed_tabs
}

/// 「保存」:有文档、可编辑,且(有修改或还没有文件)。未命名的新文档即使不脏
/// (刚建的空文档)也该能存,所以条件是「脏 或 没有文件」。
pub fn is_save_enabled(state: &MenuState) -> bool {
    state.has_document && !state.is_read_only && (state.is_dirty || state.active_path.is_none())
}

/// 「另存为」:有文档即可(只读文档也靠它才有出路,所以不看只读)。
pub fn is_save_as_enabled(state: &MenuState) -> bool {
    state.has_document
}

/// 「保存全部」:窗口里有需要保存的标签。
pub fn is_save_all_enabled(state: &MenuState) -> bool {
    state.has_savable_target
}

/// 「重命名」:有文件的、可编辑的文档。
pub fn can_rename_active_document(state: &MenuState) -> bool {
    state.active_path.is_some() && !state.is_read_only
}

/// 某个标签算不算「保存全部」的目标:有未保存的修改,且不是只读的。
/// 「保存全部」的菜单项是否可点看窗口里有没有这样的标签;真正保存时也按它挑。
pub fn tab_is_savable(is_dirty: bool, is_read_only: bool) -> bool {
    is_dirty && !is_read_only
}

/// 路径是否在文件夹里。两侧先做词法规整(去掉 `.`、消解 `..`、合并重复的分隔符),
/// 不解析符号链接——文档路径与工作区根都是用户给的路径,符号链接的两半应该按原样比较。
///
/// 文件夹本身不算「在里面」:比较的是规整后的文件夹路径后面接一个分隔符,
/// 所以 `/a/bc` 不会因为 `/a/b` 是它的前缀而被算进 `/a/b`。
pub fn is_path_inside(path: &Path, root: &Path) -> bool {
    let path = lexical_components(path);
    let root = lexical_components(root);
    // 文档必须比文件夹多出分量(文件夹本身不算在里面),且前面那几段逐项相同。
    path.len() > root.len() && path[..root.len()] == root[..]
}

/// 路径的分量序列,`.` 已去掉、`..` 已消解。绝对路径里 `..` 走到根之上就被吞掉
/// (与 `standardizedFileURL` 一致:根的上一层还是根);相对路径开头的 `..` 留着。
fn lexical_components(path: &Path) -> Vec<Component<'_>> {
    let mut out: Vec<Component<'_>> = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match out.last() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                // 相对路径里还没有分量:`..` 留着。栈顶是根目录:吞掉。
                Some(Component::RootDir) => {}
                _ => out.push(component),
            },
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document() -> MenuState {
        MenuState {
            has_document: true,
            tab_count: 1,
            active_path: Some(PathBuf::from("/docs/a.md")),
            ..MenuState::default()
        }
    }

    #[test]
    fn next_and_previous_tab_wrap_around() {
        // 三个标签:下一个从最后一个绕回第一个,上一个从第一个绕到最后一个。
        let count = 3;
        assert_eq!(neighbor_tab(0, count, false), Some(1));
        assert_eq!(neighbor_tab(1, count, false), Some(2));
        assert_eq!(neighbor_tab(2, count, false), Some(0));
        assert_eq!(neighbor_tab(0, count, true), Some(2));
        assert_eq!(neighbor_tab(1, count, true), Some(0));
        assert_eq!(neighbor_tab(2, count, true), Some(1));
    }

    #[test]
    fn next_and_previous_tab_do_nothing_without_somewhere_to_go() {
        // 没有标签、只有一个标签,或者当前序号已经越界(标签刚被关掉):不动。
        assert_eq!(neighbor_tab(0, 0, false), None);
        assert_eq!(neighbor_tab(0, 1, false), None);
        assert_eq!(neighbor_tab(0, 1, true), None);
        assert_eq!(neighbor_tab(5, 3, false), None);
        assert_eq!(neighbor_tab(5, 3, true), None);
    }

    #[test]
    fn a_numbered_tab_shortcut_only_reaches_existing_tabs() {
        // Alt+1 是第一个标签;超出标签数的序号不动(与 Windows 一致)。
        assert_eq!(tab_at_position(1, 3), Some(0));
        assert_eq!(tab_at_position(3, 3), Some(2));
        assert_eq!(tab_at_position(4, 3), None);
        assert_eq!(tab_at_position(1, 0), None);
        // 没有第 0 个标签。
        assert_eq!(tab_at_position(0, 3), None);
    }

    #[test]
    fn closing_tabs_to_the_right_needs_a_tab_on_the_right() {
        // 三个标签:对前两个可用,对最后一个(右边没有了)置灰。与 macOS 的
        // `index < tabs.count - 1` 是同一条。
        assert!(has_tabs_to_the_right(0, 3));
        assert!(has_tabs_to_the_right(1, 3));
        assert!(!has_tabs_to_the_right(2, 3));
        // 只有一个标签、或者没有标签:右边都不会有东西。
        assert!(!has_tabs_to_the_right(0, 1));
        assert!(!has_tabs_to_the_right(0, 0));
        // 序号越界(标签刚被关掉)不算有。
        assert!(!has_tabs_to_the_right(5, 3));
    }

    #[test]
    fn numbered_tab_commands_follow_the_tab_count() {
        // 三个标签:Alt+1 到 Alt+3 可用,Alt+4 起置灰;与切换时的判断是同一条。
        let mut state = document();
        state.tab_count = 3;
        for position in 1..=3 {
            assert!(is_tab_command_enabled(&format!("switchToTab{position}"), &state));
        }
        for position in 4..=9 {
            assert!(!is_tab_command_enabled(&format!("switchToTab{position}"), &state), "只有 3 个标签时 Alt+{position} 应置灰");
        }
        // 空窗口:全部置灰(标签命令不看有没有文档,只看标签数)。
        state.tab_count = 0;
        for position in 1..=9 {
            assert!(!is_tab_command_enabled(&format!("switchToTab{position}"), &state));
        }
    }

    #[test]
    fn zoom_options_match_the_desktop_list() {
        // 与 macOS 的 zoomOptions 同一张表,顺序相同。
        assert_eq!(ZOOM_OPTIONS, &[50, 75, 90, 100, 110, 125, 150, 175, 200]);
    }

    #[test]
    fn a_zoom_option_is_checked_only_at_its_exact_percent() {
        assert!(zoom_option_checked(100, 100));
        assert!(!zoom_option_checked(90, 100));
        // 缩放到列表之外的值:哪一项都不勾。
        for option in ZOOM_OPTIONS {
            assert!(!zoom_option_checked(*option, 83), "{option}% 不该在缩放为 83% 时打勾");
        }
        // 倍率转百分比:四舍五入。
        assert_eq!(zoom_percent_of(1.0), 100);
        assert_eq!(zoom_percent_of(1.25), 125);
        assert_eq!(zoom_percent_of(0.833), 83);
    }

    #[test]
    fn tab_management_opens_with_tabs_or_with_closed_tabs_to_reopen() {
        let mut state = MenuState::default();
        // 空窗口、没关过标签:置灰。
        assert!(!is_tab_management_enabled(&state));
        // 关过标签:可点(从这里重新打开)。
        state.has_closed_tabs = true;
        assert!(is_tab_management_enabled(&state));
        // 有标签:可点,不管有没有关闭记录。
        state.has_closed_tabs = false;
        state.tab_count = 2;
        assert!(is_tab_management_enabled(&state));
    }

    #[test]
    fn an_empty_window_keeps_only_the_whitelisted_commands() {
        // 没有文档时:文件菜单里只有新建、打开、恢复这几样还能用。
        for command in ["new", "newPlainText", "newWindow", "open", "openReadOnly", "openInNewWindow", "openFolder", "recoverUnsavedFiles", "showPreferences", "showAbout", "toggleSidebar", "toggleStatusBar", "toggleMenuBar"] {
            assert!(is_empty_window_command_enabled(command, false, false), "{command} 在空窗口里应可用");
        }
        // 需要文档的命令全部置灰。
        for command in ["save", "saveAs", "saveAll", "print", "export", "closeCurrentTab", "undo", "toggleBold", "insertTable", "zoomIn", "toggleReadOnlyMode", "renameActiveTab", "copyActiveTabPath", "find", "showWelcome"] {
            assert!(!is_empty_window_command_enabled(command, false, false), "{command} 在空窗口里应置灰");
        }
    }

    #[test]
    fn closing_the_folder_and_restoring_a_tab_need_something_to_act_on() {
        assert!(!is_empty_window_command_enabled("closeFolder", false, false));
        assert!(is_empty_window_command_enabled("closeFolder", true, false));
        assert!(!is_empty_window_command_enabled("restoreClosedTab", false, false));
        assert!(is_empty_window_command_enabled("restoreClosedTab", false, true));
        assert!(is_empty_window_command_enabled("tabManagementParent", false, true));
        assert!(!is_empty_window_command_enabled("tabManagementParent", true, false));
    }

    #[test]
    fn tab_commands_follow_the_tab_count_and_the_active_path() {
        let mut state = MenuState::default();
        // 没有标签:没有可关闭、可切换的。
        assert!(!is_tab_command_enabled("closeCurrentTab", &state));
        assert!(!is_tab_command_enabled("tabNext", &state));
        state.tab_count = 1;
        state.has_document = true;
        assert!(is_tab_command_enabled("closeCurrentTab", &state));
        // 只有一个标签时,「下一个」「上一个」「关闭其他」都没有意义。
        assert!(!is_tab_command_enabled("tabNext", &state));
        assert!(!is_tab_command_enabled("tabPrevious", &state));
        assert!(!is_tab_command_enabled("closeOtherTabs", &state));
        state.tab_count = 2;
        assert!(is_tab_command_enabled("tabNext", &state));
        assert!(is_tab_command_enabled("closeOtherTabs", &state));
        // 路径类命令要有文件:未命名文档不行。
        state = document();
        state.active_path = None;
        state.has_content = true;
        assert!(!is_tab_command_enabled("copyActiveTabPath", &state));
        assert!(!is_tab_command_enabled("shareActiveTab", &state));
        assert!(!is_tab_command_enabled("revealActiveTabInFinder", &state));
        // 复制文件内容:未命名文档也可以,只要有内容。
        assert!(is_tab_command_enabled("copyActiveFileContents", &state));
        state.has_content = false;
        assert!(!is_tab_command_enabled("copyActiveFileContents", &state));
        // 表里没有的命令恒可用。
        assert!(is_tab_command_enabled("anythingElse", &state));
    }

    #[test]
    fn reveal_in_workspace_needs_the_document_inside_the_root() {
        let mut state = document();
        // 没有工作区:置灰。
        assert!(!is_tab_command_enabled("revealActiveTabInWorkspace", &state));
        state.workspace_root = Some(PathBuf::from("/docs"));
        assert!(is_tab_command_enabled("revealActiveTabInWorkspace", &state));
        // 文档在别的文件夹里。
        state.active_path = Some(PathBuf::from("/other/a.md"));
        assert!(!is_tab_command_enabled("revealActiveTabInWorkspace", &state));
        // 前缀相同但不是同一个文件夹:/docs-extra 不是 /docs 的下级。
        state.active_path = Some(PathBuf::from("/docs-extra/a.md"));
        assert!(!is_tab_command_enabled("revealActiveTabInWorkspace", &state));
        // 规整之后在里面:`.` 与 `..` 不影响判断。
        state.active_path = Some(PathBuf::from("/docs/notes/../a.md"));
        assert!(is_tab_command_enabled("revealActiveTabInWorkspace", &state));
        state.active_path = Some(PathBuf::from("/docs/./notes/./b.md"));
        assert!(is_tab_command_enabled("revealActiveTabInWorkspace", &state));
        // `..` 走出了文件夹:不算在里面。
        state.active_path = Some(PathBuf::from("/docs/notes/../../a.md"));
        assert!(!is_tab_command_enabled("revealActiveTabInWorkspace", &state));
        // 文档本身用 `..` 写,但规整后还在文件夹里。
        state.active_path = Some(PathBuf::from("/docs/notes/../a.md"));
        assert!(is_tab_command_enabled("revealActiveTabInWorkspace", &state));
    }

    #[test]
    fn save_needs_an_editable_document_with_something_to_save() {
        let mut state = MenuState::default();
        // 没有文档。
        assert!(!is_save_enabled(&state));
        state.has_document = true;
        state.active_path = Some(PathBuf::from("/docs/a.md"));
        // 有文件、没修改:不用保存。
        assert!(!is_save_enabled(&state));
        state.is_dirty = true;
        assert!(is_save_enabled(&state));
        // 只读文档不能保存。
        state.is_read_only = true;
        assert!(!is_save_enabled(&state));
        // 未命名的新文档即使不脏也能保存(要选落点)。
        state.is_read_only = false;
        state.is_dirty = false;
        state.active_path = None;
        assert!(is_save_enabled(&state));
    }

    #[test]
    fn save_as_and_save_all_have_their_own_conditions() {
        let mut state = MenuState::default();
        assert!(!is_save_as_enabled(&state));
        assert!(!is_save_all_enabled(&state));
        state.has_document = true;
        // 只读文档也能「另存为」。
        state.is_read_only = true;
        assert!(is_save_as_enabled(&state));
        state.has_savable_target = true;
        assert!(is_save_all_enabled(&state));
        for (dirty, read_only, expected) in [(true, false, true), (true, true, false), (false, false, false), (false, true, false)] {
            assert_eq!(tab_is_savable(dirty, read_only), expected, "dirty={dirty} read_only={read_only}");
        }
    }

    #[test]
    fn renaming_needs_a_writable_file() {
        let mut state = MenuState::default();
        assert!(!can_rename_active_document(&state));
        state.has_document = true;
        // 未命名文档没有文件可改名。
        assert!(!can_rename_active_document(&state));
        state.active_path = Some(PathBuf::from("/docs/a.md"));
        assert!(can_rename_active_document(&state));
        state.is_read_only = true;
        assert!(!can_rename_active_document(&state));
    }

    #[test]
    fn path_containment_normalises_both_sides() {
        let inside = [
            ("/docs/a.md", "/docs"),
            ("/docs/notes/a.md", "/docs"),
            ("/docs/notes/../a.md", "/docs"),
            ("/docs/./a.md", "/docs"),
            ("/docs//notes/a.md", "/docs"),
            // 根两侧的写法不同也没关系。
            ("/docs/notes/a.md", "/docs/notes"),
            ("/docs/notes/a.md", "/docs/./notes"),
            // 根里的 `..` 与 `.` 消解之后仍是同一个文件夹。
            ("/docs/x/y/a.md", "/docs/x/y/../y"),
            ("/docs/x/y/a.md", "/docs/./x/./y"),
            // 根之上多余的 `..` 被吞掉。
            ("/docs/a.md", "/../docs"),
            // 相对路径同样按词法比较。
            ("docs/notes/a.md", "docs"),
            ("../docs/a.md", "../docs"),
        ];
        for (path, root) in inside {
            assert!(is_path_inside(Path::new(path), Path::new(root)), "{path} 应在 {root} 里");
        }
        let outside = [
            ("/docs-extra/a.md", "/docs"),
            ("/docs", "/docs"),
            ("/a.md", "/docs"),
            ("/docs/../other/a.md", "/docs"),
            ("/docs/notes/../../a.md", "/docs"),
            // 相对与绝对不是同一个位置。
            ("docs/a.md", "/docs"),
            // 上到文件夹之上再下到同名的另一个文件夹:规整后不在里面。
            ("/docs/notes/../../docs-other/a.md", "/docs"),
        ];
        for (path, root) in outside {
            assert!(!is_path_inside(Path::new(path), Path::new(root)), "{path} 不应在 {root} 里");
        }
    }

    #[test]
    fn lexical_components_drop_dots_and_resolve_parent_dirs() {
        let names = |path: &str| lexical_components(Path::new(path)).iter().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(names("/a/./b"), vec!["/", "a", "b"]);
        assert_eq!(names("/a/../b"), vec!["/", "b"]);
        // 绝对路径的 `..` 不会走出根。
        assert_eq!(names("/../a"), vec!["/", "a"]);
        // 相对路径开头的 `..` 留着。
        assert_eq!(names("../a"), vec!["..", "a"]);
        assert_eq!(names("a/../../b"), vec!["..", "b"]);
        assert_eq!(names("./a"), vec!["a"]);
        assert_eq!(names("a//b"), vec!["a", "b"]);
    }

    #[test]
    fn the_whitelists_name_real_commands() {
        // 两张表里不能有重复……
        for table in [EMPTY_WINDOW_APP_COMMANDS, EMPTY_WINDOW_WINDOW_COMMANDS] {
            for (index, command) in table.iter().enumerate() {
                assert!(!table[..index].contains(command), "{command} 在表里出现两次");
            }
        }
        for command in EMPTY_WINDOW_WINDOW_COMMANDS {
            assert!(!EMPTY_WINDOW_APP_COMMANDS.contains(command), "{command} 两张表里都有");
        }
        // ……也不能有哪一端都不认识的命令 id(拼错的 id 会让菜单项永远点不动)。
        // 样例文档与帮助类命令是 macOS 的 id,Linux 的帮助菜单在 M4 按同一套 id 接上;
        // 这里只钉住现在已经在宿主路由表里的那些。
        for command in ["recoverUnsavedFiles", "showPreferences", "showAbout", "new", "newPlainText", "open", "openReadOnly", "openInNewWindow", "openFolder", "toggleSidebar", "toggleStatusBar", "toggleMenuBar"] {
            assert_eq!(crate::bridge::command_router::route(command), crate::bridge::command_router::CommandRoute::Host(command), "{command} 应是宿主命令");
        }
    }
}
