// 恢复快照测试:.recovery.json 共享格式、64 位修订字符串保精度、原子写。
use markleaf::data::recovery::{
    discard_all, discard_recovery, list_recovery, save_recovery, RecoveryEntry,
};

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("markleaf-recovery-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建临时目录");
    dir
}

fn sample_entry(document_id: &str) -> RecoveryEntry {
    RecoveryEntry {
        document_id: document_id.into(),
        path: None,
        markdown: "x".into(),
        revision: "1".into(),
        saved_at: 0,
        save_format: None,
        display_name: None,
    }
}

#[test]
fn save_list_discard_round_trip() {
    let dir = temp_dir("roundtrip");
    let entry = RecoveryEntry {
        document_id: "doc-abc".into(),
        path: Some("/home/u/notes/a.md".into()),
        markdown: "# 草稿\n\n未保存内容".into(),
        revision: "42".into(),
        saved_at: 1_700_000_000,
        save_format: None,
        display_name: None,
    };
    save_recovery(&dir, &entry).expect("保存");
    let listed = list_recovery(&dir);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0], entry);
    discard_recovery(&dir, "doc-abc");
    assert!(list_recovery(&dir).is_empty());
}

#[test]
fn large_revision_keeps_64bit_precision_as_string() {
    let dir = temp_dir("precision");
    let entry = RecoveryEntry {
        document_id: "doc-big".into(),
        path: None,
        markdown: "x".into(),
        // 超过 i32 的修订号:字符串承载,不丢失精度。
        revision: "9223372036854775807".into(),
        saved_at: 0,
        save_format: None,
        display_name: None,
    };
    save_recovery(&dir, &entry).expect("保存");
    let raw = std::fs::read_to_string(dir.join("doc-big.recovery.json")).expect("读原始 JSON");
    assert!(raw.contains("9223372036854775807"), "修订号必须是保精度字符串:{raw}");
    assert_eq!(list_recovery(&dir)[0].revision, "9223372036854775807");
}

#[test]
fn concurrent_save_same_id_leaves_no_partial_file() {
    let dir = temp_dir("concurrent");
    let handles: Vec<_> = (0..8)
        .map(|i| {
            let dir = dir.clone();
            std::thread::spawn(move || {
                save_recovery(
                    &dir,
                    &RecoveryEntry {
                        document_id: "doc-race".into(),
                        path: None,
                        markdown: format!("writer {i}"),
                        revision: "1".into(),
                        saved_at: i as i64,
                        save_format: None,
                        display_name: None,
                    },
                )
            })
        })
        .collect();
    for handle in handles {
        handle.join().expect("线程成功").expect("写入成功");
    }
    // 单文件、完整 JSON(最终写入者胜,内容可解析)。
    let listed = list_recovery(&dir);
    assert_eq!(listed.len(), 1);
    assert!(listed[0].markdown.starts_with("writer "));
}

#[test]
fn display_name_uses_the_shared_json_key() {
    let dir = temp_dir("display-name");
    let mut entry = sample_entry("doc-name");
    entry.display_name = Some("未命名 3".into());
    save_recovery(&dir, &entry).expect("保存");
    let raw = std::fs::read_to_string(dir.join("doc-name.recovery.json")).expect("读原始 JSON");
    assert!(
        raw.contains(r#""displayName": "未命名 3""#),
        "显示名须写入共享键 displayName:{raw}"
    );
    assert_eq!(list_recovery(&dir)[0].display_name.as_deref(), Some("未命名 3"));
}

#[test]
fn snapshots_without_a_display_name_still_load_and_omit_the_key() {
    let dir = temp_dir("no-display-name");
    // 加字段之前写出的快照:可正常读取,显示名为 None。
    std::fs::write(
        dir.join("doc-old.recovery.json"),
        r#"{"documentId":"doc-old","path":null,"markdown":"旧内容","revision":"7","savedAt":5}"#,
    )
    .expect("写旧快照");
    let listed = list_recovery(&dir);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].display_name, None);
    assert_eq!(listed[0].markdown, "旧内容");
    // 没有显示名时不写出该键,保持与旧快照一致的形状。
    let serialized = serde_json::to_string(&listed[0]).expect("序列化");
    assert!(!serialized.contains("displayName"), "{serialized}");
}

#[test]
fn discard_all_removes_every_snapshot() {
    let dir = temp_dir("discard-all");
    for id in ["doc-a", "doc-b", "doc-c"] {
        save_recovery(&dir, &sample_entry(id)).expect("写入");
    }
    assert_eq!(list_recovery(&dir).len(), 3);
    discard_all(&dir);
    assert!(list_recovery(&dir).is_empty());
}

#[test]
fn recovered_files_preserve_encoding_bom_and_newlines_or_refuse_lossy_output() {
    use markleaf::data::recovery::SaveFormat;
    use markleaf::documents::store::{read_document, write_document};
    let dir = temp_dir("format");
    let path = dir.join("a.md");
    let original = [0xff, 0xfe, 65, 0, 13, 0, 10, 0];
    std::fs::write(&path, original).unwrap();
    let mut draft = sample_entry("format");
    draft.markdown = "中\n".into();
    let expected = [0xff, 0xfe, 0x2d, 0x4e, 13, 0, 10, 0];
    assert_eq!(draft.encoded_bytes(Some(&original)).unwrap(), expected);
    draft.save_format = Some(SaveFormat {
        encoding: "UTF-16LE".into(), bom: true, new_line: "CRLF".into(), plain_text: true,
    });
    save_recovery(&dir, &draft).unwrap();
    let restored = list_recovery(&dir).pop().unwrap();
    let bytes = restored.encoded_bytes(None).unwrap();
    write_document(&path, &bytes, &read_document(&path).unwrap()).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), expected);
    draft.save_format.as_mut().unwrap().encoding = "US-ASCII".into();
    assert_eq!(draft.encoded_bytes(None).unwrap_err(), "US-ASCII");
    draft.save_format.as_mut().unwrap().encoding = "GB2312".into();
    assert_eq!(draft.encoded_bytes(None).unwrap(), [0xd6, 0xd0, 13, 10]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn legacy_snapshot_is_readable_and_does_not_resurface_after_discard() {
    use markleaf::data::recovery::{read_recovery, discard_recovery};
    let dir = temp_dir("legacy");
    std::fs::write(dir.join("draft_1.md"), "旧内容").unwrap();
    std::fs::write(dir.join("draft_1.meta"), r#"{"revision":"7"}"#).unwrap();
    assert_eq!(read_recovery(&dir, "draft_1").unwrap().markdown, "旧内容");
    save_recovery(&dir, &sample_entry("draft_1")).unwrap();
    discard_recovery(&dir, "../draft_1");
    assert_eq!(read_recovery(&dir, "draft_1").unwrap().markdown, "x");
    discard_recovery(&dir, "draft_1");
    assert!(list_recovery(&dir).is_empty());
    assert!(!dir.join("draft_1.meta").exists());
    std::fs::remove_dir_all(dir).unwrap();
}
