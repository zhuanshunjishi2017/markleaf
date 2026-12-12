// 保存冲突与外部修改的决策:什么时候算冲突、冲突之后有哪几条路、监视到文件变了怎么办。
// 对齐两端:冲突检测的适用范围照 Windows(DocumentFileService.SaveAsync——只对「文档自己的
// 路径」检测,另存为到别的路径不算冲突);外部修改的去向照 macOS(TabExternalChangePolicy)。
// 只做决定,不碰文件系统与 GTK;接线在 ui::window。
use std::path::{Path, PathBuf};

use super::store::DocumentSnapshot;

/// 一次写入的目标相对文档是什么关系。
#[derive(Debug, Clone)]
pub enum SaveTarget<'a> {
    /// 写回文档自己的路径:磁盘上的内容必须还是上次读到的那一份。
    Own { baseline: &'a DocumentSnapshot },
    /// 另存为到别的路径(用户在保存对话框里已经确认过要不要替换):直接写。
    Other,
}

/// 判断这次保存要不要做冲突检测、拿什么当基线。
///
/// `document` 是文档当前的路径,`target` 是这次要写的路径。两者相同是「保存」,
/// 用读入时的快照当基线;不同是「另存为」,那个文件是否存在、内容如何都与本文档无关。
pub fn save_target<'a>(document: Option<&'a Path>, target: &'a Path, baseline: &'a DocumentSnapshot) -> SaveTarget<'a> {
    match document {
        Some(document) if same_file(document, target) => SaveTarget::Own { baseline },
        _ => SaveTarget::Other,
    }
}

/// 同名路径和指向同一文件的链接都不能绕过只读与覆盖检查。
pub fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    normalize(a) == normalize(b) || matches!((a.metadata(), b.metadata()),
        (Ok(x), Ok(y)) if x.dev() == y.dev() && x.ino() == y.ino())
}

fn normalize(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map(|cwd| cwd.join(path)).unwrap_or_else(|_| path.to_path_buf())
    }
}

/// 冲突之后用户选了哪条路。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictChoice {
    /// 什么都不做:当前内容留在编辑器里,磁盘上的外部版本原样保留。
    Cancel,
    /// 丢掉当前内容,重新读磁盘上的版本。
    Reload,
    /// 把当前内容存到别的文件去,两个版本都保留。
    SaveAs,
    /// 用当前内容覆盖磁盘上的外部版本。
    Overwrite,
}

impl ConflictChoice {
    /// 对话框的响应 id → 去向。关闭窗口、按 Esc 走的都是 close_response("cancel");
    /// 认不出的响应 id 同样按取消处理——宁可什么都不写。
    pub fn from_response(response: &str) -> Self {
        match response {
            "reload" => Self::Reload,
            "save-as" => Self::SaveAs,
            "overwrite" => Self::Overwrite,
            _ => Self::Cancel,
        }
    }
}

/// 一次保存的结局,决定状态栏说什么、文档算不算已保存。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveOutcome {
    /// 写盘成功。
    Saved,
    /// 用户取消了:内容还在编辑器里,文档仍是未保存。
    Cancelled,
    /// 写盘失败(权限、磁盘满……),内容同样留在编辑器里。
    Failed,
}

impl SaveOutcome {
    /// 保存成功之后文档才算干净。
    pub fn is_saved(self) -> bool {
        matches!(self, SaveOutcome::Saved)
    }
}

/// 磁盘上的文件相对基线变没变。读不出来(被删了、没权限)都算变了。
pub fn disk_matches(baseline: &DocumentSnapshot, disk: &std::io::Result<DocumentSnapshot>) -> bool {
    match disk {
        Ok(current) => baseline.content_hash == current.content_hash && baseline.path == current.path,
        Err(_) => false,
    }
}

/// 监视到文件有动静时的去向(对齐 macOS TabExternalChangePolicy)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalChange {
    /// 与己无关(自己刚写的、内容没变):什么都不做。
    Ignore,
    /// 文件没了、文档有未保存的修改:留着内容,状态栏说明。
    KeepPending,
    /// 文件没了、文档是干净的:状态栏说明。
    ShowMissing,
    /// 文件变了、文档是干净的:直接重新加载。
    Reload,
    /// 文件变了、文档有未保存的修改:问用户「重新加载 / 忽略」。
    PresentConflict,
}

/// `fingerprint_changed`:磁盘上的内容与基线是否不同;文件读不出来时为真。
pub fn external_change(dirty: bool, file_exists: bool, fingerprint_changed: bool) -> ExternalChange {
    if !file_exists {
        return if dirty { ExternalChange::KeepPending } else { ExternalChange::ShowMissing };
    }
    if !fingerprint_changed {
        return ExternalChange::Ignore;
    }
    if dirty {
        ExternalChange::PresentConflict
    } else {
        ExternalChange::Reload
    }
}

