// PDF:把导出 HTML 用 WebKitGTK 的打印管线非交互输出成 PDF(纸张 / 方向 / 边距经
// GtkPageSetup 交给打印阶段),以及带打印对话框的系统打印。
use std::cell::RefCell;
use std::os::raw::c_char;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gtk::{gio, glib};
use gtk::prelude::*;
use webkit::prelude::*;

use super::html::{PRINT_BACKGROUNDS_CSS, PRINT_FRIENDLY_CSS, count_pdf_pages, inject_style};
use super::options::{ExportMargins, PaperSize};
use super::render::{RenderBay, when_page_settled};

mod decoration;
mod outline;

pub use decoration::PdfDecoration;

type PostprocessResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// 导出 HTML 的 base URI:KaTeX 字体等相对资源走编辑器同一套 scheme handler。
pub const EDITOR_BASE_URI: &str = "markleaf://editor/";

/// 管线结束时的回调(主线程),Err 为给用户看的失败原因。
pub type Done<T> = Box<dyn FnOnce(Result<T, String>) + 'static>;

pub struct PdfRequest {
    pub html: String,
    pub paper: &'static PaperSize,
    pub landscape: bool,
    pub margins: ExportMargins,
    pub out: PathBuf,
    /// 打印友好:不论主题强制白底深字。
    pub print_friendly: bool,
    /// Export jobs use a private intermediate PDF. Previews use the same decoration as exports.
    pub decoration: Option<PdfDecoration>,
}

pub struct PdfOutput {
    pub out: PathBuf,
    pub pages: usize,
}

extern "C" {
    fn g_dcgettext(domain: *const c_char, msgid: *const c_char, category: i32) -> *mut c_char;
}

/// GTK 自带的“打印到文件”打印机名随界面语言变化(zh_CN 下是“打印到文件”):
/// 先用 GTK 翻译域里的本地化名字,找不到打印机时再用英文名重试。
fn file_printer_candidates() -> Vec<String> {
    let localized = unsafe {
        std::ffi::CStr::from_ptr(g_dcgettext(c"gtk40".as_ptr(), c"Print to File".as_ptr(), 5))
            .to_string_lossy()
            .into_owned()
    };
    let mut candidates = vec![localized, "Print to File".to_string()];
    candidates.dedup();
    candidates
}

fn page_setup(paper: &'static PaperSize, landscape: bool, margins: ExportMargins) -> gtk::PageSetup {
    let size = gtk::PaperSize::new_custom(paper.id, paper.id, paper.width_mm, paper.height_mm, gtk::Unit::Mm);
    let setup = gtk::PageSetup::new();
    setup.set_paper_size(&size);
    setup.set_orientation(if landscape { gtk::PageOrientation::Landscape } else { gtk::PageOrientation::Portrait });
    setup.set_top_margin(margins.top, gtk::Unit::Mm);
    setup.set_bottom_margin(margins.bottom, gtk::Unit::Mm);
    setup.set_left_margin(margins.left, gtk::Unit::Mm);
    setup.set_right_margin(margins.right, gtk::Unit::Mm);
    setup
}

/// 可打印宽度对应的 CSS 像素(96 dpi):离屏 WebView 按它定宽,排版与打印结果一致。
fn content_width_px(paper: &'static PaperSize, landscape: bool, margins: ExportMargins) -> i32 {
    let width_mm = if landscape { paper.height_mm } else { paper.width_mm } - margins.left - margins.right;
    (width_mm * 96.0 / 25.4).round() as i32
}

struct Job {
    bay: Rc<RenderBay>,
    view: webkit::WebView,
    out: PathBuf,
    raw_path: PathBuf,
    out_uri: String,
    temporary: Option<tempfile::TempDir>,
    decoration: Option<PdfDecoration>,
    margins: ExportMargins,
    headings: Vec<outline::Heading>,
    setup: gtk::PageSetup,
    candidates: Vec<String>,
    attempt: usize,
    finished: bool,
    postprocessing: bool,
    done: Option<Done<PdfOutput>>,
}

