// 导出选项到内核载荷的映射(对齐 macOS ExportOptions / Android ExportController)。
use markleaf::export::options::*;
use serde_json::Value;

fn parse(json: &str) -> Value {
    serde_json::from_str(json).expect("payload json")
}

#[test]
fn format_ids_round_trip_and_unknown_falls_back_to_pdf() {
    assert_eq!(ExportFormat::Pdf.id(), "pdf");
    assert_eq!(ExportFormat::Html.id(), "html");
    assert_eq!(ExportFormat::Image.id(), "image");
    assert_eq!(ExportFormat::from_id("html"), ExportFormat::Html);
    assert_eq!(ExportFormat::from_id("IMAGE"), ExportFormat::Image);
    assert_eq!(ExportFormat::from_id("docx"), ExportFormat::Pdf);
    assert_eq!(ExportFormat::from_id(""), ExportFormat::Pdf);
}

#[test]
fn paper_sizes_follow_macos_and_lookup_is_case_insensitive() {
    let ids: Vec<&str> = PAPER_SIZES.iter().map(|paper| paper.id).collect();
    assert_eq!(ids, ["A4", "A3", "A5", "Letter", "Legal", "B4", "B5"]);
    assert_eq!(paper_size("a4").unwrap().width_mm, 210.0);
    assert_eq!(paper_size("Letter").unwrap().height_mm, 279.4);
    assert_eq!(paper_size("B4").unwrap().width_mm, 250.0);
    assert!(paper_size("A6").is_none());
    assert_eq!(normalize_paper_size(" a5 "), "A4", "未知纸张回退 A4");
    assert_eq!(normalize_paper_size("a5"), "A5");
}

#[test]
fn margin_presets_match_exactly_otherwise_custom() {
    assert_eq!(margin_preset("standard"), Some(ExportMargins { top: 18.0, bottom: 18.0, left: 15.0, right: 15.0 }));
    assert_eq!(margin_preset("narrow").unwrap().top, 10.0);
    assert_eq!(margin_preset("wide"), Some(ExportMargins { top: 25.0, bottom: 25.0, left: 20.0, right: 20.0 }));
    assert_eq!(margin_preset("none").unwrap().left, 0.0);
    assert!(margin_preset("custom").is_none());
    assert_eq!(margin_preset("standard").unwrap().preset_id(), "standard");
    assert_eq!(ExportMargins { top: 18.0, bottom: 18.0, left: 15.0, right: 14.0 }.preset_id(), CUSTOM_MARGINS);
    assert!(ExportMargins { top: 0.0, bottom: 100.0, left: 33.5, right: 12.0 }.is_valid());
    assert!(!ExportMargins { top: 100.5, bottom: 0.0, left: 0.0, right: 0.0 }.is_valid());
    assert!(!ExportMargins { top: f64::NAN, bottom: 0.0, left: 0.0, right: 0.0 }.is_valid());
}

#[test]
fn header_footer_preset_ids_match_macos_settings() {
    assert_eq!(HEADER_FOOTER_PRESET_IDS, ["none", "title-left", "page-center", "page-right", "page-total-center", "custom"]);
    assert_eq!(normalize_header_footer_preset("page-right"), "page-right");
    assert_eq!(normalize_header_footer_preset("bogus"), "none");
}

fn typography() -> Typography {
    default_typography(true)
}

#[test]
fn pdf_payload_carries_keep_flags_and_no_header_footer_on_linux() {
    let mut options = ExportOptions {
        header_preset: "title-left".into(),
        footer_preset: "page-center".into(),
        paper_size: "A5".into(),
        landscape: true,
        ..ExportOptions::default()
    };
    let payload = parse(&export_request_payload(&options, &typography(), "/*theme*/", "笔记"));
    assert_eq!(payload["format"], "pdf");
    assert_eq!(payload["style"], "serif");
    assert_eq!(payload["header"], "", "WebKitGTK 打印做不出页眉页脚,不下发");
    assert_eq!(payload["footer"], "");
    assert_eq!(payload["keepTablesTogether"], true);
    assert_eq!(payload["keepHeadingsWithNextBlock"], true);
    assert_eq!(payload["maxWidth"], 820);
    assert_eq!(payload["fontSize"], 16.0);
    assert_eq!(payload["lineHeight"], 1.75);
    assert_eq!(payload["visualCjkAutoSpacing"], true);
    assert_eq!(payload["colorSchemeCss"], "/*theme*/");
    assert_eq!(payload["title"], "笔记");
    // 纸张、方向、边距是打印阶段的参数,不进内核载荷。
    for key in ["paperSize", "landscape", "margins"] {
        assert!(payload.get(key).is_none(), "{key} 不应出现在载荷里");
    }
    options.keep_tables_together = false;
    options.keep_headings_with_next_block = false;
    let payload = parse(&export_request_payload(&options, &typography(), "", "笔记"));
    assert_eq!(payload["keepTablesTogether"], false);
    assert_eq!(payload["keepHeadingsWithNextBlock"], false);
}

