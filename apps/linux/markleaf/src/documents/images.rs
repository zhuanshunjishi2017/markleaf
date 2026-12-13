// 文档图片的文件策略(对齐 macOS ImageImportPolicy / MarkdownImagePathPolicy 与
// Windows ImageAssetService、ImageOriginalExportService):
//   - 插入或更换本地图片:校验扩展名与文件头 → 按设置拷到文档目录 assets/ 或引用原位置 →
//     算出写进 Markdown 的引用;
//   - 图片另存为:读出本地原始数据,按文件头识别格式(网络图片由 WebKit 下载,
//     见 editor::webview::EditorWebView::download)。
// 这里只有纯逻辑与文件操作,不依赖 GTK,也不出现界面文案。
use std::path::{Component, Path, PathBuf};

/// 可导入的图片扩展名(小写,不含点)。两端一致:PNG、JPEG、GIF、WebP、BMP。
pub const IMPORT_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// 「图片另存为」读取原始数据的大小上限(两端一致)。
pub const MAX_ORIGINAL_BYTES: u64 = 64 * 1024 * 1024;

/// 一种图片格式:另存为时的扩展名与 MIME 类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageKind {
    pub extension: &'static str,
    pub mime: &'static str,
}

const PNG: ImageKind = ImageKind { extension: "png", mime: "image/png" };
const JPEG: ImageKind = ImageKind { extension: "jpg", mime: "image/jpeg" };
const GIF: ImageKind = ImageKind { extension: "gif", mime: "image/gif" };
const WEBP: ImageKind = ImageKind { extension: "webp", mime: "image/webp" };
const BMP: ImageKind = ImageKind { extension: "bmp", mime: "image/bmp" };
const TIFF: ImageKind = ImageKind { extension: "tif", mime: "image/tiff" };
const SVG: ImageKind = ImageKind { extension: "svg", mime: "image/svg+xml" };

/// 按文件头识别图片格式(规则取自 Windows ImageOriginalExportService.Detect)。
/// JPEG 的扩展名统一成 `jpg`;SVG 看根元素(见 [`is_svg`]);识别不出返回 None。
pub fn detect_image(data: &[u8]) -> Option<ImageKind> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") && data.len() >= 24 {
        return Some(PNG);
    }
    if data.starts_with(&[0xff, 0xd8, 0xff]) && data.len() >= 4 {
        return Some(JPEG);
    }
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        return Some(GIF);
    }
    if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return Some(WEBP);
    }
    if data.starts_with(b"BM") && data.len() >= 26 {
        return Some(BMP);
    }
    if data.starts_with(b"II*\0") || data.starts_with(b"MM\0*") {
        return Some(TIFF);
    }
    is_svg(data).then_some(SVG)
}

/// 数据是不是 SVG:跳过 XML 声明、注释与文档类型声明后,第一个元素必须是 `<svg`。
/// 只看开头,不做完整的 XML 解析(两端在这一步也不加载外部实体)。
/// 「图片另存为」识别格式、「图表另存为」校验内核发来的 SVG,用的都是这一条。
pub(crate) fn is_svg(data: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(data) else { return false };
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text).trim_start();
    loop {
        if let Some(after) = rest.strip_prefix("<?") {
            let Some(end) = after.find("?>") else { return false };
            rest = after[end + 2..].trim_start();
        } else if let Some(after) = rest.strip_prefix("<!--") {
            let Some(end) = after.find("-->") else { return false };
            rest = after[end + 3..].trim_start();
        } else if let Some(after) = rest.strip_prefix("<!DOCTYPE") {
            rest = after_doctype(after);
        } else {
            break;
        }
    }
    // `<svg …>`、`<svg/>` 算;`<svgx`、没写完的 `<svg` 不算。
    let Some(after) = rest.strip_prefix("<svg") else { return false };
    let mut next = after.chars();
    match next.next() {
        Some('>') => true,
        Some('/') => next.next() == Some('>'),
        Some(character) => character.is_whitespace(),
        None => false,
    }
}

/// 跳过文档类型声明(引号里的 `>` 不算结束,内部子集 `[ … ]` 里的也不算),返回其后的文本。
fn after_doctype(rest: &str) -> &str {
    let mut quote = None;
    let mut subset = false;
    for (index, character) in rest.char_indices() {
        if let Some(open) = quote {
            if character == open {
                quote = None;
            }
        } else {
            match character {
                '"' | '\'' => quote = Some(character),
                '[' => subset = true,
                ']' => subset = false,
                '>' if !subset => return rest[index + 1..].trim_start(),
                _ => {}
            }
        }
    }
    ""
}

