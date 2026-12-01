// 导出窗口里不依赖 GTK 的纯逻辑:文案填参、边距预设下拉、摘要标签与目标路径
// (对齐 macOS ExportWindowController 的同类文案)。
use std::path::{Path, PathBuf};

use markleaf::export::options::{ExportFormat, ExportMargins, ExportOptions, margin_preset};
use markleaf::ui::export_dialog::{
    PREVIEW_DEBOUNCE_MS, format_tr, image_summary, margin_preset_index, margin_preset_key,
    margin_preset_labels, margin_summary, page_count_label, slice_count_label, strip_extension,
};

const LANGS: [&str; 4] = ["zh-Hans", "zh-Hant", "en-US", "ja-JP"];

fn margins(value: f64) -> ExportMargins {
    ExportMargins { top: value, bottom: value, left: value, right: value }
}

fn image_options(content_width: u32, scale: u32, max_height: u32) -> ExportOptions {
    ExportOptions { format: ExportFormat::Image, image_content_width: content_width, image_scale: scale, image_max_height: max_height, ..Default::default() }
}

#[test]
fn format_tr_fills_placeholders_in_text_order_regardless_of_kind() {
    // 同一种占位符:按出现顺序依次填入。
    assert_eq!(format_tr("zh-Hans", "共 %d 张 · 宽 %d px", &["3", "2400"]), "共 3 张 · 宽 2400 px");
    assert_eq!(format_tr("en-US", "共 %d 张 · 宽 %d px", &["3", "2400"]), "3 images · Width 2400 px");
    // 译文里混用两种占位符时仍按位置填,而不是先填完所有 %@ 再填 %d。
    assert_eq!(format_tr("zh-Hans", "%d / %@", &["a", "1"]), "a / 1");
    assert_eq!(format_tr("zh-Hans", "%@ / %d", &["a", "1"]), "a / 1");
    // 参数多于占位符:多余的忽略;缺键或未知语言时回退到原文。
    assert_eq!(format_tr("zh-Hans", "导出失败：%@", &["EIO", "extra"]), "导出失败：EIO");
    assert_eq!(format_tr("zh-Hans", "没有这个键 %@", &["x"]), "没有这个键 x");
    assert_eq!(format_tr("fr-FR", "导出失败：%@", &["EIO"]), "导出失败：EIO");
    assert_eq!(format_tr("en-US", "导出失败：%@", &["EIO"]), "Export failed: EIO");
}

#[test]
fn margin_summary_lists_top_bottom_then_left_right_in_every_language() {
    let custom = ExportMargins { top: 18.0, bottom: 12.34, left: 0.0, right: 100.0 };
    for lang in LANGS {
        let summary = margin_summary(lang, custom);
        // 各语言的分隔符不同,只断言四个值按「上、下、左、右」出现且保留一位小数。
        let (top, bottom, left, right) = ("18", "12.3", "0", "100");
        let positions = [top, bottom, left, right].map(|value| summary.find(value).unwrap_or_else(|| panic!("{lang}: {summary} 缺少 {value}")));
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{lang}: {summary} 顺序不对");
        assert!(summary.contains('\n'), "{lang}: {summary} 应分两行");
    }
    assert_eq!(margin_summary("en-US", margins(18.0)), "Top: 18mm, Bottom: 18mm\nLeft: 18mm, Right: 18mm");
    assert_eq!(margin_summary("zh-Hans", margins(18.0)), "上: 18mm, 下: 18mm\n左: 18mm, 右: 18mm");
    assert_eq!(margin_summary("ja-JP", margins(18.0)), "上: 18mm、下: 18mm\n左: 18mm、右: 18mm");
}

#[test]
fn margin_preset_dropdown_lists_presets_then_custom() {
    assert_eq!(margin_preset_key("standard"), "标准");
    assert_eq!(margin_preset_key("narrow"), "窄");
    assert_eq!(margin_preset_key("wide"), "宽");
    assert_eq!(margin_preset_key("none"), "无");
    assert_eq!(margin_preset_key("custom"), "标准");
    assert_eq!(margin_preset_key("whatever"), "标准");

    let expected = [
        ("zh-Hans", ["标准", "窄", "宽", "无", "自定义"]),
        ("zh-Hant", ["標準", "窄", "寬", "無", "自訂"]),
        ("en-US", ["Standard", "Narrow", "Wide", "None", "Custom"]),
        ("ja-JP", ["標準", "狭い", "幅", "なし", "カスタム"]),
    ];
    for (lang, labels) in expected {
        let items = margin_preset_labels(lang);
        let ids: Vec<&str> = items.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["standard", "narrow", "wide", "none", "custom"], "{lang}: 预设 id 顺序");
        let texts: Vec<&str> = items.iter().map(|(_, label)| label.as_str()).collect();
        assert_eq!(texts, labels, "{lang}: 预设文案");
    }
}

