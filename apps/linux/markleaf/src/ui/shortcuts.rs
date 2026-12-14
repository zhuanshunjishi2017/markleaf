// 快捷键系统:默认表(对齐 macOS ShortcutSettings,Ctrl 代替 Cmd)、
// 自定义覆盖、冲突检测、GTK accel 字符串解析。
// 设置持久化走 settings.shortcuts(命令 id → accel 字符串)。

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutConflict {
    pub command: String,
    pub accel: String,
}

/// 解析 GTK accel 字符串 → (规范化修饰串, 键);非法输入返回 None。
pub fn resolve_accel(accel: &str) -> Option<(String, String)> {
    let mut ctrl = false;
    let mut shift = false;
    let mut alt = false;
    let key: Option<String> = None;
    let mut rest = accel;
    while let Some(start) = rest.find('<') {
        let after = &rest[start + 1..];
        let end = after.find('>')?;
        let modifier = &after[..end];
        match modifier {
            "Control" if !ctrl => ctrl = true,
            "Shift" if !shift => shift = true,
            "Alt" if !alt => alt = true,
            _ => return None, // 未知或重复修饰键。
        }
        rest = &after[end + 1..];
    }
    let key = key.or_else(|| {
        let trimmed = rest.trim();
        if trimmed.is_empty() || trimmed.contains('<') {
            None
        } else {
            Some(trimmed.to_string())
        }
    })?;
    // 规范化顺序:Control → Shift → Alt;返回完整 accel(修饰串+键)。
    let mut normalized = String::new();
    if ctrl {
        normalized.push_str("<Control>");
    }
    if shift {
        normalized.push_str("<Shift>");
    }
    if alt {
        normalized.push_str("<Alt>");
    }
    normalized.push_str(&key);
    Some((normalized, key))
}

