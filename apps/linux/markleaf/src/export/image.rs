// 长图:把导出 HTML 按“内容宽度 × 倍率”渲染为整篇快照,按内容切分 PNG 或 JPEG。
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gdk::prelude::TextureExt;
use webkit::prelude::*;

use super::html::{HIDDEN_SCROLLBARS_CSS, IMAGE_DOCUMENT_WIDTH_CSS, inject_style};
use super::options::{ExportOptions, ImageFormat};
use super::pdf::{EDITOR_BASE_URI, Done};
use super::render::{RenderBay, when_page_settled};

pub const DEFAULT_MAX_HEIGHT: u32 = 12000;

pub struct ImageOutput {
    pub path: PathBuf,
    /// 输出宽度与整篇高度(设备像素)。
    pub width: u32,
    pub height: u32,
}

/// 在渲染位里渲染并写入单张或编号分片。
/// `bay` 必须在一个已映射的窗口里(快照要求 WebView 可见)。
pub fn render_image(
    context: &webkit::WebContext,
    bay: &Rc<RenderBay>,
    html: String,
    options: &ExportOptions,
    path: PathBuf,
    done: Done<Vec<PathBuf>>,
) {
    let format = options.image_format;
    let quality = options.image_jpeg_quality as u8;
    let settings = options.clone();
    snapshot_image(context, bay, html, options, (f64::from(options.image_scale), DEFAULT_MAX_HEIGHT), Box::new(move |result| {
        done(result.and_then(|(texture, pages)| {
            if pages.len() == 1 {
                write_image(&texture, format, quality, &path)?;
                return Ok(vec![path]);
            }
            // Only the selected filename was approved for replacement.
            write_chunks(texture, pages, &path, &settings, false, |target| {
                tempfile::NamedTempFile::new_in(target.parent().ok_or("invalid output")?)
                    .map(|f| f.into_temp_path()).map_err(|e| e.to_string())
            })
        }).map_err(|reason| crate::l10n::tf("图像导出失败：%@", &[&reason])));
    }));
}

type Pages = Vec<[u32; 4]>;
type Snapshot = (gdk::Texture, Pages);

pub(super) fn snapshot_image(
    context: &webkit::WebContext,
    bay: &Rc<RenderBay>,
    html: String,
    options: &ExportOptions,
    (scale, limit): (f64, u32),
    done: Done<Snapshot>,
) {
    // 控件宽度按设备像素预留完整的图片宽度,缩放倍率除掉窗口的设备缩放,
    // 这样在 HiDPI 屏上输出的像素尺寸也和倍率一致。
    let device_scale = f64::from(bay.widget().scale_factor()).max(1.0);
    let width_px = (f64::from(options.image_content_width + 112) * scale).ceil() as i32;
    // 整篇页面很高,滚动条会占掉一截宽度:隐藏它,但保留滚动范围(快照按文档高度取);
    // 文档宽度由样式强制,不依赖离屏视图分到多宽。
    let html = inject_style(&inject_style(&html, HIDDEN_SCROLLBARS_CSS), IMAGE_DOCUMENT_WIDTH_CSS);
    let view = bay.spawn(context, width_px);
    let bay = Rc::clone(bay);
    let view_for_remove = view.clone();
    let done = Rc::new(RefCell::new(Some(done)));
    let deliver = move |result: Result<Snapshot, String>| {
        bay.release(&view_for_remove);
        if let Err(reason) = &result {
            log::warn!("[export] 长图失败:{reason}");
        }
        if let Some(done) = done.borrow_mut().take() {
            done(result);
        }
    };
    // 不等渲染位把宽度分给视图:文档宽度由样式强制,不依赖视图分到多宽。
    view.set_zoom_level(scale / device_scale);
    view.load_html(&html, Some(EDITOR_BASE_URI));
    let view_for_snapshot = view.clone();
    when_page_settled(&view, None, move || {
        let planner = view_for_snapshot.clone();
        view_for_snapshot.snapshot(
            webkit::SnapshotRegion::FullDocument,
            webkit::SnapshotOptions::empty(),
            None::<&gtk::gio::Cancellable>,
            move |outcome| match outcome {
                Ok(texture) => {
                    let height = texture.height();
                    planner.evaluate_javascript(
                        &format!("window.__markleafImagePages({height},{scale},{limit})"),
                        None, None, None::<&gtk::gio::Cancellable>, move |value| {
                            let pages = match value {
                                Ok(value) => value.to_json(0).and_then(|json| serde_json::from_str::<Pages>(&json).ok()),
                                Err(error) => return deliver(Err(error.to_string())),
                            };
                            let valid = pages.filter(|pages| {
                                let mut cursor = 0u64;
                                for &[y, size, top, bottom] in pages {
                                    if u64::from(y) != cursor || size == 0 ||
                                        u64::from(size) + u64::from(top) + u64::from(bottom) > u64::from(limit) {
                                        return false;
                                    }
                                    cursor += u64::from(size);
                                }
                                cursor == height as u64 && !pages.is_empty()
                            });
                            deliver(valid.map(|pages| (texture, pages)).ok_or_else(|| "Invalid image page layout".into()));
                        },
                    );
                }
                Err(err) => deliver(Err(crate::l10n::tf("图像导出失败：%@", &[&err.message()]))),
            },
        );
    });
}

