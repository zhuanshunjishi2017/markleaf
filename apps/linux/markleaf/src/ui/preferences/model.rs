// 偏好设置的纯逻辑:页面范围、枚举选项与恢复默认。
// GTK 控件只读写 AppSettings;哪些键属于哪一页、非法选项如何回落,在这里钉死。
use crate::data::session::StartupAction;
use crate::data::settings::AppSettings;
use crate::documents::controller::ENCODING_CHOICES;

/// 与 macOS 相同的五个分类;顺序就是偏好窗口里的顺序。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreferencesPage {
    File,
    Editor,
    Appearance,
    General,
    Images,
}

impl PreferencesPage {
    pub const ALL: [Self; 5] = [Self::File, Self::Editor, Self::Appearance, Self::General, Self::Images];

    pub const fn index(self) -> usize {
        match self {
            Self::File => 0,
            Self::Editor => 1,
            Self::Appearance => 2,
            Self::General => 3,
            Self::Images => 4,
        }
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::File)
    }
}

/// 只恢复当前页拥有的键。最近项目、会话位置、已关闭标签和用户快捷键不属于
/// 任何一页,恢复默认不能碰它们。
pub fn restore_page_defaults(settings: &mut AppSettings, page: PreferencesPage) {
    let defaults = AppSettings::default();
    match page {
        PreferencesPage::File => {
            settings.startup_action = defaults.startup_action;
            settings.external_file_open_mode = defaults.external_file_open_mode;
            settings.workspace_open_in_new_tab = defaults.workspace_open_in_new_tab;
            settings.auto_save_enabled = defaults.auto_save_enabled;
            settings.save_on_document_switch = defaults.save_on_document_switch;
            settings.snapshot_interval_seconds = defaults.snapshot_interval_seconds;
            settings.default_encoding = defaults.default_encoding;
            settings.new_line_style = defaults.new_line_style;
            settings.record_recent_files = defaults.record_recent_files;
            settings.record_recent_folders = defaults.record_recent_folders;
        }
        PreferencesPage::Editor => {
            settings.multi_tab_enabled = defaults.multi_tab_enabled;
            settings.visual_line_height = defaults.visual_line_height;
            settings.visual_font_size = defaults.visual_font_size;
            settings.visual_max_content_width = defaults.visual_max_content_width;
            settings.visual_ignore_max_width = defaults.visual_ignore_max_width;
            settings.visual_adaptive_justification = defaults.visual_adaptive_justification;
            settings.allow_table_column_resize = defaults.allow_table_column_resize;
            settings.visual_cjk_auto_spacing = defaults.visual_cjk_auto_spacing;
            settings.source_font_size = defaults.source_font_size;
            settings.source_font_family = defaults.source_font_family;
            settings.source_cjk_font_family = defaults.source_cjk_font_family;
            settings.cjk_language_tag = defaults.cjk_language_tag;
            settings.show_paragraph_block_handle = defaults.show_paragraph_block_handle;
            settings.inline_common_actions = defaults.inline_common_actions;
            settings.source_indent_width = defaults.source_indent_width;
            settings.exit_block_on_empty_enter = defaults.exit_block_on_empty_enter;
            settings.use_shift_enter_hard_break = defaults.use_shift_enter_hard_break;
            settings.escape_literal_symbols = defaults.escape_literal_symbols;
            settings.escape_markdown_literal_symbols = defaults.escape_markdown_literal_symbols;
            settings.code_block_spellcheck = defaults.code_block_spellcheck;
            settings.markdown_code_fence = defaults.markdown_code_fence;
            settings.markdown_emphasis_marker = defaults.markdown_emphasis_marker;
            settings.markdown_bullet_marker = defaults.markdown_bullet_marker;
            settings.restore_zoom_on_open = defaults.restore_zoom_on_open;
            settings.ctrl_wheel_zoom = defaults.ctrl_wheel_zoom;
        }
        PreferencesPage::Appearance => {
            settings.markdown_style = defaults.markdown_style;
            settings.color_theme = defaults.color_theme;
            settings.default_light_theme_id = defaults.default_light_theme_id;
            settings.default_dark_theme_id = defaults.default_dark_theme_id;
            settings.follow_system_theme = defaults.follow_system_theme;
            settings.show_code_highlight = defaults.show_code_highlight;
            settings.auto_hide_scrollbars = defaults.auto_hide_scrollbars;
            settings.menu_bar_visible = defaults.menu_bar_visible;
            settings.top_most_window = defaults.top_most_window;
            settings.status_bar = defaults.status_bar;
        }
        PreferencesPage::General => {
            settings.display_language = defaults.display_language;
            settings.auto_check_for_updates = defaults.auto_check_for_updates;
        }
        PreferencesPage::Images => {
            settings.clipboard_image_handling = defaults.clipboard_image_handling;
            settings.file_image_handling = defaults.file_image_handling;
            settings.image_default_directory = defaults.image_default_directory;
            settings.use_relative_paths = defaults.use_relative_paths;
            settings.prefix_relative_with_dot_slash = defaults.prefix_relative_with_dot_slash;
        }
    }
    settings.normalize();
}