/// 默认键位表:以 macOS ShortcutCatalog 为准,只把 Command 换成 Control、Option 换成 Alt。
/// 唯一的例外是「重做」:Windows 保留 Ctrl+Y 的平台惯例,这里跟随 Windows 用 Ctrl+Shift+Z;
/// 「引用」在 macOS 是 Command+Control+Q,换成 Control 后会和退出冲突,改用 Ctrl+Shift+Q。
pub fn default_table() -> ShortcutTable {
    let defaults: &[(&str, &str)] = &[
        ("new", "<Control>n"),
        ("newPlainText", "<Control><Alt>n"),
        ("newWindow", "<Control><Shift>N"),
        ("open", "<Control>o"),
        ("save", "<Control>s"),
        ("saveAll", "<Control><Alt>s"),
        ("saveAs", "<Control><Shift>S"),
        ("export", "<Control><Shift>e"),
        ("print", "<Control>p"),
        ("undo", "<Control>z"),
        ("redo", "<Control><Shift>Z"),
        ("cut", "<Control>x"),
        ("copy", "<Control>c"),
        ("paste", "<Control>v"),
        ("find", "<Control>f"),
        ("replace", "<Control>h"),
        ("pastePlainText", "<Control><Shift>V"),
        ("selectAll", "<Control>a"),
        ("toggleBold", "<Control>b"),
        ("toggleItalic", "<Control>i"),
        ("toggleUnderline", "<Control>u"),
        ("toggleStrike", "<Control>d"),
        ("toggleCode", "<Control><Alt>grave"),
        ("toggleHighlight", "<Control><Shift>h"),
        ("clearFormat", "<Control>backslash"),
        ("formatPainter", "<Control><Shift>c"),
        ("insertLink", "<Control>k"),
        ("insertMathInline", "<Control><Alt>m"),
        ("insertMathBlock", "<Control><Shift>m"),
        ("insertHorizontalRule", "<Control><Shift>l"),
        ("insertFootnote", "<Control><Alt>f"),
        ("insertTable", "<Control>t"),
        ("promoteHeading", "<Control><Alt>period"),
        ("demoteHeading", "<Control><Alt>comma"),
        ("setParagraph", "<Control><Shift>0"),
        ("setHeading1", "<Control>1"),
        ("setHeading2", "<Control>2"),
        ("setHeading3", "<Control>3"),
        ("setHeading4", "<Control>4"),
        ("setHeading5", "<Control>5"),
        ("setHeading6", "<Control>6"),
        ("toggleBlockquote", "<Control><Shift>Q"),
        ("toggleCodeBlock", "<Control><Shift>k"),
        ("formatCodeBlock", "<Shift><Alt>f"),
        ("toggleBulletList", "<Control><Shift>bracketright"),
        ("toggleOrderedList", "<Control><Shift>bracketleft"),
        ("toggleTaskList", "<Control><Alt>t"),
        ("restoreClosedTab", "<Control><Shift>T"),
        // 标签页:macOS 的 tabPrevious / tabNext;Ctrl+W、Ctrl+Shift+Tab 与下面的 Alt+1–9 取自
        // Windows(两端取并集)。macOS 的「关闭其他标签」没有快捷键,Windows 给它的是 Ctrl+Shift+W,
        // 那个键在 Linux 上是「关闭窗口」(ui::window::install_actions),所以这里用 Ctrl+Alt+W:
        // 比 Ctrl+W 多一个 Alt,表示关的范围更大,与 closeFolder 的 Ctrl+Alt+Q 同一种做法。
        ("tabPrevious", "<Control><Shift>Tab"),
        ("tabNext", "<Control>Tab"),
        ("closeCurrentTab", "<Control>w"),
        ("closeOtherTabs", "<Control><Alt>w"),
        ("switchToTab1", "<Alt>1"),
        ("switchToTab2", "<Alt>2"),
        ("switchToTab3", "<Alt>3"),
        ("switchToTab4", "<Alt>4"),
        ("switchToTab5", "<Alt>5"),
        ("switchToTab6", "<Alt>6"),
        ("switchToTab7", "<Alt>7"),
        ("switchToTab8", "<Alt>8"),
        ("switchToTab9", "<Alt>9"),
        ("indentListItem", "<Control>bracketright"),
        ("outdentListItem", "<Control>bracketleft"),
        ("openFolder", "<Control><Shift>o"),
        ("closeFolder", "<Control><Alt>q"),
        // 关闭窗口与退出:各有专用动作(win.close-window、app.quit),键登记在那些动作上;
        // 表里有它们是为了别的命令(包括用户自定义的)不能占用这两个键。
        ("closeWindow", "<Control><Shift>w"),
        ("quit", "<Control>q"),
        ("toggleSidebar", "<Control><Alt>z"),
        ("toggleStatusBar", "<Control><Alt>x"),
        ("toggleEditorFocusMode", "F8"),
        ("toggleTypewriterMode", "F9"),
        ("sourceMode", "<Control><Alt>u"),
        ("toggleFocusMode", "<Control><Shift>f"),
        ("toggleFullScreen", "F11"),
        ("zoomIn", "<Control>plus"),
        ("zoomOut", "<Control>minus"),
        ("showThemeSettings", "<Shift><Alt>t"),
        ("resetZoom", "<Control>0"),
    ];
    let mut table = ShortcutTable::default();
    for (command, accel) in defaults {
        table
            .bind(command, accel)
            .expect("默认表内部无冲突");
    }
    // bind 会把键位记进自定义表;默认表本身不是「用户覆盖」,清掉后 custom_bindings
    // 才只包含用户改过的命令(窗口整表写回设置时靠这个)。
    table.custom.clear();
    table
}


