// 设置存储:$XDG_CONFIG_HOME/markleaf/settings.json(镜像 macOS settings.json
// 哲学:camelCase 键名、缺键容错回默认、原子写)。
// 未知键保留策略:serde 无法表达"保留未知字段",save 以磁盘现有 JSON 为底、
// 逐键覆盖已知字段(merge)——其他端/未来版本写入的键不丢失。
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RecentEntry {
    pub path: String,
    pub name: String,
    pub at: i64,
}

/// 外部文件打开方式，与桌面设置的字段及枚举值一致。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExternalFileOpenMode {
    #[default]
    NewWindow,
    NewTab,
    CurrentWindow,
}

impl ExternalFileOpenMode {
    pub const OPTIONS: [Self; 3] = [Self::NewWindow, Self::NewTab, Self::CurrentWindow];

    pub fn for_event(self, index: usize) -> Self {
        if self == Self::CurrentWindow && index > 0 { Self::NewWindow } else { self }
    }
}

/// 状态栏命令状态的显示策略(对齐 macOS StatusBarCommandDisplayMode)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StatusBarCommandDisplayMode {
    #[default]
    Always,
    Temporary,
    Hidden,
}

/// 状态栏自定义设置(对齐 macOS StatusBarSettings 的 10 项开关)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StatusBarSettings {
    pub sidebar_toggle_visible: bool,
    pub command_status_visible: bool,
    pub command_display_mode: StatusBarCommandDisplayMode,
    pub word_count_visible: bool,
    pub block_type_visible: bool,
    pub position_visible: bool,
    pub encoding_visible: bool,
    pub new_line_visible: bool,
    pub mode_toggle_visible: bool,
    pub zoom_visible: bool,
}

impl Default for StatusBarSettings {
    fn default() -> Self {
        Self {
            sidebar_toggle_visible: true,
            command_status_visible: true,
            command_display_mode: StatusBarCommandDisplayMode::Always,
            word_count_visible: true,
            block_type_visible: true,
            position_visible: true,
            encoding_visible: true,
            new_line_visible: true,
            mode_toggle_visible: true,
            zoom_visible: true,
        }
    }
}

