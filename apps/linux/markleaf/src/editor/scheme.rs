// 自定义 URI scheme 解析与 GTK 注册:
//   markleaf://editor/<rel>         → resources/editor 内的页面与静态资产(镜像 macOS EditorSchemeHandler)
//   markleaf-asset://local/image?…  → 文档图片(镜像 macOS markleaf-asset:,对齐内核 assetOrigin Linux 分支)
// 路径约束:页面路径必须在 editor_root 内(拒绝 `..` 穿越);图片路径按文档目录解析
// (规则见 [`local_image_path`],与导出内联共用),访问范围对齐 macOS AssetSchemeHandler
// 与 Windows ImageAssetService.ResolveLocalImagePath——相对路径按文档目录,绝对路径放行,
// 只限定图片扩展名,不做目录白名单(文档引用工作区之外的图片是正常用法)。
use std::path::{Path, PathBuf};

use gtk::gio::prelude::FileExt;

/// 文档图片允许的扩展名(小写,不含点;对齐 macOS AssetSchemeHandler)。
const IMAGE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// 把 Markdown 里的图片引用或内核给出的资源 URL 解析成本地文件路径。
///
/// 接受三种写法:`markleaf-asset://local/image?path=<编码>`(内核 resolveImageResource 的输出)、
/// `file:` URL、绝对或相对路径。相对路径按文档目录解析;没有文档目录时无法确定基准,
/// 返回 None。其它 scheme(http、data、blob 等)与空串不是本地图片,返回 None。
///
/// 编辑器在线显示与导出内联共用这一条规则,两边不会出现「编辑器里看得到、导出后缺图」的分歧。
pub fn local_image_path(src: &str, document_dir: Option<&Path>) -> Option<PathBuf> {
    const ASSET: &str = "markleaf-asset://";
    let rest = src.strip_prefix(ASSET);
    if let Some(rest) = rest {
        let (endpoint, query) = rest.split_once('?')?;
        if endpoint != "local/image" {
            return None;
        }
        let raw = query
            .split('&')
            .find_map(|pair| pair.strip_prefix("path="))
            .filter(|value| !value.is_empty())?;
        let decoded = percent_decode(raw);
        if decoded.is_empty() {
            return None;
        }
        return resolve_against(document_dir, Path::new(&decoded));
    }
    if let Some(rest) = src.strip_prefix("file://") {
        return Some(PathBuf::from(rest));
    }
    if has_scheme(src) || src.is_empty() {
        return None;
    }
    resolve_against(document_dir, Path::new(src))
}

/// 相对路径按文档目录拼接;绝对路径、或没有文档目录时原样返回。
fn resolve_against(document_dir: Option<&Path>, path: &Path) -> Option<PathBuf> {
    match document_dir {
        Some(dir) if !path.is_absolute() && !path.as_os_str().is_empty() => Some(dir.join(path)),
        _ if path.is_absolute() => Some(path.to_path_buf()),
        _ => None,
    }
}

/// `scheme:` 形式(字母开头,其后为字母数字或 + - .,16 个字符内出现冒号)。
fn has_scheme(src: &str) -> bool {
    let mut chars = src.char_indices();
    match chars.next() {
        Some((_, first)) if first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    for (_, ch) in chars.take(15) {
        if ch == ':' {
            return true;
        }
        if !(ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.')) {
            return false;
        }
    }
    false
}

/// 扩展名是否在文档图片白名单内(对齐 macOS;SVG 等不通过 scheme 提供)。
pub fn is_served_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| IMAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// 文档图片的 MIME 类型(白名单内的扩展名;其余按通用二进制)。
pub fn image_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        _ => "application/octet-stream",
    }
}


/// `markleaf://` 的页面请求:editor 静态资源,相对于 resources/editor。
/// 文档图片不走这里(见 [`local_image_path`] 与 [`serve_asset`])。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRequest(pub PathBuf);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemeError {
    UnsupportedScheme(String),
    Traversal,
    UnexpectedEndpoint,
}