/// 扩展名(小写,不含点)。
fn extension_of(path: &Path) -> Option<String> {
    path.extension().map(|extension| extension.to_string_lossy().to_lowercase())
}

/// 本地图片能否导入:只看扩展名(对齐 macOS ImageImportPolicy.supports)。
pub fn is_importable_image(path: &Path) -> bool {
    extension_of(path).is_some_and(|extension| IMPORT_EXTENSIONS.contains(&extension.as_str()))
}

/// 导入一张本地图片失败的原因。
#[derive(Debug)]
pub enum ImportError {
    /// 扩展名不在白名单里,或文件头与扩展名对不上。
    UnsupportedFormat,
    /// 读源文件失败(不存在、没有权限)。
    Read(std::io::Error),
    /// 拷贝到 assets 失败。
    Copy(std::io::Error),
}

/// 导入前的校验(对齐两端):扩展名在白名单里,且文件头与扩展名一致——改名成 `.png`
/// 的其他文件在这里就被拒掉,不会在文档里留下一张破图。
fn open_image_file(source: &Path) -> Result<std::fs::File, ImportError> {
    let Some(extension) = extension_of(source) else { return Err(ImportError::UnsupportedFormat) };
    if !IMPORT_EXTENSIONS.contains(&extension.as_str()) {
        return Err(ImportError::UnsupportedFormat);
    }
    let (mut file, _) = super::store::open_regular(source).map_err(ImportError::Read)?;
    let mut header = [0u8; 32];
    let filled = read_prefix(&mut file, &mut header).map_err(ImportError::Read)?;
    match detect_image(&header[..filled]) {
        Some(kind) if kind.extension == extension || (kind == JPEG && extension == "jpeg") => Ok(file),
        _ => Err(ImportError::UnsupportedFormat),
    }
}

/// 把 `buffer` 读满或读到文件末尾,返回读到的字节数。
fn read_prefix(reader: &mut impl std::io::Read, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
    Ok(filled)
}

/// 插入本地图片时的落点(对齐两端的图片处理设置)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImagePlacement {
    /// 拷贝到文档同目录的 assets/(默认)。
    #[default]
    CopyToAssets,
    /// 不拷贝,引用原位置。
    ReferenceOriginal,
}

impl ImagePlacement {
    /// 设置里的值:`"copyToAssets"` / `"referenceOriginal"`。其它值(含旧设置里的空串)
    /// 与 macOS 的判断一样(`!= "copyToAssets"`)按引用原位置处理。
    pub fn from_setting(value: &str) -> Self {
        if value == "copyToAssets" { Self::CopyToAssets } else { Self::ReferenceOriginal }
    }

    pub fn as_setting(self) -> &'static str {
        match self {
            Self::CopyToAssets => "copyToAssets",
            Self::ReferenceOriginal => "referenceOriginal",
        }
    }
}

/// 图片引用路径的写法(对齐两端「在可用时使用相对路径」「相对路径加 ./ 前缀」)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImagePathOptions {
    /// 图片在文档目录之内时用相对路径。
    pub relative: bool,
    /// 相对引用以 `./` 开头。
    pub prefix_dot_slash: bool,
}

impl Default for ImagePathOptions {
    fn default() -> Self {
        Self { relative: true, prefix_dot_slash: true }
    }
}

/// 导入一张本地图片的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedImage {
    /// 写进 Markdown 的引用。
    pub markdown: String,
    /// 图片实际所在的文件:拷到 assets 后的位置,或原位置。
    pub physical: PathBuf,
    /// 设置是拷到 assets 而文档未保存:退回引用原位置,需要提示用户。
    pub unsaved_fallback: bool,
}