#[test]
fn html_and_image_payloads_differ_where_the_kernel_cares() {
    let mut options = ExportOptions {
        format: ExportFormat::Html,
        html_header: "<b>页眉</b>".into(),
        html_footer: "{title} 页脚".into(),
        ..ExportOptions::default()
    };
    let payload = parse(&export_request_payload(&options, &typography(), "", "笔记"));
    assert_eq!(payload["format"], "html");
    assert_eq!(payload["header"], "<b>页眉</b>", "HTML 页眉按用户输入原样下发(与 macOS 一致)");
    assert_eq!(payload["footer"], "{title} 页脚");
    assert_eq!(payload["keepTablesTogether"], false, "分页行为只对 PDF 生效");

    options.format = ExportFormat::Image;
    options.image_content_width = 640;
    let payload = parse(&export_request_payload(&options, &default_typography(false), "", "笔记"));
    assert_eq!(payload["format"], "image");
    assert_eq!(payload["maxWidth"], 640, "长图用内容宽度排版");
    assert_eq!(payload["header"], "");
    assert_eq!(payload["footer"], "");
    assert_eq!(payload["visualCjkAutoSpacing"], Value::Bool(false));
}

#[test]
fn image_options_validate_against_macos_ranges() {
    let mut options = ExportOptions::default();
    assert!(options.image_is_valid());
    assert_eq!((options.image_max_height, options.image_content_width, options.image_scale), (12000, 1200, 2));
    assert_eq!(options.image_output_width(), 2400);
    for (width, height, scale) in [(319, 12000, 2), (4001, 12000, 2), (1200, 999, 2), (1200, 30001, 2), (1200, 12000, 5), (1200, 12000, 0)] {
        options.image_content_width = width;
        options.image_max_height = height;
        options.image_scale = scale;
        assert!(!options.image_is_valid(), "{width}/{height}/{scale} 应判为无效");
    }
    options = ExportOptions::default();
    options.image_content_width = 320;
    options.image_max_height = 30000;
    options.image_scale = 4;
    assert!(options.image_is_valid());
    assert_eq!(options.image_output_width(), 1280);
    assert_eq!(ImageFormat::from_id("JPG"), ImageFormat::Jpg);
    assert_eq!(ImageFormat::from_id("jpeg"), ImageFormat::Png, "macOS 只认 png/jpg");
    assert_eq!(ImageFormat::Jpg.id(), "jpg");
}

#[test]
fn file_names_and_extensions() {
    assert_eq!(default_file_name("笔记", ExportFormat::Pdf, ImageFormat::Png), "笔记.pdf");
    assert_eq!(default_file_name("", ExportFormat::Html, ImageFormat::Png), "document.html");
    assert_eq!(default_file_name("  ", ExportFormat::Image, ImageFormat::Jpg), "document.jpg");
    assert_eq!(file_extension(ExportFormat::Image, ImageFormat::Png), "png");
    assert_eq!(file_extension(ExportFormat::Image, ImageFormat::Jpg), "jpg");
    let path = std::path::PathBuf::from("/tmp/笔记.pdf");
    assert_eq!(ensure_extension(path.clone(), ExportFormat::Pdf, ImageFormat::Png), path);
    let path = std::path::PathBuf::from("/tmp/笔记.PDF");
    assert_eq!(ensure_extension(path, ExportFormat::Pdf, ImageFormat::Png), std::path::PathBuf::from("/tmp/笔记.PDF"));
    assert_eq!(
        ensure_extension(std::path::PathBuf::from("/tmp/笔记.txt"), ExportFormat::Html, ImageFormat::Png),
        std::path::PathBuf::from("/tmp/笔记.txt.html")
    );
    assert_eq!(
        ensure_extension(std::path::PathBuf::from("/tmp/notes"), ExportFormat::Image, ImageFormat::Jpg),
        std::path::PathBuf::from("/tmp/notes.jpg")
    );
}

#[test]
fn color_theme_falls_back_to_the_editor_theme() {
    let mut options = ExportOptions::default();
    assert_eq!(options.resolve_color_theme(Some("colors-dark")), "colors-dark");
    assert_eq!(options.resolve_color_theme(None), "");
    options.color_theme = "colors-memo".into();
    assert_eq!(options.resolve_color_theme(Some("colors-dark")), "colors-memo");
    assert!(!default_typography(false).visual_cjk_auto_spacing);
}