/// 快捷键窗口里列出的命令,顺序与菜单大致一致。
pub const COMMANDS: &[&str] = &[
    "new",
    "newPlainText",
    "newWindow",
    "open",
    "save",
    "saveAll",
    "saveAs",
    "export",
    "print",
    "undo",
    "redo",
    "cut",
    "copy",
    "paste",
    "find",
    "replace",
    "pastePlainText",
    "selectAll",
    "toggleBold",
    "toggleItalic",
    "toggleUnderline",
    "toggleStrike",
    "toggleCode",
    "toggleHighlight",
    "clearFormat",
    "formatPainter",
    "insertLink",
    "insertMathInline",
    "insertMathBlock",
    "insertHorizontalRule",
    "insertFootnote",
    "insertTable",
    "promoteHeading",
    "demoteHeading",
    "setParagraph",
    "setHeading1",
    "setHeading2",
    "setHeading3",
    "setHeading4",
    "setHeading5",
    "setHeading6",
    "toggleBlockquote",
    "toggleCodeBlock",
    "formatCodeBlock",
    "toggleBulletList",
    "toggleOrderedList",
    "toggleTaskList",
    "restoreClosedTab",
    "tabPrevious",
    "tabNext",
    "closeCurrentTab",
    "closeOtherTabs",
    "switchToTab1",
    "switchToTab2",
    "switchToTab3",
    "switchToTab4",
    "switchToTab5",
    "switchToTab6",
    "switchToTab7",
    "switchToTab8",
    "switchToTab9",
    "indentListItem",
    "outdentListItem",
    "openFolder",
    "closeFolder",
    "closeWindow",
    "quit",
    "toggleSidebar",
    "toggleStatusBar",
    "toggleEditorFocusMode",
    "toggleTypewriterMode",
    "sourceMode",
    "toggleFocusMode",
    "toggleFullScreen",
    "zoomIn",
    "zoomOut",
    "showThemeSettings",
    "resetZoom",
];

/// 命令 id → 快捷键窗口里显示的名字(简体原文为键,经 tr 翻译)。
pub fn command_title(command: &str) -> &'static str {
    match command {
        "new" => "新建",
        "newPlainText" => "新建纯文本",
        "newWindow" => "新建窗口",
        "open" => "打开",
        "save" => "保存",
        "saveAll" => "保存全部",
        "saveAs" => "另存为",
        "export" => "导出",
        "print" => "打印",
        "undo" => "撤销",
        "redo" => "重做",
        "cut" => "剪切",
        "copy" => "拷贝",
        "paste" => "粘贴",
        "find" => "查找与替换",
        "replace" => "替换",
        "pastePlainText" => "粘贴为纯文本",
        "selectAll" => "全选",
        "toggleBold" => "加粗",
        "toggleItalic" => "斜体",
        "toggleUnderline" => "下划线",
        "toggleStrike" => "删除线",
        "toggleCode" => "行内代码",
        "toggleHighlight" => "高亮",
        "clearFormat" => "清除格式",
        "formatPainter" => "格式刷",
        "insertLink" => "插入超链接",
        "insertMathInline" => "行内公式",
        "insertMathBlock" => "块级公式",
        "insertHorizontalRule" => "水平线",
        "insertFootnote" => "插入脚注",
        "insertTable" => "插入表格",
        "promoteHeading" => "提升标题级别",
        "demoteHeading" => "降低标题级别",
        "setParagraph" => "正文",
        "setHeading1" => "一级标题",
        "setHeading2" => "二级标题",
        "setHeading3" => "三级标题",
        "setHeading4" => "四级标题",
        "setHeading5" => "五级标题",
        "setHeading6" => "六级标题",
        "toggleBlockquote" => "引用",
        "toggleCodeBlock" => "代码块",
        "formatCodeBlock" => "格式化代码块",
        "toggleBulletList" => "无序列表",
        "toggleOrderedList" => "有序列表",
        "toggleTaskList" => "任务列表",
        "restoreClosedTab" => "重新打开关闭的标签",
        "tabPrevious" => "上一个标签",
        "tabNext" => "下一个标签",
        "closeCurrentTab" => "关闭当前标签页",
        "closeOtherTabs" => "关闭其他标签",
        "switchToTab1" => "切换到标签 1",
        "switchToTab2" => "切换到标签 2",
        "switchToTab3" => "切换到标签 3",
        "switchToTab4" => "切换到标签 4",
        "switchToTab5" => "切换到标签 5",
        "switchToTab6" => "切换到标签 6",
        "switchToTab7" => "切换到标签 7",
        "switchToTab8" => "切换到标签 8",
        "switchToTab9" => "切换到标签 9",
        "indentListItem" => "增加列表缩进",
        "outdentListItem" => "减少列表缩进",
        "openFolder" => "打开文件夹",
        "closeFolder" => "关闭文件夹",
        "closeWindow" => "关闭窗口",
        "quit" => "退出 MarkLeaf",
        "toggleSidebar" => "显示侧栏",
        "toggleStatusBar" => "显示状态栏",
        "toggleEditorFocusMode" => "段落专注模式",
        "toggleTypewriterMode" => "打字机模式",
        "sourceMode" => "源码模式",
        "toggleFocusMode" => "最简模式",
        "toggleFullScreen" => "全屏幕模式",
        "zoomIn" => "放大",
        "zoomOut" => "缩小",
        "showThemeSettings" => "主题设置…",
        "resetZoom" => "重置为100%",
        _ => "",
    }
}

