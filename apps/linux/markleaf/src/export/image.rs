// 长图:把 format:"image" 的导出 HTML 在离屏 WebView 里按“内容宽度 × 倍率”渲染,
// 整篇快照后按高度分片,编码成 PNG 或 JPEG。
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gdk::prelude::TextureExt;
use gtk::glib;
use webkit::prelude::*;

use super::html::{HIDDEN_SCROLLBARS_CSS, IMAGE_DOCUMENT_WIDTH_CSS, inject_style};
use super::options::{ExportOptions, ImageFormat};
use super::pdf::{EDITOR_BASE_URI, Done};
use super::render::{RenderBay, when_allocated, when_page_settled};
use super::slice_heights;

pub struct ImageOutput {
    /// 写出的文件:一张为 `<base>.<ext>`,多张为 `<base>-01.<ext>`、`-02` …
    pub files: Vec<PathBuf>,
    /// 每张的宽度与整篇高度(设备像素)。
    pub width: u32,
    pub height: u32,
}

/// 在渲染位里渲染并写出长图。`base` 为不含扩展名的目标路径。
/// `bay` 必须在一个已映射的窗口里(快照要求 WebView 可见)。
pub fn render_images(
    context: &webkit::WebContext,
    bay: &Rc<RenderBay>,
    html: String,
    options: &ExportOptions,
    base: PathBuf,
    done: Done<ImageOutput>,
) {
    // 控件宽度按设备像素给足“内容宽度 × 倍率”,缩放倍率除掉窗口的设备缩放,
    // 这样在 HiDPI 屏上输出的像素尺寸也和倍率一致。
    let device_scale = f64::from(bay.widget().scale_factor()).max(1.0);
    let scale = f64::from(options.image_scale);
    let width_px = (f64::from(options.image_content_width) * scale).round() as i32;
    // 整篇页面很高,滚动条会占掉一截宽度:隐藏它,但保留滚动范围(快照按文档高度取);
    // 文档宽度由样式强制,不依赖离屏视图分到多宽。
    let html = inject_style(&inject_style(&html, HIDDEN_SCROLLBARS_CSS), IMAGE_DOCUMENT_WIDTH_CSS);
    let view = bay.spawn(context, width_px);
    let image_format = options.image_format;
    let quality = options.image_jpeg_quality as u8;
    let max_height = options.image_max_height;
    let bay = Rc::clone(bay);
    let view_for_remove = view.clone();
    let done = Rc::new(RefCell::new(Some(done)));
    let deliver = move |result: Result<ImageOutput, String>| {
        bay.release(&view_for_remove);
        if let Err(reason) = &result {
            log::warn!("[export] 长图失败:{reason}");
        }
        if let Some(done) = done.borrow_mut().take() {
            done(result);
        }
    };
    // 先等渲染位把宽度分给视图再加载;文档宽度由样式强制,不依赖视图分到多宽。
    let view_for_load = view.clone();
    let view_for_snapshot = view.clone();
    when_allocated(&view, width_px, move || {
        view_for_load.set_zoom_level(scale / device_scale);
        view_for_load.load_html(&html, Some(EDITOR_BASE_URI));
        when_page_settled(&view_for_load, None, move || {
            view_for_snapshot.snapshot(
                webkit::SnapshotRegion::FullDocument,
                webkit::SnapshotOptions::empty(),
                None::<&gtk::gio::Cancellable>,
                move |outcome| match outcome {
                    Ok(texture) => match write_slices(&texture, max_height, image_format, quality, &base) {
                        Ok(output) => deliver(Ok(output)),
                        Err(reason) => deliver(Err(format!("图像导出失败:{reason}"))),
                    },
                    Err(err) => deliver(Err(format!("图像导出失败:{}", err.message()))),
                },
            );
        });
    });
}

fn write_slices(
    texture: &gdk::Texture,
    max_height: u32,
    image_format: ImageFormat,
    quality: u8,
    base: &Path,
) -> Result<ImageOutput, String> {
    let width = texture.width().max(0) as u32;
    let height = texture.height().max(0) as u32;
    if width == 0 || height == 0 {
        return Err("无法生成图像内容".to_string());
    }
    let (bgra, premultiplied) = match texture.format() {
        gdk::MemoryFormat::R8g8b8a8 => (false, false),
        gdk::MemoryFormat::R8g8b8a8Premultiplied => (false, true),
        gdk::MemoryFormat::B8g8r8a8 => (true, false),
        gdk::MemoryFormat::B8g8r8a8Premultiplied => (true, true),
        other => return Err(format!("不支持的像素格式 {other:?}")),
    };
    let stride = texture.width().max(0) as usize * 4;
    let mut pixels = vec![0u8; stride * height as usize];
    texture.download(&mut pixels, stride);
    let rgba = to_straight_rgba(&pixels, bgra, premultiplied);
    let heights = slice_heights(height, max_height);
    let mut files = Vec::with_capacity(heights.len());
    let mut offset = 0usize;
    for (index, slice_height) in heights.iter().enumerate() {
        let rows = &rgba[offset..offset + stride * *slice_height as usize];
        let path = slice_path(base, image_format, heights.len(), index);
        match image_format {
            ImageFormat::Png => write_png(width, *slice_height, rows, stride, &path)?,
            ImageFormat::Jpg => write_jpeg(width, *slice_height, rows, quality, &path)?,
        }
        files.push(path);
        offset += stride * *slice_height as usize;
    }
    Ok(ImageOutput { files, width, height })
}

/// 第 index 张(从 0 数)的路径:只有一张时直接用 base,多张时加两位序号。
pub fn slice_path(base: &Path, image_format: ImageFormat, count: usize, index: usize) -> PathBuf {
    let stem = base.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let parent = base.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    // base 已是去掉扩展名的完整文件名,不用 with_extension(它会把“笔记.v2”的 v2 当扩展名)。
    let name = if count <= 1 { format!("{stem}.{}", image_format.id()) } else { format!("{stem}-{:02}.{}", index + 1, image_format.id()) };
    parent.join(name)
}

/// 快照像素转成直通的 RGBA:GDK 的纹理可能是 BGRA 顺序或预乘 alpha。
pub fn to_straight_rgba(src: &[u8], bgra: bool, premultiplied: bool) -> Vec<u8> {
    let mut out = src.to_vec();
    for start in (0..out.len()).step_by(4) {
        let pixel = &mut out[start..start + 4];
        if bgra {
            pixel.swap(0, 2);
        }
        if premultiplied && pixel[3] != 255 && pixel[3] != 0 {
            let alpha = f64::from(pixel[3]);
            for channel in &mut pixel[..3] {
                *channel = (f64::from(*channel) * 255.0 / alpha).round().min(255.0) as u8;
            }
        }
    }
    out
}

fn write_png(width: u32, height: u32, rgba: &[u8], stride: usize, path: &Path) -> Result<(), String> {
    let bytes = glib::Bytes::from_owned(rgba.to_vec());
    let texture = gdk::MemoryTexture::new(width as i32, height as i32, gdk::MemoryFormat::R8g8b8a8, &bytes, stride);
    texture.save_to_png(path).map_err(|err| err.to_string())
}

fn write_jpeg(width: u32, height: u32, rgba: &[u8], quality: u8, path: &Path) -> Result<(), String> {
    let mut file = std::io::BufWriter::new(std::fs::File::create(path).map_err(|err| err.to_string())?);
    let encoder = jpeg_encoder::Encoder::new(&mut file, quality);
    encoder
        .encode(rgba, width as u16, height as u16, jpeg_encoder::ColorType::Rgba)
        .map_err(|err| err.to_string())
}