/// 百分号解码(`%XX` → 字节;非法转义原样保留)。scheme 路由与导出图片内联共用
/// (内核把本地图片路径编成 markleaf-asset://local/image?path=<编码>)。
pub fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3);
            if let Some(hex) = hex {
                if let Ok(byte) = u8::from_str_radix(std::str::from_utf8(hex).unwrap_or(""), 16) {
                    out.push(byte);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn has_traversal(relative: &str) -> bool {
    relative.split('/').any(|segment| segment == "..")
}

/// 解析页面请求 `markleaf://editor/<path>`(纯逻辑):路径必须在 editor_root 内,
/// 拒绝空路径与 `..` 穿越。
pub fn resolve_page_uri(uri: &str, editor_root: &Path) -> Result<PageRequest, SchemeError> {
    let (scheme, rest) = uri.split_once("://").ok_or_else(|| SchemeError::UnsupportedScheme(uri.to_string()))?;
    if scheme != "markleaf" {
        return Err(SchemeError::UnsupportedScheme(scheme.to_string()));
    }
    // host 必须为 editor。
    let (host, path) = rest.split_once('/').ok_or(SchemeError::UnexpectedEndpoint)?;
    if host != "editor" {
        return Err(SchemeError::UnsupportedScheme(uri.to_string()));
    }
    let path = percent_decode(path);
    if path.is_empty() || has_traversal(&path) {
        return Err(SchemeError::Traversal);
    }
    Ok(PageRequest(editor_root.join(path)))
}

/// 静态资源 MIME 推断(编辑器 dist 内出现的类型全覆盖)。
pub fn guess_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") => "text/html",
        Some("js") | Some("mjs") => "text/javascript",
        Some("css") => "text/css",
        Some("json") | Some("map") => "application/json",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("wasm") => "application/wasm",
        Some("txt") => "text/plain",
        _ => "application/octet-stream",
    }
}


// ---- GTK 侧:向 WebContext 注册两个 scheme ----
// 注册在 webkitgtk-6.0 的 WebContext 上;页面请求由 resolve_page_uri 裁决,
// 文档图片按发起请求的 WebView 找到所属标签的文档目录(见 [`ImageRoots`])。
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use gtk::gio;
use gtk::glib;
use gtk::glib::object::ObjectType;
use webkit::{URISchemeRequest, URISchemeResponse, WebContext, WebView};

/// 文档图片的目录登记:WebView → 该标签文档所在目录。
///
/// scheme 回调是进程级的,只拿得到发请求的 WebView;这里按 WebView 的原生指针登记
/// 每个标签的文档目录,请求到来时现查。未命名文档没有目录,相对路径的图片无从解析
/// (与 Windows 一致);标签关闭时必须 [`unregister`](Self::unregister),否则原生指针
/// 被回收后可能被新 WebView 复用而指到别的文档目录。
#[derive(Default)]
pub struct ImageRoots {
    roots: Mutex<HashMap<usize, Option<PathBuf>>>,
}

/// WebView 的原生指针,作登记表的键(scheme 回调里只拿得到发起请求的 WebView)。
fn pointer_of(webview: &WebView) -> usize {
    webview.as_ptr() as usize
}

impl ImageRoots {
    /// 登记或更新某个标签的文档目录(`None` = 未命名文档)。
    pub fn set(&self, webview: &WebView, document_dir: Option<PathBuf>) {
        self.roots
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(pointer_of(webview), document_dir);
    }

    /// 标签关闭时移除登记。
    pub fn remove(&self, webview: &WebView) {
        self.roots
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&(pointer_of(webview)));
    }

    fn get(&self, webview: &WebView) -> Option<Option<PathBuf>> {
        self.roots
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&(pointer_of(webview)))
            .cloned()
    }
}

/// 进程级的登记表:所有窗口的标签共用(scheme 回调拿不到窗口)。
pub fn image_roots() -> &'static ImageRoots {
    static ROOTS: OnceLock<ImageRoots> = OnceLock::new();
    ROOTS.get_or_init(ImageRoots::default)
}

pub fn register_schemes(context: &WebContext, editor_root: &Path) {
    let root = editor_root.to_path_buf();
    context.register_uri_scheme("markleaf", move |request: &URISchemeRequest| {
        serve_page(request, &root);
    });
    context.register_uri_scheme("markleaf-asset", serve_asset);
}

/// `markleaf-asset://local/image?path=…`:按发起请求的标签的文档目录解析并回文件。
/// 成功 200;请求不合法或没有文档目录 400;文件不存在、读不到或不是图片 404。
fn serve_asset(request: &URISchemeRequest) {
    let uri = request.uri().unwrap_or_default();
    let document_dir = request.web_view().and_then(|webview| image_roots().get(&webview).flatten());
    log::debug!("[scheme] 图片请求 {uri}(文档目录 {:?})", document_dir.as_deref().map(Path::display));
    let Some(path) = local_image_path(&uri, document_dir.as_deref()) else {
        log::debug!("[scheme] 拒绝图片请求 {uri}(无文档目录或不是本地图片)");
        respond(request, 400, "Bad Request", "text/plain", b"bad request");
        return;
    };
    if !is_served_image(&path) {
        log::debug!("[scheme] 拒绝图片请求 {:?}:不在图片扩展名白名单内", path);
        respond(request, 404, "Not Found", "text/plain", b"not found");
        return;
    }
    match std::fs::read(&path) {
        Ok(bytes) => respond(request, 200, "OK", image_mime(&path), &bytes),
        Err(err) => {
            log::debug!("[scheme] 图片读取失败 {path:?}: {err}");
            respond(request, 404, "Not Found", "text/plain", b"not found");
        }
    }
}