pub fn startup_action_at(index: u32) -> StartupAction {
    match index {
        0 => StartupAction::NewDocument,
        1 => StartupAction::OpenLastWorkspace,
        _ => StartupAction::RestoreSession,
    }
}

pub fn startup_action_index(action: StartupAction) -> u32 {
    match action {
        StartupAction::NewDocument => 0,
        StartupAction::OpenLastWorkspace => 1,
        StartupAction::RestoreSession => 2,
    }
}

pub fn default_encoding_at(index: u32) -> &'static str {
    ENCODING_CHOICES.get(index as usize).copied().unwrap_or("UTF-8")
}

pub fn default_encoding_index(value: &str) -> u32 {
    ENCODING_CHOICES.iter().position(|choice| *choice == value).unwrap_or(0) as u32
}

pub fn new_line_at(index: u32) -> &'static str {
    if index == 0 { "crlf" } else { "lf" }
}

pub fn new_line_index(value: &str) -> u32 {
    if value == "crlf" { 0 } else { 1 }
}

/// 空串是「跟随系统」,后面四项与桌面端的语言列表同序。
pub fn language_at(index: u32) -> &'static str {
    match index {
        1 => "zh-Hans",
        2 => "zh-Hant",
        3 => "en-US",
        4 => "ja-JP",
        _ => "",
    }
}

pub fn language_index(value: &str) -> u32 {
    match value {
        "zh-Hans" => 1,
        "zh-Hant" => 2,
        "en-US" => 3,
        "ja-JP" => 4,
        _ => 0,
    }
}

/// 剪贴板图片的默认目录是系统图片目录;文件图片只能引用原位置或复制到资源目录。
pub fn image_handling_at(index: u32, clipboard: bool) -> &'static str {
    match (index, clipboard) {
        (0, true) => "saveToDefault",
        (0, false) => "referenceOriginal",
        _ => "copyToAssets",
    }
}

