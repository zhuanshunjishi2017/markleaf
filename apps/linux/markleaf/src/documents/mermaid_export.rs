// 「将图表另存为图片」的宿主侧逻辑(对齐 macOS MermaidImageExportPayload 与
// Windows MermaidImageExportPayload):内核把选中的 Mermaid 图表渲染成 PNG 或 SVG,
// 以 base64 装进 mermaidImageExport 回包;宿主校验后再写盘。
// 这里只有纯逻辑,不依赖 GTK,也不出现界面文案(报错的文案在窗口层按错误种类挑)。
use std::path::Path;

/// 另存为能选的图片格式(两端一致)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagramFormat {
    Png,
    Svg,
}

/// 保存框里可选的格式,按两端的次序(PNG 在前)。
pub const DIAGRAM_FORMATS: [DiagramFormat; 2] = [DiagramFormat::Png, DiagramFormat::Svg];

/// 回包里 base64 文本的长度上限(与内核 handleMermaidImageExport 的 16 MiB 消息上限同一道闸;
/// 两端用同一个数)。
pub const MAX_ENCODED_LENGTH: usize = 16 * 1024 * 1024 - 1024;

impl DiagramFormat {
    /// 发给内核的格式名(`exportMermaidImage` 的 text),也是回包里的 fileExtension。
    pub fn kernel_name(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
        }
    }

    /// MIME 类型,与回包里的 mediaType 对照。
    pub fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Svg => "image/svg+xml",
        }
    }

    /// 保存框里的初始文件名(两端一致都是 diagram)。
    pub fn suggested_name(self) -> String {
        format!("diagram.{}", self.kernel_name())
    }

    /// 落点的扩展名与所选格式是否相符(不分大小写)。不相符时不写:不能在用户确认过的
    /// 文件名下默默写出另一种格式(两端一致的规则)。
    pub fn extension_matches(self, path: &Path) -> bool {
        path.extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case(self.kernel_name()))
    }
}

/// 校验通过的导出结果:可以直接落盘的数据与它的格式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramImage {
    pub data: Vec<u8>,
    pub format: DiagramFormat,
}

/// 没拿到图。窗口层据此挑文案。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// 内核自己报的错(图表没渲染成功、超出画布上限……),消息原样给用户看。
    Reported(String),
    /// 载荷缺字段、格式对不上、base64 解不开、数据头不是声明的格式。
    Malformed,
    /// base64 文本超过长度上限。
    TooLarge,
    /// 等了 30 秒内核没有回包(与两端同一个时限)。
    TimedOut,
}