/// 用 [`URISchemeResponse`] 回一个带真实状态码的响应(空流配 200 会让内核把破图当成加载成功)。
fn respond(request: &URISchemeRequest, status: u32, reason: &str, mime: &str, body: &[u8]) {
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(body.to_vec()));
    let response = URISchemeResponse::new(&stream, body.len() as i64);
    response.set_content_type(mime);
    response.set_status(status, Some(reason));
    request.finish_with_response(&response);
}

fn serve_page(request: &URISchemeRequest, editor_root: &Path) {
    let uri = request.uri().unwrap_or_default();
    if crate::fonts::is_font_request(&uri) {
        let font = crate::fonts::installed_font_path(&uri).and_then(|path| {
            let stream = gio::File::for_path(&path).read(None::<&gio::Cancellable>).ok()?;
            Some((stream, guess_mime(&path)))
        });
        if let Some((stream, mime)) = font {
            request.finish(&stream, -1, Some(mime));
        } else {
            respond(request, 404, "Not Found", "text/plain", b"");
        }
        return;
    }
    match resolve_page_uri(&uri, editor_root) {
        // 内核懒加载按文档根请求 katex.min.css,而装配产物在 kernel/ 下;
        // macOS 端同样缺省(样式内嵌,404 无害),此处回退映射消掉错误日志。
        Ok(PageRequest(ref path))
            if path.file_name().map(|n| n == "katex.min.css").unwrap_or(false)
                && !path.exists() =>
        {
            serve_page_fallback_kernel(request, editor_root, path)
        }
        Ok(PageRequest(path)) => match std::fs::read(&path) {
            Ok(bytes) => {
                let mime = guess_mime(&path);
                let length = bytes.len() as i64;
                let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(bytes));
                request.finish(&stream, length, Some(mime));
            }
            Err(err) => {
                log::warn!("[scheme] 读取失败 {path:?}: {err}");
                finish_empty(request);
            }
        },
        Err(err) => {
            log::warn!("[scheme] 拒绝 {uri}: {err:?}");
            finish_empty(request);
        }
    }
}

fn serve_page_fallback_kernel(
    request: &URISchemeRequest,
    editor_root: &Path,
    original: &Path,
) {
    let fallback = editor_root.join("kernel").join("katex.min.css");
    match std::fs::read(&fallback) {
        Ok(bytes) => {
            let length = bytes.len() as i64;
            let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(bytes));
            request.finish(&stream, length, Some("text/css"));
        }
        Err(_) => {
            log::warn!("[scheme] 读取失败 {original:?} 与回退均失败");
            finish_empty(request);
        }
    }
}