/// 另存为之后文档的类型跟着扩展名走(`.txt` 是纯文本,其余按 Markdown;与两端的
/// NewDocumentKind.from(fileExtension:) 一致)。
pub fn document_type_for(path: &Path) -> &'static str {
    match path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("txt") => "plainText",
        _ => "markdown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(path: &str, content: &[u8]) -> DocumentSnapshot {
        DocumentSnapshot {
            path: PathBuf::from(path),
            bytes: content.to_vec(),
            mtime: std::time::SystemTime::UNIX_EPOCH,
            content_hash: content_hash(content),
        }
    }

    fn content_hash(content: &[u8]) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        Sha256::digest(content).into()
    }

    #[test]
    fn saving_to_the_documents_own_path_checks_the_baseline() {
        let baseline = snapshot("/notes/a.md", b"old");
        match save_target(Some(Path::new("/notes/a.md")), Path::new("/notes/a.md"), &baseline) {
            SaveTarget::Own { baseline: found } => assert!(std::ptr::eq(found, &baseline), "基线要是读入时的那份快照"),
            SaveTarget::Other => panic!("保存到自己的路径要检测冲突"),
        }
    }

    #[test]
    fn save_as_to_another_path_is_never_a_conflict() {
        let baseline = snapshot("/notes/a.md", b"old");
        // 目标文件已存在也照样写:要不要替换是保存对话框问过了的。
        assert!(matches!(save_target(Some(Path::new("/notes/a.md")), Path::new("/notes/b.md"), &baseline), SaveTarget::Other));
        // 未命名文档第一次保存:同样不算冲突。
        assert!(matches!(save_target(None, Path::new("/notes/new.md"), &DocumentSnapshot::default()), SaveTarget::Other));
    }

    #[test]
    fn aliases_are_not_new_save_targets() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("doc.md");
        let link = dir.path().join("link.md");
        std::fs::write(&path, "text").unwrap();
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(same_file(&path, &link));
        assert!(matches!(save_target(Some(&path), &link, &DocumentSnapshot::default()), SaveTarget::Own { .. }));
    }

    #[test]
    fn a_relative_and_an_absolute_path_to_the_same_file_match() {
        let cwd = std::env::current_dir().expect("工作目录");
        let absolute = cwd.join("same.md");
        assert!(same_file(Path::new("same.md"), &absolute));
        assert!(!same_file(Path::new("a.md"), Path::new("b.md")));
    }

    #[test]
    fn a_changed_or_missing_disk_file_fails_the_baseline() {
        let baseline = snapshot("/notes/a.md", b"old");
        assert!(disk_matches(&baseline, &Ok(snapshot("/notes/a.md", b"old"))));
        assert!(!disk_matches(&baseline, &Ok(snapshot("/notes/a.md", b"new"))));
        // 文件被删了:基线对不上。
        assert!(!disk_matches(&baseline, &Err(std::io::Error::other("gone"))));
    }

    #[test]
    fn only_a_successful_save_makes_the_document_clean() {
        assert!(SaveOutcome::Saved.is_saved());
        assert!(!SaveOutcome::Cancelled.is_saved());
        assert!(!SaveOutcome::Failed.is_saved());
    }

    #[test]
    fn external_changes_follow_the_macos_policy() {
        use ExternalChange::*;
        // 文件没了。
        assert_eq!(external_change(true, false, true), KeepPending);
        assert_eq!(external_change(false, false, true), ShowMissing);
        // 内容没变(自己刚写的那一次)。
        assert_eq!(external_change(true, true, false), Ignore);
        assert_eq!(external_change(false, true, false), Ignore);
        // 内容变了。
        assert_eq!(external_change(false, true, true), Reload);
        assert_eq!(external_change(true, true, true), PresentConflict);
    }

    #[test]
    fn dialog_responses_map_to_choices_and_unknown_ones_cancel() {
        use ConflictChoice::*;
        assert_eq!(ConflictChoice::from_response("cancel"), Cancel);
        assert_eq!(ConflictChoice::from_response("reload"), Reload);
        assert_eq!(ConflictChoice::from_response("save-as"), SaveAs);
        assert_eq!(ConflictChoice::from_response("overwrite"), Overwrite);
        // 关窗、Esc、认不出的 id:都按取消。
        assert_eq!(ConflictChoice::from_response("close"), Cancel);
        assert_eq!(ConflictChoice::from_response(""), Cancel);
    }

    #[test]
    fn the_document_type_follows_the_new_extension() {
        assert_eq!(document_type_for(Path::new("/n/a.txt")), "plainText");
        assert_eq!(document_type_for(Path::new("/n/A.TXT")), "plainText");
        assert_eq!(document_type_for(Path::new("/n/a.md")), "markdown");
        assert_eq!(document_type_for(Path::new("/n/a")), "markdown");
        assert_eq!(document_type_for(Path::new("/n/a.markdown")), "markdown");
    }
}
