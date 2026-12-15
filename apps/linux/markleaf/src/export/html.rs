// 导出 HTML 的宿主侧处理(对齐 macOS ExportLocalImageEmbedder 与 PDFGenerator 的样式注入):
// 本地图片内联成 data URI、打印用样式注入、PDF 页数统计。纯逻辑,不依赖 GTK。
use std::path::Path;

use crate::editor::scheme::{guess_mime, local_image_path};

pub struct Embedded {
    pub html: String,
    /// 未能内联的本地图片数(文件不存在、类型不支持等),用于状态栏提示。
    pub unresolved: usize,
}

/// 把导出 HTML 里的本地图片换成 data URI,让 HTML / PDF / 长图自包含。
///
/// 只处理真正的 `<img … src=…>` 起始标签:跳过注释与 script / style / textarea 的内容,
/// 其余标签与属性原样保留。可内联的来源:内核给出的
/// `markleaf-asset://local/image?path=<编码>`(相对路径按文档目录解析)、绝对路径与
/// `file:` URL。`data:` / `http(s):` / `blob:` 原样保留且不计数。
pub fn embed_local_images(html: &str, document_dir: Option<&Path>) -> Embedded {
    let mut out = String::with_capacity(html.len());
    let mut unresolved = 0usize;
    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            let ch = html[i..].chars().next().expect("char boundary");
            out.push_str(&html[i..i + ch.len_utf8()]);
            i += ch.len_utf8();
            continue;
        }
        let rest = &html[i..];
        if let Some(after) = rest.strip_prefix("<!--") {
            let end = after.find("-->").map_or(html.len(), |offset| i + 4 + offset + 3);
            out.push_str(&html[i..end]);
            i = end;
            continue;
        }
        if let Some((tag_len, closing)) = raw_text_tag(rest) {
            let body_start = i + tag_len;
            let end = find_closing_tag(&html[body_start..], closing).map_or(html.len(), |offset| body_start + offset);
            out.push_str(&html[i..end]);
            i = end;
            continue;
        }
        if is_tag_start(rest, "img") {
            if let Some(tag_end) = tag_end(rest) {
                let tag = &rest[..tag_end];
                match src_attribute(tag) {
                    Some((value_start, value_end)) => {
                        let src = &tag[value_start..value_end];
                        match local_image_uri(src, document_dir) {
                            Some(uri) => {
                                out.push_str(&tag[..value_start]);
                                out.push_str(&uri);
                                out.push_str(&tag[value_end..]);
                            }
                            None => {
                                if is_local_source(src) {
                                    unresolved += 1;
                                }
                                out.push_str(tag);
                            }
                        }
                    }
                    None => out.push_str(tag),
                }
                i += tag_end;
                continue;
            }
        }
        out.push('<');
        i += 1;
    }
    Embedded { html: out, unresolved }
}

/// `<script` / `<style` / `<textarea` 起始标签:返回(标签长度, 对应的闭标签小写文案)。
fn raw_text_tag(rest: &str) -> Option<(usize, &'static str)> {
    for (name, closing) in [("script", "</script"), ("style", "</style"), ("textarea", "</textarea")] {
        if is_tag_start(rest, name) {
            let tag_end = tag_end(rest)?;
            return Some((tag_end, closing));
        }
    }
    None
}

/// `rest` 是否以 `<name`(不分大小写)开头,且后面紧跟空白、`>` 或 `/`。
fn is_tag_start(rest: &str, name: &str) -> bool {
    let Some(after) = rest.strip_prefix('<') else { return false };
    // 按字节比较:标签名后面可能紧跟多字节字符,不能按字符切。
    if after.len() < name.len() || !after.as_bytes()[..name.len()].eq_ignore_ascii_case(name.as_bytes()) {
        return false;
    }
    after.as_bytes().get(name.len()).is_none_or(|byte| byte.is_ascii_whitespace() || *byte == b'>' || *byte == b'/')
}

/// 从 `rest[0] == '<'` 起找到标签的 `>`(引号内的 `>` 不算),返回 `>` 之后的偏移。
fn tag_end(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let mut quote = 0u8;
    for (offset, &byte) in bytes.iter().enumerate().skip(1) {
        match (quote, byte) {
            (0, b'"') | (0, b'\'') => quote = byte,
            (q, _) if q == byte => quote = 0,
            (0, b'>') => return Some(offset + 1),
            _ => {}
        }
    }
    None
}

fn find_closing_tag(html: &str, closing: &str) -> Option<usize> {
    html.as_bytes()
        .windows(closing.len())
        .position(|window| window.eq_ignore_ascii_case(closing.as_bytes()))
        .and_then(|start| html[start..].find('>').map(|offset| start + offset + 1))
}

/// 标签文本里 `src` 属性值的(起, 止)偏移;只认第一个 src。
fn src_attribute(tag: &str) -> Option<(usize, usize)> {
    let bytes = tag.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && !b"=/>".contains(&bytes[i]) {
            i += 1;
        }
        let name = &tag[name_start..i];
        if name.is_empty() {
            break;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) != Some(&b'=') {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let Some(&delimiter) = bytes.get(i) else { break };
        let (value_start, value_end) = if delimiter == b'"' || delimiter == b'\'' {
            let start = i + 1;
            let end = bytes[start..].iter().position(|byte| *byte == delimiter).map_or(bytes.len(), |o| start + o);
            (start, end)
        } else {
            let start = i;
            let end = bytes[start..]
                .iter()
                .position(|byte| byte.is_ascii_whitespace() || *byte == b'>')
                .map_or(bytes.len(), |o| start + o);
            (start, end)
        };
        if name.eq_ignore_ascii_case("src") {
            return Some((value_start, value_end));
        }
        i = value_end;
    }
    None
}