fn finish_empty(request: &URISchemeRequest) {
    let stream = gio::MemoryInputStream::new();
    request.finish(&stream, 0, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        PathBuf::from("/tmp/markleaf-editor")
    }

    #[test]
    fn resolves_editor_pages_within_root() {
        let request = resolve_page_uri("markleaf://editor/index.html", &root()).unwrap();
        assert_eq!(request, PageRequest(root().join("index.html")));

        let request = resolve_page_uri("markleaf://editor/kernel/editor-core.js", &root()).unwrap();
        assert_eq!(request, PageRequest(root().join("kernel/editor-core.js")));
    }

    #[test]
    fn rejects_editor_traversal_and_unknown_hosts() {
        assert_eq!(
            resolve_page_uri("markleaf://editor/../../etc/passwd", &root()),
            Err(SchemeError::Traversal)
        );
        assert_eq!(resolve_page_uri("markleaf://editor/", &root()), Err(SchemeError::Traversal));
        assert!(resolve_page_uri("markleaf://other/index.html", &root()).is_err());
        // 图片 scheme 不走页面解析。
        assert!(resolve_page_uri("markleaf-asset://local/image?path=a.png", &root()).is_err());
        assert!(resolve_page_uri("https://example.com/index.html", &root()).is_err());
    }

    #[test]
    fn percent_decoding_keeps_malformed_escapes() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("%E4%B8%AD"), "中");
        // 非法的转义与孤立的百分号原样保留。
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("a%ZZb"), "a%ZZb");
        assert_eq!(percent_decode("a%2"), "a%2");
    }

    #[test]
    fn relative_paths_resolve_against_the_document_directory() {
        let dir = Path::new("/home/u/notes");
        let uri = |path: &str| format!("markleaf-asset://local/image?path={path}");
        assert_eq!(
            local_image_path(&uri("images%2Fpic.png"), Some(dir)).as_deref(),
            Some(Path::new("/home/u/notes/images/pic.png"))
        );
        // 内核给出的相对路径带 ./ 前缀,拼接后原样保留(由文件系统解析)。
        assert_eq!(
            local_image_path(&uri(".%2Fimages%2Fpic.png"), Some(dir)).as_deref(),
            Some(Path::new("/home/u/notes/./images/pic.png"))
        );
        // 绝对路径不按文档目录解析。
        assert_eq!(
            local_image_path(&uri("%2Fhome%2Fu%2Fpic.png"), Some(dir)).as_deref(),
            Some(Path::new("/home/u/pic.png"))
        );
        // 中文文件名。
        assert_eq!(
            local_image_path(&uri("%E4%B8%AD%E6%96%87.png"), Some(dir)).as_deref(),
            Some(Path::new("/home/u/notes/中文.png"))
        );
    }

    #[test]
    fn relative_paths_need_a_document_directory() {
        // 未命名文档没有目录,相对路径无从解析(与 Windows 一致);绝对路径仍可用。
        let relative = "markleaf-asset://local/image?path=images%2Fpic.png";
        assert_eq!(local_image_path(relative, None), None);
        assert_eq!(local_image_path("images/pic.png", None), None);
        assert_eq!(
            local_image_path("markleaf-asset://local/image?path=%2Ftmp%2Fpic.png", None).as_deref(),
            Some(Path::new("/tmp/pic.png"))
        );
    }

    #[test]
    fn file_urls_and_other_schemes() {
        assert_eq!(
            local_image_path("file:///home/u/pic.png", None).as_deref(),
            Some(Path::new("/home/u/pic.png"))
        );
        // 远程与内嵌来源不是本地图片。
        for src in ["https://example.com/a.png", "http://example.com/a.png", "data:image/png;base64,AAAA", "blob:x"] {
            assert_eq!(local_image_path(src, Some(Path::new("/home/u"))), None, "{src}");
        }
        // 冒号在 16 个字符内的 `X:` 写法按 scheme 处理而被拒(包括 Windows 盘符):
        // Linux 上不存在盘符路径的图片,把它当成 scheme 拒掉,比拼出一个无效路径更稳妥。
        assert_eq!(local_image_path("C:\\Users\\u\\pic.png", Some(Path::new("/home/u"))), None);
        // 冒号在 16 个字符之外的不算 scheme(文件名里可以带冒号)。
        assert_eq!(
            local_image_path("a-very-long-name-x:1.png", Some(Path::new("/home/u"))).as_deref(),
            Some(Path::new("/home/u/a-very-long-name-x:1.png"))
        );
    }

    #[test]
    fn rejects_malformed_asset_uris() {
        let dir = Some(Path::new("/home/u"));
        assert_eq!(local_image_path("markleaf-asset://local/other?path=a.png", dir), None);
        assert_eq!(local_image_path("markleaf-asset://local/image", dir), None);
        assert_eq!(local_image_path("markleaf-asset://local/image?path=", dir), None);
        assert_eq!(local_image_path("", dir), None);
    }

    #[test]
    fn only_whitelisted_image_extensions_are_served() {
        for name in ["a.png", "a.JPG", "a.jpeg", "a.gif", "a.webp", "a.bmp"] {
            assert!(is_served_image(Path::new(name)), "{name}");
        }
        // SVG、字体与无扩展名文件不通过图片 scheme 提供(对齐 macOS)。
        for name in ["a.svg", "a.html", "a.js", "a.woff2", "a", "a.png.txt"] {
            assert!(!is_served_image(Path::new(name)), "{name}");
        }
        assert_eq!(image_mime(Path::new("a.PNG")), "image/png");
        assert_eq!(image_mime(Path::new("a.jpeg")), "image/jpeg");
        assert_eq!(image_mime(Path::new("a.bmp")), "image/bmp");
        assert_eq!(image_mime(Path::new("a.svg")), "application/octet-stream");
    }

    #[test]
    fn guesses_mime_types() {
        assert_eq!(guess_mime(Path::new("index.html")), "text/html");
        assert_eq!(guess_mime(Path::new("a.js")), "text/javascript");
        assert_eq!(guess_mime(Path::new("a.css")), "text/css");
        assert_eq!(guess_mime(Path::new("a.png")), "image/png");
        assert_eq!(guess_mime(Path::new("a.svg")), "image/svg+xml");
        assert_eq!(guess_mime(Path::new("a.woff2")), "font/woff2");
        assert_eq!(guess_mime(Path::new("a.unknown")), "application/octet-stream");
    }
}
