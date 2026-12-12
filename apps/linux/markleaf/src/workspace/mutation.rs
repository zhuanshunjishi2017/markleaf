// 工作区文件系统变更:新建/重命名/删除(对齐桌面 WorkspaceMutationPolicy)。
// 所有路径参数为"工作区根内的相对路径",函数内强制拼回根下,杜绝逃逸。
use std::fs;
use std::path::{Path, PathBuf};

fn resolve(root: &Path, relative: &str) -> PathBuf {
    // 防御性过滤分隔符逃逸(".."、绝对路径),相对路径分段拼接。
    let safe: String = relative
        .split('/')
        .filter(|seg| !seg.is_empty() && *seg != ".." && *seg != ".")
        .collect::<Vec<_>>()
        .join("/");
    root.join(safe)
}

pub fn unique_path(target: &Path) -> PathBuf {
    // 同名去重:未命名.md → 未命名-2.md → 未命名-3.md(保留扩展名)。
    if !target.exists() {
        return target.to_path_buf();
    }
    let stem = target
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = target
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    for index in 2..1000 {
        let candidate = target.with_file_name(format!("{stem}-{index}{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    target.with_file_name(format!("{stem}-new{ext}"))
}

fn ensure_parent(target: &Path) -> std::io::Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}

/// 名字不可用的情形;文案经 [`std::fmt::Display`] 按进程级语言给出。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    /// 去掉首尾空白后为空。
    Empty,
    /// 含路径分隔符、NUL,或是 `.` / `..`:不是单个文件或文件夹的名字。
    NotSingleSegment,
    /// 同名文件或文件夹已存在。
    AlreadyExists,
}

impl NameError {
    fn message_key(self) -> &'static str {
        match self {
            NameError::Empty => "名称不能为空",
            NameError::NotSingleSegment => "名称不能包含路径分隔符",
            NameError::AlreadyExists => "同名文件或文件夹已存在。",
        }
    }
}

impl std::fmt::Display for NameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", crate::l10n::t(self.message_key()))
    }
}

impl std::error::Error for NameError {}

impl From<NameError> for std::io::Error {
    fn from(error: NameError) -> Self {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, error)
    }
}

/// 校验用户输入的单个名字(文件或文件夹):去掉首尾空白,非空,且是单个路径段。
/// 不含 `/` 与 NUL,也不是 `.` / `..`。Ok 返回规范化后的名字。
pub fn single_segment_name(raw: &str) -> Result<String, NameError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(NameError::Empty);
    }
    // 反斜杠在 Linux 上是合法的文件名字符,不是分隔符,保留。
    if trimmed.contains(['/', '\0']) || trimmed == "." || trimmed == ".." {
        return Err(NameError::NotSingleSegment);
    }
    Ok(trimmed.to_string())
}

/// 新文档的类型(决定缺省扩展名与初始内容)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewFileKind {
    Markdown,
    PlainText,
}

impl NewFileKind {
    pub fn extension(self) -> &'static str {
        match self {
            NewFileKind::Markdown => "md",
            NewFileKind::PlainText => "txt",
        }
    }
}

/// 按用户输入定文件名(对齐 macOS workspaceFileName):已经带 md / markdown / txt
/// 扩展名就原样用,否则补上该类型的扩展名。
pub fn new_file_name(requested: &str, kind: NewFileKind) -> Result<String, NameError> {
    let name = single_segment_name(requested)?;
    let has_known_extension = std::path::Path::new(&name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "md" | "markdown" | "txt"));
    Ok(if has_known_extension { name } else { format!("{name}.{}", kind.extension()) })
}

/// 在相对目录(空 = 根)下新建文件。
/// `requested` 是用户输入的名字(Some)或缺省名(None);用户输入的名字按 [`new_file_name`]
/// 定形,同名已存在时报错;缺省名同名自动追加序号。
pub fn create_file(root: &Path, dir_relative: &str, requested: Option<&str>, kind: NewFileKind) -> std::io::Result<PathBuf> {
    let dir = resolve(root, dir_relative);
    let target = match requested {
        // 用户给了名字:同名已存在就报错,不替用户改名(对齐 macOS)。
        Some(input) => {
            let target = dir.join(new_file_name(input, kind)?);
            if target.exists() {
                return Err(NameError::AlreadyExists.into());
            }
            target
        }
        None => unique_path(&dir.join(crate::l10n::t(match kind {
            NewFileKind::Markdown => "未命名.md",
            NewFileKind::PlainText => "未命名.txt",
        }))),
    };
    ensure_parent(&target)?;
    fs::write(&target, if kind == NewFileKind::Markdown { "# \n" } else { "" })?;
    Ok(target)
}

