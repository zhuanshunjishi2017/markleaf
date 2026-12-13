// 工作区枚举与增量 diff:仅 .md/.txt 与文件夹(与 README 承诺一致),
// 忽略隐藏条目;排序:目录在前、名称字典序(侧栏树/列表数据源)。
use std::fs;

use crate::documents::encoding::detect;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceKind {
    Markdown,
    PlainText,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceEntry {
    /// 相对工作区根的 POSIX 风格路径(如 sub/d.md)。
    pub relative: String,
    pub kind: WorkspaceKind,
    /// 列表模式卡片:修改时间(Unix 秒;目录/不可得 = 0)。
    pub modified: i64,
    /// 列表模式卡片:正文预览(截断;目录/读取失败 = 空)。
    pub preview: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceSortOrder {
    FileNameAscending,
    FileNameDescending,
    ModifiedTimeAscending,
    #[default]
    ModifiedTimeDescending,
}

impl WorkspaceSortOrder {
    pub fn sort_cards(self, entries: &mut [WorkspaceEntry]) {
        // 列表跨目录，按文件名排序；同名、同一秒修改时以相对路径稳定区分。
        match self {
            Self::FileNameAscending => entries.sort_by_cached_key(|e| e.display_name().to_lowercase()),
            Self::FileNameDescending => entries.sort_by_cached_key(|e| std::cmp::Reverse(e.display_name().to_lowercase())),
            Self::ModifiedTimeAscending => entries.sort_by_key(|e| e.modified),
            Self::ModifiedTimeDescending => entries.sort_by_key(|e| std::cmp::Reverse(e.modified)),
        }
    }
}

impl WorkspaceEntry {
    pub fn display_name(&self) -> &str {
        self.relative.rsplit('/').next().unwrap_or(&self.relative)
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct WorkspaceDelta {
    pub added: Vec<WorkspaceEntry>,
    pub removed: Vec<WorkspaceEntry>,
}

pub(super) fn is_markdown(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

pub fn is_document(name: &str) -> bool {
    is_markdown(name) || is_plain_text(name)
}

fn is_plain_text(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".txt")
}

fn scan_dir(
    root: &Path, relative_prefix: &str, previews: bool, out: &mut Vec<WorkspaceEntry>,
    cancelled: &impl Fn() -> bool,
) {
    let Ok(read) = fs::read_dir(root) else {
        return;
    };
    for item in read.flatten() {
        if cancelled() { return; }
        let Ok(file_type) = item.file_type() else {
            continue;
        };
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let relative = if relative_prefix.is_empty() {
            name.clone()
        } else {
            format!("{relative_prefix}/{name}")
        };
        if file_type.is_dir() {
            out.push(WorkspaceEntry {
                relative: relative.clone(),
                kind: WorkspaceKind::Folder,
                modified: 0,
                preview: String::new(),
            });
            scan_dir(&item.path(), &relative, previews, out, cancelled);
        } else if file_type.is_file() && is_document(&name) {
            let kind = if is_markdown(&name) { WorkspaceKind::Markdown } else { WorkspaceKind::PlainText };
            if !previews {
                out.push(WorkspaceEntry { relative, kind, modified: 0, preview: String::new() });
                continue;
            }
            let modified = item
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let preview = read_preview(&item.path(), kind == WorkspaceKind::Markdown);
            out.push(WorkspaceEntry {
                relative,
                kind,
                modified,
                preview,
            });
        }
    }
}

// 枚举后文件仍可能被替换。打开时避免等待管道写端，并在读取前核对实际类型。
pub(super) fn open_document(path: &Path) -> std::io::Result<fs::File> {
    use rustix::fs::{open, Mode, OFlags};
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = fs::File::from(open(path, flags, Mode::empty())?);
    if !file.metadata()?.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

/// 列表模式只读文件开头，沿用打开文档时的编码检测。
fn read_preview(path: &Path, markdown: bool) -> String {
    use std::io::Read;
    let Ok(file) = open_document(path) else {
        return String::new();
    };
    const LIMIT: usize = 2048;
    let mut buffer = Vec::with_capacity(LIMIT + 1);
    if file.take((LIMIT + 1) as u64).read_to_end(&mut buffer).is_err() {
        return String::new();
    }
    if buffer.len() > LIMIT {
        buffer.truncate(LIMIT);
        // 字节上限可能正好切断 UTF-8 字符，不能据此把整段判作其他编码。
        if let Err(err) = std::str::from_utf8(&buffer) {
            if err.error_len().is_none() {
                buffer.truncate(err.valid_up_to());
            }
        }
    }
    let text = detect(&buffer).decoded.replace('\0', "�");
    let mut preview = String::new();
    super::plain_text::visit_lines(&text, markdown, |_, line| {
        if !preview.is_empty() { preview.push(' '); }
        preview.push_str(line);
        preview.chars().count() <= 60
    });
    let mut chars = preview.chars();
    let mut head: String = chars.by_ref().take(60).collect();
    if chars.next().is_some() { head.push('…'); }
    head
}

/// 全量扫描(侧栏刷新数据源;文件数在产品语义内为中小规模,直接递归)。
pub fn scan_workspace(root: &Path) -> Vec<WorkspaceEntry> {
    scan_for_view(root, true)
}

pub fn scan_for_view(root: &Path, previews: bool) -> Vec<WorkspaceEntry> {
    scan_until_cancelled(root, previews, || false)
}

pub(crate) fn scan_until_cancelled(
    root: &Path, previews: bool, cancelled: impl Fn() -> bool,
) -> Vec<WorkspaceEntry> {
    let mut entries = Vec::new();
    scan_dir(root, "", previews, &mut entries, &cancelled);
    if cancelled() { return Vec::new(); }
    // 排序:目录在前,其余名称字典序(与桌面侧栏一致)。
    entries.sort_by(|a, b| {
        let folder_a = a.kind == WorkspaceKind::Folder;
        let folder_b = b.kind == WorkspaceKind::Folder;
        folder_b.cmp(&folder_a).then_with(|| a.relative.cmp(&b.relative))
    });
    entries
}

/// 增量 diff(监视器防抖后刷新用;展开/选中/滚动状态由 GTK 层保留)。
pub fn diff_entries(before: &[WorkspaceEntry], after: &[WorkspaceEntry]) -> WorkspaceDelta {
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for entry in after {
        if !before.contains(entry) {
            added.push(entry.clone());
        }
    }
    for entry in before {
        if !after.contains(entry) {
            removed.push(entry.clone());
        }
    }
    WorkspaceDelta { added, removed }
}
