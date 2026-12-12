use cairo::{Context, PdfSurface};
use gtk::pango::{self, Alignment, EllipsizeMode, FontDescription};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};

use super::PostprocessResult;
use crate::export::options::{ExportMargins, ExportOptions};

const PT_PER_MM: f64 = 72.0 / 25.4;
const MIN_DECORATED_MARGIN: f64 = 8.0;

#[derive(Debug, Default, Clone)]
pub struct PdfDecoration {
    title: String,
    header: Text,
    footer: Text,
    background: Option<[f64; 3]>,
}

#[derive(Debug, Clone)]
struct Text {
    template: String,
    alignment: Alignment,
}

impl Default for Text {
    fn default() -> Self {
        Self::from_preset("none", "")
    }
}

impl Text {
    fn from_preset(preset: &str, custom: &str) -> Self {
        let (template, alignment) = match preset {
            "title-left" => ("{title}", Alignment::Left),
            "page-center" => ("{page}", Alignment::Center),
            "page-right" => ("{page}", Alignment::Right),
            "page-total-center" => ("{page}/{pages}", Alignment::Center),
            "custom-center" => (custom.trim(), Alignment::Center),
            "custom-right" => (custom.trim(), Alignment::Right),
            "custom" => (custom.trim(), Alignment::Left),
            _ => ("", Alignment::Left),
        };
        Self {
            template: template.into(),
            alignment,
        }
    }

    fn resolve(&self, title: &str, page: &str, pages: &str) -> String {
        // Expand only the input template. Braces in a file's title are literal.
        let mut result = String::new();
        let mut remaining = self.template.as_str();
        while let Some(brace) = remaining.find('{') {
            result.push_str(&remaining[..brace]);
            remaining = &remaining[brace..];
            let Some(end) = remaining.find('}') else {
                break;
            };
            let token = &remaining[..=end];
            result.push_str(match token {
                "{title}" | "{document-title}" => title,
                "{page}" => page,
                "{pages}" | "{total}" => pages,
                _ => token,
            });
            remaining = &remaining[end + 1..];
        }
        result.push_str(remaining);
        result
    }
}

impl PdfDecoration {
    pub fn from_options(options: &ExportOptions, title: &str) -> Self {
        Self {
            title: title.into(),
            background: None,
            header: Text::from_preset(&options.header_preset, &options.header_custom),
            footer: Text::from_preset(&options.footer_preset, &options.footer_custom),
        }
    }

    pub(super) fn set_background(&mut self, css: &str) {
        self.background = gdk::RGBA::parse(css).ok()
            .filter(|color| color.alpha() == 1.0)
            .map(|color| [color.red().into(), color.green().into(), color.blue().into()]);
    }

    /// Reserve room only on the side carrying text, even when its margin was zero.
    pub fn margins(&self, mut margins: ExportMargins) -> ExportMargins {
        if !self.header.template.is_empty() {
            margins.top = margins.top.max(MIN_DECORATED_MARGIN);
        }
        if !self.footer.template.is_empty() {
            margins.bottom = margins.bottom.max(MIN_DECORATED_MARGIN);
        }
        margins
    }

    pub(super) fn stamp(
        &self,
        document: &mut Document,
        pages: &[ObjectId],
        margins: ExportMargins,
    ) -> PostprocessResult<()> {
        let boxes = pages
            .iter()
            .map(|&page| page_box(document, page))
            .collect::<Result<Vec<_>, _>>()?;
        // WebKit leaves the bottom margin transparent. Paint the paper behind
        // the original page, without changing the printable area or pagination.
        if let Some([r, g, b]) = self.background.filter(|rgb| *rgb != [1.0; 3]) {
            for (&page, &[x, y, right, top]) in pages.iter().zip(&boxes) {
                let fill = format!(
                    "q {r:.6} {g:.6} {b:.6} rg {x:.6} {y:.6} {:.6} {:.6} re f Q\n",
                    right - x, top - y
                );
                let id = document.add_object(Stream::new(Dictionary::new(), fill.into_bytes()));
                let mut streams = vec![Object::Reference(id)];
                streams.extend(document.get_page_contents(page).into_iter().map(Object::Reference));
                document.get_dictionary_mut(page)?.set("Contents", streams);
            }
        }
        if self.header.template.is_empty() && self.footer.template.is_empty() {
            return Ok(());
        }
        let overlay = self.render_overlay(&boxes, margins)?;
        import_overlay(document, pages, &boxes, overlay)
    }