/// 本地图片来源 → data URI;不是本地来源、文件读不到或类型不支持时返回 None。
fn local_image_uri(src: &str, document_dir: Option<&Path>) -> Option<String> {
    let path = local_image_path(src, document_dir)?;
    let mime = guess_mime(&path);
    if !mime.starts_with("image/") {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    Some(format!("data:{mime};base64,{}", base64_encode(&bytes)))
}

/// 是否是需要宿主内联的本地来源(用于失败计数;远程与内嵌图片不算)。
fn is_local_source(src: &str) -> bool {
    !(src.starts_with("data:") || src.starts_with("http:") || src.starts_with("https:") || src.starts_with("blob:"))
}

/// 标准 base64(带填充)。
pub fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

/// 解开标准 base64(带填充),与两端的 `Data(base64Encoded:)` / `Convert.FromBase64String`
/// 同样的宽松度:长度不是 4 的倍数、字母表之外(含空白)、填充不在末尾,都算非法。
/// 内核发来的图片数据原样落盘,解不开就当导出失败,不猜。
pub fn base64_decode(encoded: &str) -> Option<Vec<u8>> {
    fn value(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    if !encoded.len().is_multiple_of(4) {
        return None;
    }
    let quads = encoded.len() / 4;
    // 填充只能出现在最后一组的末尾,最多两个(三个 `=` 解不出一个字节,没有意义)。
    let padding = encoded.as_bytes().iter().rev().take_while(|byte| **byte == b'=').count();
    if padding > 2 {
        return None;
    }
    let mut out = Vec::with_capacity(quads * 3);
    for (index, quad) in encoded.as_bytes().chunks(4).enumerate() {
        // 最后一组按填充的个数少读几个;其余组必须是四个数据字符。
        // `=` 只可能是填充:出现在别处,下面的 value 会拒掉。
        let data = if index == quads - 1 { 4 - padding } else { 4 };
        let mut values = [0u8; 4];
        for (slot, byte) in quad.iter().take(data).enumerate() {
            values[slot] = value(*byte)?;
        }
        out.push((values[0] << 2) | (values[1] >> 4));
        if data > 2 {
            out.push((values[1] << 4) | (values[2] >> 2));
        }
        if data > 3 {
            out.push((values[2] << 6) | values[3]);
        }
    }
    Some(out)
}

/// 在 `</head>` 前注入一段样式;没有 head 时放在最前面。
pub fn inject_style(html: &str, css: &str) -> String {
    let style = format!("<style>\n{css}\n</style>\n");
    match find_ci(html, "</head>") {
        Some(at) => format!("{}{style}{}", &html[..at], &html[at..]),
        None => format!("{style}{html}"),
    }
}

fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

/// 打印友好:不论当前主题强制白底深字(对齐 macOS forcePrintFriendly)。注入的 :root
/// 覆盖排在主题 CSS 之后,同选择器同优先级下后声明生效。
pub const PRINT_FRIENDLY_CSS: &str = ":root {
  --bg-primary: #FFFFFF;
  --bg-hover: #F3F2F8;
  --bg-selected: #E7E7EF;
  --bg-selected-hover: #E4E2EB;
  --text-primary: #000000;
  --text-secondary: #555555;
  --text-tertiary: #6B6B6B;
  --text-selected: #FFFFFF;
  --theme-light: #0088FE;
  --theme-dark: #0051A8;
  --icon: #0088FE;
  --icon-secondary: #505864;
  --scrollbar-idle: #8B8B8B;
  --scrollbar-active: #636363;
}";

/// 隐藏滚动条但保留滚动范围(长图快照按文档高度取整页,滚动条会占掉一截宽度)。
pub const HIDDEN_SCROLLBARS_CSS: &str = "::-webkit-scrollbar { width: 0 !important; height: 0 !important; }\nhtml { scrollbar-width: none; }";

/// 长图文档宽度与视口无关:内核导出页的宽度是 max-width + 112px,这里给 html 同样的
/// 最小宽度,离屏视图再窄(渲染位的宽度分配不可靠)也按内容宽度出图。
pub const IMAGE_DOCUMENT_WIDTH_CSS: &str = "html { min-width: calc(var(--ml-max-width) + 112px); }";

/// 打印页边距由纸张设置提供，去掉网页底部留白以免生成空白尾页。
/// 强制打印背景色与背景图(WebKit 打印默认不输出)。
pub const PRINT_BACKGROUNDS_CSS: &str =
    "*, *::before, *::after { -webkit-print-color-adjust: exact; print-color-adjust: exact; }\n\
     @media print { .markleaf-document { padding-bottom: 0 !important; } .markleaf-document > :last-child { margin-bottom: 0 !important; } }";

/// 统计 PDF 的页数:数 `/Type /Page`(非 `/Pages`)对象。WebKitGTK 打印(Skia PDF)输出的
/// 页对象不压缩,这样数与 pdfinfo 一致。
pub fn count_pdf_pages(bytes: &[u8]) -> usize {
    let mut count = 0usize;
    let mut i = 0usize;
    while let Some(offset) = find_subslice(&bytes[i..], b"/Type") {
        let mut j = i + offset + 5;
        while matches!(bytes.get(j), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            j += 1;
        }
        if bytes.get(j) == Some(&b'/') && bytes[j + 1..].starts_with(b"Page") {
            // "Page" 占 j+1..j+5,看它后面那个字符是不是 /Pages 的 s。
            let after = j + 5;
            if !bytes.get(after).is_some_and(u8::is_ascii_alphabetic) {
                count += 1;
            }
        }
        i += offset + 5;
    }
    count
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|window| window == needle)
}