pub fn image_handling_index(value: &str, clipboard: bool) -> u32 {
    let copied = value == "copyToAssets";
    if clipboard { u32::from(copied) } else { u32::from(!copied) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::session::StartupAction;
    use crate::data::settings::AppSettings;

    #[test]
    fn restoring_a_page_keeps_other_pages_and_user_data() {
        // 恢复「文件」不能顺手改掉外观、最近项目、会话位置或用户快捷键。
        let mut settings = AppSettings {
            startup_action: StartupAction::NewDocument,
            multi_tab_enabled: false,
            workspace_open_in_new_tab: false,
            auto_save_enabled: true,
            save_on_document_switch: false,
            snapshot_interval_seconds: 99,
            default_encoding: "GBK".into(),
            new_line_style: "crlf".into(),
            record_recent_files: false,
            record_recent_folders: false,
            recent_files: vec![crate::data::settings::RecentEntry { path: "/a.md".into(), name: "a.md".into(), at: 1 }],
            last_file: Some("/a.md".into()),
            shortcuts: [("save".into(), "<Control><Shift>s".into())].into(),
            show_code_highlight: false,
            visual_font_size: 22,
            ..AppSettings::default()
        };
        restore_page_defaults(&mut settings, PreferencesPage::File);
        assert_eq!(settings.startup_action, StartupAction::RestoreSession);
        assert!(!settings.multi_tab_enabled && settings.workspace_open_in_new_tab);
        assert!(!settings.auto_save_enabled);
        assert!(settings.save_on_document_switch);
        assert_eq!(settings.snapshot_interval_seconds, 30);
        assert_eq!(settings.default_encoding, "UTF-8");
        assert_eq!(settings.new_line_style, "lf");
        assert!(settings.record_recent_files && settings.record_recent_folders);
        assert_eq!(settings.recent_files.len(), 1);
        assert_eq!(settings.last_file.as_deref(), Some("/a.md"));
        assert_eq!(settings.shortcuts["save"], "<Control><Shift>s");
        assert!(!settings.show_code_highlight);
        assert_eq!(settings.visual_font_size, 22);
        restore_page_defaults(&mut settings, PreferencesPage::Editor);
        assert!(settings.multi_tab_enabled);
    }

    #[test]
    fn each_page_resets_only_its_own_keys() {
        // 五页各改一个代表键;恢复哪一页只动哪一页。
        let mut settings = AppSettings {
            auto_save_enabled: true,
            source_indent_width: 8,
            menu_bar_visible: true,
            display_language: "ja-JP".into(),
            auto_check_for_updates: false,
            skipped_update_version: Some("1.7.9".into()),
            file_image_handling: "referenceOriginal".into(),
            ..AppSettings::default()
        };
        restore_page_defaults(&mut settings, PreferencesPage::Editor);
        assert!(settings.auto_save_enabled);
        assert_eq!(settings.source_indent_width, 2);
        assert!(settings.menu_bar_visible, "编辑器页不能改掉外观页的菜单栏设置");
        assert_eq!(settings.display_language, "ja-JP");
        assert_eq!(settings.file_image_handling, "referenceOriginal");
        restore_page_defaults(&mut settings, PreferencesPage::Appearance);
        assert!(!settings.menu_bar_visible);
        restore_page_defaults(&mut settings, PreferencesPage::General);
        assert_eq!(settings.display_language, "");
        assert!(settings.auto_check_for_updates);
        assert_eq!(settings.skipped_update_version.as_deref(), Some("1.7.9"));
        restore_page_defaults(&mut settings, PreferencesPage::Images);
        assert_eq!(settings.file_image_handling, "copyToAssets");
    }

    #[test]
    fn enum_options_round_trip_and_bad_values_fall_back() {
        for (index, action) in [(0, StartupAction::NewDocument), (1, StartupAction::OpenLastWorkspace), (2, StartupAction::RestoreSession)] {
            assert_eq!(startup_action_at(index), action);
            assert_eq!(startup_action_index(action), index);
        }
        assert_eq!(startup_action_at(99), StartupAction::RestoreSession);
        assert_eq!(default_encoding_at(0), "UTF-8");
        assert_eq!(default_encoding_index("GBK"), 3);
        assert_eq!(default_encoding_index("not-an-encoding"), 0);
        assert_eq!(new_line_at(0), "crlf");
        assert_eq!(new_line_at(1), "lf");
        assert_eq!(new_line_index("bad"), 1);
        assert_eq!(language_at(0), "");
        assert_eq!(language_at(1), "zh-Hans");
        assert_eq!(language_at(4), "ja-JP");
        assert_eq!(language_index("bad"), 0);
        assert_eq!(image_handling_at(0, true), "saveToDefault");
        assert_eq!(image_handling_at(1, true), "copyToAssets");
        assert_eq!(image_handling_at(0, false), "referenceOriginal");
        assert_eq!(image_handling_at(1, false), "copyToAssets");
        assert_eq!(image_handling_index("bad", false), 1);
    }
}