impl StatusBarSettings {
    pub const fn all_on() -> Self {
        Self {
            sidebar_toggle_visible: true,
            command_status_visible: true,
            command_display_mode: StatusBarCommandDisplayMode::Always,
            word_count_visible: true,
            block_type_visible: true,
            position_visible: true,
            encoding_visible: true,
            new_line_visible: true,
            mode_toggle_visible: true,
            zoom_visible: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppSettings {
    pub schema_version: i32,
    /// 界面语言(zh-CN/en-US/ja-JP/zh-TW;空 = 跟随系统)。
    pub display_language: String,
    pub markdown_style: String,
    pub color_theme: String,
    pub zoom_percent: i32,
    pub restore_zoom_on_open: bool,
    /// Ctrl+滚轮缩放(桌面非 macOS 默认开)。
    pub ctrl_wheel_zoom: bool,
    pub auto_hide_scrollbars: bool,
    pub follow_system_theme: bool,
    pub default_light_theme_id: String,
    pub default_dark_theme_id: String,
    /// 可视化排版(对齐 macOS / Windows 的同名设置)。
    pub visual_line_height: f64,
    pub visual_font_size: i32,
    pub visual_max_content_width: i32,
    pub visual_ignore_max_width: bool,
    pub visual_adaptive_justification: bool,
    pub allow_table_column_resize: bool,
    pub source_font_size: i32,
    /// 源码模式的西文与中文字体;空中文 = 系统默认,空西文 = monospace。
    pub source_font_family: String,
    pub source_cjk_font_family: String,
    /// CJK 排版语言:zh-Hans / zh-Hant / ja / ko。
    pub cjk_language_tag: String,
    pub visual_cjk_auto_spacing: bool,
    pub show_code_highlight: bool,
    pub show_paragraph_block_handle: bool,
    pub source_indent_width: i32,
    /// Markdown 行为(对齐 macOS / Windows 的同名设置)。
    pub exit_block_on_empty_enter: bool,
    pub use_shift_enter_hard_break: bool,
    pub escape_literal_symbols: bool,
    pub escape_markdown_literal_symbols: bool,
    pub code_block_spellcheck: bool,
    pub markdown_code_fence: String,
    pub markdown_emphasis_marker: String,
    pub markdown_bullet_marker: String,
    pub new_line_style: String,
    pub default_encoding: String,
    pub snapshot_interval_seconds: i32,
    /// 定时保存已有文件的脏文档;未命名与只读文档不自动保存。
    pub auto_save_enabled: bool,
    /// 切换活动标签时保存旧标签;未命名文档只立即写恢复快照。
    pub save_on_document_switch: bool,
    pub record_recent_files: bool,
    pub record_recent_folders: bool,
    /// 自定义快捷键:命令 id → GTK accel 字符串。
    pub shortcuts: std::collections::HashMap<String, String>,
    pub recent_files: Vec<RecentEntry>,
    pub recent_folders: Vec<RecentEntry>,
    /// 状态栏自定义(对齐 macOS StatusBarSettings)。
    pub status_bar: StatusBarSettings,
    /// 侧栏宽度(px;Paned 分隔条可拖拽调整)。
    pub sidebar_width: i32,
    pub workspace_list_mode: bool,
    pub workspace_sort_order: crate::workspace::model::WorkspaceSortOrder,
    pub workspace_tree_descending: bool,
    /// 导出窗口的上次选项(对齐 macOS exportSettings)。
    pub export: crate::export::settings::ExportSettings,
    /// 插入本地图片时的落点:`"copyToAssets"`(拷到文档目录 assets/)或
    /// `"referenceOriginal"`(键名与取值对齐 macOS fileImageHandling)。
    pub file_image_handling: String,
    /// 图片在文档目录之内时用相对路径(对齐 macOS useRelativePaths)。
    pub use_relative_paths: bool,
    /// 相对引用以 `./` 开头(对齐 macOS prefixRelativeWithDotSlash)。
    pub prefix_relative_with_dot_slash: bool,
    /// 粘贴的剪贴板图片落到哪里:`"copyToAssets"`(文档目录 assets/)或其他(图片默认目录);
    /// 键名与取值对齐 macOS clipboardImageHandling。
    pub clipboard_image_handling: String,
    /// 图片默认目录(空串表示系统的「图片」目录下的 MarkLeaf;对齐 macOS imageDefaultDirectory)。
    pub image_default_directory: String,
    /// 启动时打开什么(对齐 macOS startupAction;默认恢复完整会话)。
    pub startup_action: crate::data::session::StartupAction,
    pub external_file_open_mode: ExternalFileOpenMode,
    pub multi_tab_enabled: bool,
    pub workspace_open_in_new_tab: bool,
    pub last_changelog_shown_version: Option<String>,
    pub auto_check_for_updates: bool,
    pub skipped_update_version: Option<String>,
    pub code_formatter_paths: std::collections::HashMap<String, String>,
    pub sql_formatter_dialect: String,
    /// 上次打开的工作区与文件(对齐 macOS lastFolder / lastFile):启动选项据此决定打开什么。
    pub last_folder: Option<String>,
    pub last_file: Option<String>,
    /// 主菜单显示成菜单栏(标题栏中间一排顶层菜单);关着时是标题栏右端的汉堡按钮。默认汉堡。
    /// Linux 专有:macOS 的菜单栏由系统画,Windows 的 appearance.menuBarStyle 多一种「跟随系统」。
    pub menu_bar_visible: bool,
    /// 窗口置顶(对齐 macOS topMostWindow;Wayland 下由合成器决定)。
    pub top_most_window: bool,
    /// 右键菜单顶部内联常见格式操作(对齐 macOS / Windows)。
    pub inline_common_actions: bool,
}

impl AppSettings {
    /// 把设置拉回桌面端约定的合法范围。加载旧设置、偏好设置保存前都调用;
    /// 未知枚举值回退默认,避免把非法值发给内核。
    pub fn normalize(&mut self) {
        if !self.multi_tab_enabled && self.external_file_open_mode == ExternalFileOpenMode::NewTab {
            self.external_file_open_mode = ExternalFileOpenMode::CurrentWindow;
        }
        self.export.normalize();
        self.sql_formatter_dialect = super::code_formatters::normalize_dialect(&self.sql_formatter_dialect).into();
        self.zoom_percent = self.zoom_percent.clamp(50, 300);
        self.snapshot_interval_seconds = self.snapshot_interval_seconds.clamp(10, 300);
        self.visual_line_height = if self.visual_line_height.is_finite() {
            self.visual_line_height.clamp(1.0, 3.0)
        } else {
            1.75
        };
        self.visual_font_size = self.visual_font_size.clamp(12, 24);
        self.visual_max_content_width = self.visual_max_content_width.clamp(600, 1200);
        self.source_font_size = self.source_font_size.clamp(12, 24);
        self.source_indent_width = self.source_indent_width.clamp(2, 8);
        self.source_font_family = if self.source_font_family.trim().is_empty() {
            "monospace".into()
        } else {
            self.source_font_family.trim().to_string()
        };
        self.source_cjk_font_family = self.source_cjk_font_family.trim().to_string();
        if !matches!(self.cjk_language_tag.as_str(), "zh-Hans" | "zh-Hant" | "ja" | "ko") {
            self.cjk_language_tag = "zh-Hans".into();
        }
        if !matches!(self.markdown_code_fence.as_str(), "backtick" | "tilde") {
            self.markdown_code_fence = "backtick".into();
        }
        if !matches!(self.markdown_emphasis_marker.as_str(), "asterisk" | "underscore") {
            self.markdown_emphasis_marker = "asterisk".into();
        }
        if !matches!(self.markdown_bullet_marker.as_str(), "dash" | "asterisk" | "plus") {
            self.markdown_bullet_marker = "dash".into();
        }
        if !matches!(self.new_line_style.as_str(), "lf" | "crlf") {
            self.new_line_style = "lf".into();
        }
    }

    /// 记录最近文件(新开顶置去重,上限 10;对齐桌面 recentFiles 语义)。
    pub fn remember_recent_file(&mut self, path: &str, name: &str) {
        if !self.record_recent_files {
            return;
        }
        self.recent_files.retain(|entry| entry.path != path);
        self.recent_files.insert(
            0,
            RecentEntry {
                path: path.to_string(),
                name: name.to_string(),
                at: chrono_time_secs(),
            },
        );
        self.recent_files.truncate(10);
    }

    /// 记录最近文件夹(对齐桌面 recentFolders 语义)。
    pub fn remember_recent_folder(&mut self, path: &str, name: &str) {
        if !self.record_recent_folders {
            return;
        }
        self.recent_folders.retain(|entry| entry.path != path);
        self.recent_folders.insert(
            0,
            RecentEntry {
                path: path.to_string(),
                name: name.to_string(),
                at: chrono_time_secs(),
            },
        );
        self.recent_folders.truncate(10);
    }

    /// 插入本地图片时的落点。
    pub fn image_placement(&self) -> crate::documents::images::ImagePlacement {
        crate::documents::images::ImagePlacement::from_setting(&self.file_image_handling)
    }

    /// 图片引用路径的写法(相对路径、`./` 前缀)。
    pub fn image_path_options(&self) -> crate::documents::images::ImagePathOptions {
        crate::documents::images::ImagePathOptions {
            relative: self.use_relative_paths,
            prefix_dot_slash: self.prefix_relative_with_dot_slash,
        }
    }

    /// 粘贴的剪贴板图片是否拷到文档目录 assets/。
    pub fn clipboard_image_copied_to_assets(&self) -> bool {
        self.clipboard_image_handling == "copyToAssets"
    }

    /// 剪贴板图片的默认目录:设置里指定了就用它,否则是系统「图片」目录下的 MarkLeaf,
    /// 没有「图片」目录时是用户主目录下的 MarkLeaf(对齐 macOS imageTargetDirectory)。
    pub fn clipboard_image_default_directory(&self) -> PathBuf {
        if !self.image_default_directory.is_empty() {
            return PathBuf::from(&self.image_default_directory);
        }
        gtk::glib::user_special_dir(gtk::glib::UserDirectory::Pictures)
            .unwrap_or_else(gtk::glib::home_dir)
            .join("MarkLeaf")
    }

    /// 移动目录时同步子项，保留原访问顺序。同一路径仅保留最近的一次。
    pub fn sync_recent_paths(&mut self, old: &Path, new: Option<&Path>) -> bool {
        let mut changed = false;
        for entries in [&mut self.recent_files, &mut self.recent_folders] {
            if !entries.iter().any(|entry| Path::new(&entry.path).starts_with(old)) { continue; }
            changed = true;
            let mut seen = std::collections::HashSet::new();
            entries.retain_mut(|entry| {
                if let Ok(suffix) = Path::new(&entry.path).strip_prefix(old) {
                    let Some(base) = new else { return false };
                    let path = if suffix.as_os_str().is_empty() { base.to_owned() } else { base.join(suffix) };
                    entry.name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    entry.path = path.to_string_lossy().into_owned();
                }
                seen.insert(entry.path.clone())
            });
        }
        changed
    }

    /// 关闭记录时隐藏已有历史，不删除用户数据。
    pub fn recent_menu_entries(&self) -> (&[RecentEntry], &[RecentEntry]) {
        let visible = |enabled: bool, count: usize| if enabled { count.min(10) } else { 0 };
        (
            &self.recent_files[..visible(self.record_recent_files, self.recent_files.len())],
            &self.recent_folders[..visible(self.record_recent_folders, self.recent_folders.len())],
        )
    }
}

fn chrono_time_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: 3,
            display_language: String::new(),
            markdown_style: "serif".into(),
            color_theme: "apple-blue".into(),
            zoom_percent: 100,
            restore_zoom_on_open: true,
            ctrl_wheel_zoom: true,
            auto_hide_scrollbars: true,
            follow_system_theme: true,
            default_light_theme_id: "apple-blue".into(),
            default_dark_theme_id: "apple-dark".into(),
            visual_line_height: 1.75,
            visual_font_size: 16,
            visual_max_content_width: 820,
            visual_ignore_max_width: false,
            visual_adaptive_justification: false,
            allow_table_column_resize: true,
            source_font_size: 14,
            source_font_family: "monospace".into(),
            source_cjk_font_family: String::new(),
            cjk_language_tag: "zh-Hans".into(),
            visual_cjk_auto_spacing: true,
            show_code_highlight: true,
            show_paragraph_block_handle: true,
            source_indent_width: 2,
            exit_block_on_empty_enter: false,
            use_shift_enter_hard_break: true,
            escape_literal_symbols: false,
            escape_markdown_literal_symbols: false,
            code_block_spellcheck: false,
            markdown_code_fence: "backtick".into(),
            markdown_emphasis_marker: "asterisk".into(),
            markdown_bullet_marker: "dash".into(),
            new_line_style: "lf".into(),
            default_encoding: "UTF-8".into(),
            snapshot_interval_seconds: 30,
            auto_save_enabled: false,
            save_on_document_switch: true,
            record_recent_files: true,
            record_recent_folders: true,
            shortcuts: Default::default(),
            recent_files: Vec::new(),
            recent_folders: Vec::new(),
            status_bar: StatusBarSettings::all_on(),
            sidebar_width: 240,
            workspace_list_mode: false,
            workspace_sort_order: Default::default(),
            workspace_tree_descending: false,
            export: Default::default(),
            file_image_handling: "copyToAssets".into(),
            use_relative_paths: true,
            prefix_relative_with_dot_slash: true,
            clipboard_image_handling: "copyToAssets".into(),
            image_default_directory: String::new(),
            external_file_open_mode: ExternalFileOpenMode::default(),
            multi_tab_enabled: true,
            workspace_open_in_new_tab: true,
            startup_action: crate::data::session::StartupAction::RestoreSession,
            last_changelog_shown_version: None,
            auto_check_for_updates: true,
            skipped_update_version: None,
            code_formatter_paths: Default::default(),
            sql_formatter_dialect: "ansi".into(),
            last_folder: None,
            last_file: None,
            menu_bar_visible: false,
            top_most_window: false,
            inline_common_actions: true,
        }
    }
}