/// 在相对目录下新建文件夹;名字先过 [`single_segment_name`]。
pub fn create_folder(root: &Path, dir_relative: &str, name: &str) -> std::io::Result<PathBuf> {
    let dir = resolve(root, dir_relative);
    let target = unique_path(&dir.join(single_segment_name(name)?));
    fs::create_dir_all(&target)?;
    Ok(target)
}

/// 重命名(同目录内);返回新相对路径。目标同名已存在时报错。
pub fn rename_entry(root: &Path, relative: &str, new_name: &str) -> std::io::Result<String> {
    let source = resolve(root, relative);
    let parent = source
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| root.to_path_buf());
    // 名字必须单个路径段:否则 `../x` 会把文件挪出所在目录。
    let target = parent.join(single_segment_name(new_name)?);
    rename_without_overwrite(&source, &target)?;
    Ok(target.strip_prefix(root).expect("workspace entry").to_string_lossy().into_owned())
}

pub fn rename_without_overwrite(source: &Path, target: &Path) -> std::io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    match renameat_with(CWD, source, CWD, target, RenameFlags::NOREPLACE) {
        Err(rustix::io::Errno::EXIST) => Err(NameError::AlreadyExists.into()),
        result => result.map_err(Into::into),
    }
}

/// 拖动的落点是相对目录，空目录表示根。返回实际落点供标签和恢复记录同步。
pub fn move_entry(root: &Path, relative: &str, directory: &str) -> std::io::Result<PathBuf> {
    let source = resolve(root, relative);
    let parent = resolve(root, directory);
    if source == root || parent.starts_with(&source) || !parent.canonicalize()?.starts_with(root.canonicalize()?) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let target = parent.join(source.file_name().ok_or(std::io::ErrorKind::InvalidInput)?);
    rename_without_overwrite(&source, &target)?;
    Ok(target)
}

