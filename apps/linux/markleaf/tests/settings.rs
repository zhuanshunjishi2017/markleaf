// 设置存储测试:camelCase 对齐 macOS settings.json 键名、缺键容错、
// 未知键保留(merge 策略)、损坏 JSON 回退默认并告警、原子写。
use markleaf::data::settings::{load_settings, save_settings, AppSettings, RecentEntry};

fn temp_path(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("markleaf-settings-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建目录");
    dir.join("settings.json")
}

#[test]
fn defaults_match_desktop_shape() {
    let settings = AppSettings::default();
    assert_eq!(settings.schema_version, 3);
    assert_eq!(settings.markdown_style, "serif");
    assert!(settings.follow_system_theme);
    assert!(settings.ctrl_wheel_zoom);
    assert_eq!(settings.zoom_percent, 100);
    assert_eq!(settings.source_indent_width, 2);
    assert!(settings.record_recent_files);
    assert!(settings.auto_check_for_updates);
    assert_eq!(settings.skipped_update_version, None);
    assert!(settings.code_formatter_paths.is_empty());
    assert_eq!(settings.sql_formatter_dialect, "ansi");
    assert!(settings.shortcuts.is_empty());
    assert!(settings.recent_files.is_empty());
    // 图片设置与 macOS 的默认值一致:拷到 assets、相对路径、./ 前缀。
    assert_eq!(settings.file_image_handling, "copyToAssets");
    assert!(settings.use_relative_paths);
    assert!(settings.prefix_relative_with_dot_slash);
    assert_eq!(settings.image_placement(), markleaf::documents::images::ImagePlacement::CopyToAssets);
    assert_eq!(
        settings.image_path_options(),
        markleaf::documents::images::ImagePathOptions { relative: true, prefix_dot_slash: true }
    );
}

#[test]
fn image_settings_use_the_macos_keys_and_default_when_absent() {
    let path = temp_path("images");
    std::fs::write(
        &path,
        r#"{"fileImageHandling":"referenceOriginal","useRelativePaths":false,"prefixRelativeWithDotSlash":false}"#,
    )
    .expect("预置");
    let settings = load_settings(&path);
    assert_eq!(settings.file_image_handling, "referenceOriginal");
    assert!(!settings.use_relative_paths);
    assert!(!settings.prefix_relative_with_dot_slash);
    assert_eq!(settings.image_placement(), markleaf::documents::images::ImagePlacement::ReferenceOriginal);
    assert_eq!(
        settings.image_path_options(),
        markleaf::documents::images::ImagePathOptions { relative: false, prefix_dot_slash: false }
    );
    // 一个键都没写:默认值。
    let fresh = load_settings(&temp_path("absent"));
    assert_eq!(fresh.image_placement(), markleaf::documents::images::ImagePlacement::CopyToAssets);
    // 非法的落点值按 macOS 的 `!= "copyToAssets"` 语义:引用原位置。
    let unknown = AppSettings { file_image_handling: "something-else".into(), ..AppSettings::default() };
    assert_eq!(unknown.image_placement(), markleaf::documents::images::ImagePlacement::ReferenceOriginal);
}

