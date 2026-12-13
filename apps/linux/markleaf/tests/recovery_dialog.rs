// 恢复对话框的纯逻辑:排序、下一条选中、列文案与另存为默认文件名
// (对齐 macOS RecoveryWindowController / RecoveryQueueSelection)。
use markleaf::data::recovery::RecoveryEntry;
use markleaf::ui::recovery_dialog::{
    display_name_of, introduction, newest_first, next_row_after_removing, original_path_of,
    save_as_base_name,
};

fn entry(id: &str, saved_at: i64) -> RecoveryEntry {
    RecoveryEntry {
        document_id: id.into(),
        path: None,
        markdown: String::new(),
        revision: "1".into(),
        saved_at,
        save_format: None,
        display_name: None,
    }
}

#[test]
fn pending_snapshots_are_newest_first() {
    let sorted = newest_first(vec![entry("b", 10), entry("a", 30), entry("c", 20)]);
    let ids: Vec<&str> = sorted.iter().map(|entry| entry.document_id.as_str()).collect();
    assert_eq!(ids, vec!["a", "c", "b"]);
}

#[test]
fn next_row_clamps_to_the_last_remaining_row() {
    assert_eq!(next_row_after_removing(0, 2), Some(0));
    assert_eq!(next_row_after_removing(1, 2), Some(1));
    // 移除末行后选中新的末行。
    assert_eq!(next_row_after_removing(2, 2), Some(1));
    // 没有剩余:对话框关闭。
    assert_eq!(next_row_after_removing(0, 0), None);
}

#[test]
fn name_column_prefers_the_display_name_then_the_path() {
    let mut named = entry("named", 0);
    named.display_name = Some("未命名 3".into());
    assert_eq!(display_name_of(&named, "未命名文档"), "未命名 3");

    // 加字段之前写出的快照:退回原路径的文件名,再退回「未命名文档」。
    let mut with_path = entry("path", 0);
    with_path.path = Some("/home/u/notes/a.md".into());
    assert_eq!(display_name_of(&with_path, "未命名文档"), "a.md");
    let mut empty_name = entry("empty", 0);
    empty_name.display_name = Some(String::new());
    assert_eq!(display_name_of(&empty_name, "未命名文档"), "未命名文档");
}

#[test]
fn path_column_marks_unsaved_documents() {
    let mut with_path = entry("path", 0);
    with_path.path = Some("/tmp/a.md".into());
    assert_eq!(original_path_of(&with_path, "（未保存）"), "/tmp/a.md");
    assert_eq!(original_path_of(&entry("untitled", 0), "（未保存）"), "（未保存）");
}

#[test]
fn save_as_name_follows_the_original_file_or_the_display_name() {
    let mut with_path = entry("path", 0);
    with_path.path = Some("/home/u/notes/draft.md".into());
    assert_eq!(save_as_base_name(&with_path, "恢复的文档"), "draft.md");

    let mut named = entry("named", 0);
    named.display_name = Some("未命名 2".into());
    assert_eq!(save_as_base_name(&named, "恢复的文档"), "未命名 2.md");

    assert_eq!(save_as_base_name(&entry("plain", 0), "恢复的文档"), "恢复的文档.md");
}

#[test]
fn introduction_switches_between_singular_and_plural() {
    assert_eq!(introduction(1, "找到一个", "找到 %d 个"), "找到一个");
    assert_eq!(introduction(3, "找到一个", "找到 %d 个"), "找到 3 个");
    // 空列表不会进入对话框;数量 0 仍走复数模板而不残留占位符。
    assert_eq!(introduction(0, "找到一个", "找到 %d 个"), "找到 0 个");
}
