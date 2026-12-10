// 会话清单测试(走公开 API + 真实文件):往返、空会话、越界收拢、旧版清单照样读。
// 清单内容的逐项判定在 data::session 的单元测试里,这里只看文件这一层。
use markleaf::data::session::{read_manifest, write_manifest, SessionTab, SessionWindow, WindowManifest, SCHEMA_VERSION};

fn scratch(tag: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(format!(
        "{}/markleaf-session-{tag}-{}.json",
        std::env::temp_dir().display(),
        std::process::id()
    ))
}

#[test]
fn manifest_round_trip() {
    let first = SessionTab::from_path("/home/u/a.md");
    let manifest = WindowManifest {
        schema_version: SCHEMA_VERSION,
        windows: vec![
            SessionWindow {
                tabs: vec![first.clone(), SessionTab::from_path("/home/u/b.txt")],
                active_tab: 1,
                width: 1024,
                height: 768,
                workspace_path: Some("/home/u".into()),
                ..SessionWindow::default()
            },
            SessionWindow {
                tabs: vec![SessionTab::from_path("/home/u/c.md")],
                active_tab: 0,
                width: 800,
                height: 600,
                ..SessionWindow::default()
            },
        ],
    };
    let path = scratch("round");
    let _ = std::fs::remove_file(&path);
    write_manifest(&path, &manifest).expect("write the manifest");
    let loaded = read_manifest(&path);
    assert_eq!(loaded.windows.len(), 2, "both windows come back");
    let first_window = &loaded.windows[0];
    assert_eq!(first_window.tabs.len(), 2);
    assert_eq!(first_window.tabs[0].path.as_deref(), Some("/home/u/a.md"));
    assert_eq!(first_window.tabs[0].title, first.title);
    assert_eq!(first_window.active_tab, 1);
    assert_eq!((first_window.width, first_window.height), (1024, 768));
    assert_eq!(first_window.workspace_path.as_deref(), Some("/home/u"));
    let second_window = &loaded.windows[1];
    assert_eq!(second_window.tabs.len(), 1);
    assert_eq!((second_window.width, second_window.height), (800, 600));
    // 键名与 macOS 的清单同一套(camelCase),不是 Rust 的字段名。
    let text = std::fs::read_to_string(&path).expect("read the file back");
    assert!(text.contains("\"schemaVersion\": 2"), "{text}");
    assert!(text.contains("\"workspacePath\": \"/home/u\""), "{text}");
    assert!(text.contains("\"activeTab\": 1"), "{text}");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn missing_file_yields_empty_manifest() {
    let path = scratch("nonexistent");
    let _ = std::fs::remove_file(&path);
    let manifest = read_manifest(&path);
    assert!(manifest.windows.is_empty());
}

#[test]
fn active_tab_clamped_on_load() {
    let manifest = WindowManifest {
        schema_version: SCHEMA_VERSION,
        windows: vec![SessionWindow {
            tabs: vec![SessionTab::from_path("a.md")],
            active_tab: 7,
            width: 0,
            height: 0,
            ..SessionWindow::default()
        }],
    };
    let path = scratch("clamp");
    let _ = std::fs::remove_file(&path);
    write_manifest(&path, &manifest).expect("write the manifest");
    let loaded = read_manifest(&path);
    assert_eq!(loaded.windows[0].active_tab, 0, "an out-of-range active tab is pulled back to the first one");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn the_old_path_array_manifest_still_loads() {
    // 上一版写下的清单:标签只有路径,活动标签是 snake_case。升级后照样恢复。
    let path = scratch("v1");
    let _ = std::fs::remove_file(&path);
    std::fs::write(
        &path,
        r#"{"windows":[{"tabs":["/tmp/one.md","/tmp/two.md"],"active_tab":1,"width":900,"height":700}]}"#,
    )
    .expect("write an old manifest");
    let loaded = read_manifest(&path);
    let window = loaded.windows.first().expect("the old window is restored");
    let paths: Vec<Option<&str>> = window.tabs.iter().map(|tab| tab.path.as_deref()).collect();
    assert_eq!(paths, vec![Some("/tmp/one.md"), Some("/tmp/two.md")]);
    assert_eq!(window.active_tab, 1);
    let _ = std::fs::remove_file(&path);
}