#[test]
fn clipboard_image_settings_use_the_macos_keys() {
    // 默认与 macOS 一致:拷到 assets,没有自定义的默认目录。
    let settings = AppSettings::default();
    assert_eq!(settings.clipboard_image_handling, "copyToAssets");
    assert!(settings.image_default_directory.is_empty());
    assert!(settings.clipboard_image_copied_to_assets());

    let path = temp_path("clipboard-image");
    std::fs::write(&path, r#"{"clipboardImageHandling":"defaultDirectory","imageDefaultDirectory":"/home/u/Pictures"}"#).expect("预置");
    let loaded = load_settings(&path);
    // 与 macOS 的 `== "copyToAssets"` 语义一致:其他取值都落到默认目录。
    assert!(!loaded.clipboard_image_copied_to_assets());
    assert_eq!(loaded.clipboard_image_default_directory(), std::path::PathBuf::from("/home/u/Pictures"));

    // 没有自定义目录:系统「图片」目录(没有就是主目录)下的 MarkLeaf。
    let base = gtk::glib::user_special_dir(gtk::glib::UserDirectory::Pictures).unwrap_or_else(gtk::glib::home_dir);
    assert_eq!(AppSettings::default().clipboard_image_default_directory(), base.join("MarkLeaf"));
}

#[test]
fn round_trip_preserves_values() {
    let path = temp_path("roundtrip");
    let mut settings = AppSettings { markdown_style: "latex".into(), color_theme: "nord".into(), zoom_percent: 150, ..AppSettings::default() };
    settings.auto_check_for_updates = false;
    settings.skipped_update_version = Some("1.7.9".into());
    settings.code_formatter_paths.insert("rustfmt".into(), "/home/u/my tools/rustfmt".into());
    settings.sql_formatter_dialect = " PostgreSQL ".into();
    settings.shortcuts.insert("save".into(), "<Control>s".into());
    settings.recent_files.push(RecentEntry {
        path: "/home/u/notes/a.md".into(),
        name: "a.md".into(),
        at: 1_700_000_000,
    });
    save_settings(&path, &settings).expect("保存");
    let loaded = load_settings(&path);
    assert_eq!(loaded.markdown_style, "latex");
    assert_eq!(loaded.color_theme, "nord");
    assert_eq!(loaded.zoom_percent, 150);
    assert!(!loaded.auto_check_for_updates);
    assert_eq!(loaded.skipped_update_version.as_deref(), Some("1.7.9"));
    assert_eq!(loaded.code_formatter_paths.get("rustfmt").map(String::as_str), Some("/home/u/my tools/rustfmt"));
    assert_eq!(loaded.sql_formatter_dialect, "postgres");
    assert_eq!(loaded.shortcuts.get("save").map(String::as_str), Some("<Control>s"));
    assert_eq!(loaded.recent_files.len(), 1);
}

#[test]
fn unknown_keys_survive_save_merge() {
    let path = temp_path("merge");
    // 预置含 Linux 版尚不支持的键(未来版本/其他端写入)。
    std::fs::write(
        &path,
        r#"{"schemaVersion":3,"futureOnlyKey":{"nested":1},"markdownStyle":"print"}"#,
    )
    .expect("预置");
    let mut settings = load_settings(&path);
    assert_eq!(settings.markdown_style, "print", "已有键读出");
    settings.zoom_percent = 125;
    save_settings(&path, &settings).expect("保存");
    let raw = std::fs::read_to_string(&path).expect("读原始");
    assert!(raw.contains("futureOnlyKey"), "未知键必须保留:{raw}");
    let reloaded = load_settings(&path);
    assert_eq!(reloaded.zoom_percent, 125);
}

#[test]
fn corrupted_json_falls_back_to_defaults() {
    let path = temp_path("corrupt");
    std::fs::write(&path, "{ not json !!").expect("写坏");
    let settings = load_settings(&path);
    assert_eq!(settings, AppSettings::default(), "损坏回退默认");
}

#[test]
fn missing_keys_fall_back_per_field() {
    let path = temp_path("partial");
    std::fs::write(&path, r#"{"markdownStyle":"typewriter"}"#).expect("写部分");
    let settings = load_settings(&path);
    assert_eq!(settings.markdown_style, "typewriter");
    assert_eq!(settings.zoom_percent, 100, "缺键回默认");
}

#[test]
fn workspace_view_and_sort_survive_restart() {
    use markleaf::workspace::model::WorkspaceSortOrder;
    let path = temp_path("workspace-view");
    let mut prefs = load_settings(&path);
    assert!(!prefs.workspace_list_mode);
    assert_eq!(prefs.workspace_sort_order, WorkspaceSortOrder::ModifiedTimeDescending);
    prefs.workspace_list_mode = true;
    prefs.workspace_sort_order = WorkspaceSortOrder::FileNameDescending;
    prefs.workspace_tree_descending = true;
    save_settings(&path, &prefs).unwrap();
    let loaded = load_settings(&path);
    assert!(loaded.workspace_list_mode && loaded.workspace_tree_descending);
    assert_eq!(loaded.workspace_sort_order, WorkspaceSortOrder::FileNameDescending);
}

#[test]
fn recent_history_tracks_directory_changes_and_respects_each_visibility_setting() {
    use std::path::Path;
    let mut settings = AppSettings::default();
    settings.remember_recent_file("/old2/a.md", "a.md");
    settings.remember_recent_file("/new/a.md", "a.md");
    settings.remember_recent_file("/old/a.md", "a.md");
    settings.remember_recent_folder("/old", "old");
    settings.record_recent_files = false;
    assert!(settings.sync_recent_paths(Path::new("/old"), Some(Path::new("/new"))));
    let (files, folders) = settings.recent_menu_entries();
    assert!(files.is_empty());
    assert_eq!(folders[0].name, "new");
    settings.record_recent_files = true;
    settings.record_recent_folders = false;
    let (files, folders) = settings.recent_menu_entries();
    assert!(folders.is_empty());
    assert_eq!(files.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["/new/a.md", "/old2/a.md"]);
    assert!(settings.sync_recent_paths(Path::new("/new"), None));
    assert!(settings.recent_folders.is_empty());
    assert_eq!(settings.recent_files.len(), 1);
    assert_eq!(settings.recent_files[0].path, "/old2/a.md");
}
