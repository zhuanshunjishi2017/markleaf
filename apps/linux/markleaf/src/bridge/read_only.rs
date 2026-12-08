// 只读模式的决策:打开时是不是只读、切换时怎么走、哪些命令在只读下发不出去。
// 对齐 macOS(EditorSession.swift 的 load / toggleReadOnlyMode / execute 与
// ReadOnlyModePolicy.swift)。只做决定,不碰文件系统与 GTK;接线在 ui::window。
use std::path::Path;

/// 打开(或另存为之后)一个文档时的只读状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReadOnlyState {
    /// 文档此刻是只读的:用户要求的,或者文件在磁盘上不可写。
    pub read_only: bool,
    /// 文件系统上的权限只读:菜单解不开,只能另存为别的文件。
    pub locked: bool,
}

impl ReadOnlyState {
    /// 按打开方式推导。「以只读方式打开」与恢复的会话里的只读标志都算 `requested`;
    /// 文件在磁盘上不可写时锁定(macOS 用 isWritableFile 判定,这里由调用方查好传入)。
    pub fn on_open(requested: bool, file_is_writable: Option<bool>) -> Self {
        // 未保存的文档没有文件可写与否的问题:按可写处理。
        let unwritable = file_is_writable == Some(false);
        Self {
            read_only: requested || unwritable,
            locked: unwritable,
        }
    }

    /// 另存为之后的文档按新文件重新推导:用户原先要求的只读随之取消,新文件不可写才只读。
    pub fn after_save_as(file_is_writable: bool) -> Self {
        Self::on_open(false, Some(file_is_writable))
    }

    /// 菜单的「只读模式」按下之后的结果。
    pub fn toggle(&self, dirty: bool) -> Toggle {
        if self.locked {
            // 权限只读的磁盘文件不能靠菜单恢复可写。
            return Toggle::BlockedFileNotWritable;
        }
        if self.read_only {
            return Toggle::MakeEditable;
        }
        // 转为只读:有未保存的修改先处置,与 macOS 一致。
        if dirty {
            Toggle::ResolveUnsavedChanges
        } else {
            Toggle::MakeReadOnly
        }
    }
}

/// 「只读模式」命令的走向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    /// 文件系统权限只读:不切换,状态栏说明。
    BlockedFileNotWritable,
    /// 有未保存的修改:先走「保存 / 不保存 / 取消」,再转为只读。
    ResolveUnsavedChanges,
    /// 直接转为只读。
    MakeReadOnly,
    /// 解除只读。
    MakeEditable,
}

/// 只读时拦截的命令:macOS `readOnlyBlockedCommands` 与内核的 `READ_ONLY_ALLOWED_COMMANDS`
/// 取补集之后的并集。内核自己也拦,宿主再拦一次的意义在于:需要在宿主侧做事的命令
/// (弹对话框、拷图片进 assets、读剪贴板)不会白做一遍再被内核拒收。
pub const BLOCKED_COMMANDS: &[&str] = &[
    // 保存与历史。「另存为」不在这里:只读文档(包括权限只读的)只有靠它才有出路,
    // macOS 的名单同样只拦 save(SaveMenuPolicy.isSaveAsEnabled 只看有没有会话)。
    "save",
    "undo",
    "redo",
    // 剪贴板里会改动文档的
    "cut",
    "paste",
    "pastePlainText",
    "pasteText",
    "deleteSelection",
    // 查找替换
    "replace",
    "replaceOne",
    "replaceAll",
    // 段落与标题
    "setParagraph",
    "setHeading1",
    "setHeading2",
    "setHeading3",
    "setHeading4",
    "setHeading5",
    "setHeading6",
    "promoteHeading",
    "demoteHeading",
    // 行内格式
    "toggleBold",
    "toggleItalic",
    "toggleUnderline",
    "toggleStrike",
    "toggleCode",
    "toggleHighlight",
    // 块
    "toggleBlockquote",
    "toggleCodeBlock",
    "toggleBulletList",
    "toggleOrderedList",
    "toggleTaskList",
    "indentListItem",
    "outdentListItem",
    // 插入
    "insertLink",
    "insertImage",
    "insertImageFromUrl",
    "insertHorizontalRule",
    "insertTable",
    "insertLineBefore",
    "insertLineAfter",
    // 表格
    "addRowBefore",
    "addRowAfter",
    "deleteRow",
    "addColumnBefore",
    "addColumnAfter",
    "deleteColumn",
    "deleteTable",
    "fitTableContents",
    "distributeTableColumns",
    "resetTableWidths",
    "alignTableLeft",
    "alignTableCenter",
    "alignTableRight",
    // 图片
    "rotateImage",
    "resizeImage",
    "resizeImage100",
    "resizeImage75",
    "resizeImage90",
    "resizeImage50",
    "changeImage",
    "clearFormat",
    // 格式化器
    "formatPainter",
    "formatPainterArm",
    "formatPainterApply",
    "formatCodeBlock",
    "normalizeInlineCode",
    // 公式
    "insertMathInline",
    "insertMathBlock",
    "editMath",
    "setMathNumber",
    "convertMath",
    "deleteMath",
    "exitCode",
    // 提示块
    "insertAlertNote",
    "insertAlertTip",
    "insertAlertImportant",
    "insertAlertWarning",
    "insertAlertCaution",
    "showFrontMatter",
    // Mermaid
    "insertMermaid",
    "editMermaid",
    "deleteMermaid",
    // 代码块
    "setCodeBlockLanguage",
    "setCodeBlockLanguageAt",
    "insertCodeBlockWithLanguage",
    "declareCodeLanguage",
    // 表格标题、图片标题、脚注、链接
    "editTableCaption",
    "editImageCaption",
    "insertFootnote",
    "resetFootnoteLabel",
    "clearFootnoteReferences",
    "deleteFootnote",
    "deleteFootnoteReference",
    "removeLink",
    "cancelAlert",
];

