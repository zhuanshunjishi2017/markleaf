// 拖入文件的分类(对齐 macOS EditorDropPolicy):按扩展名分成图片与文档,其余扩展名不处理。
// 图片走与「插入图片」相同的导入(按「文件图片」设置拷到 assets 或引用原位置),文档在新标签打开。
// 从文件管理器复制后粘贴的文件只用其中的图片。
use std::path::PathBuf;

use crate::documents::images::is_importable_image;

/// 拖进来会当作文档打开的扩展名(小写,不含点)。
pub const DOCUMENT_EXTENSIONS: [&str; 3] = ["md", "txt", "markdown"];

/// 一批拖入文件的分类结果,各部分保持原顺序。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ClassifiedFiles {
    pub images: Vec<PathBuf>,
    pub documents: Vec<PathBuf>,
}

/// 按扩展名分类,不分大小写;没有扩展名或不认识的扩展名被忽略。
pub fn classify(paths: impl IntoIterator<Item = PathBuf>) -> ClassifiedFiles {
    let mut classified = ClassifiedFiles::default();
    for path in paths {
        let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase());
        if is_importable_image(&path) {
            classified.images.push(path);
        } else if extension.as_deref().is_some_and(|extension| DOCUMENT_EXTENSIONS.contains(&extension)) {
            classified.documents.push(path);
        }
    }
    classified
}

/// 从剪贴板粘贴的文件里能导入的图片(对齐 macOS:文件优先,但只认图片)。
pub fn pasted_images(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    paths.into_iter().filter(|path| is_importable_image(path)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn images_and_documents_are_split_by_extension() {
        let classified = classify(paths(&[
            "/tmp/a.PNG",
            "/tmp/b.jpeg",
            "/tmp/c.webp",
            "/tmp/notes.md",
            "/tmp/notes.TXT",
            "/tmp/notes.markdown",
        ]));
        assert_eq!(classified.images, paths(&["/tmp/a.PNG", "/tmp/b.jpeg", "/tmp/c.webp"]));
        assert_eq!(classified.documents, paths(&["/tmp/notes.md", "/tmp/notes.TXT", "/tmp/notes.markdown"]));
    }

    #[test]
    fn other_files_are_ignored() {
        // 不是图片也不是文档的文件、没有扩展名的文件、隐藏文件(只有名字没有扩展名)都不处理。
        let classified = classify(paths(&["/tmp/a.pdf", "/tmp/a.docx", "/tmp/README", "/tmp/.gitignore", "/tmp/archive.tar.gz"]));
        assert_eq!(classified, ClassifiedFiles::default());
        assert_eq!(classify(Vec::new()), ClassifiedFiles::default());
    }

    #[test]
    fn pasted_files_only_yield_images() {
        assert_eq!(pasted_images(paths(&["/tmp/a.png", "/tmp/b.md", "/tmp/c"])), paths(&["/tmp/a.png"]));
    }

}
