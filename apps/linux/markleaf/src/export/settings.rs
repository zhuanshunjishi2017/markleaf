// 导出设置的持久化(对齐 macOS PersistedExportSettings):settings.json 的 export 段。
// 缺字段与旧文件按默认值补齐,非法值加载时规范化。
use serde::{Deserialize, Serialize};

use super::options::{
    ExportFormat, ExportMargins, ExportOptions, ImageFormat, IMAGE_CONTENT_WIDTH_RANGE,
    IMAGE_DEFAULT_CONTENT_WIDTH, IMAGE_DEFAULT_JPEG_QUALITY, IMAGE_DEFAULT_MAX_HEIGHT,
    IMAGE_DEFAULT_SCALE, IMAGE_JPEG_QUALITY_RANGE, IMAGE_MAX_HEIGHT_RANGE, IMAGE_SCALES,
    MARGIN_RANGE_MM, normalize_header_footer_preset, normalize_paper_size,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ExportSettings {
    /// pdf / html / image。
    pub format: String,
    pub paper_size: String,
    pub landscape: bool,
    pub margin_top: f64,
    pub margin_bottom: f64,
    pub margin_left: f64,
    pub margin_right: f64,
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
    pub image_format: String,
    pub image_jpeg_quality: u32,
}

impl Default for ExportSettings {
    fn default() -> Self {
        let options = ExportOptions::default();
        Self::from(&options)
    }
}

impl ExportSettings {
    fn from(options: &ExportOptions) -> Self {
        Self {
            format: options.format.id().to_string(),
            paper_size: options.paper_size.clone(),
            landscape: options.landscape,
            margin_top: options.margins.top,
            margin_bottom: options.margins.bottom,
            margin_left: options.margins.left,
            margin_right: options.margins.right,
            style: options.style.clone(),
            color_theme: options.color_theme.clone(),
            html_header: options.html_header.clone(),
            html_footer: options.html_footer.clone(),
            header_preset: options.header_preset.clone(),
            footer_preset: options.footer_preset.clone(),
            header_custom: options.header_custom.clone(),
            footer_custom: options.footer_custom.clone(),
            keep_tables_together: options.keep_tables_together,
            keep_headings_with_next_block: options.keep_headings_with_next_block,
            image_max_height: options.image_max_height,
            image_content_width: options.image_content_width,
            image_scale: options.image_scale,
            image_format: options.image_format.id().to_string(),
            image_jpeg_quality: options.image_jpeg_quality,
        }
    }

    /// 把非法值拉回合法范围(对齐 macOS normalize):未知格式按 PDF,未知纸张按 A4,
    /// 边距越界回默认值,长图参数夹到范围内。
    pub fn normalize(&mut self) {
        self.format = ExportFormat::from_id(&self.format).id().to_string();
        self.paper_size = normalize_paper_size(&self.paper_size);
        for (value, default) in [
            (&mut self.margin_top, 18.0),
            (&mut self.margin_bottom, 18.0),
            (&mut self.margin_left, 15.0),
            (&mut self.margin_right, 15.0),
        ] {
            if !value.is_finite() || !MARGIN_RANGE_MM.contains(value) {
                *value = default;
            }
        }
        if self.style.trim().is_empty() {
            self.style = "serif".to_string();
        }
        self.header_preset = normalize_header_footer_preset(&self.header_preset);
        self.footer_preset = normalize_header_footer_preset(&self.footer_preset);
        self.image_max_height =
            clamp_or(self.image_max_height, &IMAGE_MAX_HEIGHT_RANGE, IMAGE_DEFAULT_MAX_HEIGHT);
        self.image_content_width =
            clamp_or(self.image_content_width, &IMAGE_CONTENT_WIDTH_RANGE, IMAGE_DEFAULT_CONTENT_WIDTH);
        self.image_scale =
            if IMAGE_SCALES.contains(&self.image_scale) { self.image_scale } else { IMAGE_DEFAULT_SCALE };
        self.image_format = ImageFormat::from_id(&self.image_format).id().to_string();
        self.image_jpeg_quality =
            clamp_or(self.image_jpeg_quality, &IMAGE_JPEG_QUALITY_RANGE, IMAGE_DEFAULT_JPEG_QUALITY);
    }

    pub fn margins(&self) -> ExportMargins {
        ExportMargins {
            top: self.margin_top,
            bottom: self.margin_bottom,
            left: self.margin_left,
            right: self.margin_right,
        }
    }

    pub fn to_options(&self) -> ExportOptions {
        ExportOptions {
            format: ExportFormat::from_id(&self.format),
            paper_size: self.paper_size.clone(),
            landscape: self.landscape,
            margins: self.margins(),
            style: self.style.clone(),
            color_theme: self.color_theme.clone(),
            html_header: self.html_header.clone(),
            html_footer: self.html_footer.clone(),
            header_preset: self.header_preset.clone(),
            footer_preset: self.footer_preset.clone(),
            header_custom: self.header_custom.clone(),
            footer_custom: self.footer_custom.clone(),
            keep_tables_together: self.keep_tables_together,
            keep_headings_with_next_block: self.keep_headings_with_next_block,
            image_max_height: self.image_max_height,
            image_content_width: self.image_content_width,
            image_scale: self.image_scale,
            image_format: ImageFormat::from_id(&self.image_format),
            image_jpeg_quality: self.image_jpeg_quality,
        }
    }

    /// 确认导出后记下这次的选项(对齐 macOS persist):HTML 页眉页脚只在导出 HTML 时
    /// 更新,PDF/长图下保留上次的值;自定义页眉页脚文本总是更新。
    pub fn update_from_options(&mut self, options: &ExportOptions) {
        let mut next = Self::from(options);
        if options.format != ExportFormat::Html {
            next.html_header = std::mem::take(&mut self.html_header);
            next.html_footer = std::mem::take(&mut self.html_footer);
        }
        *self = next;
    }
}

fn clamp_or(value: u32, range: &std::ops::RangeInclusive<u32>, default: u32) -> u32 {
    if range.contains(&value) { value } else { default }
}
