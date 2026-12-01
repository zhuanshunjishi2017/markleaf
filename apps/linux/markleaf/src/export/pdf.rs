// PDF:把导出 HTML 用 WebKitGTK 的打印管线非交互输出成 PDF(纸张 / 方向 / 边距经
// GtkPageSetup 交给打印阶段),以及带打印对话框的系统打印。
use std::cell::RefCell;
use std::os::raw::c_char;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;
use webkit::prelude::*;

use super::html::{PRINT_BACKGROUNDS_CSS, PRINT_FRIENDLY_CSS, count_pdf_pages, inject_style};
use super::options::{ExportMargins, PaperSize};
use super::render::{RenderBay, when_allocated, when_page_settled};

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
    out_uri: String,
    setup: gtk::PageSetup,
    candidates: Vec<String>,
    attempt: usize,
    finished: bool,
    done: Option<Done<PdfOutput>>,
}

/// 在渲染位里加载导出 HTML,页面就绪后打印到 `request.out`。
/// `bay` 必须在一个已映射的窗口里(打印要求 WebView 可见)。
pub fn render_pdf(context: &webkit::WebContext, bay: &Rc<RenderBay>, request: PdfRequest, done: Done<PdfOutput>) {
    let mut html = inject_style(&request.html, PRINT_BACKGROUNDS_CSS);
    if request.print_friendly {
        html = inject_style(&html, PRINT_FRIENDLY_CSS);
    }
    let view = bay.spawn(context, content_width_px(request.paper, request.landscape, request.margins));
    let job = Rc::new(RefCell::new(Job {
        bay: Rc::clone(bay),
        view: view.clone(),
        out_uri: format!("file://{}", request.out.display()),
        out: request.out,
        setup: page_setup(request.paper, request.landscape, request.margins),
        candidates: file_printer_candidates(),
        attempt: 0,
        finished: false,
        done: Some(done),
    }));
    {
        let job = job.clone();
        glib::timeout_add_local_once(Duration::from_secs(60), move || {
            if !job.borrow().finished {
                finish(&job, Err("PDF 导出超时".to_string()));
            }
        });
    }
    let width = content_width_px(request.paper, request.landscape, request.margins);
    // 先等渲染位把宽度分给视图再加载(分页由纸张设置决定,不依赖视图宽度)。
    let view_for_load = view.clone();
    let for_settled = job.clone();
    when_allocated(&view, width, move || {
        view_for_load.load_html(&html, Some(EDITOR_BASE_URI));
        when_page_settled(&view_for_load, None, move || start_print(&for_settled));
    });
}

fn start_print(job_rc: &Rc<RefCell<Job>>) {
    let job: &Rc<RefCell<Job>> = job_rc;
    let printer = {
        let job = job.borrow();
        job.candidates.get(job.attempt).cloned()
    };
    let Some(printer) = printer else {
        finish(job, Err("无法导出 PDF:找不到“打印到文件”打印机".to_string()));
        return;
    };
    job.borrow_mut().attempt += 1;
    // 信号回调会再借 job,所以打印前先放开借用。
    let operation = {
        let job = job.borrow();
        let settings = gtk::PrintSettings::new();
        settings.set_printer(&printer);
        settings.set("output-uri", Some(job.out_uri.as_str()));
        settings.set("output-file-format", Some("pdf"));
        let operation = webkit::PrintOperation::new(&job.view);
        operation.set_print_settings(&settings);
        operation.set_page_setup(&job.setup);
        let for_failed = Rc::clone(job_rc);
        operation.connect_failed(move |_, error| {
            let message = error.message();
            let more_candidates = for_failed.borrow().attempt < for_failed.borrow().candidates.len();
            if more_candidates {
                log::info!("[export] 打印机名不可用({message}),换下一个名字重试");
                start_print(&for_failed);
            } else {
                finish(&for_failed, Err(format!("无法导出 PDF:{message}")));
            }
        });
        let for_finished = Rc::clone(job_rc);
        operation.connect_finished(move |_| {
            let out = for_finished.borrow().out.clone();
            match std::fs::read(&out) {
                Ok(bytes) if !bytes.is_empty() => {
                    let pages = count_pdf_pages(&bytes);
                    finish(&for_finished, Ok(PdfOutput { out, pages }));
                }
                _ => finish(&for_finished, Err("无法导出 PDF:打印没有生成文件".to_string())),
            }
        });
        operation
    };
    operation.print();
}

fn finish(job: &Rc<RefCell<Job>>, result: Result<PdfOutput, String>) {
    let (view, bay, done) = {
        let mut job = job.borrow_mut();
        if job.finished {
            return;
        }
        job.finished = true;
        (job.view.clone(), job.bay.clone(), job.done.take())
    };
    bay.release(&view);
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
    done: Done<()>,
) {
    let html = inject_style(&inject_style(&html, PRINT_BACKGROUNDS_CSS), PRINT_FRIENDLY_CSS);
    let view = bay.spawn(context, 794);
    let view_for_remove = view.clone();
    let bay = Rc::clone(bay);
    let done = Rc::new(RefCell::new(Some(done)));
    let deliver: Rc<dyn Fn(Result<(), String>)> = Rc::new(move |result: Result<(), String>| {
        bay.release(&view_for_remove);
        if let Some(done) = done.borrow_mut().take() {
            done(result);
        }
    });
    let parent = parent.clone().upcast::<gtk::Window>();
    let for_settled = deliver.clone();
    let view_for_load = view.clone();
    when_allocated(&view, 794, move || {
        view_for_load.load_html(&html, Some(EDITOR_BASE_URI));
        let view_for_print = view_for_load.clone();
        when_page_settled(&view_for_load, None, move || {
            let operation = webkit::PrintOperation::new(&view_for_print);
            let for_failed = for_settled.clone();
            operation.connect_failed(move |_, error| for_failed(Err(format!("打印失败:{}", error.message()))));
            let for_finished = for_settled.clone();
            operation.connect_finished(move |_| for_finished(Ok(())));
            operation.run_dialog(Some(&parent));
            // 取消对话框时不会有 finished:回到主循环后若还没回调,按取消(成功)收尾。
            glib::idle_add_local_once(move || for_settled(Ok(())));
        });
    });
}
