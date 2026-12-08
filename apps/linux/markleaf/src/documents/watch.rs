// 打开的文档的外部修改监视:notify(inotify)监视每个文档所在的目录,有动静时置一个标志;
// 主循环轮询到标志后重读文件、与基线比对,再按 conflict::external_change 的决定行事。
//
// 为什么监视目录而不是文件本身:保存走的是 temp + rename,原文件被整个换掉之后,
// 对它的 inotify 订阅就失效了——别的程序用编辑器保存也是这样。监视目录不受影响,
// 顺便也看得见「文件被删除」。
//
// 回调在 notify 线程触发,而窗口(Rc)不能跨线程:所以这里只置原子标志,判断都在主循环做。
// 事件本身只当「该看一眼了」的信号;文件到底变没变,以重读后的内容比对为准。
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use notify::event::{AccessKind, AccessMode, CreateKind, EventKind, ModifyKind};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};

use super::conflict::same_file;

/// 每个目录一条:notify 的一个 watch 只管一个目录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryWatch {
    /// 被监视的目录。
    pub directory: PathBuf,
    /// 挂在这个目录下、当前打开着的文档。
    pub documents: Vec<PathBuf>,
}

/// 把文档路径按所在目录归组(同一目录的文档共用一个监视)。没有父目录的路径(如根目录
/// 下的文件)跳过;文档路径原样保留,匹配时再比。返回的表按目录排序,结果稳定。
pub fn group_by_directory(documents: &[PathBuf]) -> BTreeMap<PathBuf, Vec<PathBuf>> {
    let mut groups: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for document in documents {
        // 相对路径的 parent 是空路径("a.md" → ""),那种监视没有意义。
        if let Some(directory) = document.parent().filter(|directory| !directory.as_os_str().is_empty()) {
            groups.entry(directory.to_path_buf()).or_default().push(document.clone());
        }
    }
    groups
}

/// 这个事件是不是在说「内容可能变了」。只读、改权限、改时间戳都不算——它们不改内容,
/// 而且很频繁(预览、侧栏扫描都会读文件)。
pub fn is_content_event(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Access(AccessKind::Close(AccessMode::Write))
            | EventKind::Create(CreateKind::File)
            | EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Name(_))
            | EventKind::Remove(_)
            | EventKind::Any
    )
}

/// 事件涉及的路径里,有没有一个是 `watch` 管着的文档。原子替换会报出「从哪改名到哪」,
/// 两个路径都算。
pub fn concerns(watch: &DirectoryWatch, event_paths: &[PathBuf]) -> Option<PathBuf> {
    watch
        .documents
        .iter()
        .find(|document| event_paths.iter().any(|event| same_file(document, event)))
        .cloned()
}

/// 文档的监视器集合:每个目录一个 inotify watch,任何一个有动静都置位同一个标志。
pub struct DocumentWatcher {
    /// notify 的 Watcher 们。它们只为了维持 inotify 订阅而活着:这个结构体被丢弃时
    /// 订阅随之撤销。事件不经过它们(回调只置标志),所以不读这个字段。
    _watchers: Vec<RecommendedWatcher>,
}