/// 在渲染位里加载导出 HTML,页面就绪后打印到 `request.out`。
/// `bay` 必须在一个已映射的窗口里(打印要求 WebView 可见)。
pub fn render_pdf(context: &webkit::WebContext, bay: &Rc<RenderBay>, request: PdfRequest, done: Done<PdfOutput>) {
    let mut html = inject_style(&request.html, PRINT_BACKGROUNDS_CSS);
    if request.print_friendly {
        html = inject_style(&html, PRINT_FRIENDLY_CSS);
    }
    let temporary = if request.decoration.is_some() {
        match tempfile::tempdir() {
            Ok(dir) => Some(dir),
            Err(error) => {
                done(Err(export_error(&error.to_string())));
                return;
            }
        }
    } else {
        None
    };
    let raw_path = temporary.as_ref().map_or_else(|| request.out.clone(), |dir| dir.path().join("print.pdf"));
    let margins = request.decoration.as_ref().map_or(request.margins, |d| d.margins(request.margins));
    let view = bay.spawn(context, content_width_px(request.paper, request.landscape, margins));
    let job = Rc::new(RefCell::new(Job {
        bay: Rc::clone(bay),
        view: view.clone(),
        out_uri: gio::File::for_path(&raw_path).uri().to_string(),
        raw_path,
        out: request.out,
        temporary,
        decoration: request.decoration,
        margins,
        headings: Vec::new(),
        setup: page_setup(request.paper, request.landscape, margins),
        candidates: file_printer_candidates(),
        attempt: 0,
        finished: false,
        postprocessing: false,
        done: Some(done),
    }));
    let weak = Rc::downgrade(&job);
    glib::timeout_add_local_once(Duration::from_secs(60), move || {
        if let Some(job) = weak.upgrade() {
            let pending = {
                let state = job.borrow();
                !state.finished && !state.postprocessing
            };
            if pending {
                finish(&job, Err(crate::l10n::t("PDF 导出超时")));
            }
        }
    });
    view.load_html(&html, Some(EDITOR_BASE_URI));
    when_page_settled(&view, None, move || prepare_print(&job));
}

fn prepare_print(job: &Rc<RefCell<Job>>) {
    let view = job.borrow().view.clone();
    if job.borrow().decoration.is_none() {
        start_print(job);
        return;
    }
    let job = job.clone();
    view.evaluate_javascript(
        outline::MARK_HEADINGS, None, None, None::<&gio::Cancellable>,
        move |result| {
            let headings = result
                .map_err(|error| error.to_string())
                .and_then(|value| {
                    let json = value.to_json(0).ok_or("could not read PDF headings")?;
                    serde_json::from_str::<(Vec<outline::Heading>, String)>(json.as_str()).map_err(|error| error.to_string())
                });
            match headings {
                Ok((headings, color)) => {
                    let mut state = job.borrow_mut();
                    state.headings = headings;
                    if let Some(decoration) = &mut state.decoration {
                        decoration.set_background(&color);
                    }
                    drop(state);
                    start_print(&job);
                }
                Err(error) => finish(&job, Err(export_error(&error))),
            }
        },
    );
}

fn start_print(job: &Rc<RefCell<Job>>) {
    let (attempt, operation) = {
        let mut state = job.borrow_mut();
        if state.finished {
            return;
        }
        let Some(printer) = state.candidates.get(state.attempt) else {
            drop(state);
            finish(job, Err(crate::l10n::t("无法导出 PDF：找不到可用的 PDF 打印机")));
            return;
        };
        let settings = gtk::PrintSettings::new();
        settings.set_printer(printer);
        settings.set("output-uri", Some(&state.out_uri));
        settings.set("output-file-format", Some("pdf"));
        let operation = webkit::PrintOperation::new(&state.view);
        operation.set_print_settings(&settings);
        operation.set_page_setup(&state.setup);
        state.attempt += 1;
        (state.attempt, operation)
    };
    let for_failed = job.clone();
    operation.connect_failed(move |_, error| {
        let retry = {
            let state = for_failed.borrow();
            !state.finished && state.attempt < state.candidates.len()
        };
        if retry {
            start_print(&for_failed);
        } else {
            finish(&for_failed, Err(export_error(error.message())));
        }
    });
    let printed = job.clone();
    operation.connect_finished(move |_| {
        let state = printed.borrow();
        if state.finished || state.attempt != attempt {
            return;
        }
        drop(state);
        handle_printed(&printed);
    });
    operation.print();
}

fn handle_printed(job: &Rc<RefCell<Job>>) {
    let mut state = job.borrow_mut();
    let raw_path = state.raw_path.clone();
    let out = state.out.clone();
    let Some(decoration) = state.decoration.take() else {
        drop(state);
        match std::fs::read(&raw_path) {
            Ok(bytes) if !bytes.is_empty() => finish(job, Ok(PdfOutput { out, pages: count_pdf_pages(&bytes) })),
            _ => finish(job, Err(crate::l10n::t("无法导出 PDF：打印没有生成文件"))),
        }
        return;
    };
    let margins = state.margins;
    let title = state.view.title().unwrap_or_default().to_string();
    let headings = std::mem::take(&mut state.headings);
    state.postprocessing = true;
    drop(state);
    let job = job.clone();
    glib::spawn_future_local(async move {
        let target = out.clone();
        let result = gio::spawn_blocking(move || {
            complete_export(&raw_path, &target, decoration, margins, headings, &title).map_err(|error| error.to_string())
        })
        .await;
        let outcome = match result {
            Ok(Ok(pages)) => Ok(PdfOutput { out, pages }),
            Ok(Err(error)) => Err(export_error(&error)),
            Err(_) => Err(export_error("PDF post-processing failed")),
        };
        finish(&job, outcome);
    });
}

