// 导出设置的持久化(对齐 macOS PersistedExportSettings)与 AppSettings 的接入。
use std::path::PathBuf;

use markleaf::data::settings::{AppSettings, load_settings, save_settings};
use markleaf::export::options::{ExportFormat, ExportOptions, ImageFormat};
use markleaf::export::settings::ExportSettings;
use serde_json::{Value, json};


fn settings_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("markleaf-export-settings-{}-{}.json", std::process::id(), name))
}

#[test]
fn defaults_match_macos_and_use_camel_case_keys() {
    let json = serde_json::to_value(ExportSettings::default()).unwrap();
    let expected = json!({
        "format": "pdf",
        "paperSize": "A4",
        "landscape": false,
        "marginTop": 18.0,
        "marginBottom": 18.0,
        "marginLeft": 15.0,
        "marginRight": 15.0,
        "style": "serif",
        "colorTheme": "",
        "htmlHeader": "",
        "htmlFooter": "",
        "headerPreset": "none",
        "footerPreset": "none",
        "headerCustom": "",
        "footerCustom": "",
        "keepTablesTogether": true,
        "keepHeadingsWithNextBlock": true,
        "imageMaxHeight": 12000,
        "imageContentWidth": 1200,
        "imageScale": 2,
        "imageFormat": "png",
        "imageJpegQuality": 90,
    });
    assert_eq!(json, expected);
}

#[test]
fn missing_keys_fall_back_per_field() {
    let parsed: ExportSettings = serde_json::from_str(r#"{"format":"image","imageFormat":"jpg"}"#).unwrap();
    assert_eq!(parsed.format, "image");
    assert_eq!(parsed.image_format, "jpg");
    assert_eq!(parsed.paper_size, "A4");
    assert_eq!(parsed.margin_left, 15.0);
    assert_eq!(parsed.image_max_height, 12000);
}

#[test]
fn normalize_pulls_invalid_values_back_into_range() {
    let mut settings: ExportSettings = serde_json::from_value(json!({
        "format": "docx", "paperSize": "A6", "marginTop": -1.0, "marginBottom": 1000.0,
        "marginLeft": 12.5, "marginRight": 20.0, "style": "  ",
        "headerPreset": "nope", "footerPreset": "page-right",
        "imageMaxHeight": 500, "imageContentWidth": 99999, "imageScale": 7,
        "imageFormat": "gif", "imageJpegQuality": 0,
    }))
    .unwrap();
    settings.normalize();
    assert_eq!(settings.format, "pdf");
    assert_eq!(settings.paper_size, "A4");
    assert_eq!((settings.margin_top, settings.margin_bottom), (18.0, 18.0));
    assert_eq!((settings.margin_left, settings.margin_right), (12.5, 20.0));
    assert_eq!(settings.style, "serif");
    assert_eq!(settings.header_preset, "none");
    assert_eq!(settings.footer_preset, "page-right");
    assert_eq!(settings.image_max_height, 12000, "越界回默认值");
    assert_eq!(settings.image_content_width, 1200);
    assert_eq!(settings.image_scale, 2);
    assert_eq!(settings.image_format, "png", "只认 png/jpg");
    assert_eq!(settings.image_jpeg_quality, 90);
    // 大小写与空白不影响合法值。
    settings.paper_size = "a5".into();
    settings.format = "HTML".into();
    settings.normalize();
    assert_eq!(settings.paper_size, "A5");
    assert_eq!(settings.format, "html");
}

#[test]
fn options_round_trip_through_settings() {
    let mut options = ExportOptions {
        format: ExportFormat::Image,
        paper_size: "B5".into(),
        landscape: true,
        ..ExportOptions::default()
    };
    options.margins.top = 33.5;
    options.style = "latex".into();
    options.color_theme = "colors-memo".into();
    options.html_header = "页眉".into();
    options.html_footer = "页脚".into();
    options.header_custom = "x".into();
    options.keep_tables_together = false;
    options.image_max_height = 5000;
    options.image_content_width = 800;
    options.image_scale = 3;
    options.image_format = ImageFormat::Jpg;
    options.image_jpeg_quality = 60;
    let settings = ExportSettings::default();
    let mut updated = settings.clone();
    updated.update_from_options(&options);
    // 导出的不是 HTML:HTML 页眉页脚保留上次的值(这里为空)。
    assert_eq!(updated.html_header, "");
    assert_eq!(updated.header_custom, "x", "自定义页眉文本总是更新");
    assert_eq!(updated.format, "image");
    assert_eq!(updated.paper_size, "B5");
    assert!(updated.landscape);
    assert_eq!(updated.margin_top, 33.5);
    assert_eq!(updated.image_scale, 3);
    assert_eq!(updated.image_format, "jpg");
    assert_eq!(updated.image_jpeg_quality, 60);
    let restored = updated.to_options();
    assert_eq!(restored.format, ExportFormat::Image);
    assert_eq!(restored.paper_size, "B5");
    assert_eq!(restored.margins.top, 33.5);
    assert!(!restored.keep_tables_together);
    assert_eq!(restored.image_format, ImageFormat::Jpg);
    // 导出 HTML 时页眉页脚随之更新。
    options.format = ExportFormat::Html;
    updated.update_from_options(&options);
    assert_eq!(updated.html_header, "页眉");
    assert_eq!(updated.html_footer, "页脚");
    // 往返序列化不丢字段。
    let text = serde_json::to_string(&updated).unwrap();
    let back: ExportSettings = serde_json::from_str(&text).unwrap();
    assert_eq!(back, updated);
}

#[test]
fn app_settings_gain_an_export_section_without_breaking_old_files() {
    let path = settings_path("old");
    std::fs::write(&path, r#"{"schemaVersion":3,"zoomPercent":120,"markdownStyle":"serif"}"#).unwrap();
    let settings = load_settings(&path);
    assert_eq!(settings.zoom_percent, 120);
    assert_eq!(settings.export, ExportSettings::default(), "旧文件没有 export 段时取默认值");
    assert_eq!(serde_json::to_value(AppSettings::default()).unwrap()["export"]["format"], "pdf");

    let mut settings = settings;
    settings.export.format = "html".into();
    settings.export.paper_size = "Legal".into();
    settings.export.margin_top = 25.0;
    save_settings(&path, &settings).unwrap();
    let reloaded = load_settings(&path);
    assert_eq!(reloaded.export.format, "html");
    assert_eq!(reloaded.export.paper_size, "Legal");
    assert_eq!(reloaded.export.margin_top, 25.0);
    assert_eq!(reloaded.zoom_percent, 120);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn loading_normalizes_the_export_section() {
    let path = settings_path("normalize");
    let settings = AppSettings {
        export: serde_json::from_value(json!({
            "format": "image", "paperSize": "A6", "imageMaxHeight": 10, "imageContentWidth": 640
        }))
        .unwrap(),
        ..AppSettings::default()
    };
    save_settings(&path, &settings).unwrap();
    let loaded = load_settings(&path);
    assert_eq!(loaded.export.format, "image");
    assert_eq!(loaded.export.paper_size, "A4");
    assert_eq!(loaded.export.image_max_height, 12000);
    assert_eq!(loaded.export.image_content_width, 640);
    let _ = std::fs::remove_file(&path);
    let value: Value = serde_json::to_value(loaded.export).unwrap();
    assert!(value.get("marginTop").is_some(), "边距字段保持驼峰命名");
}