impl DocumentWatcher {
    /// 为 `documents` 里的每个文档所在的目录建监视。监视不了的目录(不存在、没权限)
    /// 跳过并记日志,不影响其余的。
    pub fn new(documents: &[PathBuf], changed: Arc<AtomicBool>) -> Self {
        let mut watchers = Vec::new();
        for (directory, documents) in group_by_directory(documents) {
            let watch = DirectoryWatch { directory: directory.clone(), documents };
            let flag = changed.clone();
            let mut watcher = match notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
                let Ok(event) = result else { return };
                if !is_content_event(&event.kind) {
                    return;
                }
                // 事件带着路径、却明显说的是别的文件时才不理。认不准(没带路径、对不上)
                // 的时候宁可多看一眼:漏掉一次外部修改比多读一次文件糟得多。
                if !event.paths.is_empty() && concerns(&watch, &event.paths).is_none() {
                    return;
                }
                flag.store(true, Ordering::Relaxed);
            }) {
                Ok(watcher) => watcher,
                Err(err) => {
                    log::warn!("[documents] 监视启动失败:{} {err}", directory.display());
                    continue;
                }
            };
            // 只看这一层,不递归:文档的兄弟节点与我们无关。
            if let Err(err) = watcher.watch(&directory, RecursiveMode::NonRecursive) {
                log::warn!("[documents] 监视 {} 失败:{err}", directory.display());
                continue;
            }
            watchers.push(watcher);
        }
        Self { _watchers: watchers }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn path(text: &str) -> PathBuf {
        PathBuf::from(text)
    }

    #[test]
    fn documents_in_one_directory_share_a_watch() {
        let groups = group_by_directory(&[path("/notes/a.md"), path("/notes/b.md"), path("/other/c.md")]);
        let directories: Vec<&Path> = groups.keys().map(PathBuf::as_path).collect();
        assert_eq!(directories, [Path::new("/notes"), Path::new("/other")]);
        assert_eq!(groups[&path("/notes")], [path("/notes/a.md"), path("/notes/b.md")]);
        assert_eq!(groups[&path("/other")], [path("/other/c.md")]);
    }

    #[test]
    fn a_path_without_a_usable_parent_is_skipped() {
        // 根目录下的文件:parent 与自身相同,没有可监视的目录。
        assert_eq!(Path::new("/").parent(), None);
        assert!(group_by_directory(&[path("/")]).is_empty());
        // 相对路径的 parent 是空路径("a.md" → Some("")),不拿它去建监视。
        assert_eq!(Path::new("a.md").parent(), Some(Path::new("")));
        assert!(group_by_directory(&[path("a.md")]).is_empty());
        assert!(group_by_directory(&[]).is_empty());
    }

    #[test]
    fn only_events_that_can_change_content_count() {
        use notify::event::{DataChange, RenameMode};
        assert!(is_content_event(&EventKind::Access(AccessKind::Close(AccessMode::Write))), "写完关闭");
        assert!(is_content_event(&EventKind::Create(CreateKind::File)));
        assert!(is_content_event(&EventKind::Modify(ModifyKind::Data(DataChange::Any))));
        assert!(is_content_event(&EventKind::Modify(ModifyKind::Name(RenameMode::Both))));
        assert!(is_content_event(&EventKind::Remove(notify::event::RemoveKind::File)));
        assert!(is_content_event(&EventKind::Any));
        // 只读、改权限、改时间戳、新建目录:都不是内容变化。
        assert!(!is_content_event(&EventKind::Access(AccessKind::Open(AccessMode::Read))));
        assert!(!is_content_event(&EventKind::Access(AccessKind::Close(AccessMode::Read))));
        assert!(!is_content_event(&EventKind::Modify(ModifyKind::Metadata(notify::event::MetadataKind::Any))));
        assert!(!is_content_event(&EventKind::Create(CreateKind::Folder)));
        assert!(!is_content_event(&EventKind::Other));
    }

    #[test]
    fn an_event_is_matched_to_the_document_it_concerns() {
        let watch = DirectoryWatch { directory: path("/notes"), documents: vec![path("/notes/a.md"), path("/notes/b.md")] };
        assert_eq!(concerns(&watch, &[path("/notes/a.md")]), Some(path("/notes/a.md")));
        assert_eq!(concerns(&watch, &[path("/notes/.a.md.tmp"), path("/notes/a.md")]), Some(path("/notes/a.md")), "原子替换的两个路径都算");
        // 兄弟文件、别处的同名文件、子目录里的文件:与我们无关。
        assert_eq!(concerns(&watch, &[path("/notes/c.md")]), None);
        assert_eq!(concerns(&watch, &[path("/elsewhere/a.md")]), None);
        assert_eq!(concerns(&watch, &[path("/notes/sub/a.md")]), None);
        assert_eq!(concerns(&watch, &[]), None);
    }
}
