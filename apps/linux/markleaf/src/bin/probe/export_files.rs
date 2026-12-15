use std::rc::Rc;

use gtk::prelude::*;
use lopdf::{Document, ObjectId};
use markleaf::editor::webview::build_context;
use markleaf::export::image::render_image;
use markleaf::export::options::{margin_preset, paper_size, ExportOptions, ImageFormat};
use markleaf::export::pdf::{render_pdf, PdfDecoration, PdfRequest};
use markleaf::export::render::RenderBay;

use super::{Scratch, Session};

pub fn run(session: &Rc<Session>) {
    gtk::init().expect("GTK init");
    let scratch = Scratch::new("export-files");
    let bay = Rc::new(RenderBay::new());
    let window = gtk::Window::builder()
        .default_width(800)
        .default_height(660)
        .child(bay.widget())
        .build();
    window.present();
    let context = build_context(&markleaf::app::editor_resources_root());
    let html = r#"<!doctype html><html><meta charset="utf-8"><head><style>
      body { background: rgb(32, 48, 64); color: white; }
      /* Oversized web-only spacing must not generate a fourth printed page. */
      .markleaf-document { padding-bottom: 800px; }
      .markleaf-document > :last-child { margin-bottom: 800px; }
      @media print { .next-page { break-before: page; } }
      h1, h2 { break-after: avoid; }
      </style></head><body><main class="markleaf-document">
      <h1>Repeated heading</h1><p>First page</p>
      <h2 class="next-page">Second heading</h2><p>Second page</p>
      <h1 class="next-page">Repeated heading</h1><p>Third page</p>
      </main></body></html>"#;
    let session = session.clone();
    let next_context = context.clone();
    let next_bay = bay.clone();
    render_pdf(
        &context,
        &bay,
        PdfRequest {
            html: html.into(),
            paper: paper_size("A5").unwrap(),
            landscape: true,
            margins: margin_preset("standard").unwrap(),
            out: scratch.path().join("笔记 #1.pdf"),
            print_friendly: false,
            decoration: Some(PdfDecoration::from_options(
                &ExportOptions {
                    header_preset: "custom".into(),
                    header_custom: "Header {title}".into(),
                    footer_preset: "page-total-center".into(),
                    ..Default::default()
                },
                "MarkLeaf",
            )),
        },
        Box::new(move |result| {
            let output = match result {
                Ok(output) => output,
                Err(error) => return session.fail(error),
            };
            if let Err(error) = verify_pdf(&output.out) {
                return session.fail(error.to_string());
            }
            verify_images(
                &session,
                next_context,
                next_bay,
                window,
                scratch,
                ImageFormat::Png,
            );
        }),
    );
}

fn verify_pdf(path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let pdf = Document::load(path)?;
    let pages = pdf.get_pages();
    assert_eq!(pages.len(), 3);
    if std::env::var_os("MARKLEAF_TEST_PDF_PREVIEW").is_some() {
        // Check the final stamped pages, including the middle page and total count.
        let text = std::process::Command::new("pdftotext")
            .arg(path)
            .arg("-")
            .output()?;
        assert!(text.status.success(), "{}", String::from_utf8_lossy(&text.stderr));
        let text = String::from_utf8(text.stdout)?;
        let sheets: Vec<_> = text.split_terminator('\x0c').collect();
        assert_eq!(sheets.len(), pages.len());
        for (index, sheet) in sheets.iter().enumerate() {
            let footer = format!("{}/{}", index + 1, pages.len());
            assert!(sheet.lines().any(|line| line.trim() == "Header MarkLeaf"), "{sheet:?}");
            assert!(sheet.lines().any(|line| line.trim() == footer), "{sheet:?}");
        }
        let first = markleaf::export::pdf::preview_page(path, 1)?;
        let last = markleaf::export::pdf::preview_page(path, 3)?;
        assert!(first.contains("data:image/png;base64,"));
        assert_ne!(first, last);
        assert!(markleaf::export::pdf::preview_page(path, 4).is_err());
        for page in ["1", "3"] {
            let raster = std::process::Command::new("pdftoppm")
                .args(["-singlefile", "-scale-to", "200", "-f", page, "-l", page])
                .arg(path)
                .output()?;
            assert!(raster.status.success());
            let pixels = raster.stdout.splitn(4, |b| *b == b'\n').nth(3).unwrap();
            let bottom = &pixels[pixels.len() - 3 * 300..][..3];
            assert!(bottom.iter().zip([32, 48, 64]).all(|(a, b)| a.abs_diff(b) <= 2),
                "page {page} bottom margin RGB {bottom:?}");
        }
    }
    let outline = pdf.catalog()?.get(b"Outlines")?.as_reference()?;
    let first = pdf.get_dictionary(outline)?.get(b"First")?.as_reference()?;
    let second = pdf.get_dictionary(first)?.get(b"First")?.as_reference()?;
    let third = pdf.get_dictionary(first)?.get(b"Next")?.as_reference()?;
    let target = |id: ObjectId| -> lopdf::Result<ObjectId> {
        let action = pdf.get_dictionary(id)?.get(b"A")?.as_reference()?;
        pdf.get_dictionary(action)?.get(b"D")?.as_array()?[0].as_reference()
    };
    assert_eq!(
        [target(first)?, target(second)?, target(third)?],
        [pages[&1], pages[&2], pages[&3]]
    );
    Ok(())
}