/// 读取设置:文件缺失/损坏 → 默认(损坏时 stderr 告警)。
pub fn load_settings(path: &Path) -> AppSettings {
    let Ok(text) = fs::read_to_string(path) else {
        return AppSettings::default();
    };
    match serde_json::from_str::<AppSettings>(&text) {
        Ok(mut settings) => {
            // 导出选项与编辑器设置的非法值加载时拉回合法范围。
            settings.normalize();
            settings
        }
        Err(err) => {
            eprintln!("[settings] {} 解析失败,回退默认:{err}", path.display());
            AppSettings::default()
        }
    }
}

/// 原子保存,并保留磁盘上既有的未知键(见模块注释)。
pub fn save_settings(path: &Path, settings: &AppSettings) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // 底稿:现有文件(若有);覆盖:已知字段。
    let mut merged: serde_json::Value = fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| serde_json::Value::Object(Default::default()));
    let known = serde_json::to_value(settings).expect("AppSettings 序列化");
    if let (serde_json::Value::Object(base), serde_json::Value::Object(update)) = (&mut merged, known) {
        for (key, value) in update {
            base.insert(key, value);
        }
    }
    let json = serde_json::to_string_pretty(&merged).expect("merge 后序列化");
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, json)?;
    fs::rename(&temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_open_preferences_follow_desktop_routing() {
        use super::ExternalFileOpenMode::*;
        assert_eq!(AppSettings::default().external_file_open_mode, NewWindow);
        for (mode, key) in [(NewWindow, "newWindow"), (NewTab, "newTab"), (CurrentWindow, "currentWindow")] {
            let value = serde_json::json!({ "externalFileOpenMode": key });
            let settings: AppSettings = serde_json::from_value(value).unwrap();
            assert_eq!(settings.external_file_open_mode, mode);
            assert_eq!(serde_json::to_value(settings).unwrap()["externalFileOpenMode"], key);
            assert_eq!(mode.for_event(0), mode);
            assert_eq!(mode.for_event(1), if mode == NewTab { NewTab } else { NewWindow });
        }
    }

    #[test]
    fn settings_without_the_startup_keys_get_the_defaults() {
        // 旧版设置文件:没有 startupAction / lastFolder / lastFile。
        let settings: AppSettings = serde_json::from_str(r#"{"zoomPercent":120}"#).expect("parse");
        assert_eq!(settings.zoom_percent, 120);
        assert_eq!(settings.startup_action, crate::data::session::StartupAction::RestoreSession);
        assert_eq!((settings.last_folder.clone(), settings.last_file.clone()), (None, None));
    }

    #[test]
    fn editor_settings_without_the_new_keys_get_the_desktop_defaults() {
        let settings: AppSettings = serde_json::from_str(r#"{"zoomPercent":120}"#).expect("parse");
        assert_eq!(settings.visual_line_height, 1.75);
        assert_eq!(settings.visual_font_size, 16);
        assert_eq!(settings.visual_max_content_width, 820);
        assert!(!settings.visual_ignore_max_width);
        assert!(!settings.visual_adaptive_justification);
        assert!(settings.allow_table_column_resize);
        assert_eq!(settings.source_font_size, 14);
        assert_eq!(settings.source_font_family, "monospace");
        assert!(settings.source_cjk_font_family.is_empty());
        assert_eq!(settings.cjk_language_tag, "zh-Hans");
        assert!(settings.show_code_highlight);
        assert!(settings.show_paragraph_block_handle);
        assert!(!settings.exit_block_on_empty_enter);
        assert!(settings.use_shift_enter_hard_break);
        assert!(!settings.escape_literal_symbols);
        assert!(!settings.escape_markdown_literal_symbols);
        assert!(!settings.code_block_spellcheck);
        assert_eq!(settings.markdown_code_fence, "backtick");
        assert_eq!(settings.markdown_emphasis_marker, "asterisk");
        assert_eq!(settings.markdown_bullet_marker, "dash");
    }

    #[test]
    fn editor_settings_use_the_desktop_names_and_round_trip() {
        let settings: AppSettings = serde_json::from_str(
            r#"{"visualLineHeight":2.1,"visualFontSize":19,"visualMaxContentWidth":900,"visualIgnoreMaxWidth":true,"visualAdaptiveJustification":true,"allowTableColumnResize":false,"sourceFontSize":17,"sourceFontFamily":"Test Mono","sourceCjkFontFamily":"Noto Sans CJK","cjkLanguageTag":"ja","showCodeHighlight":false,"showParagraphBlockHandle":false,"sourceIndentWidth":4,"exitBlockOnEmptyEnter":true,"useShiftEnterHardBreak":false,"escapeLiteralSymbols":true,"escapeMarkdownLiteralSymbols":true,"codeBlockSpellcheck":true,"markdownCodeFence":"tilde","markdownEmphasisMarker":"underscore","markdownBulletMarker":"plus"}"#,
        )
        .expect("parse");
        assert_eq!(settings.visual_line_height, 2.1);
        assert_eq!(settings.visual_font_size, 19);
        assert_eq!(settings.visual_max_content_width, 900);
        assert!(settings.visual_ignore_max_width);
        assert!(settings.visual_adaptive_justification);
        assert!(!settings.allow_table_column_resize);
        assert_eq!(settings.source_font_size, 17);
        assert_eq!(settings.source_font_family, "Test Mono");
        assert_eq!(settings.source_cjk_font_family, "Noto Sans CJK");
        assert_eq!(settings.cjk_language_tag, "ja");
        assert!(!settings.show_code_highlight);
        assert!(!settings.show_paragraph_block_handle);
        assert_eq!(settings.source_indent_width, 4);
        assert!(settings.exit_block_on_empty_enter);
        assert!(!settings.use_shift_enter_hard_break);
        assert!(settings.escape_literal_symbols);
        assert!(settings.escape_markdown_literal_symbols);
        assert!(settings.code_block_spellcheck);
        assert_eq!(settings.markdown_code_fence, "tilde");
        assert_eq!(settings.markdown_emphasis_marker, "underscore");
        assert_eq!(settings.markdown_bullet_marker, "plus");

        let text = serde_json::to_string(&settings).expect("serialize");
        for key in [
            "\"visualLineHeight\"", "\"visualFontSize\"", "\"visualMaxContentWidth\"", "\"visualIgnoreMaxWidth\"",
            "\"visualAdaptiveJustification\"", "\"allowTableColumnResize\"", "\"sourceFontSize\"", "\"sourceFontFamily\"",
            "\"sourceCjkFontFamily\"", "\"cjkLanguageTag\"", "\"showCodeHighlight\"", "\"showParagraphBlockHandle\"",
            "\"sourceIndentWidth\"", "\"exitBlockOnEmptyEnter\"", "\"useShiftEnterHardBreak\"", "\"escapeLiteralSymbols\"",
            "\"escapeMarkdownLiteralSymbols\"", "\"codeBlockSpellcheck\"", "\"markdownCodeFence\"",
            "\"markdownEmphasisMarker\"", "\"markdownBulletMarker\"",
        ] {
            assert!(text.contains(key), "settings should use the desktop key {key}");
        }
    }

    #[test]
    fn editor_settings_are_normalized_to_the_desktop_ranges() {
        let mut settings = AppSettings {
            visual_line_height: f64::NAN,
            visual_font_size: 2,
            visual_max_content_width: 9_999,
            source_font_size: 0,
            source_indent_width: 99,
            cjk_language_tag: "unknown".into(),
            markdown_code_fence: "unknown".into(),
            markdown_emphasis_marker: "unknown".into(),
            markdown_bullet_marker: "unknown".into(),
            source_font_family: "  Test Mono  ".into(),
            source_cjk_font_family: "  Noto Sans CJK  ".into(),
            ..AppSettings::default()
        };
        settings.normalize();
        assert_eq!(settings.visual_line_height, 1.75);
        assert_eq!(settings.visual_font_size, 12);
        assert_eq!(settings.visual_max_content_width, 1_200);
        assert_eq!(settings.source_font_size, 12);
        assert_eq!(settings.source_indent_width, 8);
        assert_eq!(settings.cjk_language_tag, "zh-Hans");
        assert_eq!(settings.markdown_code_fence, "backtick");
        assert_eq!(settings.markdown_emphasis_marker, "asterisk");
        assert_eq!(settings.markdown_bullet_marker, "dash");
        assert_eq!(settings.source_font_family, "Test Mono");
        assert_eq!(settings.source_cjk_font_family, "Noto Sans CJK");

        settings.visual_line_height = 99.0;
        settings.source_font_family = String::new();
        settings.normalize();
        assert_eq!(settings.visual_line_height, 3.0);
        assert_eq!(settings.source_font_family, "monospace");
    }

    #[test]
    fn startup_keys_use_the_desktop_names_and_migrate_the_old_value() {
        // macOS 的旧值 openLastWorkspaceAndFiles 并入 restoreSession。
        let settings: AppSettings = serde_json::from_str(
            r#"{"startupAction":"openLastWorkspaceAndFiles","lastFolder":"/ws","lastFile":"/ws/a.md"}"#,
        )
        .expect("parse");
        assert_eq!(settings.startup_action, crate::data::session::StartupAction::RestoreSession);
        assert_eq!(settings.last_folder.as_deref(), Some("/ws"));
        assert_eq!(settings.last_file.as_deref(), Some("/ws/a.md"));

        let text = serde_json::to_string(&settings).expect("serialize");
        for key in ["\"startupAction\"", "\"lastFolder\"", "\"lastFile\""] {
            assert!(text.contains(key), "settings should use the desktop key {key}");
        }
    }

    #[test]
    fn save_preferences_default_and_round_trip_like_the_desktop_hosts() {
        // 缺这三个键的旧设置必须得到与 macOS 相同的默认值。
        let old: AppSettings = serde_json::from_str(r#"{"zoomPercent":110}"#).expect("parse");
        assert!(!old.auto_save_enabled);
        assert!(old.save_on_document_switch);
        assert!(!old.top_most_window);
        assert!(old.inline_common_actions);

        let settings: AppSettings = serde_json::from_str(
            r#"{"autoSaveEnabled":true,"saveOnDocumentSwitch":false,"topMostWindow":true,"inlineCommonActions":false}"#,
        )
        .expect("parse");
        assert!(settings.auto_save_enabled);
        assert!(!settings.save_on_document_switch);
        assert!(settings.top_most_window);
        assert!(!settings.inline_common_actions);
        let text = serde_json::to_string(&settings).expect("serialize");
        for key in ["\"autoSaveEnabled\"", "\"saveOnDocumentSwitch\"", "\"topMostWindow\"", "\"inlineCommonActions\""] {
            assert!(text.contains(key), "settings should use the desktop key {key}");
        }
    }

    #[test]
    fn saving_keeps_the_startup_keys_and_unknown_ones() {
        let dir = std::env::temp_dir().join(format!("markleaf-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{"zoomPercent":90,"futureKey":true}"#).expect("write");
        let mut settings = load_settings(&path);
        settings.startup_action = crate::data::session::StartupAction::OpenLastWorkspace;
        settings.last_folder = Some("/ws".into());
        save_settings(&path, &settings).expect("save");
        let text = std::fs::read_to_string(&path).expect("read back");
        assert!(text.contains("\"futureKey\": true"), "unknown keys must survive: {text}");
        assert!(text.contains("\"startupAction\": \"openLastWorkspace\""), "{text}");
        assert!(text.contains("\"lastFolder\": \"/ws\""), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
