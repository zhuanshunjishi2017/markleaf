// 宿主命令的输入校验与载荷构造(对齐 macOS 宿主侧的预检规则与 execute 的 text 形态)。
// 宿主的校验只用于即时反馈(禁用确认按钮);权威校验在内核,失败经 commandResult 回报。
use serde_json::json;

/// 脚注标识不可用的情形(界面据此查文案;macOS 两种情形用同一句提示)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FootnoteLabelError {
    Empty,
    BracketOrNewline,
}

/// 规范化脚注标识;Ok 返回去掉首尾空白的标识。
/// 对齐 macOS FootnoteLabelPolicy.normalized:非空,不含 `[`、`]`、换行。
pub fn normalize_footnote_label(input: &str) -> Result<String, FootnoteLabelError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(FootnoteLabelError::Empty);
    }
    if trimmed.contains(['[', ']', '\n', '\r']) {
        return Err(FootnoteLabelError::BracketOrNewline);
    }
    Ok(trimmed.to_string())
}

/// 公式编号是否可用:空串有效(表示清除编号);否则按 `.` 分段,每段都是 ASCII 数字
/// (对齐 macOS isValidMathNumberTag / 内核 `^[0-9]+(?:\.[0-9]+)*$`)。
pub fn is_valid_math_number(input: &str) -> bool {
    let trimmed = input.trim();
    // 空串 split 出的是一个空段,正好落入「有空段」分支,所以空串需要单独放行。
    trimmed.is_empty() || trimmed.split('.').all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// 超链接地址是否可用(对齐 macOS LocalLinkPolicy.isAllowedAddress):非空、无控制字符,
/// 且要么 scheme 是 http/https/mailto/file,要么不含冒号(相对路径)。
pub fn is_allowed_link_address(input: &str) -> bool {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return false;
    }
    match trimmed.split_once(':') {
        Some((scheme, _)) => matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https" | "mailto" | "file"),
        None => true,
    }
}

/// 插入图片的命令文本:`路径⏎图片`。这是跨平台的协议常量,alt 固定是未翻译的「图片」
/// (macOS 同样发 `url + "\n图片"`;内核按第一个换行切成 src 与 alt)。
pub fn insert_image_text(markdown_path: &str) -> String {
    format!("{markdown_path}\n图片")
}

/// 重设脚注编号的命令文本:JSON 字符串 `{"oldLabel":…,"newLabel":…}`。
pub fn reset_footnote_label_text(old_label: &str, new_label: &str) -> String {
    json!({ "oldLabel": old_label, "newLabel": new_label }).to_string()
}

/// 插入脚注的命令文本:JSON 字符串 `{"label":…,"note":…}`。
pub fn insert_footnote_text(label: &str, note: &str) -> String {
    json!({ "label": label, "note": note }).to_string()
}

/// 插入表格的命令文本:`行,列`;越界(不在 1–100)时回退 3×3(对齐 macOS tableCommandText)。
pub fn table_command_text(rows: u32, columns: u32) -> String {
    let clamp = |value: u32| if (1..=100).contains(&value) { value } else { 3 };
    format!("{},{}", clamp(rows), clamp(columns))
}

/// 给指定位置的代码块声明语言的命令文本:JSON 字符串 `{"position":…,"language":…}`。
/// 代码块的语言按钮报出它在文档里的位置(内核 setCodeBlockLanguageAt 的载荷)。
pub fn code_language_at_text(position: i64, language: &str) -> String {
    json!({ "position": position, "language": language }).to_string()
}