/// 命令在只读下是否被拦下。
pub fn is_blocked(read_only: bool, command: &str) -> bool {
    read_only && BLOCKED_COMMANDS.contains(&command)
}

/// 这个路径上能不能写文件。
///
/// 文件已存在:能以写方式打开就算可写(只打开、不写内容,不会截断它)。打不开是只读位之类,
/// 算不可写。文件还不存在:看所在的目录能不能写——「另存为」是新路径,保存之前文件并不存在,
/// 这时要按目录判定,不然刚另存为的文档会被当成不可写。目录也不存在或只读才算不可写。
/// 与 macOS 的 isWritableFile 一致:root 等特权用户除外,系统本身也不按权限位拦。
pub fn file_is_writable(path: &Path) -> bool {
    if std::fs::OpenOptions::new().write(true).open(path).is_ok() {
        return true;
    }
    if path.is_file() {
        // 文件在,却打不开:只读位、属主不对……
        return false;
    }
    // 文件不存在:在目录里试建一个临时文件,建完就删。不替调用方建目录。
    let Some(parent) = path.parent() else { return false };
    if !parent.is_dir() {
        return false;
    }
    let probe = parent.join(format!(".markleaf-writable-probe-{}", std::process::id()));
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// 另存为之后的文档按新文件重新推导。
pub fn state_after_save_as(path: &Path) -> ReadOnlyState {
    ReadOnlyState::after_save_as(file_is_writable(path))
}

/// 对一个已经在标签里打开的可编辑文档发起「以只读方式打开」,等于把那个标签转成只读:
/// 先问一声再转(macOS 与 Windows 一致)。已经只读的、权限只读的都不用问。
pub fn needs_confirmation(existing: ReadOnlyState) -> bool {
    !existing.read_only && !existing.locked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_writable_file_opens_editable_unless_asked_otherwise() {
        assert_eq!(ReadOnlyState::on_open(false, Some(true)), ReadOnlyState::default());
        let asked = ReadOnlyState::on_open(true, Some(true));
        assert!(asked.read_only && !asked.locked, "用户要求的只读可以由菜单解除");
    }

    #[test]
    fn an_unwritable_file_is_read_only_and_locked() {
        let state = ReadOnlyState::on_open(false, Some(false));
        assert!(state.read_only && state.locked);
        // 既是要求的、又不可写:照样锁定。
        assert!(ReadOnlyState::on_open(true, Some(false)).locked);
    }

    #[test]
    fn an_unsaved_document_is_never_locked() {
        let state = ReadOnlyState::on_open(false, None);
        assert!(!state.read_only && !state.locked);
        assert!(!ReadOnlyState::on_open(true, None).locked);
    }

    #[test]
    fn save_as_drops_the_requested_read_only_but_keeps_the_locked_one() {
        assert_eq!(ReadOnlyState::after_save_as(true), ReadOnlyState::default());
        assert!(ReadOnlyState::after_save_as(false).locked);
    }

    #[test]
    fn a_locked_document_cannot_be_made_editable_from_the_menu() {
        let locked = ReadOnlyState { read_only: true, locked: true };
        assert_eq!(locked.toggle(true), Toggle::BlockedFileNotWritable);
        assert_eq!(locked.toggle(false), Toggle::BlockedFileNotWritable);
    }

    #[test]
    fn a_clean_document_just_toggles() {
        let editable = ReadOnlyState::default();
        assert_eq!(editable.toggle(false), Toggle::MakeReadOnly);
        assert_eq!(editable.toggle(true), Toggle::ResolveUnsavedChanges);
        let read_only = ReadOnlyState { read_only: true, locked: false };
        // 只读转回可写:不可能有未保存的修改,直接切。
        assert_eq!(read_only.toggle(false), Toggle::MakeEditable);
        assert_eq!(read_only.toggle(true), Toggle::MakeEditable);
    }

    #[test]
    fn blocked_commands_match_the_macos_list() {
        for command in ["save", "undo", "cut", "paste", "toggleBold", "insertTable", "formatCodeBlock", "removeLink"] {
            assert!(is_blocked(true, command), "{command}");
        }
        // 只读下仍然可用的:查找、导出、视图、转到定义、拷贝。
        for command in [
            "find",
            "findNext",
            "copy",
            "copyMarkdown",
            "selectAll",
            "toggleSourceMode",
            "exportSelection",
            "exportDocument",
            "goToFootnoteDefinition",
            "openLink",
            "setStyle",
        ] {
            assert!(!is_blocked(true, command), "{command}");
        }
        // 可写时什么都不拦。
        assert!(!is_blocked(false, "toggleBold"));
    }

    #[test]
    fn blocked_commands_do_not_overlap_the_kernel_allow_list() {
        // 内核只读时放行的命令,宿主不能拦:否则这些命令在只读下谁也不发。
        for allowed in [
            "find",
            "toggleSourceMode",
            "setStyle",
            "setSourceSelection",
            "findText",
            "findNext",
            "findPrev",
            "findClose",
            "setLanguage",
            "setSourceIndent",
            "setAutoConvertUnsafeEmphasis",
            "setMarkdownEditingSettings",
            "setAutoHideScrollbar",
            "setReadOnly",
            "setEditorFocusMode",
            "setEditorTypewriterMode",
            "setBlockHandleVisible",
            "setCodeHighlightVisible",
            "rerenderAllMermaid",
            "exportSelection",
            "exportMermaidImage",
            "exportDocument",
            "selectAll",
            "scrollToPosition",
            "scrollToSourceHeading",
            "goToFootnoteReference",
            "goToFootnoteDefinition",
            "openLink",
            "viewMathSource",
            "viewMermaidSource",
            "rerenderMermaid",
            "setBlockHighlight",
            "clearBlockHighlight",
            "previewFormat",
            "endContextMenu",
        ] {
            assert!(!BLOCKED_COMMANDS.contains(&allowed), "{allowed} 在内核的只读放行名单里");
        }
    }

    #[test]
    fn writability_follows_the_permission_bits() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("markleaf-readonly-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        let file = dir.join("doc.md");
        std::fs::write(&file, "x").expect("写临时文件");
        let original = std::fs::metadata(&file).expect("读权限").permissions().mode();
        assert!(file_is_writable(&file));
        // 去掉所有写位:只读位生效,应不可写。
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(original & !0o222)).expect("设为只读");
        assert!(!file_is_writable(&file), "只读位已设,应不可写");
        // 恢复原权限位(不是放开成全员可写),临时目录才删得掉。
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(original)).expect("恢复权限");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_as_stays_available_for_read_only_documents() {
        // 只读文档只能另存为不同的文件:这条出路在权限只读时是唯一的一条。
        assert!(!is_blocked(true, "saveAs"), "另存为不能被拦");
        assert!(!is_blocked(true, "open"), "以别的文件打开也不受当前文档只读的影响");
    }

    #[test]
    fn a_new_file_follows_its_directory() {
        // 另存为的落点:保存之前文件还不存在,能不能写由目录决定。
        let dir = std::env::temp_dir().join(format!("markleaf-readonly-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        assert!(file_is_writable(&dir.join("not-yet.md")), "可写目录里的新文件算可写");
        // 目录不存在:没地方写。
        assert!(!file_is_writable(&dir.join("no-such-dir").join("x.md")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_read_only_directory_makes_new_files_unwritable() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("markleaf-readonly-dir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        let mode = std::fs::metadata(&dir).expect("读权限").permissions().mode();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode & !0o222)).expect("目录设为只读");
        let writable = file_is_writable(&dir.join("new.md"));
        // 恢复原权限位,临时目录才删得掉。
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).expect("恢复权限");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!writable, "只读目录里建不了新文件");
    }

    #[test]
    fn opening_read_only_asks_before_converting_an_editable_tab() {
        assert!(needs_confirmation(ReadOnlyState::default()));
        assert!(!needs_confirmation(ReadOnlyState { read_only: true, locked: false }));
        assert!(!needs_confirmation(ReadOnlyState { read_only: true, locked: true }));
    }
}