#[derive(Debug, Default, Clone)]
pub struct ShortcutTable {
    /// 命令 id → 规范化 accel(如 <Control><Shift>s)。
    bindings: Vec<(String, String)>,
    /// 自定义覆盖的命令集合(设置持久化来源)。
    custom: std::collections::HashMap<String, String>,
}

impl ShortcutTable {
    pub fn accel_for(&self, command: &str) -> Option<String> {
        self.bindings
            .iter()
            .find(|(id, _)| id == command)
            .map(|(_, accel)| accel.clone())
    }

    /// 全部绑定(命令 id, 规范化 accel)。窗口层用它把每个命令挂到 win.command::<id> 上。
    pub fn bindings(&self) -> impl Iterator<Item = (&str, &str)> {
        self.bindings.iter().map(|(id, accel)| (id.as_str(), accel.as_str()))
    }

    pub fn custom_bindings(&self) -> &std::collections::HashMap<String, String> {
        &self.custom
    }

    /// 应用设置里的自定义映射(在默认表之上)。空串表示用户清掉了这个快捷键。
    pub fn apply_custom(&mut self, custom: &std::collections::HashMap<String, String>) {
        // 先释放整批旧键，再应用新键。否则交换两个键或复用清掉的键时，
        // 重启后的结果会依赖 HashMap 遍历顺序。
        let mut entries: Vec<_> = custom.iter().collect();
        entries.sort_unstable_by_key(|(command, _)| *command);
        let previous = self.bindings.clone();
        self.bindings.retain(|(command, _)| !custom.contains_key(command));
        for (command, accel) in entries {
            if accel.is_empty() {
                self.clear_accel(command);
            } else if self.bind(command, accel).is_err() {
                eprintln!("[shortcuts] 跳过冲突的自定义键位 {command}={accel}");
            }
        }
        for (command, accel) in previous {
            if custom.contains_key(&command) && !custom[&command].is_empty()
                && !self.bindings.iter().any(|(id, key)| id == &command || key.eq_ignore_ascii_case(&accel))
            {
                self.bindings.push((command, accel));
            }
        }
    }

    /// 绑定命令;accel 已被其他命令占用时返回冲突。
    pub fn bind(&mut self, command: &str, accel: &str) -> Result<(), ShortcutConflict> {
        let Some((normalized, _key)) = resolve_accel(accel) else {
            return Err(ShortcutConflict {
                command: "invalid".to_string(),
                accel: accel.to_string(),
            });
        };
        let command = command.to_string();
        // 冲突检测:同一 accel 已被其他命令占用。
        if let Some((owner, _)) = self
            .bindings
            .iter()
            .find(|(id, existing)| *id != command && existing.eq_ignore_ascii_case(&normalized))
        {
            return Err(ShortcutConflict {
                command: owner.clone(),
                accel: accel.to_string(),
            });
        }
        self.bindings.retain(|(id, _)| id != &command);
        self.bindings.push((command.clone(), normalized));
        self.custom.insert(command, accel.to_string());
        Ok(())
    }