/// 图片 URL 是否可用(对齐 macOS insertImageFromUrl):scheme 是 http 或 https,且主机部分非空。
/// 不引入 URL 解析库:去掉 `scheme://` 前缀后看剩下什么。
pub fn is_http_url(input: &str) -> bool {
    let lowered = input.trim().to_ascii_lowercase();
    for scheme in ["https://", "http://"] {
        if let Some(rest) = lowered.strip_prefix(scheme) {
            return !rest.is_empty();
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footnote_labels_are_trimmed_and_reject_brackets() {
        assert_eq!(normalize_footnote_label("  note-1 ").as_deref(), Ok("note-1"));
        assert_eq!(normalize_footnote_label(""), Err(FootnoteLabelError::Empty));
        assert_eq!(normalize_footnote_label("   "), Err(FootnoteLabelError::Empty));
        for bad in ["a]b", "a[b", "a\nb", "a\rb"] {
            assert_eq!(normalize_footnote_label(bad), Err(FootnoteLabelError::BracketOrNewline), "{bad:?}");
        }
        // 中文与连字符可用。
        assert_eq!(normalize_footnote_label("注-一").as_deref(), Ok("注-一"));
    }

    #[test]
    fn math_numbers_accept_digits_and_dots_only() {
        for valid in ["", "1", "1.1", "12.345.6", " 2 "] {
            assert!(is_valid_math_number(valid), "{valid:?}");
        }
        for invalid in ["1.", ".1", "1..2", "a", "1a", "1.2a", "-1", "1,2"] {
            assert!(!is_valid_math_number(invalid), "{invalid:?}");
        }
    }

    #[test]
    fn link_addresses_allow_known_schemes_and_relative_paths() {
        for allowed in ["https://example.com/a?b=1#c", "http://example.com", "HTTPS://EXAMPLE.COM", "mailto:a@b.c", "file:///tmp/a.md", "docs/a.md", "../a.md", "a"] {
            assert!(is_allowed_link_address(allowed), "{allowed:?}");
        }
        for rejected in ["", "  ", "ftp://example.com/a", "javascript:alert(1)", "data:text/html,x", "a\nb", "a\u{1}b", "notes:2024"] {
            assert!(!is_allowed_link_address(rejected), "{rejected:?}");
        }
    }

    #[test]
    fn image_urls_need_http_or_https() {
        for allowed in ["https://example.com/image.png", "http://example.com/a b.png", "HTTPS://EXAMPLE.COM/x"] {
            assert!(is_http_url(allowed), "{allowed:?}");
        }
        for rejected in ["", "example.com/a.png", "ftp://example.com/a.png", "https://", "file:///tmp/a.png", "data:image/png;base64,AAAA"] {
            assert!(!is_http_url(rejected), "{rejected:?}");
        }
    }

    #[test]
    fn command_texts_match_the_kernel_contract() {
        // 插入图片:路径 + 换行 + 未翻译的「图片」。
        assert_eq!(insert_image_text("./assets/a.png"), "./assets/a.png\n图片");
        assert_eq!(insert_image_text("/tmp/a b.png"), "/tmp/a b.png\n图片");
        // 重设脚注编号与插入脚注:JSON 对象,按值比较(键序由 serde 决定,内核 JSON.parse 不依赖它)。
        let parse = |text: String| serde_json::from_str::<serde_json::Value>(&text).expect("合法 JSON");
        assert_eq!(parse(reset_footnote_label_text("1", "2")), json!({ "oldLabel": "1", "newLabel": "2" }));
        // 引号与换行被正确转义,解析后原样还原。
        assert_eq!(parse(reset_footnote_label_text("a\"b", "x")), json!({ "oldLabel": "a\"b", "newLabel": "x" }));
        assert_eq!(parse(insert_footnote_text("注", "第一行\n第二行")), json!({ "label": "注", "note": "第一行\n第二行" }));
        // 表格:行,列;越界回退 3。
        assert_eq!(table_command_text(3, 4), "3,4");
        assert_eq!(table_command_text(1, 100), "1,100");
        assert_eq!(table_command_text(0, 5), "3,5");
        assert_eq!(table_command_text(4, 101), "4,3");
        // 给指定位置的代码块声明语言:JSON 对象;空串表示清除声明。
        assert_eq!(parse(code_language_at_text(42, "rust")), json!({ "position": 42, "language": "rust" }));
        assert_eq!(parse(code_language_at_text(0, "")), json!({ "position": 0, "language": "" }));
        assert_eq!(parse(code_language_at_text(7, "a\"b")), json!({ "position": 7, "language": "a\"b" }));
    }
}