pub(super) fn write_image(
    texture: &gdk::Texture,
    image_format: ImageFormat,
    quality: u8,
    path: &Path,
) -> Result<ImageOutput, String> {
    let width = texture.width().max(0) as u32;
    let height = texture.height().max(0) as u32;
    if width == 0 || height == 0 {
        return Err(crate::l10n::t("无法生成图像内容"));
    }
    if image_format == ImageFormat::Jpg && (width > u16::MAX.into() || height > u16::MAX.into()) {
        return Err(crate::l10n::t("图像超出 JPEG 尺寸上限，请降低输出倍率或改用 PNG。"));
    }

    let directory = path.parent().filter(|directory| !directory.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(directory).map_err(|error| error.to_string())?;
    match image_format {
        ImageFormat::Png => texture.save_to_png(temporary.path()).map_err(|error| error.to_string())?,
        ImageFormat::Jpg => {
            let (bgra, premultiplied) = match texture.format() {
                gdk::MemoryFormat::R8g8b8a8 => (false, false),
                gdk::MemoryFormat::R8g8b8a8Premultiplied => (false, true),
                gdk::MemoryFormat::B8g8r8a8 => (true, false),
                gdk::MemoryFormat::B8g8r8a8Premultiplied => (true, true),
                other => return Err(format!("{}: {other:?}", crate::l10n::t("不支持的像素格式"))),
            };
            let stride = width as usize * 4;
            let bytes = stride.checked_mul(height as usize).ok_or_else(|| crate::l10n::t("无法生成图像内容"))?;
            let mut pixels = Vec::new();
            pixels.try_reserve_exact(bytes).map_err(|error| error.to_string())?;
            pixels.resize(bytes, 0);
            texture.download(&mut pixels, stride);
            to_straight_rgba(&mut pixels, bgra, premultiplied);
            let encoder = jpeg_encoder::Encoder::new(temporary.as_file_mut(), quality);
            encoder.encode(&pixels, width as u16, height as u16, jpeg_encoder::ColorType::Rgba)
                .map_err(|error| error.to_string())?;
        }
    }
    temporary.persist(path).map_err(|error| error.to_string())?;
    Ok(ImageOutput { path: path.to_owned(), width, height })
}

/// 快照像素转成直通的 RGBA:GDK 的纹理可能是 BGRA 顺序或预乘 alpha。
fn to_straight_rgba(pixels: &mut [u8], bgra: bool, premultiplied: bool) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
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
}

pub(super) fn write_chunks(
    texture: gdk::Texture, pages: Pages, output: &Path, options: &ExportOptions, overwrite: bool,
    stage: impl Fn(&Path) -> Result<tempfile::TempPath, String>,
) -> Result<Vec<PathBuf>, String> {
    use gdk::prelude::*;
    let width = texture.width();
    let height = texture.height() as u32;
    let stride = width as usize * 4;
    let mut pixels = Vec::new();
    let size = stride
        .checked_mul(height as usize)
        .ok_or("image too large")?;
    pixels.try_reserve_exact(size).map_err(|e| e.to_string())?;
    pixels.resize(size, 0u8);
    texture.download(&mut pixels, stride);
    drop(texture);
    let stem = output.file_stem().ok_or("missing filename")?.to_string_lossy();
    let mut staged = Vec::new();
    for (i, [y, size, top, bottom]) in pages.into_iter().enumerate() {
        let path = output.with_file_name(format!(
            "{stem}-{:02}.{}",
            i + 1,
            options.image_format.id()
        ));
        if !overwrite && path.try_exists().map_err(|e| e.to_string())? {
            return Err(format!("refusing to replace {}", path.display()));
        }
        let tmp = stage(&path)?;
        let mut chunk = pixels[..4].repeat(width as usize * (size + top + bottom) as usize);
        let start = top as usize * stride;
        let length = size as usize * stride;
        let offset = y as usize * stride;
        chunk[start..start + length].copy_from_slice(&pixels[offset..offset + length]);
        let part = gdk::MemoryTexture::new(
            width,
            (chunk.len() / stride) as i32,
            gdk::MemoryFormat::B8g8r8a8Premultiplied,
            &gtk::glib::Bytes::from_owned(chunk),
            stride,
        );
        write_image(
            part.upcast_ref(),
            options.image_format,
            options.image_jpeg_quality as u8,
            &tmp,
        )?;
        staged.push((path, tmp));
    }
    staged
        .into_iter()
        .map(|(path, tmp)| {
            super::cli::publish(tmp, &path, overwrite)?;
            Ok(path)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::to_straight_rgba;

    #[test]
    fn straight_rgba_swaps_bgra_and_unpremultiplies() {
        let mut bgra = [0, 0, 128, 128];
        to_straight_rgba(&mut bgra, true, true);
        assert_eq!(bgra, [255, 0, 0, 128]);
        let mut rgba = [10, 20, 30, 255];
        to_straight_rgba(&mut rgba, false, false);
        assert_eq!(rgba, [10, 20, 30, 255]);
        let mut transparent = [0, 0, 0, 0];
        to_straight_rgba(&mut transparent, true, true);
        assert_eq!(transparent, [0, 0, 0, 0]);
    }
}