    fn render_overlay(
        &self,
        boxes: &[[f64; 4]],
        margins: ExportMargins,
    ) -> PostprocessResult<Document> {
        let [left, bottom, right, top] = boxes[0];
        let surface = PdfSurface::for_stream(right - left, top - bottom, Vec::<u8>::new())?;
        let cr = Context::new(&surface)?;
        let layout = pangocairo::functions::create_layout(&cr);
        let mut font = FontDescription::from_string("Sans");
        font.set_absolute_size(10.0 * f64::from(pango::SCALE));
        layout.set_font_description(Some(&font));
        layout.set_single_paragraph_mode(true);
        layout.set_auto_dir(false);
        layout.set_ellipsize(EllipsizeMode::End);
        let [r, g, b] = self.background.unwrap_or([1.0; 3]);
        let linear = |c: f64| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        let luminance = 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
        let ink = if luminance < 0.18 { 1.0 } else if luminance < 0.33 { 0.0 } else { 0.20 };
        cr.set_source_rgb(ink, ink, ink);
        let pages = boxes.len().to_string();
        for (index, [left, bottom, right, top]) in boxes.iter().copied().enumerate() {
            let (width, height) = (right - left, top - bottom);
            surface.set_size(width, height)?;
            let horizontal_inset = 4.0;
            let x = (margins.left * PT_PER_MM).max(horizontal_inset);
            let end = width - (margins.right * PT_PER_MM).max(horizontal_inset);
            if end <= x {
                return Err("PDF margins leave no space for page text".into());
            }
            layout.set_width(((end - x) * f64::from(pango::SCALE)).round() as i32);
            let page = (index + 1).to_string();
            let bands = [
                (&self.header, 0.0, margins.top * PT_PER_MM),
                (&self.footer, height - margins.bottom * PT_PER_MM, height),
            ];
            for (text, start, end) in bands {
                if text.template.is_empty() {
                    continue;
                }
                let resolved = text.resolve(&self.title, &page, &pages);
                let resolved = resolved.replace(['\n', '\r', '\0'], " ");
                layout.set_text(&resolved);
                layout.set_alignment(text.alignment);
                let text_height = f64::from(layout.size().1) / f64::from(pango::SCALE);
                cr.move_to(x, start + ((end - start) - text_height).max(0.0) / 2.0);
                pangocairo::functions::show_layout(&cr, &layout);
            }
            cr.show_page()?;
        }
        drop(cr);
        let stream = surface
            .finish_output_stream()
            .map_err(|error| error.error)?;
        let bytes = stream
            .downcast::<Vec<u8>>()
            .map_err(|_| "unexpected PDF stream type")?;
        Ok(Document::load_mem(&bytes)?)
    }
}

fn page_box(document: &Document, page: ObjectId) -> PostprocessResult<[f64; 4]> {
    let values = inherited_entry(document, page, b"MediaBox")?.as_array()?;
    let [left, bottom, right, top] = values.as_slice() else {
        return Err("invalid PDF page box".into());
    };
    let points = [
        left.as_float_f64()?,
        bottom.as_float_f64()?,
        right.as_float_f64()?,
        top.as_float_f64()?,
    ];
    if !points.iter().all(|point| point.is_finite())
        || points[2] <= points[0]
        || points[3] <= points[1]
    {
        return Err("invalid PDF page dimensions".into());
    }
    Ok(points)
}