/// 由桌面环境选择对应卷的回收站。失败时保留原件并由调用方报告错误。
pub fn delete_entry(root: &Path, relative: &str) -> std::io::Result<()> {
    use gtk::gio::{self, prelude::FileExt};
    let target = resolve(root, relative);
    if target == root {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    gio::File::for_path(target)
        .trash(gio::Cancellable::NONE)
        .map_err(std::io::Error::other)
}

/// 读取文本文件内容(复制文件内容用)。
pub fn read_text(root: &Path, relative: &str) -> std::io::Result<String> {
    fs::read(resolve(root, relative)).map(|bytes| crate::documents::encoding::detect(&bytes).decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每个测试自己的临时工作区根;Drop 时清理。
    struct Root(PathBuf);

    impl Root {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("markleaf-mutation-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("建临时目录");
            Root(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn single_segment_names_trim_and_reject_separators() {
        assert_eq!(single_segment_name("  notes.md ").as_deref(), Ok("notes.md"));
        assert_eq!(single_segment_name("中文 名.txt").as_deref(), Ok("中文 名.txt"));
        // 反斜杠在 Linux 上是普通字符。
        assert_eq!(single_segment_name(r"a\b.md").as_deref(), Ok(r"a\b.md"));
        for empty in ["", "   ", "\t\n"] {
            assert_eq!(single_segment_name(empty), Err(NameError::Empty), "{empty:?}");
        }
        // 含分隔符、NUL,或是目录别名:都不是单个名字。
        for bad in ["a/b.md", "../x.md", "..", ".", "a\0b"] {
            assert_eq!(single_segment_name(bad), Err(NameError::NotSingleSegment), "{bad:?}");
        }
    }

    #[test]
    fn new_file_names_keep_known_extensions_and_add_missing_ones() {
        // 没有 md / markdown / txt 扩展名就补上该类型的扩展名。
        assert_eq!(new_file_name("notes", NewFileKind::Markdown).as_deref(), Ok("notes.md"));
        assert_eq!(new_file_name("notes", NewFileKind::PlainText).as_deref(), Ok("notes.txt"));
        // 已带任一种已知扩展名就原样用(大小写不敏感)。
        for kept in ["notes.md", "notes.MD", "notes.markdown", "notes.txt"] {
            assert_eq!(new_file_name(kept, NewFileKind::Markdown).as_deref(), Ok(kept), "{kept}");
        }
        // 其它扩展名不算:照补。
        assert_eq!(new_file_name("notes.docx", NewFileKind::Markdown).as_deref(), Ok("notes.docx.md"));
        assert_eq!(new_file_name("", NewFileKind::Markdown), Err(NameError::Empty));
    }

    #[test]
    fn create_file_uses_the_requested_name() {
        let root = Root::new("create-file");
        let path = create_file(root.path(), "", Some("我的笔记"), NewFileKind::Markdown).expect("新建");
        assert_eq!(path, root.path().join("我的笔记.md"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "# \n");

        let path = create_file(root.path(), "", Some("readme"), NewFileKind::PlainText).expect("新建");
        assert_eq!(path, root.path().join("readme.txt"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "");

        // 相对目录下的文件。
        let path = create_file(root.path(), "docs", Some("a.md"), NewFileKind::Markdown).expect("新建");
        assert_eq!(path, root.path().join("docs").join("a.md"));
    }

    #[test]
    fn create_file_refuses_duplicates_and_escapes() {
        let root = Root::new("create-file-refuse");
        create_file(root.path(), "", Some("a"), NewFileKind::Markdown).expect("新建");
        // 同名已存在:报错,不替用户改名(对齐 macOS)。
        assert_eq!(
            create_file(root.path(), "", Some("a.md"), NewFileKind::Markdown).unwrap_err().kind(),
            std::io::ErrorKind::InvalidInput
        );
        assert!(!root.path().join("a-2.md").exists());

        // 带分隔符的名字被拒,不会在工作区之外或子目录里冒出文件。
        assert!(create_file(root.path(), "", Some("../escape"), NewFileKind::Markdown).is_err());
        assert!(create_file(root.path(), "", Some("sub/inner"), NewFileKind::Markdown).is_err());
        assert!(!root.path().parent().unwrap().join("escape.md").exists());
        assert!(!root.path().join("sub").exists());
    }

    #[test]
    fn create_file_without_a_request_numbers_the_default_name() {
        let root = Root::new("create-default");
        let first = create_file(root.path(), "", None, NewFileKind::Markdown).expect("新建");
        let second = create_file(root.path(), "", None, NewFileKind::Markdown).expect("新建");
        assert_ne!(first, second, "缺省名同名自动加序号");
        assert!(first.is_file() && second.is_file());
    }

    #[test]
    fn drag_moves_both_ways_without_overwriting_or_renaming_a_collision() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("note.md"), "one").unwrap();
        assert_eq!(move_entry(root, "note.md", "a/b").unwrap(), root.join("a/b/note.md"));
        assert!(move_entry(root, "a", "a/b").is_err());
        fs::write(root.join("note.md"), "two").unwrap();
        assert!(move_entry(root, "a/b/note.md", "").is_err());
        assert!(rename_entry(root, "note.md", "a").is_err());
        assert_eq!(fs::read(root.join("note.md")).unwrap(), b"two");
        fs::remove_file(root.join("note.md")).unwrap();
        assert_eq!(move_entry(root, "a/b/note.md", "").unwrap(), root.join("note.md"));
        assert_eq!(fs::read(root.join("note.md")).unwrap(), b"one");
    }

    #[test]
    fn rename_and_folder_stay_inside_the_workspace() {
        let root = Root::new("rename");
        let source = create_file(root.path(), "docs", Some("a"), NewFileKind::Markdown).expect("新建");
        let relative = "docs/a.md";

        // 同目录内改名。
        rename_entry(root.path(), relative, "b.md").expect("改名");
        assert!(root.path().join("docs").join("b.md").exists());
        assert!(!source.exists());

        // 带分隔符的名字被拒:文件不会被挪出所在目录。
        let err = rename_entry(root.path(), "docs/b.md", "../../escaped.md").unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        assert!(root.path().join("docs").join("b.md").exists());
        assert!(!root.path().parent().unwrap().join("escaped.md").exists());

        // 文件夹同理。
        assert!(create_folder(root.path(), "", "../folder").is_err());
        assert!(!root.path().parent().unwrap().join("folder").exists());
        assert_eq!(create_folder(root.path(), "", "folder").expect("新建文件夹"), root.path().join("folder"));
    }
}

#[cfg(test)]
mod file_tests {
    use super::*;
    use crate::workspace::{model::scan_workspace, search::{SearchMode, search_workspace}};

    #[test]
    fn imported_markdown_is_listed_searchable_and_copied_with_its_encoding() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let name = "abc.MARKDOWN";
        fs::write(root.join(name), [0xd6, 0xd0, 0xce, 0xc4]).unwrap();
        assert_eq!(scan_workspace(root)[0].relative, name);
        assert_eq!(read_text(root, name).unwrap(), "中文");
        assert_eq!(search_workspace(root, "中文", SearchMode::Content).len(), 1);
    }
}
