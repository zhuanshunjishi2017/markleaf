// 导出选项与内核载荷(对齐 macOS ExportOptions / Android ExportController):格式、纸张、
// 边距、页眉页脚预设、长图参数,以及它们到内核 `exportDocument` 载荷的映射。
use std::ops::RangeInclusive;
use std::path::PathBuf;

use serde_json::json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Pdf,
    Html,
    Image,
}

impl ExportFormat {
    /// 内核与设置文件里使用的格式 id;未知值按 PDF 处理(对齐 macOS)。
    pub fn id(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Html => "html",
            Self::Image => "image",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id.to_ascii_lowercase().as_str() {
            "html" => Self::Html,
            "image" => Self::Image,
            _ => Self::Pdf,
        }
    }
}

pub struct PaperSize {
    pub id: &'static str,
    pub width_mm: f64,
    pub height_mm: f64,
}

/// 纸张尺寸(对齐 macOS PaperSize;顺序即下拉顺序)。
pub const PAPER_SIZES: [PaperSize; 7] = [
    PaperSize { id: "A4", width_mm: 210.0, height_mm: 297.0 },
    PaperSize { id: "A3", width_mm: 297.0, height_mm: 420.0 },
    PaperSize { id: "A5", width_mm: 148.0, height_mm: 210.0 },
    PaperSize { id: "Letter", width_mm: 215.9, height_mm: 279.4 },
    PaperSize { id: "Legal", width_mm: 215.9, height_mm: 355.6 },
    PaperSize { id: "B4", width_mm: 250.0, height_mm: 353.0 },
    PaperSize { id: "B5", width_mm: 176.0, height_mm: 250.0 },
];

/// 按 id 查纸张(不分大小写);找不到时回退 A4。
pub fn paper_size(id: &str) -> Option<&'static PaperSize> {
    PAPER_SIZES.iter().find(|paper| paper.id.eq_ignore_ascii_case(id))
}

pub fn normalize_paper_size(id: &str) -> String {
    paper_size(id).map(|paper| paper.id.to_string()).unwrap_or_else(|| "A4".to_string())
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExportMargins {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

pub const MARGIN_RANGE_MM: RangeInclusive<f64> = 0.0..=100.0;

/// 边距预设(mm;对齐 macOS 标准 / 窄 / 宽 / 无)。
pub const MARGIN_PRESETS: [(&str, ExportMargins); 4] = [
    (
        "standard",
        ExportMargins { top: 18.0, bottom: 18.0, left: 15.0, right: 15.0 },
    ),
    ("narrow", ExportMargins { top: 10.0, bottom: 10.0, left: 10.0, right: 10.0 }),
    ("wide", ExportMargins { top: 25.0, bottom: 25.0, left: 20.0, right: 20.0 }),
    ("none", ExportMargins { top: 0.0, bottom: 0.0, left: 0.0, right: 0.0 }),
];

pub const CUSTOM_MARGINS: &str = "custom";

pub fn margin_preset(id: &str) -> Option<ExportMargins> {
    MARGIN_PRESETS.iter().find(|(preset, _)| *preset == id).map(|(_, margins)| *margins)
}

impl ExportMargins {
    pub fn is_valid(self) -> bool {
        [self.top, self.bottom, self.left, self.right]
            .iter()
            .all(|value| value.is_finite() && MARGIN_RANGE_MM.contains(value))
    }

    /// 与某个预设四边完全相等时返回该预设 id,否则为「自定义」。
    pub fn preset_id(self) -> &'static str {
        MARGIN_PRESETS
            .iter()
            .find(|(_, margins)| *margins == self)
            .map(|(id, _)| *id)
            .unwrap_or(CUSTOM_MARGINS)
    }
}

/// PDF 页眉/页脚预设 id(与 macOS 设置文件保持一致,只用于读写设置:WebKitGTK 打印做不出
/// 页眉页脚与页码,Linux 的导出窗口不提供这两项,载荷里也不下发)。
pub const HEADER_FOOTER_PRESET_IDS: [&str; 6] =
    ["none", "title-left", "page-center", "page-right", "page-total-center", "custom"];

pub fn normalize_header_footer_preset(id: &str) -> String {
    HEADER_FOOTER_PRESET_IDS
        .iter()
        .find(|preset| **preset == id)
        .map(|preset| (*preset).to_string())
        .unwrap_or_else(|| "none".to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpg,
}

impl ImageFormat {
    pub fn id(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpg => "jpg",
        }
    }

    pub fn from_id(id: &str) -> Self {
        if id.eq_ignore_ascii_case("jpg") { Self::Jpg } else { Self::Png }
    }
}

/// 长图参数范围(对齐 macOS ImageExportPolicy)。
pub const IMAGE_CONTENT_WIDTH_RANGE: RangeInclusive<u32> = 320..=4000;
pub const IMAGE_MAX_HEIGHT_RANGE: RangeInclusive<u32> = 1000..=30000;
pub const IMAGE_SCALES: [u32; 4] = [1, 2, 3, 4];
pub const IMAGE_JPEG_QUALITY_RANGE: RangeInclusive<u32> = 1..=100;
pub const IMAGE_DEFAULT_MAX_HEIGHT: u32 = 12000;
pub const IMAGE_DEFAULT_CONTENT_WIDTH: u32 = 1200;
pub const IMAGE_DEFAULT_SCALE: u32 = 2;
pub const IMAGE_DEFAULT_JPEG_QUALITY: u32 = 90;

#[derive(Debug, Clone, PartialEq)]
pub struct ExportOptions {
    pub format: ExportFormat,
    pub paper_size: String,
    pub landscape: bool,
    pub margins: ExportMargins,
    /// 排版样式 id。
    pub style: String,
    /// 配色主题 id;空表示沿用编辑器当前主题。
    pub color_theme: String,
    pub html_header: String,
    pub html_footer: String,
    pub header_preset: String,
    pub footer_preset: String,
    pub header_custom: String,
    pub footer_custom: String,
    pub keep_tables_together: bool,
    pub keep_headings_with_next_block: bool,
    pub image_max_height: u32,
    pub image_content_width: u32,
    pub image_scale: u32,
    pub image_format: ImageFormat,
    pub image_jpeg_quality: u32,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: ExportFormat::Pdf,
            paper_size: "A4".into(),
            landscape: false,
            margins: margin_preset("standard").expect("standard preset"),
            style: "serif".into(),
            color_theme: String::new(),
            html_header: String::new(),
            html_footer: String::new(),
            header_preset: "none".into(),
            footer_preset: "none".into(),
            header_custom: String::new(),
            footer_custom: String::new(),
            keep_tables_together: true,
            keep_headings_with_next_block: true,
            image_max_height: IMAGE_DEFAULT_MAX_HEIGHT,
            image_content_width: IMAGE_DEFAULT_CONTENT_WIDTH,
            image_scale: IMAGE_DEFAULT_SCALE,
            image_format: ImageFormat::Png,
            image_jpeg_quality: IMAGE_DEFAULT_JPEG_QUALITY,
        }
    }
}