fn complete_export(
    raw: &Path,
    output: &Path,
    decoration: PdfDecoration,
    margins: ExportMargins,
    headings: Vec<outline::Heading>,
    title: &str,
) -> PostprocessResult<usize> {
    let mut pdf = lopdf::Document::load(raw)?;
    let pages: Vec<_> = pdf.get_pages().into_values().collect();
    if pages.is_empty() {
        return Err("PDF has no pages".into());
    }
    if !title.is_empty() {
        let mut info = pdf.trailer.get(b"Info").ok().and_then(|obj| pdf.dereference(obj).ok())
            .and_then(|(_, obj)| obj.as_dict().ok()).cloned().unwrap_or_default();
        info.set("Title", lopdf::text_string(title));
        let id = pdf.add_object(info);
        pdf.trailer.set("Info", id);
    }
    outline::add_outline(&mut pdf, &pages, headings)?;
    decoration.stamp(&mut pdf, &pages, margins)?;

    let directory = output.parent().filter(|path| !path.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    pdf.save_to(temporary.as_file_mut())?;
    temporary.persist(output)?;
    Ok(pages.len())
}

fn export_error(reason: &str) -> String {
    crate::l10n::tf("无法导出 PDF：%@", &[&reason])
}

fn finish(job: &Rc<RefCell<Job>>, result: Result<PdfOutput, String>) {
    let (view, bay, out_uri, temporary, done) = {
        let mut job = job.borrow_mut();
        if job.finished {
            return;
        }
        job.finished = true;
        (job.view.clone(), job.bay.clone(), job.out_uri.clone(), job.temporary.take(), job.done.take())
    };
    bay.release(&view);
    drop(temporary);
    // GTK 的文件打印后端会把产出的 PDF 登记进系统“最近使用的文件”(数页数的临时文件也不例外)。
    // 导出不留系统最近记录,与 HTML / 长图导出一致(应用有自己的最近文件列表)。
    // 登记可能发生在 finished 之后,所以先清一次,稍后再清一次。
    let recent = gtk::RecentManager::default();
    let _ = recent.remove_item(&out_uri);
    glib::timeout_add_local_once(std::time::Duration::from_millis(1000), move || {
        let _ = recent.remove_item(&out_uri);
    });
    if let Err(reason) = &result {
        log::warn!("[export] PDF 失败:{reason}");
    }
    if let Some(done) = done {
        done(result);
    }
}

/// 系统打印对话框:打印导出 HTML(带打印友好浅色覆盖与强制背景色),而不是编辑器本体。
/// 对话框关闭后回调;`parent` 为对话框的父窗口。
pub fn print_html(
    context: &webkit::WebContext,
    bay: &Rc<RenderBay>,
    parent: &impl IsA<gtk::Window>,
    html: String,
    done: Done<bool>,
) {
    let html = inject_style(&inject_style(&html, PRINT_BACKGROUNDS_CSS), PRINT_FRIENDLY_CSS);
    let view = bay.spawn(context, 794);
    let view_for_remove = view.clone();
    let bay = Rc::clone(bay);
    let done = Rc::new(RefCell::new(Some(done)));
    let deliver: Rc<dyn Fn(Result<bool, String>)> = Rc::new(move |result: Result<bool, String>| {
        bay.release(&view_for_remove);
        if let Some(done) = done.borrow_mut().take() {
            done(result);
        }
    });
    let parent = parent.clone().upcast::<gtk::Window>();
    // 打印对话框自己排版,不等渲染位把宽度分给视图。
    view.load_html(&html, Some(EDITOR_BASE_URI));
    let view_for_print = view.clone();
    when_page_settled(&view, None, move || {
        let operation = webkit::PrintOperation::new(&view_for_print);
        let for_failed = deliver.clone();
        operation.connect_failed(move |_, error| for_failed(Err(crate::l10n::tf("打印失败：%@", &[&error.message()]))));
        let for_finished = deliver.clone();
        operation.connect_finished(move |_| for_finished(Ok(true)));
        // 打印任务异步完成，只有取消时才没有 finished 信号。
        if operation.run_dialog(Some(&parent)) != webkit::PrintOperationResponse::Print {
            deliver(Ok(false));
        }
    });
}

mod native;

pub fn preview_available() -> bool {
    native::available() || glib::find_program_in_path("pdftoppm").is_some()
}

/// Rasterize just the selected page. Run outside the GTK main loop.
pub fn preview_page(file: &Path, page: i32) -> std::io::Result<String> {
    let png = if native::available() {
        native::png(file, page)?
    } else {
        preview_using_command(file, page)?
    };
    let data = super::html::base64_encode(&png);
    Ok(format!("data:image/png;base64,{data}"))
}

fn preview_using_command(file: &Path, page: i32) -> std::io::Result<Vec<u8>> {
    let number = page.to_string();
    let output = std::process::Command::new("pdftoppm")
        .args(["-png", "-singlefile", "-scale-to", "1600", "-f", &number, "-l", &number])
        .arg(file)
        .output()?;
    if !output.status.success() || !output.stdout.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(std::io::Error::other("Invalid PDF page"));
    }
    Ok(output.stdout)
}
