// 代码语言选择(对齐 macOS showCodeBlockLanguagePicker):常用语言下拉 + 自定义输入。
use adw::prelude::*;

use super::alert::{boxed_list, present, tr, ConfirmDialog, SelectionGuard};

/// 常用代码语言,与 macOS CodeBlockLanguageCatalog.commonLanguages 同序。
/// 这是便利表而不是白名单:自定义框里可以填任何语言标识。
pub const COMMON_LANGUAGES: [&str; 31] = [
    "swift",
    "c",
    "cpp",
    "objective-c",
    "java",
    "kotlin",
    "python",
    "javascript",
    "typescript",
    "jsx",
    "tsx",
    "html",
    "css",
    "json",
    "yaml",
    "xml",
    "shell",
    "powershell",
    "sql",
    "markdown",
    "verilog",
    "latex",
    "go",
    "rust",
    "php",
    "ruby",
    "r",
    "toml",
    "ini",
    "diff",
    "mermaid",
];

/// 打开选择器时下拉框与自定义框的初始状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InitialSelection {
    /// 当前语言在常用表里(不分大小写):选中它。
    Common(usize),
    /// 当前语言不在表里:填进自定义框。
    Custom(String),
    /// 没有声明语言:选「未指定」。
    Unspecified,
}

/// `unspecified` 是「未指定」这一项的译文(下拉框的第一项)。
pub fn initial_selection(current: &str, unspecified: &str) -> InitialSelection {
    let current = current.trim();
    if current.is_empty() || current == unspecified {
        return InitialSelection::Unspecified;
    }
    match COMMON_LANGUAGES.iter().position(|language| language.eq_ignore_ascii_case(current)) {
        Some(index) => InitialSelection::Common(index),
        None => InitialSelection::Custom(current.to_string()),
    }
}

/// 确认时的语言标识:自定义框优先于下拉;选到「未指定」得到空串(清除语言声明)。
pub fn chosen_language(custom: &str, popup: &str, unspecified: &str) -> String {
    let custom = custom.trim();
    let chosen = if custom.is_empty() { popup.trim() } else { custom };
    if chosen == unspecified { String::new() } else { chosen.to_string() }
}

/// 弹出代码语言选择;确认时把语言标识交给 `on_pick`(空串表示清除声明),
/// 取消或关闭不做任何事。
pub fn pick_code_language(
    parent: &impl IsA<gtk::Widget>,
    lang: &str,
    current: &str,
    guard: &SelectionGuard,
    on_pick: impl FnOnce(String) + 'static,
) {
    let unspecified = tr(lang, "未指定");
    let names: Vec<String> = std::iter::once(unspecified.clone())
        .chain(COMMON_LANGUAGES.iter().map(|language| language.to_string()))
        .collect();
    let model = gtk::StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let popup = adw::ComboRow::builder().title(tr(lang, "代码语言")).model(&model).build();
    let custom = adw::EntryRow::builder().title(tr(lang, "自定义语言（可选）")).build();
    match initial_selection(current, &unspecified) {
        InitialSelection::Common(index) => popup.set_selected(index as u32 + 1),
        InitialSelection::Custom(language) => custom.set_text(&language),
        InitialSelection::Unspecified => popup.set_selected(0),
    }

    // 确认时读下拉与自定义框的最终值:闭包各拿一份克隆,对话框参数里借用的是外面那两个。
    let on_confirm = {
        let popup = popup.clone();
        let custom = custom.clone();
        move || {
            let shown = popup
                .selected_item()
                .and_then(|item| item.downcast::<gtk::StringObject>().ok())
                .map(|item| item.string().to_string())
                .unwrap_or_default();
            on_pick(chosen_language(&custom.text(), &shown, &unspecified));
        }
    };
    let ConfirmDialog { dialog, .. } = ConfirmDialog::new(
        &tr(lang, "代码语言"),
        Some(&tr(lang, "选择代码块语言；选择“未指定”可清除语言声明。")),
        lang,
        &boxed_list(&[popup.upcast_ref::<gtk::Widget>(), custom.upcast_ref::<gtk::Widget>()]),
        Some(&popup),
        on_confirm,
    );
    present(&dialog, parent, guard);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_languages_match_the_macos_catalog() {
        assert_eq!(COMMON_LANGUAGES.len(), 31);
        assert_eq!(&COMMON_LANGUAGES[..3], ["swift", "c", "cpp"]);
        assert_eq!(COMMON_LANGUAGES.last(), Some(&"mermaid"));
    }

    #[test]
    fn the_current_language_decides_the_initial_selection() {
        // 常用表里的语言(不分大小写)直接选中。
        assert_eq!(initial_selection("Rust", "未指定"), InitialSelection::Common(23));
        assert_eq!(initial_selection("  python ", "Unspecified"), InitialSelection::Common(6));
        // 表里没有的语言填进自定义框。
        assert_eq!(initial_selection("nim", "未指定"), InitialSelection::Custom("nim".to_string()));
        // 没有声明语言,或内核报的就是「未指定」:选第一项。
        assert_eq!(initial_selection("", "未指定"), InitialSelection::Unspecified);
        assert_eq!(initial_selection("未指定", "未指定"), InitialSelection::Unspecified);
    }

    #[test]
    fn the_custom_field_wins_and_unspecified_clears() {
        assert_eq!(chosen_language("", "rust", "未指定"), "rust");
        assert_eq!(chosen_language("  nim  ", "rust", "未指定"), "nim");
        // 自定义框里只填了空白:不算自定义。
        assert_eq!(chosen_language("   ", "rust", "未指定"), "rust");
        // 选到「未指定」得到空串,内核据此清除语言声明。
        assert_eq!(chosen_language("", "未指定", "未指定"), "");
        assert_eq!(chosen_language("", "  ", "未指定"), "");
    }
}