fn verify_images(
    session: &Rc<Session>,
    context: webkit::WebContext,
    bay: Rc<RenderBay>,
    window: gtk::Window,
    scratch: Scratch,
    format: ImageFormat,
) {
    let options = ExportOptions {
        format: markleaf::export::options::ExportFormat::Image,
        image_content_width: 320,
        image_scale: 1,
        image_format: format,
        ..ExportOptions::default()
    };
    let session = session.clone();
    let next_context = context.clone();
    let next_bay = bay.clone();
    let path = scratch.path().join(format!("长图.v2.{}", format.id()));
    render_image(
        &context,
        &bay,
        r#"<!doctype html><html><head><style>
          :root { --ml-max-width: 320px; }
          body { margin: 0; width: calc(var(--ml-max-width) + 112px); }
          div { height: 12500px; background: linear-gradient(red, blue); }
          </style></head><body><div></div></body></html>"#
            .into(),
        &options,
        path.clone(),
        Box::new(move |result| {
            let output = match result {
                Ok(output) => output,
                Err(error) => return session.fail(error),
            };
            expect!(session, output.path == path, "长图应保存到用户选定的路径");
            let duplicate = scratch.path().join(format!("长图.v2-01.{}", format.id()));
            expect!(session, !duplicate.exists(), "长图应该只生成一个文件");
            let pixbuf = gtk::gdk_pixbuf::Pixbuf::from_file(path).expect("读取整图");
            expect!(
                session,
                pixbuf.height() as u32 == output.height && output.height >= 12500,
                "长图应覆盖全文高度,实际 {}",
                output.height
            );
            expect!(
                session,
                output.width == 432 && pixbuf.width() == 432,
                "长图应包括两侧留白,实际宽度 {}",
                output.width
            );
            let pixels = pixbuf.read_pixel_bytes();
            let rowstride = pixbuf.rowstride() as usize;
            let top = &pixels[rowstride * 5..][..3];
            let bottom = &pixels[rowstride * (pixbuf.height() as usize - 6)..][..3];
            expect!(
                session,
                top[0] > 220 && top[2] < 35,
                "长图顶部应保留红色,实际 {top:?}"
            );
            expect!(
                session,
                bottom[2] > 220 && bottom[0] < 35,
                "长图底部应保留蓝色,实际 {bottom:?}"
            );
            println!(
                "[probe] {} {} × {}",
                format.id(),
                output.width,
                output.height
            );
            if format == ImageFormat::Png {
                verify_images(
                    &session,
                    next_context,
                    next_bay,
                    window,
                    scratch,
                    ImageFormat::Jpg,
                );
            } else {
                window.close();
                session.finish(Ok(()));
            }
        }),
    );
}
