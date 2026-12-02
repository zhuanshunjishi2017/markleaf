// 快捷键表测试:默认键位对齐桌面、自定义覆盖、冲突检测、accel 解析。
use markleaf::ui::shortcuts::{default_table, resolve_accel, ShortcutConflict};

#[test]
fn defaults_follow_the_macos_catalog() {
    let table = default_table();
    // 每个默认键位都等于 macOS ShortcutCatalog 的键位,只把 Command 换成 Control、Option 换成 Alt。
    // 例外:重做跟随 Windows 用 Ctrl+Shift+Z;引用在 macOS 是 Command+Control+Q,
    // 换成 Control 后会等于退出键,这里用 Ctrl+Shift+Q。
    let expected: &[(&str, &str)] = &[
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
    for (command, accel) in expected {
        assert_eq!(table.accel_for(command).as_deref(), Some(*accel), "default for {command}");
    }
    assert_eq!(table.accel_for("formatPainterApply"), None, "Linux has no format painter apply command");
}

#[test]
fn custom_override_replaces_default() {
    let mut table = default_table();
    table.bind("save", "<Alt>s").expect("无冲突");
    assert_eq!(table.accel_for("save").as_deref(), Some("<Alt>s"));
}

#[test]
fn conflict_detected_when_accel_already_used() {
    let mut table = default_table();
    // <Control>s 已被 save 占用。
    assert_eq!(
        table.bind("find", "<Control>s"),
        Err(ShortcutConflict { command: "save".into(), accel: "<Control>s".into() })
    );
    // 清除既有绑定后允许重派。
    table.clear_accel("save");
    assert_eq!(table.bind("find", "<Control>s"), Ok(()));
}

#[test]
fn accel_string_normalizes_order() {
    // 显示用字符串与解析等价(顺序无关)。
    assert_eq!(resolve_accel("<Shift><Control>p"), Some(("<Control><Shift>p".into(), "p".into())));
    assert_eq!(resolve_accel("<Control>p"), Some(("<Control>p".into(), "p".into())));
    assert_eq!(resolve_accel("p"), Some(("p".into(), "p".into())), "无修饰键返回完整 accel");
    assert_eq!(resolve_accel("<Control><Control>p"), None, "重复修饰键拒绝");
    assert_eq!(resolve_accel("<Control>"), None, "空键拒绝");
}
