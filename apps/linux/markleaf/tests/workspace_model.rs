// 工作区模型测试:扫描过滤(.md/.txt/目录,忽略隐藏)、排序、增量 diff。
use std::fs;

use markleaf::workspace::model::{scan_workspace, WorkspaceEntry, WorkspaceKind};

fn temp_ws(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("markleaf-ws-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("sub")).expect("建子目录");
    fs::write(dir.join("a.md"), "# A").expect("写 a");
    fs::write(dir.join("b.txt"), "B").expect("写 b");
    fs::write(dir.join("c.png"), "x").expect("写 c(应被过滤)");
    fs::write(dir.join(".hidden.md"), "h").expect("写隐藏(应被过滤)");
    fs::write(dir.join("sub/d.md"), "# D").expect("写子目录文档");
    dir
}

#[test]
fn scan_filters_and_sorts() {
    let root = temp_ws("scan");
    let entries = scan_workspace(&root);
    let names: Vec<&str> = entries.iter().map(|e| e.relative.as_str()).collect();
    assert!(names.contains(&"a.md"), "实得 {names:?}");
    assert!(names.contains(&"b.txt"));
    assert!(names.contains(&"sub/d.md"), "递归子目录");
    assert!(!names.iter().any(|n| n.contains(".hidden")), "隐藏文件过滤");
    assert!(!names.contains(&"c.png"), "仅 .md/.txt");
    assert!(entries.iter().any(|e| e.kind == WorkspaceKind::Folder && e.relative == "sub"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn diff_reports_added_and_removed() {
    let root = temp_ws("diff");
    let before = scan_workspace(&root);
    fs::write(root.join("new.md"), "n").expect("新增");
    fs::remove_file(root.join("b.txt")).expect("删除");
    let after = scan_workspace(&root);
    let delta = markleaf::workspace::model::diff_entries(&before, &after);
    assert!(delta.added.iter().any(|e| e.relative == "new.md"));
    assert!(delta.removed.iter().any(|e| e.relative == "b.txt"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn entry_display_name_from_relative() {
    let entry = WorkspaceEntry {
        relative: "sub/d.md".into(),
        kind: WorkspaceKind::Markdown,
        modified: 0,
        preview: String::new(),
    };
    assert_eq!(entry.display_name(), "d.md");
}

#[test]
fn tree_skips_previews_and_cards_decode_the_document_prefix() {
    let root = tempfile::tempdir().unwrap();
    let (gbk, _, _) = encoding_rs::GBK.encode("中文测试");
    fs::write(root.path().join("a.md"), gbk).unwrap();
    let utf16 = std::iter::once(0xfeffu16)
        .chain("\n 中文测试".encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    fs::write(root.path().join("b.txt"), utf16).unwrap();
    fs::write(root.path().join("c.markdown"), "中".repeat(800)).unwrap();
    let tree = markleaf::workspace::model::scan_for_view(root.path(), false);
    assert_eq!(tree.len(), 3);
    assert!(tree.iter().all(|e| e.preview.is_empty()));
    let cards = scan_workspace(root.path());
    assert_eq!(cards[0].preview, "中文测试");
    assert_eq!(cards[1].preview, "中文测试");
    assert_eq!(cards[2].preview, format!("{}…", "中".repeat(60)));
}

#[test]
fn workspace_does_not_read_special_files_or_follow_links() {
    use markleaf::workspace::search::{search_workspace, SearchMode};
    use rustix::fs::{mkfifoat, Mode, CWD};
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::NamedTempFile::new().unwrap();
    fs::write(outside.path(), "needle").unwrap();
    std::os::unix::fs::symlink(outside.path(), root.path().join("link.md")).unwrap();
    mkfifoat(CWD, root.path().join("pipe.txt"), Mode::RUSR | Mode::WUSR).unwrap();
    assert!(scan_workspace(root.path()).is_empty());
    assert!(search_workspace(root.path(), ".", SearchMode::Name).is_empty());
    assert!(search_workspace(root.path(), "needle", SearchMode::Content).is_empty());
}

#[test]
fn list_order_uses_the_file_name_across_directories_and_breaks_ties_stably() {
    use markleaf::workspace::model::WorkspaceSortOrder::*;
    let entries = [("a/Z.md", 12), ("b/a.md", 13), ("c/a.md", 11)].map(|(name, modified)| WorkspaceEntry {
        relative: name.into(),
        kind: WorkspaceKind::Markdown,
        modified,
        preview: String::new(),
    });
    for (order, expected) in [
        (FileNameAscending, [13, 11, 12]),
        (FileNameDescending, [12, 13, 11]),
        (ModifiedTimeAscending, [11, 12, 13]),
        (ModifiedTimeDescending, [13, 12, 11]),
    ] {
        let mut sorted = entries.clone();
        order.sort_cards(&mut sorted);
        assert_eq!(sorted.map(|e| e.modified), expected);
    }
}