impl ExportOptions {
    pub fn image_is_valid(&self) -> bool {
        IMAGE_CONTENT_WIDTH_RANGE.contains(&self.image_content_width)
            && IMAGE_MAX_HEIGHT_RANGE.contains(&self.image_max_height)
            && IMAGE_SCALES.contains(&self.image_scale)
            && IMAGE_JPEG_QUALITY_RANGE.contains(&self.image_jpeg_quality)
    }

    /// 长图输出宽度(px)= 内容宽度 × 倍率。
    pub fn image_output_width(&self) -> u32 {
        self.image_content_width * self.image_scale
    }

    /// 当前主题 id 为空时回退到编辑器主题(对齐 ExportThemeSelectionPolicy:
    /// 编辑器当前主题可用则用它,否则用保存的主题)。
    pub fn resolve_color_theme<'a>(&'a self, current_theme: Option<&'a str>) -> &'a str {
        if self.color_theme.is_empty() { current_theme.unwrap_or("") } else { &self.color_theme }
    }

}

/// 可视化排版参数:macOS 取自偏好设置;Linux 没有对应设置,沿用固定值,
/// 仅中日韩自动间距跟随设置。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Typography {
    pub font_size: f64,
    pub line_height: f64,
    pub max_width: u32,
    pub visual_cjk_auto_spacing: bool,
}

pub fn default_typography(visual_cjk_auto_spacing: bool) -> Typography {
    Typography { font_size: 16.0, line_height: 1.75, max_width: 820, visual_cjk_auto_spacing }
}

/// 内核 `exportDocument` 命令的载荷(JSON 字符串,原样放进 command.text)。
///
/// Linux 的 PDF 不下发页眉页脚:WebKitGTK 打印既不重复固定定位元素,也不支持
/// `@page` 边距框,页眉/页脚/页码在打印环节做不出来(导出窗口里这两项对 PDF 隐藏)。
pub fn export_request_payload(
    options: &ExportOptions,
    typography: &Typography,
    color_scheme_css: &str,
    title: &str,
) -> String {
    let is_pdf = options.format == ExportFormat::Pdf;
    let is_html = options.format == ExportFormat::Html;
    let is_image = options.format == ExportFormat::Image;
    // 页眉页脚只有 HTML 导出有:PDF 在 Linux 上做不出来,长图不带。
    let (header, footer) =
        if is_html { (options.html_header.clone(), options.html_footer.clone()) } else { (String::new(), String::new()) };
    json!({
        "format": options.format.id(),
        "style": options.style,
        "header": header,
        "footer": footer,
        "fontSize": typography.font_size,
        "lineHeight": typography.line_height,
        "maxWidth": if is_image { options.image_content_width } else { typography.max_width },
        "visualCjkAutoSpacing": typography.visual_cjk_auto_spacing,
        "colorSchemeCss": color_scheme_css,
        "title": title,
        "keepTablesTogether": is_pdf && options.keep_tables_together,
        "keepHeadingsWithNextBlock": is_pdf && options.keep_headings_with_next_block,
    })
    .to_string()
}

/// 保存面板的默认文件名:<文档显示名>.<扩展名>;显示名为空时用 document。
pub fn default_file_name(document_name: &str, format: ExportFormat, image_format: ImageFormat) -> String {
    let stem = document_name.trim();
    let stem = if stem.is_empty() { "document" } else { stem };
    format!("{stem}.{}", file_extension(format, image_format))
}

pub fn file_extension(format: ExportFormat, image_format: ImageFormat) -> &'static str {
    match format {
        ExportFormat::Pdf => "pdf",
        ExportFormat::Html => "html",
        ExportFormat::Image => image_format.id(),
    }
}

/// 用户在保存面板里省略或写错扩展名时补上(大小写不敏感地比较)。
pub fn ensure_extension(path: PathBuf, format: ExportFormat, image_format: ImageFormat) -> PathBuf {
    let extension = file_extension(format, image_format);
    let current = path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase);
    if current.as_deref() == Some(extension) {
        return path;
    }
    let mut name = path.file_name().map(|name| name.to_os_string()).unwrap_or_default();
    name.push(".");
    name.push(extension);
    path.with_file_name(name)
}