#[test]
fn margin_preset_index_matches_a_preset_or_falls_back_to_custom() {
    for lang in LANGS {
        for (index, (id, _)) in markleaf::export::options::MARGIN_PRESETS.iter().enumerate() {
            let preset = margin_preset(id).expect("preset");
            assert_eq!(margin_preset_index(lang, preset), index, "{lang}: {id}");
        }
        assert_eq!(margin_preset_index(lang, margins(12.5)), 4, "{lang}: 非预设边距应落到自定义");
        // 预设值附近的浮点误差不算匹配。
        let mut near = margin_preset("standard").expect("standard preset");
        near.top += 0.01;
        assert_eq!(margin_preset_index(lang, near), 4, "{lang}: 18.01 不是标准预设");
    }
}

#[test]
fn image_summary_reports_output_width_and_slice_height() {
    let options = image_options(1200, 2, 12000);
    assert_eq!(image_summary("zh-Hans", &options), "输出宽度 2400 px · 单张最高 12000 px");
    assert_eq!(image_summary("en-US", &options), "Output width 2400 px · Max height 12000 px");
    assert_eq!(image_summary("ja-JP", &options), "出力幅 2400 px · 最大高さ 12000 px");
    assert_eq!(image_summary("zh-Hant", &options), "輸出寬度 2400 px · 單張最高 12000 px");
    assert_eq!(image_summary("zh-Hans", &image_options(800, 3, 4000)), "输出宽度 2400 px · 单张最高 4000 px");
}

#[test]
fn slice_count_label_scales_document_height_then_ceils_by_max_height() {
    let options = image_options(1200, 2, 12000);
    // 文档高 5000 CSS px × 2 倍 = 10000 px,一张放得下。
    assert_eq!(slice_count_label("zh-Hans", &options, 5000.0), "共 1 张 · 宽 2400 px");
    assert_eq!(slice_count_label("en-US", &options, 5000.0), "1 images · Width 2400 px");
    assert_eq!(slice_count_label("ja-JP", &options, 5000.0), "1 枚 · 幅 2400 px");
    // 6100 × 2 = 12200 px,超过单张上限,分两张。
    assert_eq!(slice_count_label("zh-Hans", &options, 6100.0), "共 2 张 · 宽 2400 px");
    // 小数高度先向上取整再乘倍率:0.4 px 不会算成 0 张。
    assert_eq!(slice_count_label("zh-Hans", &options, 0.4), "共 1 张 · 宽 2400 px");
    assert_eq!(slice_count_label("zh-Hans", &options, 0.0), "共 1 张 · 宽 2400 px");
    // 恰好整除:12000 px 上限、6000 CSS px × 2 = 12000 → 一张。
    assert_eq!(slice_count_label("zh-Hans", &options, 6000.0), "共 1 张 · 宽 2400 px");
    // 三倍图、低上限:3000 CSS px × 3 = 9000,上限 3000 → 三张。
    assert_eq!(slice_count_label("zh-Hans", &image_options(800, 3, 3000), 3000.0), "共 3 张 · 宽 2400 px");
}

#[test]
fn page_count_label_is_translated() {
    let expected = [
        ("zh-Hans", "共 2 页"),
        ("zh-Hant", "共 2 頁"),
        ("en-US", "2 pages"),
        ("ja-JP", "全 2 ページ"),
    ];
    for (lang, text) in expected {
        assert_eq!(page_count_label(lang, 2), text);
    }
    assert_eq!(page_count_label("en-US", 0), "0 pages");
}

#[test]
fn strip_extension_removes_only_the_last_suffix() {
    assert_eq!(strip_extension(Path::new("/tmp/notes.md")), PathBuf::from("/tmp/notes"));
    assert_eq!(strip_extension(Path::new("/tmp/a.b.c")), PathBuf::from("/tmp/a.b"));
    assert_eq!(strip_extension(Path::new("/tmp/notes.v2.md")), PathBuf::from("/tmp/notes.v2"));
    // 没有扩展名、以点开头的名字、目录:原样返回。
    assert_eq!(strip_extension(Path::new("/tmp/README")), PathBuf::from("/tmp/README"));
    assert_eq!(strip_extension(Path::new("/tmp/.hidden")), PathBuf::from("/tmp/.hidden"));
    assert_eq!(strip_extension(Path::new("/tmp/dir/")), PathBuf::from("/tmp/dir"));
    assert_eq!(strip_extension(Path::new("notes.md")), PathBuf::from("notes"));
}

#[test]
fn preview_debounce_matches_the_mac_os_window() {
    assert_eq!(PREVIEW_DEBOUNCE_MS, 600);
    // 四种语言的译文占位符都会被替换完,标签里不会残留 %。
    for lang in LANGS {
        assert!(!page_count_label(lang, 7).contains('%'), "{lang}: 占位符未被替换");
        assert!(!image_summary(lang, &image_options(1200, 2, 12000)).contains('%'), "{lang}: 占位符未被替换");
        assert!(!margin_summary(lang, margins(18.0)).contains('%'), "{lang}: 占位符未被替换");
        assert!(!slice_count_label(lang, &image_options(1200, 2, 12000), 6000.0).contains('%'), "{lang}: 占位符未被替换");
    }
}
