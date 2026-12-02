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
        ("indentListItem", "<Control>bracketright"),
        ("outdentListItem", "<Control>bracketleft"),
        ("openFolder", "<Control><Shift>o"),
        ("closeFolder", "<Control><Alt>q"),
        ("toggleSidebar", "<Control><Alt>z"),
        ("toggleStatusBar", "<Control><Alt>x"),
        ("toggleEditorFocusMode", "F8"),
        ("toggleTypewriterMode", "F9"),
        ("sourceMode", "<Control><Alt>u"),
        ("toggleFocusMode", "<Control><Shift>f"),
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
    table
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

    /// 应用设置里的自定义映射(在默认表之上)。
    pub fn apply_custom(&mut self, custom: &std::collections::HashMap<String, String>) {
        for (command, accel) in custom {
            if self.bind(command, accel).is_err() {
                eprintln!("[shortcuts] 跳过冲突的自定义键位 {command}={accel}");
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
            .find(|(id, existing)| *id != command && existing == &normalized)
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
        self.custom.remove(command);
    }
}
