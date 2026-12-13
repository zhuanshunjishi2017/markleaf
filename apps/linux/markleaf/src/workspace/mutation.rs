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

// 与 macOS 的 availableWorkspaceName 一致。候选仅用于建议；实际创建必须独占。
fn candidates(target: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    let stem = target.file_stem().unwrap_or_default();
    std::iter::once(target.to_path_buf()).chain((2u64..).map(move |index| {
        let mut name = stem.to_os_string();
        name.push(format!(" {index}"));
        if let Some(ext) = target.extension() {
            name.push(".");
            name.push(ext);
        }
        target.with_file_name(name)
    }))
}

pub fn suggested_name(root: &Path, directory: &str, name: &str) -> String {
    let target = resolve(root, directory).join(name);
    let suggested = candidates(&target)
        .find(|path| path.symlink_metadata().is_err())
        .and_then(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| name.to_string());
    suggested
}

fn destination(root: &Path, relative: &str) -> std::io::Result<PathBuf> {
    let root_abs = root.canonicalize()?;
    let mut dir = root.to_path_buf();
    for part in relative.split('/').filter(|s| !s.is_empty()) {
        if part == "." || part == ".." { return Err(NameError::NotSingleSegment.into()); }
        dir.push(part);
        match fs::create_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            result => result?,
        }
        if !dir.canonicalize()?.starts_with(&root_abs) || !dir.is_dir() {
            return Err(NameError::NotSingleSegment.into());
        }
    }
    Ok(dir)
}

pub fn import_file(root: &Path, directory: &str, source: &Path) -> std::io::Result<PathBuf> {
    let name = source.file_name().ok_or(NameError::NotSingleSegment)?;
    if !source.is_file() { return Err(std::io::ErrorKind::InvalidInput.into()); }
    let dir = destination(root, directory)?;
    let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
    std::io::copy(&mut fs::File::open(source)?, temp.as_file_mut())?;
    for path in candidates(&dir.join(name)) {
        match temp.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => temp = e.file,
            Err(e) => return Err(e.error),
        }
    }
    Err(NameError::AlreadyExists.into())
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
    use std::io::Write;
    let name = match requested {
        Some(input) => new_file_name(input, kind)?,
        None => crate::l10n::t(match kind {
            NewFileKind::Markdown => "未命名.md",
            NewFileKind::PlainText => "未命名.txt",
        }),
    };
    let dir = destination(root, dir_relative)?;
    for path in candidates(&dir.join(name)) {
        match fs::File::create_new(&path) {
            Ok(mut file) => {
                if kind == NewFileKind::Markdown {
                    file.write_all(b"# \n")?;
                }
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if requested.is_some() { return Err(NameError::AlreadyExists.into()); }
            }
            Err(e) => return Err(e),
        }
    }
    Err(NameError::AlreadyExists.into())
}

/// 用户已在输入框确认名称，发生冲突时不擅自更名。
pub fn create_folder(root: &Path, dir_relative: &str, name: &str) -> std::io::Result<PathBuf> {
    let name = single_segment_name(name)?;
    let target = destination(root, dir_relative)?.join(name);
    match fs::create_dir(&target) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(NameError::AlreadyExists.into()),
        result => result.map(|_| target),
    }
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
    fn imports_and_new_files_do_not_clobber_existing_names_or_dangling_links() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let src = root.join("会议.md");
        fs::write(&src, "incoming").unwrap();
        let folder = create_folder(root, "", "docs").unwrap();
        assert!(create_folder(root, "", "docs").is_err());
        fs::write(folder.join("会议.md"), "old").unwrap();
        let missing = root.join("missing");
        std::os::unix::fs::symlink(&missing, folder.join("会议 2.md")).unwrap();
        assert_eq!(suggested_name(root, "docs", "会议.md"), "会议 3.md");
        assert!(create_file(root, "docs", Some("会议 2.md"), NewFileKind::Markdown).is_err());
        assert_eq!(import_file(root, "docs", &src).unwrap(), folder.join("会议 3.md"));
        assert_eq!(fs::read(folder.join("会议 3.md")).unwrap(), b"incoming");
        assert_eq!(fs::read(folder.join("会议.md")).unwrap(), b"old");
        assert!(!missing.exists());
    }

    #[test]
    fn concurrent_default_names_are_distinct() {
        let dir = tempfile::tempdir().unwrap();
        let names = std::thread::scope(|s| {
            let tasks: Vec<_> = (0..12).map(|_| s.spawn(|| {
                create_file(dir.path(), "", None, NewFileKind::Markdown).unwrap()
            })).collect();
            tasks.into_iter().map(|task| task.join().unwrap()).collect::<std::collections::HashSet<_>>()
        });
        assert_eq!(names.len(), 12);
    }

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