/// 回包的等待时限。
pub const EXPORT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// 解析 mermaidImageExport 的载荷。`expected` 是这次请求要的格式:回包必须就是它,
/// 请求 PNG 却来一份 SVG 一样算不能用。
pub fn parse_export(payload: Option<&serde_json::Value>, expected: DiagramFormat) -> Result<DiagramImage, ExportError> {
    let Some(payload) = payload else { return Err(ExportError::Malformed) };
    if let Some(error) = payload.get("error") {
        let message = error.as_str().unwrap_or_default().trim();
        return Err(ExportError::Reported(message.to_string()));
    }
    let string_field = |key: &str| payload.get(key).and_then(serde_json::Value::as_str);
    let (Some(encoded), Some(extension), Some(media_type)) = (
        string_field("base64"),
        string_field("fileExtension"),
        string_field("mediaType"),
    ) else {
        return Err(ExportError::Malformed);
    };
    if extension != expected.kernel_name() || media_type != expected.media_type() {
        return Err(ExportError::Malformed);
    }
    // 宽高是正整数,且放得进 i32(内核的 number 放不进 i32 时 JSON 里会是大整数或小数,都算坏载荷)。
    let dimension = |key: &str| -> Option<u64> {
        payload
            .get(key)?
            .as_u64()
            .filter(|value| *value > 0 && *value <= i32::MAX as u64)
    };
    let Some(_width) = dimension("width") else { return Err(ExportError::Malformed) };
    let Some(_height) = dimension("height") else { return Err(ExportError::Malformed) };
    if encoded.len() >= MAX_ENCODED_LENGTH {
        return Err(ExportError::TooLarge);
    }
    let Some(data) = crate::export::html::base64_decode(encoded) else { return Err(ExportError::Malformed) };
    if data.is_empty() {
        return Err(ExportError::Malformed);
    }
    let well_formed = match expected {
        DiagramFormat::Png => data.len() >= 24 && data.starts_with(b"\x89PNG\r\n\x1a\n"),
        DiagramFormat::Svg => super::images::is_svg(&data),
    };
    if !well_formed {
        return Err(ExportError::Malformed);
    }
    Ok(DiagramImage { data, format: expected })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 8 个字节的 PNG 文件头,后面补零到 24 字节。
    fn png_bytes() -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend([0u8; 16]);
        bytes
    }

    fn payload(format: DiagramFormat, data: &[u8]) -> serde_json::Value {
        json!({
            "base64": crate::export::html::base64_encode(data),
            "fileExtension": format.kernel_name(),
            "mediaType": format.media_type(),
            "width": 640,
            "height": 480,
        })
    }

    fn svg() -> Vec<u8> {
        b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 4 4\"></svg>".to_vec()
    }

    #[test]
    fn accepts_a_png_that_matches_what_was_requested() {
        let image = parse_export(Some(&payload(DiagramFormat::Png, &png_bytes())), DiagramFormat::Png).expect("合法的 PNG");
        assert_eq!(image.data, png_bytes());
        assert_eq!(image.format, DiagramFormat::Png);
    }

    #[test]
    fn accepts_an_svg_that_matches_what_was_requested() {
        let image = parse_export(Some(&payload(DiagramFormat::Svg, &svg())), DiagramFormat::Svg).expect("合法的 SVG");
        assert_eq!(image.data, svg());
        assert_eq!(image.format, DiagramFormat::Svg);
    }

    #[test]
    fn a_kernel_error_is_passed_through() {
        let error = parse_export(Some(&json!({ "error": "Diagram has not rendered successfully" })), DiagramFormat::Png);
        assert_eq!(error, Err(ExportError::Reported("Diagram has not rendered successfully".into())));
        // 消息是空的也当作内核报错,不往下解析。
        assert_eq!(parse_export(Some(&json!({ "error": "  " })), DiagramFormat::Png), Err(ExportError::Reported(String::new())));
    }

    #[test]
    fn missing_or_mismatched_fields_are_malformed() {
        assert_eq!(parse_export(None, DiagramFormat::Png), Err(ExportError::Malformed));
        assert_eq!(parse_export(Some(&json!({})), DiagramFormat::Png), Err(ExportError::Malformed));
        // 请求 PNG 却回了一份 SVG 的元数据:格式对不上。
        let svg_payload = payload(DiagramFormat::Svg, &svg());
        assert_eq!(parse_export(Some(&svg_payload), DiagramFormat::Png), Err(ExportError::Malformed));
        // 扩展名对、MIME 不对。
        let mut wrong_mime = payload(DiagramFormat::Png, &png_bytes());
        wrong_mime["mediaType"] = json!("image/svg+xml");
        assert_eq!(parse_export(Some(&wrong_mime), DiagramFormat::Png), Err(ExportError::Malformed));
        // 宽高必须是正整数:零、负数、小数、超出 i32 都不行。
        for bad in [json!(0), json!(-1), json!(1.5), json!("640"), json!(i32::MAX as u64 + 1)] {
            let mut value = payload(DiagramFormat::Png, &png_bytes());
            value["width"] = bad.clone();
            assert_eq!(parse_export(Some(&value), DiagramFormat::Png), Err(ExportError::Malformed), "width = {bad}");
            let mut value = payload(DiagramFormat::Png, &png_bytes());
            value["height"] = bad.clone();
            assert_eq!(parse_export(Some(&value), DiagramFormat::Png), Err(ExportError::Malformed), "height = {bad}");
        }
        // 缺宽高也不行。
        let mut no_height = payload(DiagramFormat::Png, &png_bytes());
        no_height.as_object_mut().expect("对象").remove("height");
        assert_eq!(parse_export(Some(&no_height), DiagramFormat::Png), Err(ExportError::Malformed));
    }

    #[test]
    fn base64_that_does_not_decode_is_malformed() {
        for encoded in ["!!!!", "Zg=", "Zg w", "===="] {
            let mut value = payload(DiagramFormat::Png, &png_bytes());
            value["base64"] = json!(encoded);
            assert_eq!(parse_export(Some(&value), DiagramFormat::Png), Err(ExportError::Malformed), "{encoded:?}");
        }
        // 解出来是空的:不算一张图。
        let mut empty = payload(DiagramFormat::Png, &png_bytes());
        empty["base64"] = json!("");
        assert_eq!(parse_export(Some(&empty), DiagramFormat::Png), Err(ExportError::Malformed));
    }

    #[test]
    fn data_must_start_with_the_signature_of_its_format() {
        // 说是 PNG,数据却不是 PNG 文件头。
        let mut impostor = payload(DiagramFormat::Png, &svg());
        impostor["mediaType"] = json!("image/png");
        impostor["fileExtension"] = json!("png");
        assert_eq!(parse_export(Some(&impostor), DiagramFormat::Png), Err(ExportError::Malformed));
        // PNG 文件头对、但不足 24 字节(IHDR 还没完)。
        let mut short = payload(DiagramFormat::Png, b"\x89PNG\r\n\x1a\n");
        short["fileExtension"] = json!("png");
        short["mediaType"] = json!("image/png");
        assert_eq!(parse_export(Some(&short), DiagramFormat::Png), Err(ExportError::Malformed));
        // 说是 SVG,根元素却不是 svg。
        let html = payload(DiagramFormat::Svg, b"<html><svg/></html>");
        assert_eq!(parse_export(Some(&html), DiagramFormat::Svg), Err(ExportError::Malformed));
        let text = payload(DiagramFormat::Svg, b"plain text, not markup");
        assert_eq!(parse_export(Some(&text), DiagramFormat::Svg), Err(ExportError::Malformed));
        // 恰好 24 字节的 PNG 通过。
        assert!(parse_export(Some(&payload(DiagramFormat::Png, &png_bytes())), DiagramFormat::Png).is_ok());
    }

    #[test]
    fn oversized_payloads_are_rejected_before_decoding() {
        let with_base64 = |length: usize| {
            let mut value = payload(DiagramFormat::Png, &png_bytes());
            value["base64"] = json!("A".repeat(length));
            value
        };
        // 恰好达到上限就算超限(与两端同一个比较:>= 才拒)。
        assert_eq!(parse_export(Some(&with_base64(MAX_ENCODED_LENGTH)), DiagramFormat::Png), Err(ExportError::TooLarge));
        assert_eq!(parse_export(Some(&with_base64(MAX_ENCODED_LENGTH + 4)), DiagramFormat::Png), Err(ExportError::TooLarge));
        // 差一个字节到上限:放行到后面的校验(这里数据头不对,所以是 Malformed 而不是 TooLarge)。
        assert_eq!(parse_export(Some(&with_base64(MAX_ENCODED_LENGTH - 4)), DiagramFormat::Png), Err(ExportError::Malformed));
    }

    #[test]
    fn kernel_names_and_media_types_come_in_pairs() {
        assert_eq!(DiagramFormat::Png.kernel_name(), "png");
        assert_eq!(DiagramFormat::Svg.kernel_name(), "svg");
        assert_eq!(DiagramFormat::Png.media_type(), "image/png");
        assert_eq!(DiagramFormat::Svg.media_type(), "image/svg+xml");
        assert_eq!(DIAGRAM_FORMATS, [DiagramFormat::Png, DiagramFormat::Svg]);
    }

    #[test]
    fn the_initial_name_is_diagram_with_the_formats_extension() {
        assert_eq!(DiagramFormat::Png.suggested_name(), "diagram.png");
        assert_eq!(DiagramFormat::Svg.suggested_name(), "diagram.svg");
    }

    #[test]
    fn the_extension_of_the_destination_must_match_the_format() {
        let matches = |path: &str, format: DiagramFormat| format.extension_matches(Path::new(path));
        assert!(matches("/tmp/diagram.png", DiagramFormat::Png));
        assert!(matches("/tmp/DIAGRAM.PNG", DiagramFormat::Png), "扩展名不分大小写");
        assert!(matches("/tmp/diagram.svg", DiagramFormat::Svg));
        assert!(matches("/tmp/diagram.SVG", DiagramFormat::Svg));
        assert!(!matches("/tmp/diagram.svg", DiagramFormat::Png));
        assert!(!matches("/tmp/diagram.png", DiagramFormat::Svg));
        assert!(!matches("/tmp/diagram", DiagramFormat::Png), "没有扩展名");
        assert!(!matches("/tmp/diagram.png.txt", DiagramFormat::Png));
        assert!(!matches("/tmp/diagram.png.md", DiagramFormat::Png), "双扩展名不算");
        assert!(!matches("/tmp/png", DiagramFormat::Png), "只有扩展名没有主文件名,不算");
        // 相对路径(只有文件名)同样判得出来:保存框给的可能就是相对当前目录的路径。
        assert!(matches("diagram.png", DiagramFormat::Png));
        assert!(!matches("diagram.svg", DiagramFormat::Png));
    }
}