/// 导入一张本地图片:校验后按落点处理,并算出 Markdown 引用。
///
/// 拷到 assets 时文档未保存(没有文档目录)就不拷,引用原位置并标记 `unsaved_fallback`;
/// 拷贝失败时报错,不会留下半截文件。
pub fn import_image(
    source: &Path,
    document_path: Option<&Path>,
    placement: ImagePlacement,
    options: ImagePathOptions,
) -> Result<ImportedImage, ImportError> {
    let file = open_image_file(source)?;
    let document_dir = document_directory(document_path);
    let (physical, unsaved_fallback) = match (placement, document_dir) {
        (ImagePlacement::CopyToAssets, Some(document_dir)) => {
            (copy_into_assets(file, source, &document_dir.join("assets"))?, false)
        }
        (ImagePlacement::CopyToAssets, None) => (source.to_path_buf(), true),
        (ImagePlacement::ReferenceOriginal, _) => (source.to_path_buf(), false),
    };
    Ok(ImportedImage {
        markdown: markdown_reference_path(&physical, document_path, options),
        physical,
        unsaved_fallback,
    })
}

/// 拷到 assets 目录,返回落点(同名时自动编号)。
fn copy_into_assets(mut file: std::fs::File, source: &Path, assets_dir: &Path) -> Result<PathBuf, ImportError> {
    use std::io::Seek;
    file.rewind().map_err(ImportError::Read)?;
    std::fs::create_dir_all(assets_dir).map_err(ImportError::Copy)?;
    let file_name = source.file_name().map(Path::new).unwrap_or_else(|| Path::new("image"));
    let target = unique_target(assets_dir, file_name);
    // 从已验证的描述符复制。目标被抢先创建时保留对方的文件。
    let mut output = std::fs::File::create_new(&target).map_err(ImportError::Copy)?;
    match std::io::copy(&mut file, &mut output) {
        Ok(_) => Ok(target),
        Err(err) => {
            let _ = std::fs::remove_file(&target);
            Err(ImportError::Copy(err))
        }
    }
}

/// `dir` 里还不存在的落点:`名字` 被占用时依次试 `名字-2`、`名字-3`……
/// (对齐 Windows CreateUniqueFileName:序号加在最后一个扩展名之前)。
///
/// 只认最后一个点之后的扩展名,所以 `a.b` 的主干是 `a`、`a.b.png` 的主干是 `a.b`;
/// `Path::file_stem` 把 `a.b` 的主干当成 `a`,扩展名当成 `b`,这里用不上它。
pub fn unique_target(dir: &Path, file_name: &Path) -> PathBuf {
    let candidate = dir.join(file_name);
    if candidate.symlink_metadata().is_err() {
        return candidate;
    }
    let name = file_name.file_name().unwrap_or_default().to_string_lossy();
    // 开头的点不算扩展名分隔符(`.png` 是一个名字,不是「空主干 + png」)。
    let split = name.rfind('.').filter(|&at| at != 0);
    let (stem, extension) = match split {
        Some(at) => (&name[..at], &name[at..]),
        None => (name.as_ref(), ""),
    };
    (2..)
        .map(|index| dir.join(format!("{stem}-{index}{extension}")))
        .find(|candidate| candidate.symlink_metadata().is_err())
        .expect("序号总会遇到空位")
}

/// 写进 Markdown 的图片引用(对齐 macOS markdownReferencePath):开启相对路径且图片在
/// 文档目录之内时用相对引用(可选 `./` 前缀),否则用绝对路径;空格写成 `%20`,
/// 其它字符(包括中文)原样保留。
pub fn markdown_reference_path(physical: &Path, document_path: Option<&Path>, options: ImagePathOptions) -> String {
    if options.relative {
        if let Some(relative) = relative_reference(physical, document_path, options.prefix_dot_slash) {
            return relative;
        }
    }
    encode_spaces(&clean_lexically(physical).to_string_lossy())
}

/// 文档目录之内的图片的相对引用;不在其内、或没有文档路径时返回 None。
///
/// 先按字面比较(文档目录里的符号链接保持原样,引用写成用户看得到的样子);字面上不在
/// 其内时再看真实路径——文档目录本身是符号链接、而图片按真实位置选入时也能得到
/// 相对引用。Windows 的 ToRelativeMarkdownPath 是纯字面的,这里多出的后一步只为
/// 兼顾这种情形。
pub fn relative_reference(physical: &Path, document_path: Option<&Path>, prefix_dot_slash: bool) -> Option<String> {
    let document_dir = document_directory(document_path)?;
    let relative = nested_reference(&clean_lexically(physical), &clean_lexically(document_dir))
        .or_else(|| nested_reference(&real_path(physical), &real_path(document_dir)));
    match (relative, prefix_dot_slash) {
        (Some(relative), true) => Some(format!("./{relative}")),
        (relative, _) => relative,
    }
}

