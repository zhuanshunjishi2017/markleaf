// 恢复快照存储:.recovery.json 共享格式(kernel-boundaries 统一行为节)。
// 单文件原子保存(内容+元数据一个文件),修订号用字符串保留 64 位精度;
// 正常保存后由调用方 discard;旧格式(.md+.meta)的读取在启动迁移处处理(M3)。
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use crate::documents::controller::{EncodingDecision, ENCODING_CHOICES};
use crate::documents::encoding::{NewLinePolicy, apply_newline, detect, detect_newline};

/// 快照正文为 UTF-8，写回文档时另按原来的保存格式编码。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveFormat {
    pub encoding: String,
    pub bom: bool,
    pub new_line: String,
    pub plain_text: bool,
}

impl SaveFormat {
    pub fn capture(encoding: EncodingDecision, newline: &NewLinePolicy, plain_text: bool) -> Self {
        Self {
            encoding: encoding.display_name(),
            bom: encoding.bom,
            new_line: newline.as_str().into(),
            plain_text,
        }
    }

    pub fn resolve(&self) -> Option<(EncodingDecision, NewLinePolicy)> {
        let mut encoding = if let Some(label) = ENCODING_CHOICES.iter().find(|label| label.eq_ignore_ascii_case(&self.encoding)) {
            EncodingDecision::from_menu_choice(label)?
        } else {
            let codec = encoding_rs::Encoding::for_label(self.encoding.as_bytes())?;
            if codec.name().eq_ignore_ascii_case(&self.encoding) {
                EncodingDecision { encoding: codec, ..EncodingDecision::utf8() }
            } else {
                return None;
            }
        };
        encoding.bom = self.bom;
        let newline = match self.new_line.as_str() {
            "LF" => NewLinePolicy::Lf,
            "CRLF" => NewLinePolicy::Crlf,
            "CR" => NewLinePolicy::Cr,
            "MIXED" => NewLinePolicy::Mixed,
            _ => return None,
        };
        Some((encoding, newline))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecoveryEntry {
    #[serde(rename = "saveFormat", default, skip_serializing_if = "Option::is_none")]
    pub save_format: Option<SaveFormat>,
    #[serde(rename = "documentId")]
    pub document_id: String,
    #[serde(rename = "path")]
    pub path: Option<String>,
    pub markdown: String,
    /// 修订号字符串(64 位精度)。
    pub revision: String,
    #[serde(rename = "savedAt")]
    pub saved_at: i64,
    /// 文档显示名(对齐 macOS/Windows 的 displayName:文件名或「未命名 N」);
    /// 旧快照没有该字段,读取时为 None。
    #[serde(rename = "displayName", default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

impl RecoveryEntry {
    /// 旧快照没有格式信息时，仅从原文件推断，不能借用另存为目标的格式。
    pub fn encoded_bytes(&self, original: Option<&[u8]>) -> Result<Vec<u8>, String> {
        let (encoding, newline) = if let Some(format) = &self.save_format {
            format.resolve().ok_or_else(|| format.encoding.clone())?
        } else if let Some(bytes) = original.filter(|bytes| !bytes.is_empty()) {
            let detection = detect(bytes);
            (EncodingDecision::from_detection(&detection), detect_newline(&detection.decoded))
        } else {
            return Ok(self.markdown.as_bytes().to_vec());
        };
        let text = apply_newline(&self.markdown, newline);
        if !encoding.can_encode_losslessly(&text) {
            return Err(encoding.display_name());
        }
        Ok(encoding.encode(&text))
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

fn entry_path(dir: &Path, document_id: &str) -> PathBuf {
    // documentId 来自 UUID(字母数字连字符),无路径风险;防御性过滤分隔符。
    let safe: String = document_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    dir.join(format!("{safe}.recovery.json"))
}

/// 原子保存:temp + rename,并发同 id 最终一致。
/// temp 名按调用唯一(固定名会让并发方的 rename 撞 NotFound)。
pub fn save_recovery(dir: &Path, entry: &RecoveryEntry) -> std::io::Result<()> {
    if !valid_id(&entry.document_id) {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
    }
    fs::create_dir_all(dir)?;
    let json = serde_json::to_string_pretty(entry).expect("RecoveryEntry 序列化");
    let target = entry_path(dir, &entry.document_id);
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let unique = format!(
        ".recovery.{}-{seq}.tmp",
        std::process::id()
    );
    let temp = dir.join(unique);
    fs::write(&temp, json)?;
    fs::rename(&temp, target)
}

pub fn list_recovery(dir: &Path) -> Vec<RecoveryEntry> {
    let mut entries = Vec::new();
    let Ok(read) = fs::read_dir(dir) else {
        return entries;
    };
    let items: Vec<_> = read.flatten().collect();
    for item in &items {
        let path = item.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if path.file_name().and_then(|n| n.to_str()) == Some(".recovery.tmp") {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(entry) = serde_json::from_str::<RecoveryEntry>(&text) {
                if valid_id(&entry.document_id) && path == entry_path(dir, &entry.document_id) {
                    entries.push(entry);
                }
            }
        }
    }
    // 旧格式迁移(只读):`<document_id>.md` + `<document_id>.meta`
    // (meta 为 JSON:{path?, revision?, savedAt?})。新格式优先,同 id 不重复。
    let mut legacy = Vec::new();
    for item in &items {
        let path = item.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !(name.ends_with(".md") && fs::metadata(&path).map(|m| m.is_file()).unwrap_or(false)) {
            continue;
        }
        let Some(document_id) = name.strip_suffix(".md") else {
            continue;
        };
        if !valid_id(document_id) {
            continue;
        }
        if entries.iter().any(|entry| entry.document_id == document_id) {
            continue;
        }
        let meta_path = dir.join(format!("{document_id}.meta"));
        let markdown = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => continue,
        };
        let meta: serde_json::Value = fs::read_to_string(&meta_path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        legacy.push(RecoveryEntry {
            document_id: document_id.to_string(),
            path: meta.get("path").and_then(|v| v.as_str()).map(str::to_string),
            markdown,
            revision: meta
                .get("revision")
                .map(|v| v.to_string().trim_matches('"').to_string())
                .unwrap_or_else(|| "0".into()),
            saved_at: meta.get("savedAt").and_then(|v| v.as_i64()).unwrap_or(0),
            save_format: None,
            display_name: meta.get("displayName").and_then(|v| v.as_str()).map(str::to_string),
        });
    }
    entries.extend(legacy);
    entries.sort_by(|a, b| a.document_id.cmp(&b.document_id));
    entries
}

/// 读一份恢复快照(`<id>.recovery.json`)。没有、读不了、或内容不是一份快照:None。
///
/// `document_id` 来自会话清单,那是用户可改的文本——只按 entry_path 的规则拼文件名
/// (只留字母数字与连字符),带不进路径分隔符。
pub fn read_recovery(dir: &Path, document_id: &str) -> Option<RecoveryEntry> {
    if !valid_id(document_id) { return None; }
    let path = entry_path(dir, document_id);
    if !path.exists() && dir.join(format!("{document_id}.md")).is_file() {
        return list_recovery(dir).into_iter().find(|entry| entry.document_id == document_id);
    }
    let entry: RecoveryEntry = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    (entry.document_id == document_id).then_some(entry)
}

pub fn discard_recovery(dir: &Path, document_id: &str) {
    if !valid_id(document_id) { return; }
    // 先移除旧格式，避免新快照删除后旧副本再次出现在恢复列表里。
    let _ = fs::remove_file(dir.join(format!("{document_id}.md")));
    let _ = fs::remove_file(dir.join(format!("{document_id}.meta")));
    let _ = fs::remove_file(entry_path(dir, document_id));
}

/// 全部丢弃(对齐 macOS RecoveryService.discardAll / Windows RecoveryChoice.Discard)。
pub fn discard_all(dir: &Path) {
    for entry in list_recovery(dir) {
        discard_recovery(dir, &entry.document_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("markleaf-recovery-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn entry(id: &str, markdown: &str) -> RecoveryEntry {
        RecoveryEntry {
            document_id: id.to_string(),
            path: Some("/tmp/a.md".into()),
            markdown: markdown.to_string(),
            revision: "3".into(),
            saved_at: 0,
            save_format: None,
            display_name: Some("a.md".into()),
        }
    }

    #[test]
    fn a_snapshot_is_read_back_by_its_document_id() {
        let dir = scratch("read");
        save_recovery(&dir, &entry("doc-1", "# unsaved")).expect("save");
        let found = read_recovery(&dir, "doc-1").expect("saved snapshots are readable");
        assert_eq!(found.markdown, "# unsaved");
        // 没有这份快照、或文件里不是快照:None,不报错。
        assert!(read_recovery(&dir, "doc-2").is_none());
        fs::write(dir.join("broken.recovery.json"), "not json").expect("write");
        assert!(read_recovery(&dir, "broken").is_none());
        assert!(read_recovery(&dir.join("no-such-dir"), "doc-1").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_document_id_cannot_escape_the_recovery_directory() {
        // id 来自会话清单,那是用户可改的文本:里面的分隔符与点一律不认,读不到别的文件。
        let outside = scratch("outside");
        let secret = outside.join("secret.txt");
        fs::write(&secret, "do not read me").expect("write");
        let dir = outside.join("recovery");
        fs::create_dir_all(&dir).expect("create");
        let attempted = ["../secret.txt", "..", "../../etc/passwd", "a/../../secret", "/etc/passwd"];
        let mut any_read = false;
        for id in attempted {
            // 拼出来的路径必须还在恢复目录里。
            let target = entry_path(&dir, id);
            assert_eq!(target.parent(), Some(dir.as_path()), "id {id:?} resolves outside the recovery dir: {}", target.display());
            any_read |= read_recovery(&dir, id).is_some();
        }
        assert!(!any_read, "an id with path separators must not read anything");
        let _ = fs::remove_dir_all(&outside);
    }
}