fn inherited_entry<'a>(
    doc: &'a Document,
    mut page: ObjectId,
    key: &[u8],
) -> PostprocessResult<&'a Object> {
    // WebKit and Cairo emit shallow page trees. Cap ancestry before following it.
    for _ in 0..32 {
        let node = doc.get_dictionary(page)?;
        if let Ok(value) = node.get(key) {
            return Ok(resolve(doc, value)?);
        }
        page = node.get(b"Parent")?.as_reference()?;
    }
    Err("invalid PDF page tree".into())
}

fn resolve<'a>(document: &'a Document, object: &'a Object) -> lopdf::Result<&'a Object> {
    match object {
        Object::Reference(id) => document.get_object(*id),
        _ => Ok(object),
    }
}

fn import_overlay(
    document: &mut Document,
    pages: &[ObjectId],
    boxes: &[[f64; 4]],
    mut overlay: Document,
) -> PostprocessResult<()> {
    // Form XObjects give the overlay its own font and graphics resources.
    overlay.renumber_objects_with(document.max_id + 1);
    let overlay_pages = overlay.get_pages();
    if overlay_pages.len() != pages.len() {
        return Err("PDF overlay page count did not match the document".into());
    }
    let mut forms = Vec::with_capacity(pages.len());
    for (&page, &[left, bottom, right, top]) in overlay_pages.values().zip(boxes) {
        let bbox = vec![
            0.into(),
            0.into(),
            ((right - left) as f32).into(),
            ((top - bottom) as f32).into(),
        ];
        let resources = inherited_entry(&overlay, page, b"Resources")?.clone();
        let mut form = Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => bbox, "Resources" => resources },
            overlay.get_page_content_with_limit(page, 8 * 1024 * 1024)?,
        );
        form.compress()?;
        forms.push(form);
    }
    document.max_id = overlay.max_id;
    document.objects.extend(overlay.objects);
    for ((&page, &[left, bottom, ..]), form) in pages.iter().zip(boxes).zip(forms) {
        let form = document.add_object(form);
        let mut resources = inherited_entry(document, page, b"Resources")?
            .as_dict()?
            .clone();
        let mut xobjects = match resources.get(b"XObject") {
            Ok(existing) => resolve(document, existing)?.as_dict()?.clone(),
            Err(_) => Dictionary::new(),
        };
        let mut key = "MarkLeafMarginText".to_string();
        while xobjects.has(key.as_bytes()) {
            key.push('_');
        }
        xobjects.set(key.as_str(), form);
        resources.set("XObject", xobjects);
        let start = document.add_object(Stream::new(Dictionary::new(), b"q\n".to_vec()));
        let end = document.add_object(Stream::new(
            Dictionary::new(),
            format!("Q\nq\n1 0 0 1 {left:.6} {bottom:.6} cm\n/{key} Do\nQ\n").into_bytes(),
        ));
        let mut contents = vec![start.into()];
        contents.extend(
            document
                .get_page_contents(page)
                .into_iter()
                .map(Object::Reference),
        );
        contents.push(end.into());
        let page = document.get_dictionary_mut(page)?;
        page.set("Resources", resources);
        page.set("Contents", contents);
    }
    document.prune_objects();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_expands_page_numbers_and_keeps_tokens_in_title_literal() {
        let text = Text::from_preset("custom", " {title} · {page}/{pages} · {other} ");
        assert_eq!(
            text.resolve("笔记 {page}", "2", "5"),
            "笔记 {page} · 2/5 · {other}"
        );
    }

    #[test]
    fn only_the_decorated_side_reserves_space() {
        let options = ExportOptions {
            footer_preset: "page-right".into(),
            ..Default::default()
        };
        let decoration = PdfDecoration::from_options(&options, "笔记");
        let margins = decoration.margins(crate::export::options::margin_preset("none").unwrap());
        assert_eq!(
            (margins.top, margins.bottom, margins.left, margins.right),
            (0.0, 8.0, 0.0, 0.0)
        );
    }
}