/// 文档所在目录(未命名文档、或没有目录部分时为 None)。
fn document_directory(document_path: Option<&Path>) -> Option<&Path> {
    document_path.and_then(Path::parent).filter(|dir| !dir.as_os_str().is_empty())
}

/// `target` 在 `base` 之内时,返回 `target` 去掉 `base` 之后的部分。
fn nested_reference(target: &Path, base: &Path) -> Option<String> {
    let rest = target.strip_prefix(base).ok()?;
    (!rest.as_os_str().is_empty()).then(|| encode_spaces(&rest.to_string_lossy()))
}

fn encode_spaces(path: &str) -> String {
    path.replace(' ', "%20")
}

/// 真实路径(解析符号链接);路径不存在时退回字面整理。
fn real_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| clean_lexically(path))
}

/// 只做字面整理:消掉 `.` 与 `..`,不读文件系统。
fn clean_lexically(path: &Path) -> PathBuf {
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if clean.file_name().is_some() {
                    clean.pop();
                } else if clean != Path::new("/") {
                    // 根目录之上的 `..` 保持根;相对路径开头的 `..` 原样保留。
                    clean.push("..");
                }
            }
            other => clean.push(other.as_os_str()),
        }
    }
    clean
}

/// 图片另存为时的三种来源,决定从哪里读原始数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSource {
    /// http(s) 地址:由 WebKit 下载。
    Remote(String),
    /// 本地文件(Markdown 里的相对路径已按文档目录解析)。
    Local(PathBuf),
    /// 读不到:data:、blob: 等内嵌来源,或相对路径的图片没有文档目录。
    Unavailable,
}

/// 内核给出的图片地址(Markdown 里的引用)归到三种来源之一。
pub fn image_source(source: &str, document_path: Option<&Path>) -> ImageSource {
    let lowered = source.to_ascii_lowercase();
    if lowered.starts_with("http://") || lowered.starts_with("https://") {
        return ImageSource::Remote(source.to_string());
    }
    match crate::editor::scheme::local_image_path(source, document_directory(document_path)) {
        Some(path) => ImageSource::Local(path),
        None => ImageSource::Unavailable,
    }
}

/// 图片另存为要写出的原始数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageOriginal {
    pub data: Vec<u8>,
    pub kind: ImageKind,
}

/// 读原始数据失败的原因。
#[derive(Debug)]
pub enum ReadError {
    /// 来源读不到(见 [`ImageSource::Unavailable`])。
    Unavailable,
    Io(std::io::Error),
    TooLarge,
    /// 文件头不是任何一种可识别的图片格式。
    UnsupportedFormat,
}

/// 读出一张本地图片的原始数据:先看大小上限,再读文件。
pub fn read_local_original(path: &Path) -> Result<Vec<u8>, ReadError> {
    use std::io::Read;
    let (file, metadata) = super::store::open_regular(path).map_err(ReadError::Io)?;
    check_original_length(metadata.len())?;
    let mut data = Vec::new();
    file.take(MAX_ORIGINAL_BYTES + 1).read_to_end(&mut data).map_err(ReadError::Io)?;
    check_original_length(data.len() as u64)?;
    Ok(data)
}

/// 大小上限(下载过程中每收到一段数据都会问一次)。
pub fn check_original_length(length: u64) -> Result<(), ReadError> {
    if length > MAX_ORIGINAL_BYTES { Err(ReadError::TooLarge) } else { Ok(()) }
}

/// 读完的数据整理成可写出的图片:非空、不超限,且认得出格式。
pub fn finish_original(data: Vec<u8>) -> Result<ImageOriginal, ReadError> {
    check_original_length(data.len() as u64)?;
    let kind = detect_image(&data).ok_or(ReadError::UnsupportedFormat)?;
    Ok(ImageOriginal { data, kind })
}

/// 另存为对话框里的初始文件名:`图片名.扩展名`(扩展名按识别出的格式);
/// 取不出名字时是 `image`。
pub fn suggested_image_name(source: &str, kind: ImageKind) -> String {
    // 先去掉查询串与锚点(里面可能有斜杠),再取最后一段。
    let path = source.split(['?', '#']).next().unwrap_or(source);
    let last = path.rsplit('/').next().unwrap_or(path);
    let decoded = crate::editor::scheme::percent_decode(last);
    let stem = Path::new(&decoded).file_stem().and_then(|stem| stem.to_str()).filter(|stem| !stem.is_empty());
    let stem = match stem {
        Some(stem) if stem != decoded => stem,
        _ => "image",
    };
    format!("{stem}.{extension}", extension = kind.extension)
}