    pub fn clear_accel(&mut self, command: &str) {
        self.bindings.retain(|(id, _)| id != command);
        // 空串留在自定义表里:设置持久化时才能把「清掉」这件事带回去。
        self.custom.insert(command.to_string(), String::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_default_shortcut_has_a_display_title() {
        let table = default_table();
        for (command, _) in table.bindings() {
            assert!(!command_title(command).is_empty(), "{command} 没有快捷键标题");
            assert!(COMMANDS.contains(&command), "{command} 不在快捷键窗口的命令表里");
        }
        // 标题不重名,窗口里才认得出是哪条命令。
        let mut titles: Vec<&str> = COMMANDS.iter().map(|command| command_title(command)).collect();
        assert!(titles.iter().all(|title| !title.is_empty()));
        let count = titles.len();
        titles.sort_unstable();
        titles.dedup();
        assert_eq!(titles.len(), count, "快捷键标题有重复");
    }

    #[test]
    fn the_default_table_has_no_internal_conflict() {
        // default_table() 里每条绑定都 expect 不冲突;这里把整张表再过一遍,冲突时报出是谁和谁。
        let table = default_table();
        let bindings: Vec<(&str, &str)> = table.bindings().collect();
        for (index, (command, accel)) in bindings.iter().enumerate() {
            for (other, other_accel) in &bindings[..index] {
                assert_ne!(accel, other_accel, "{command} 与 {other} 用了同一个键位 {accel}");
            }
        }
    }

    #[test]
    fn tab_shortcuts_match_the_desktop_union() {
        // macOS:上一个 / 下一个标签(Ctrl+Tab,代替 Cmd+Tab)与重新打开关闭的标签。
        // Windows 多出来的:关闭当前标签、切换到标签页 1–9。两端取并集。
        let table = default_table();
        for (command, accel) in [
            ("tabPrevious", "<Control><Shift>Tab"),
            ("tabNext", "<Control>Tab"),
            ("closeCurrentTab", "<Control>w"),
            ("restoreClosedTab", "<Control><Shift>T"),
            ("switchToTab1", "<Alt>1"),
            ("switchToTab5", "<Alt>5"),
            ("switchToTab9", "<Alt>9"),
        ] {
            assert_eq!(table.accel_for(command).as_deref(), Some(accel), "{command} 的键位应是 {accel}");
        }
    }

    #[test]
    fn close_window_and_close_other_tabs_have_separate_shortcuts() {
        // 「关闭窗口」的键也在表里:别的命令(包括用户自定义的)再想占 Ctrl+Shift+W 时,
        // 冲突检测才看得到。「关闭其他标签」是 Ctrl+Alt+W。
        let mut table = default_table();
        assert_eq!(table.accel_for("closeWindow").as_deref(), Some("<Control><Shift>w"));
        assert_eq!(table.accel_for("closeOtherTabs").as_deref(), Some("<Control><Alt>w"));
        let conflict = table.bind("toggleBold", "<Control><Shift>w").expect_err("Ctrl+Shift+W 已被关闭窗口占用");
        assert_eq!(conflict.command, "closeWindow");
        // 「退出」(文件菜单末尾)是 Ctrl+Q,同样占着位。
        assert_eq!(table.accel_for("quit").as_deref(), Some("<Control>q"));
        let conflict = table.bind("toggleItalic", "<Control>q").expect_err("Ctrl+Q 已被退出占用");
        assert_eq!(conflict.command, "quit");
    }

    #[test]
    fn a_taken_accel_is_reported_as_a_conflict() {
        let mut table = default_table();
        // Ctrl+W 已经给了「关闭当前标签」:再绑给别人报冲突,原来的绑定不动。
        assert_eq!(table.bind("toggleBold", "<Shift><Control>s").unwrap_err().command, "saveAs");
        let conflict = table.bind("toggleBold", "<Control>w").expect_err("Ctrl+W 已被占用");
        assert_eq!(conflict.command, "closeCurrentTab");
        assert_eq!(conflict.accel, "<Control>w");
        assert_eq!(table.accel_for("toggleBold").as_deref(), Some("<Control>b"));
        // 同一个命令重绑自己原来的键不算冲突。
        assert!(table.bind("toggleBold", "<Control>b").is_ok());
    }

    #[test]
    fn accels_are_normalized_before_they_are_compared() {
        // 修饰键的顺序与大小写不固定,比较前先规范化:Control → Shift → Alt。
        assert_eq!(resolve_accel("<Shift><Control>s"), Some(("<Control><Shift>s".to_string(), "s".to_string())));
        assert_eq!(resolve_accel("<Alt><Control>1"), Some(("<Control><Alt>1".to_string(), "1".to_string())));
        // 未知或重复的修饰键不接受。
        assert_eq!(resolve_accel("<Super>s"), None);
        assert_eq!(resolve_accel("<Control><Control>s"), None);
        assert_eq!(resolve_accel("<Control>"), None);
        // 规范化之后相同的两个键会冲突。
        let mut table = ShortcutTable::default();
        assert!(table.bind("a", "<Shift><Control>s").is_ok());
        assert_eq!(table.bind("b", "<Control><Shift>s").unwrap_err().command, "a");
    }

    #[test]
    fn every_display_title_belongs_to_a_default_binding() {
        // 窗口按 COMMANDS 逐行列出,实际加速键按默认表重挂;两张表必须一一对应,
        // 否则窗口里会出现一个永远录不上的行。
        let table = default_table();
        for command in COMMANDS {
            assert!(table.accel_for(command).is_some(), "{command} 不在默认快捷键表里");
        }
        assert_eq!(COMMANDS.len(), table.bindings().count(), "命令表与默认表的条数不一致");
    }

    #[test]
    fn clearing_a_shortcut_keeps_the_override() {
        // 「清掉」要作为空串留在自定义表里:窗口把 custom_bindings 整张写回设置时,
        // 别的命令的新键位不能顺手把这个清掉恢复成默认。
        let mut table = default_table();
        table.clear_accel("save");
        assert_eq!(table.accel_for("save"), None);
        assert_eq!(table.custom_bindings().get("save").map(String::as_str), Some(""));
        // 再应用一次设置里的空串,仍然是清掉的状态。
        table.apply_custom(&table.custom_bindings().clone());
        assert_eq!(table.accel_for("save"), None);
    }

    #[test]
    fn restored_shortcuts_can_swap_and_reuse_cleared_keys() {
        let mut table = default_table();
        table.apply_custom(&[
            ("save".into(), "<Control>o".into()),
            ("open".into(), "<Control>s".into()),
            ("quit".into(), String::new()),
            ("toggleFullScreen".into(), "<Control>q".into()),
            ("copy".into(), "<Control>v".into()),
        ].into());
        assert_eq!(table.accel_for("save").as_deref(), Some("<Control>o"));
        assert_eq!(table.accel_for("open").as_deref(), Some("<Control>s"));
        assert_eq!(table.accel_for("quit"), None);
        assert_eq!(table.accel_for("toggleFullScreen").as_deref(), Some("<Control>q"));
        assert_eq!(table.accel_for("copy").as_deref(), Some("<Control>c"));
    }

    #[test]
    fn apply_custom_overrides_and_clears_defaults() {
        let mut settings = crate::data::settings::AppSettings::default();
        settings.shortcuts.insert("save".to_string(), "<Control><Alt>e".to_string());
        settings.shortcuts.insert("copy".to_string(), String::new());
        let table = crate::app::shortcuts(&settings);
        assert_eq!(table.accel_for("save").as_deref(), Some("<Control><Alt>e"));
        assert_eq!(table.accel_for("copy"), None);
        // 没被自定义的命令保持默认。
        assert_eq!(table.accel_for("paste").as_deref(), Some("<Control>v"));
    }
}
