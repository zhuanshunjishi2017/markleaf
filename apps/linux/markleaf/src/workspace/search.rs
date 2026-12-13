// 工作区搜索:名称/内容;内容走 UTF-8 快路径,非 UTF-8 经编码检测解码后搜索
// (GBK 等历史文档可命中);结果带行号与摘录。
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::documents::encoding::detect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    Name,
    Content,
    Combined,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    pub path: PathBuf,
    /// 1 基行号(名称搜索为 0)。
    pub line: usize,
    pub excerpt: String,
}

fn scan_files(root: &Path, cancelled: &impl Fn() -> bool) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        for item in read.flatten() {
            if cancelled() { return Vec::new(); }
            let Ok(file_type) = item.file_type() else {
                continue;
            };
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            if file_type.is_dir() {
                stack.push(item.path());
            } else if file_type.is_file() && super::model::is_document(&name) {
                files.push(item.path());
            }
        }
    }
    files.sort_by_cached_key(|path| path.to_string_lossy().to_lowercase());
    files
}

pub fn search_workspace(root: &Path, query: &str, mode: SearchMode) -> Vec<SearchHit> {
    search_until_cancelled(root, query, mode, || false)
}

pub fn search_until_cancelled(root: &Path, query: &str, mode: SearchMode, cancelled: impl Fn() -> bool) -> Vec<SearchHit> {
    let query_lower = query.trim().to_lowercase();
    let mut hits = Vec::new();
    if query_lower.is_empty() {
        return hits;
    }
    for path in scan_files(root, &cancelled) {
        if cancelled() { return Vec::new(); }
        if mode != SearchMode::Content {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.to_lowercase().contains(&query_lower) {
                hits.push(SearchHit { excerpt: name.into_owned(), path, line: 0 });
                continue;
            }
            if mode == SearchMode::Name { continue; }
        }
        let mut bytes = Vec::new();
        if super::model::open_document(&path).and_then(|mut f| f.read_to_end(&mut bytes)).is_err() {
            continue;
        }
        if cancelled() { return Vec::new(); }
        let text = detect(&bytes).decoded;
        let markdown = super::model::is_markdown(&path.to_string_lossy());
        super::plain_text::visit_lines(&text, markdown, |number, line| {
            if cancelled() { return false; }
            let lower = line.to_lowercase();
            if let Some(offset) = lower.find(&query_lower) {
                // 大小写转换可能改变 UTF-8 字节长度，不能用命中偏移切原文。
                let start = lower[..offset].chars().count().saturating_sub(2);
                let excerpt = line.chars().skip(start).take(query_lower.chars().count() + 42)
                    .collect::<String>().replace('\0', "�");
                hits.push(SearchHit { path: path.clone(), line: number, excerpt });
                return false;
            }
            true
        });
        if cancelled() { return Vec::new(); }
    }
    hits
}