/// 写到目标位置:先写同目录的临时文件再改名覆盖,不会留下写了一半的图片
/// (对齐两端 ImageOriginalExportService 的写法)。
pub fn write_bytes_atomically(target: &Path, data: &[u8]) -> std::io::Result<()> {
    let directory = target.parent().filter(|directory| !directory.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    let temporary = directory.join(format!(".markleaf-image-{}-{nanos}.tmp", std::process::id()));
    let written = std::fs::write(&temporary, data).and_then(|()| std::fs::rename(&temporary, target));
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png() -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend([0u8; 24]);
        bytes
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("markleaf-images-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建临时目录");
        dir
    }

    #[test]
    fn detects_image_kinds_from_headers() {
        assert_eq!(detect_image(&png()), Some(PNG));
        assert_eq!(detect_image(&[0xff, 0xd8, 0xff, 0xe0]), Some(JPEG));
        assert_eq!(detect_image(b"GIF89a-----"), Some(GIF));
        assert_eq!(detect_image(b"RIFF\0\0\0\0WEBPVP8 "), Some(WEBP));
        let mut bmp = b"BM".to_vec();
        bmp.extend([0u8; 24]);
        assert_eq!(detect_image(&bmp), Some(BMP));
        assert_eq!(detect_image(b"II*\0"), Some(TIFF));
        assert_eq!(detect_image(b"MM\0*"), Some(TIFF));
        assert_eq!(detect_image(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"), Some(SVG));
        // 截断的 PNG、只有 RIFF 没有 WEBP 的文件、普通文本都认不出。
        assert_eq!(detect_image(b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(detect_image(b"RIFF\0\0\0\0WAVEfmt "), None);
        assert_eq!(detect_image(b"hello world"), None);
        assert_eq!(detect_image(&[]), None);
    }

    #[test]
    fn svg_detection_skips_the_prolog() {
        assert!(is_svg(b"  <svg/>"));
        assert!(is_svg(b"<svg\n  viewBox=\"0 0 1 1\">"));
        assert!(is_svg("\u{feff}<?xml version=\"1.0\"?>\n<!-- made by -->\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"a.dtd\">\n<svg>".as_bytes()));
        // 内部子集里的尖括号与引号里的 > 都不算声明结束。
        assert!(is_svg(b"<!DOCTYPE svg [ <!ENTITY a \"x>y\"> ]> <svg/>"));
        assert!(!is_svg(b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<html><svg/></html>"), "根元素不是 svg");
        assert!(!is_svg(b"<svgx/>"));
        assert!(!is_svg(b"<svg/ x"));
        assert!(!is_svg(b"<svg"));
        assert!(!is_svg("<!-- 没有闭合".as_bytes()));
        assert!(!is_svg("\u{fffd}\u{fffd}".as_bytes()));
    }

    #[test]
    fn importable_images_are_judged_by_extension() {
        for name in ["a.png", "a.JPG", "a.jpeg", "a.gif", "a.webp", "a.bmp"] {
            assert!(is_importable_image(Path::new(name)), "{name}");
        }
        // SVG 不通过图片 scheme 提供,也不导入;没有扩展名的文件同样拒掉。
        for name in ["a.svg", "a.txt", "a", ".png"] {
            assert!(!is_importable_image(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn placement_follows_the_setting() {
        assert_eq!(ImagePlacement::from_setting("copyToAssets"), ImagePlacement::CopyToAssets);
        assert_eq!(ImagePlacement::from_setting("referenceOriginal"), ImagePlacement::ReferenceOriginal);
        // 其它值与 macOS 的 `!= "copyToAssets"` 一致:引用原位置。
        assert_eq!(ImagePlacement::from_setting(""), ImagePlacement::ReferenceOriginal);
        assert_eq!(ImagePlacement::CopyToAssets.as_setting(), "copyToAssets");
        assert_eq!(ImagePlacement::ReferenceOriginal.as_setting(), "referenceOriginal");
        assert_eq!(ImagePlacement::default(), ImagePlacement::CopyToAssets);
        assert_eq!(ImagePathOptions::default(), ImagePathOptions { relative: true, prefix_dot_slash: true });
    }

    #[test]
    fn references_are_relative_inside_the_document_directory() {
        let document = Path::new("/home/u/notes/doc.md");
        let options = ImagePathOptions::default();
        assert_eq!(markdown_reference_path(Path::new("/home/u/notes/assets/a.png"), Some(document), options), "./assets/a.png");
        // 空格写成 %20,中文与括号原样保留。
        assert_eq!(markdown_reference_path(Path::new("/home/u/notes/图 1(二).png"), Some(document), options), "./图%201(二).png");
        // 关掉前缀、或关掉相对路径。
        let plain = ImagePathOptions { relative: true, prefix_dot_slash: false };
        assert_eq!(markdown_reference_path(Path::new("/home/u/notes/assets/a.png"), Some(document), plain), "assets/a.png");
        let absolute = ImagePathOptions { relative: false, prefix_dot_slash: true };
        assert_eq!(markdown_reference_path(Path::new("/home/u/notes/assets/a.png"), Some(document), absolute), "/home/u/notes/assets/a.png");
        // 文档目录之外的图片、未命名文档:绝对路径。
        assert_eq!(markdown_reference_path(Path::new("/home/u/pictures/a b.png"), Some(document), options), "/home/u/pictures/a%20b.png");
        assert_eq!(markdown_reference_path(Path::new("/home/u/notes/a.png"), None, options), "/home/u/notes/a.png");
        // 字面整理:`..` 与 `.` 消掉之后再比较。
        assert_eq!(
            markdown_reference_path(Path::new("/home/u/notes/assets/../assets/./a.png"), Some(Path::new("/home/u/notes/x/../doc.md")), options),
            "./assets/a.png"
        );
        assert_eq!(clean_lexically(Path::new("/a/../../b")), Path::new("/b"));
        assert_eq!(clean_lexically(Path::new("a/../../b")), Path::new("../b"));
        assert_eq!(clean_lexically(Path::new("./")), Path::new(""));
    }

    #[test]
    fn references_follow_a_symlinked_document_directory() {
        let root = temp_dir("symlink");
        let real = root.join("real");
        std::fs::create_dir_all(&real).expect("建目录");
        let link = root.join("link");
        if std::os::unix::fs::symlink(&real, &link).is_err() {
            return; // 建不了符号链接的文件系统上跳过
        }
        std::fs::write(real.join("a.png"), png()).expect("写图片");
        // 文档经符号链接打开,图片按真实位置选入:字面上不在其内,看真实路径才认得出。
        let document = link.join("doc.md");
        let physical = real.join("a.png");
        assert_eq!(relative_reference(&physical, Some(&document), true).as_deref(), Some("./a.png"));
        // 文档目录里的符号链接目录保持原样:引用写成用户看得到的样子。
        let assets = link.join("assets");
        if std::os::unix::fs::symlink(root.join("elsewhere"), &assets).is_ok() {
            std::fs::create_dir_all(root.join("elsewhere")).expect("建目录");
            assert_eq!(relative_reference(&assets.join("b.png"), Some(&document), false).as_deref(), Some("assets/b.png"));
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn unique_targets_avoid_existing_files() {
        let dir = temp_dir("unique");
        assert_eq!(unique_target(&dir, Path::new("a.b.png")), dir.join("a.b.png"));
        std::fs::write(dir.join("a.b.png"), png()).expect("写图片");
        std::fs::write(dir.join("a.b-2.png"), png()).expect("写图片");
        std::fs::write(dir.join("a.b"), png()).expect("写图片");
        std::fs::write(dir.join("c"), png()).expect("写图片");
        // 序号加在最后一个扩展名之前;没有扩展名时接在名字后面。
        assert_eq!(unique_target(&dir, Path::new("a.b.png")), dir.join("a.b-3.png"));
        assert_eq!(unique_target(&dir, Path::new("a.b")), dir.join("a-2.b"));
        assert_eq!(unique_target(&dir, Path::new("c")), dir.join("c-2"));
        std::fs::write(dir.join("截图.png"), png()).expect("写图片");
        assert_eq!(unique_target(&dir, Path::new("截图.png")), dir.join("截图-2.png"));
        // 开头的点不是扩展名分隔符;没被占用时原样返回。
        assert_eq!(unique_target(&dir, Path::new(".hidden")), dir.join(".hidden"));
        std::fs::write(dir.join(".hidden"), png()).expect("写文件");
        assert_eq!(unique_target(&dir, Path::new(".hidden")), dir.join(".hidden-2"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn image_import_rejects_pipes_and_preserves_dangling_links() {
        let dir = temp_dir("special");
        let pipe = dir.join("pipe.png");
        rustix::fs::mkfifoat(rustix::fs::CWD, &pipe, rustix::fs::Mode::RUSR).unwrap();
        assert!(open_image_file(&pipe).is_err());
        assert!(read_local_original(&pipe).is_err());
        let source = dir.join("图.png");
        std::fs::write(&source, png()).unwrap();
        let assets = dir.join("assets");
        std::fs::create_dir(&assets).unwrap();
        let missing = dir.join("missing");
        std::os::unix::fs::symlink(&missing, assets.join("图.png")).unwrap();
        let image = import_image(&source, Some(&dir.join("doc.md")), ImagePlacement::CopyToAssets, ImagePathOptions::default()).unwrap();
        assert_eq!(image.physical, assets.join("图-2.png"));
        assert_eq!(std::fs::read(image.physical).unwrap(), png());
        assert!(!missing.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn import_copies_to_assets_by_default() {
        let root = temp_dir("import");
        let document = root.join("notes").join("doc.md");
        std::fs::create_dir_all(document.parent().unwrap()).expect("建目录");
        std::fs::write(&document, "").expect("占位");
        let source = root.join("pictures").join("photo.png");
        std::fs::create_dir_all(source.parent().unwrap()).expect("建目录");
        std::fs::write(&source, png()).expect("写图片");
        let options = ImagePathOptions::default();

        let first = import_image(&source, Some(&document), ImagePlacement::CopyToAssets, options).expect("导入");
        assert_eq!(first.markdown, "./assets/photo.png");
        assert_eq!(first.physical, document.parent().unwrap().join("assets/photo.png"));
        assert!(!first.unsaved_fallback);
        assert_eq!(std::fs::read(&first.physical).expect("落点可读"), png());
        // 再导入一次:不覆盖,编号到 -2。
        let second = import_image(&source, Some(&document), ImagePlacement::CopyToAssets, options).expect("导入");
        assert_eq!(second.markdown, "./assets/photo-2.png");

        // 引用原位置:文档目录之外 → 绝对路径;之内 → 相对路径。
        let outside = import_image(&source, Some(&document), ImagePlacement::ReferenceOriginal, options).expect("导入");
        let absolute = source.to_string_lossy().into_owned();
        assert_eq!((outside.markdown.as_str(), outside.unsaved_fallback), (absolute.as_str(), false));
        assert_eq!(outside.physical, source);
        let inside_source = document.parent().unwrap().join("inline.png");
        std::fs::write(&inside_source, png()).expect("写图片");
        let inside = import_image(&inside_source, Some(&document), ImagePlacement::ReferenceOriginal, options).expect("导入");
        assert_eq!((inside.markdown.as_str(), inside.unsaved_fallback), ("./inline.png", false));
        assert_eq!(inside.physical, inside_source);

        // 文档未保存:设置是拷到 assets 也只能引用原位置。
        let unsaved = import_image(&source, None, ImagePlacement::CopyToAssets, options).expect("导入");
        assert_eq!((unsaved.markdown.as_str(), unsaved.unsaved_fallback), (absolute.as_str(), true));

        // 改名成 .png 的文本、白名单外的扩展名、不存在的文件:都不导入,也不在 assets 里留文件。
        let fake = root.join("fake.png");
        std::fs::write(&fake, "not an image").expect("写假图");
        let text = root.join("notes.txt");
        std::fs::write(&text, "x").expect("写文本");
        assert!(matches!(import_image(&fake, Some(&document), ImagePlacement::CopyToAssets, options), Err(ImportError::UnsupportedFormat)));
        assert!(matches!(import_image(&text, Some(&document), ImagePlacement::CopyToAssets, options), Err(ImportError::UnsupportedFormat)));
        assert!(matches!(import_image(&root.join("missing.png"), Some(&document), ImagePlacement::CopyToAssets, options), Err(ImportError::Read(_))));
        // .jpeg 的文件头是 JPEG 的:扩展名对得上。
        let jpeg = root.join("photo.jpeg");
        std::fs::write(&jpeg, [0xff, 0xd8, 0xff, 0xe0, 0, 0]).expect("写 JPEG 头");
        assert_eq!(import_image(&jpeg, Some(&document), ImagePlacement::CopyToAssets, options).expect("导入").markdown, "./assets/photo.jpeg");
        let mut assets: Vec<_> = std::fs::read_dir(document.parent().unwrap().join("assets")).expect("列目录").map(|entry| entry.expect("项").file_name()).collect();
        assets.sort();
        assert_eq!(assets, ["photo-2.png", "photo.jpeg", "photo.png"].map(std::ffi::OsString::from));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn sources_split_into_remote_local_and_unavailable() {
        let document = Path::new("/home/u/notes/doc.md");
        assert_eq!(image_source("https://example.com/a.png", Some(document)), ImageSource::Remote("https://example.com/a.png".into()));
        assert_eq!(image_source("HTTP://example.com/a.png", None), ImageSource::Remote("HTTP://example.com/a.png".into()));
        assert_eq!(image_source("./assets/a.png", Some(document)), ImageSource::Local(PathBuf::from("/home/u/notes/./assets/a.png")));
        assert_eq!(image_source("/home/u/a.png", None), ImageSource::Local(PathBuf::from("/home/u/a.png")));
        assert_eq!(image_source("markleaf-asset://local/image?path=a%20.png", Some(document)), ImageSource::Local(PathBuf::from("/home/u/notes/a .png")));
        // 内嵌来源、以及没有文档目录的相对路径读不到。
        assert_eq!(image_source("data:image/png;base64,AAAA", Some(document)), ImageSource::Unavailable);
        assert_eq!(image_source("blob:x", Some(document)), ImageSource::Unavailable);
        assert_eq!(image_source("./a.png", None), ImageSource::Unavailable);
        assert_eq!(image_source("", Some(document)), ImageSource::Unavailable);
    }

    #[test]
    fn originals_are_size_checked_and_typed() {
        assert!(check_original_length(MAX_ORIGINAL_BYTES).is_ok());
        assert!(matches!(check_original_length(MAX_ORIGINAL_BYTES + 1), Err(ReadError::TooLarge)));
        let original = finish_original(png()).expect("合法图片");
        assert_eq!((original.kind, original.data), (PNG, png()));
        // 空文件认不出格式,与「不是图片」同样处理。
        assert!(matches!(finish_original(Vec::new()), Err(ReadError::UnsupportedFormat)));
        assert!(matches!(finish_original(b"<html/>".to_vec()), Err(ReadError::UnsupportedFormat)));

        let root = temp_dir("original");
        std::fs::write(root.join("a.png"), png()).expect("写图片");
        assert_eq!(read_local_original(&root.join("a.png")).expect("读"), png());
        assert!(matches!(read_local_original(&root.join("nope.png")), Err(ReadError::Io(_))));
        // 原子写:覆盖已有文件,且目录里不留临时文件。
        let target = root.join("out.png");
        write_bytes_atomically(&target, b"old").expect("写旧内容");
        write_bytes_atomically(&target, &png()).expect("覆盖");
        assert_eq!(std::fs::read(&target).expect("读"), png());
        // 目录列表的顺序不作保证,先排序再比较。
        let mut entries: Vec<_> = std::fs::read_dir(&root).expect("列目录").map(|entry| entry.expect("项").file_name()).collect();
        entries.sort();
        assert_eq!(entries, ["a.png", "out.png"].map(std::ffi::OsString::from));
        assert!(write_bytes_atomically(&root.join("missing").join("a.png"), b"x").is_err());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn suggested_names_take_the_source_name_and_the_detected_extension() {
        assert_eq!(suggested_image_name("https://example.com/a%20b.png?v=1#x", PNG), "a b.png");
        assert_eq!(suggested_image_name("/home/u/pictures/图 1.jpeg", JPEG), "图 1.jpg");
        assert_eq!(suggested_image_name("./assets/photo.JPEG", JPEG), "photo.jpg");
        assert_eq!(suggested_image_name("https://example.com/", GIF), "image.gif");
        assert_eq!(suggested_image_name("https://example.com/.png", PNG), "image.png");
        assert_eq!(suggested_image_name("https://example.com/a.png?b/c", SVG), "a.svg");
    }
}
