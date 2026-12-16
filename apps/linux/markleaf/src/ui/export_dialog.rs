// 「导出文档」窗口(对齐 macOS ExportWindowController / Windows ExportDialog):左栏切换
// PDF / HTML / 图像并设置选项,右栏实时预览,底部「按上次设置导出 / 导出… / 取消」。
// PDF 连续滚动显示实际导出结果，图像与 HTML 使用连续预览。
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;
use gtk::glib;
use webkit::prelude::*;

use crate::export::html::{embed_local_images, inject_style};
use crate::export::image::{render_image, DEFAULT_MAX_HEIGHT};
use crate::export::options::{
    ExportFormat, ExportMargins, ExportOptions, HEADER_FOOTER_PRESET_IDS, IMAGE_CONTENT_WIDTH_RANGE, IMAGE_DEFAULT_CONTENT_WIDTH,
    IMAGE_DEFAULT_JPEG_QUALITY, IMAGE_JPEG_QUALITY_RANGE,
    IMAGE_SCALES, ImageFormat, MARGIN_PRESETS, PAPER_SIZES, default_file_name, default_typography, ensure_extension,
    export_request_payload, margin_preset, paper_size,
};
use crate::export::pdf::{EDITOR_BASE_URI, PdfDecoration, PdfRequest, render_pdf};
use crate::export::render::{RenderBay, when_page_settled};
use crate::export::styles::{self, StyleCatalog};
use crate::ui::window::{AppWindow, ExportSource};

/// 预览区的细滚动条(深浅主题都看得见的中性滑块)。
const PREVIEW_SCROLLBAR_CSS: &str = "::-webkit-scrollbar { width: 8px; height: 8px; } \\
::-webkit-scrollbar-thumb { background: rgba(128, 128, 128, 0.55); border-radius: 4px; } \\
::-webkit-scrollbar-track { background: transparent; }";

/// 选项变化后延迟多久再刷新预览(对齐 macOS 的 0.6 s)。
pub const PREVIEW_DEBOUNCE_MS: u64 = 600;

type Done<T> = Box<dyn FnOnce(Result<T, String>) + 'static>;

fn tr(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

/// 用参数依次替换文案里的 %@ / %d(对齐 L10n.f)。
pub fn format_tr(lang: &str, key: &str, args: &[&str]) -> String {
    crate::l10n::trf(lang, key, &args.iter().map(|arg| arg as &dyn std::fmt::Display).collect::<Vec<_>>())
}

fn present_alert(parent: &impl IsA<gtk::Window>, lang: &str, heading: &str) {
    let dialog = adw::MessageDialog::builder().heading(heading).transient_for(parent).modal(true).build();
    dialog.add_response("ok", &tr(lang, "确定"));
    dialog.present();
}

fn no_document(window: &Rc<AppWindow>) -> String {
    let lang = window.language().to_string();
    present_alert(window.gtk_window(), &lang, &tr(&lang, "没有可导出的文档"));
    tr(&lang, "没有可导出的文档")
}

// ---- 入口(窗口层与菜单调用) ----

/// 打开(或提到前面)当前编辑器窗口的导出窗口。
pub fn show(window: &Rc<AppWindow>) {
    if let Some(open) = window.export_dialog_slot().borrow().as_ref() {
        open.window.present();
        return;
    }
    if window.active_export_source().is_none() {
        no_document(window);
        return;
    }
    let dialog = Rc::new(Dialog::build(window.clone()));
    dialog.wire();
    *window.export_dialog_slot().borrow_mut() = Some(dialog.clone());
    dialog.window.present();
    // 窗口映射后再刷新预览:预览里的页数统计要在本窗口的渲染位里离屏打印。
    let for_preview = Rc::downgrade(&dialog);
    glib::idle_add_local_once(move || {
        if let Some(dialog) = for_preview.upgrade() {
            dialog.refresh_preview();
        }
    });
}

/// 不开窗口,按上次导出的设置直接导出(对齐 macOS「按上次设置导出」)。
pub fn export_with_last_settings(window: &Rc<AppWindow>) {
    let mut options = window.settings().borrow().export.to_options();
    options.color_theme = resolve_theme(window, &options.color_theme);
    let lang = window.language().to_string();
    let this = window.clone();
    prompt_and_export(window, options, Box::new(move |outcome| {
        if let Err(reason) = outcome {
            present_alert(this.gtk_window(), &lang, &format_tr(&lang, "导出失败：%@", &[&reason]));
        }
    }));
}

/// 「打印」:打印导出 HTML(带打印友好浅色覆盖),而不是编辑器本体。
pub fn print_active(window: &Rc<AppWindow>) {
    let Some(source) = window.active_export_source() else {
        no_document(window);
        return;
    };
    let lang = window.language().to_string();
    let (style, saved_theme) = {
        let settings = window.settings();
        let settings = settings.borrow();
        (settings.markdown_style.clone(), settings.export.color_theme.clone())
    };
    let options = ExportOptions { format: ExportFormat::Html, style, color_theme: resolve_theme(window, &saved_theme), ..ExportOptions::default() };
    window.set_status(&tr(&lang, "正在打开打印面板…"));
    let bay = window.export_bay();
    let context = source.context.clone();
    let this = window.clone();
    let lang_request = lang.clone();
    request_html(window, &options, source, Box::new(move |result| {
        let html = match result {
            Ok(html) => html,
            Err(reason) => {
                this.set_status(&format_tr(&lang_request, "导出失败：%@", &[&reason]));
                return present_alert(this.gtk_window(), &lang_request, &tr(&lang_request, "无法打开打印面板"));
            }
        };
        let for_status = this.clone();
        let lang_print = lang_request.clone();
        let parent = this.clone();
        crate::export::pdf::print_html(&context, &bay, this.gtk_window(), html, Box::new(move |outcome| match outcome {
            Ok(true) => for_status.set_status(&tr(&lang_print, "已发送到打印机")),
            Ok(false) => for_status.set_status(""),
            Err(reason) => {
                for_status.set_status("");
                present_alert(parent.gtk_window(), &lang_print, &reason);
            }
        }));
    }));
}

// ---- 导出流程 ----

/// 弹保存面板选好路径后按 `options` 导出;`done` 在导出结束后收到结果。
fn prompt_and_export(window: &Rc<AppWindow>, options: ExportOptions, done: Done<()>) {
    let Some(source) = window.active_export_source() else {
        let reason = no_document(window);
        return done(Err(reason));
    };
    let file = gtk::FileDialog::new();
    file.set_initial_name(Some(&default_file_name(&source.display_name, options.format, options.image_format)));
    let this = window.clone();
    file.save(Some(window.gtk_window()), None::<&gio::Cancellable>, move |result| {
        let path = result
            .ok()
            .and_then(|file| file.path())
            .map(|path| ensure_extension(path, options.format, options.image_format));
        let Some(path) = path else { return };
        run_export(&this, &options, path, done);
    });
}

/// 向内核请求导出 HTML,并把本地图片内联成 data URI。
fn request_html(window: &Rc<AppWindow>, options: &ExportOptions, source: ExportSource, done: Done<String>) {
    let typography = default_typography(window.settings().borrow().visual_cjk_auto_spacing);
    let theme_css = styles::global().theme(&options.color_theme).map(|theme| theme.css.clone()).unwrap_or_default();
    let fallback = source.path.as_deref().and_then(|path| path.file_stem())
        .and_then(|stem| stem.to_str()).unwrap_or(&source.display_name);
    let payload = export_request_payload(options, &typography, &theme_css, fallback);
    let this = window.clone();
    let lang = window.language().to_string();
    window.request_export_html(&payload, Box::new(move |result| {
        let html = match result {
            Ok(html) => html,
            Err(reason) => return done(Err(reason)),
        };
        let embedded = embed_local_images(&html, source.document_dir());
        if embedded.unresolved > 0 {
            this.set_status(&format_tr(&lang, "%d 张本地图片未能嵌入导出内容", &[&embedded.unresolved.to_string()]));
        }
        done(Ok(embedded.html))
    }));
}

/// 按格式把导出 HTML 写到 `path`;成功后状态栏提示并记下这次的选项。
pub fn run_export(window: &Rc<AppWindow>, options: &ExportOptions, path: PathBuf, done: Done<()>) {
    let lang = window.language().to_string();
    let Some(source) = window.active_export_source() else {
        return done(Err(tr(&lang, "没有可导出的文档")));
    };
    if options.format == ExportFormat::Image && !options.image_is_valid() {
        return done(Err(tr(&lang, "图像导出参数无效")));
    }
    window.set_status(&tr(&lang, "正在生成导出内容…"));
    let for_request = options.clone();
    let options = options.clone();
    let this = window.clone();
    request_html(window, &for_request, source.clone(), Box::new(move |result| {
        let html = match result {
            Ok(html) => html,
            Err(reason) => return done(Err(reason)),
        };
        // 管线结束:成功才提示并记下选项,失败原因交给调用方。
        let done = RefCell::new(Some(done));
        let for_finish = this.clone();
        let finish_options = options.clone();
        let finish: Rc<dyn Fn(Result<(), String>, String)> = Rc::new(move |outcome: Result<(), String>, status: String| {
            if outcome.is_ok() {
                for_finish.set_status(&status);
                remember(&for_finish, &finish_options);
            }
            if let Some(done) = done.borrow_mut().take() {
                done(outcome);
            }
        });
        match options.format {
            ExportFormat::Html => {
                finish(std::fs::write(&path, html.as_bytes()).map_err(|err| err.to_string()), tr(&lang, "已导出 HTML"));
            }
            ExportFormat::Pdf => {
                this.set_status(&tr(&lang, "正在生成 PDF…"));
                let paper = paper_size(&options.paper_size).unwrap_or(&PAPER_SIZES[0]);
                let bay = this.export_bay();
                let request = PdfRequest {
                    html,
                    paper,
                    landscape: options.landscape,
                    margins: options.margins,
                    out: path,
                    print_friendly: false,
                    decoration: Some(PdfDecoration::from_options(&options, &source.display_name)),
                };
                let for_result = finish.clone();
                render_pdf(&source.context, &bay, request, Box::new(move |result| {
                    if let Err(reason) = &result {
                        log::warn!("[export] PDF 失败:{reason}");
                    }
                    for_result(result.map(|_| ()), tr(&lang, "已导出 PDF"));
                }));
            }
            ExportFormat::Image => {
                this.set_status(&tr(&lang, "正在生成图像…"));
                let bay = this.export_bay();
                let for_result = finish.clone();
                render_image(&source.context, &bay, html, &options, path, Box::new(move |result| {
                    if let Err(reason) = &result {
                        log::warn!("[export] 长图失败:{reason}");
                    }
                    for_result(result.map(|_| ()), tr(&lang, "已导出图像"));
                }));
            }
        }
    }));
}

/// 确认导出后记下这次的选项(对齐 macOS persist)。
fn remember(window: &Rc<AppWindow>, options: &ExportOptions) {
    let settings = window.settings();
    let mut settings = settings.borrow_mut();
    settings.export.update_from_options(options);
    crate::app::persist_settings(&settings);
}

/// 设置里保存的主题为空或已不在目录里时,回退到编辑器当前主题。
pub fn resolve_theme(window: &Rc<AppWindow>, saved: &str) -> String {
    let catalog = styles::global();
    if catalog.theme(saved).is_some() {
        return saved.to_string();
    }
    window.current_theme_id().or_else(|| catalog.color_themes.first().map(|theme| theme.id.clone())).unwrap_or_default()
}

// ---- 纯函数(有单测) ----

/// 边距摘要(对齐 macOS 的两行格式)。
pub fn margin_summary(lang: &str, margins: ExportMargins) -> String {
    let trim = |value: f64| format!("{}", ((value * 10.0).round() / 10.0));
    format_tr(
        lang,
        "上: %@mm, 下: %@mm\n左: %@mm, 右: %@mm",
        &[&trim(margins.top), &trim(margins.bottom), &trim(margins.left), &trim(margins.right)],
    )
}

/// 边距预设 id 对应的文案键(标准 / 窄 / 宽 / 无)。
pub fn margin_preset_key(id: &str) -> &'static str {
    match id {
        "narrow" => "窄",
        "wide" => "宽",
        "none" => "无",
        _ => "标准",
    }
}

/// 边距预设下拉的选项(标准 / 窄 / 宽 / 无 / 自定义),自定义排在最后。
pub fn margin_preset_labels(lang: &str) -> Vec<(String, String)> {
    let mut items: Vec<(String, String)> = MARGIN_PRESETS.iter().map(|(id, _)| ((*id).to_string(), tr(lang, margin_preset_key(id)))).collect();
    items.push(("custom".to_string(), tr(lang, "自定义")));
    items
}

/// 边距对应的预设下标;都不匹配时为「自定义」。
pub fn margin_preset_index(lang: &str, margins: ExportMargins) -> usize {
    let id = margins.preset_id();
    margin_preset_labels(lang).iter().position(|(preset, _)| preset == id).unwrap_or(4)
}

/// 估算长图的完整像素尺寸。
pub fn image_size_label(options: &ExportOptions, document_height_px: f64) -> String {
    let height = (document_height_px.ceil() as u64).saturating_mul(u64::from(options.image_scale));
    format!("{} × {height} px", options.image_output_width())
}

pub fn page_count_label(lang: &str, pages: usize) -> String {
    format_tr(lang, "共 %d 页", &[&pages.to_string()])
}

// ---- 窗口 ----

pub(crate) struct Dialog {
    pub window: adw::Window,
    owner: Rc<AppWindow>,
    lang: String,
    source: ExportSource,
    /// 打开导出窗口时的样式目录快照(导入主题会重新装配全局目录,这里不跟着换)。
    catalog: StyleCatalog,
    /// 填充控件期间忽略控件的变更信号。
    populating: Cell<bool>,
    options: RefCell<ExportOptions>,
    debounce: RefCell<Option<glib::SourceId>>,
    /// 每次预览请求递增;回包时已过期的直接丢弃。
    generation: Cell<u64>,
    pdf_dir: RefCell<Option<Rc<tempfile::TempDir>>>,
    pdf_position: Cell<f64>,
    pdf_pages: Cell<usize>,
    pdf_messages: webkit::UserContentManager,
    stack: adw::ViewStack,
    paper: adw::ComboRow,
    orientation: adw::ComboRow,
    margins: adw::ComboRow,
    margin_summary: gtk::Label,
    custom_margins: gtk::Button,
    keep_tables: adw::SwitchRow,
    keep_headings: adw::SwitchRow,
    web_title: adw::EntryRow,
    header: adw::EntryRow,
    footer: adw::EntryRow,
    pdf_header: adw::ComboRow,
    pdf_footer: adw::ComboRow,
    header_custom: adw::EntryRow,
    footer_custom: adw::EntryRow,
    placeholder_hint: gtk::Label,
    content_width: adw::SpinRow,
    scale: adw::ComboRow,
    image_format: adw::ComboRow,
    quality: adw::SpinRow,
    quality_label: gtk::Label,
    style: adw::ComboRow,
    theme: adw::ComboRow,
    last_button: gtk::Button,
    export_button: gtk::Button,
    cancel_button: gtk::Button,
    preview: webkit::WebView,
    status: gtk::Label,
    bay: Rc<RenderBay>,
}

fn spin_row(title: &str, value: f64, lower: f64, upper: f64, step: f64, page: f64) -> adw::SpinRow {
    let row = adw::SpinRow::builder().title(title).adjustment(&gtk::Adjustment::new(value, lower, upper, step, page, 0.0)).build();
    row.set_digits(0);
    row
}

fn spin_u32(row: &adw::SpinRow) -> u32 {
    row.value().round().clamp(0.0, f64::from(u32::MAX)) as u32
}

fn set_items(row: &adw::ComboRow, items: &[String]) {
    row.set_model(Some(&gtk::StringList::new(&items.iter().map(String::as_str).collect::<Vec<_>>())));
}

fn header_footer_combo(lang: &str, title: String) -> adw::ComboRow {
    let labels = [
        tr(lang, "无"),
        tr(lang, "标题（左对齐）"),
        tr(lang, "页码（居中）"),
        tr(lang, "页码（右对齐）"),
        tr(lang, "页码/总页数（居中）"),
        tr(lang, "自定义"),
    ];
    let row = adw::ComboRow::builder().title(title).build();
    set_items(&row, &labels);
    row
}

fn preset_index(id: &str) -> u32 {
    HEADER_FOOTER_PRESET_IDS.iter().position(|preset| *preset == id).unwrap_or(0) as u32
}

fn selected_preset(row: &adw::ComboRow) -> &'static str {
    HEADER_FOOTER_PRESET_IDS.get(row.selected() as usize).copied().unwrap_or("none")
}

fn dim_label(builder: gtk::builders::LabelBuilder) -> gtk::Label {
    let label = builder.build();
    label.add_css_class("dim-label");
    label
}

impl Dialog {
    fn build(owner: Rc<AppWindow>) -> Dialog {
        let lang = owner.language().to_string();
        let catalog = styles::global().clone();
        // 调用方保证有活动标签。
        let source = owner.active_export_source().expect("导出窗口需要活动标签");
        let saved = owner.settings().borrow().export.to_options();
        let options = ExportOptions { color_theme: resolve_theme(&owner, &saved.color_theme), ..saved };

        let window = adw::Window::builder()
            .title(tr(&lang, "导出文档"))
            .default_width(880)
            .default_height(500)
            .modal(true)
            .transient_for(owner.gtk_window())
            .build();

        // ---- PDF 页 ----
        let paper = adw::ComboRow::builder().title(tr(&lang, "纸张设置")).build();
        set_items(&paper, &PAPER_SIZES.iter().map(|paper| paper.id.to_string()).collect::<Vec<_>>());
        let orientation = adw::ComboRow::builder().title(tr(&lang, "方向")).build();
        set_items(&orientation, &[tr(&lang, "纵向"), tr(&lang, "横向")]);
        let margins = adw::ComboRow::builder().title(tr(&lang, "页边距")).build();
        set_items(&margins, &margin_preset_labels(&lang).into_iter().map(|(_, label)| label).collect::<Vec<_>>());
        let margin_summary = dim_label(gtk::Label::builder().halign(gtk::Align::Start).margin_start(12).margin_end(12).wrap(true));
        let custom_margins = gtk::Button::builder().label(tr(&lang, "自定义边距…")).halign(gtk::Align::Start).margin_start(12).build();
        margin_summary.set_margin_top(8);
        margin_summary.set_margin_bottom(8);
        let page_group = adw::PreferencesGroup::new();
        page_group.add(&paper);
        page_group.add(&orientation);
        page_group.add(&margins);
        let keep_tables = adw::SwitchRow::builder().title(tr(&lang, "尽量保持表格不跨页")).use_markup(false).build();
        let keep_headings = adw::SwitchRow::builder().title(tr(&lang, "尽量避免标题孤悬页尾")).use_markup(false).build();
        let behavior_group = adw::PreferencesGroup::builder().title(tr(&lang, "页面行为")).build();
        behavior_group.set_margin_top(12);
        behavior_group.set_margin_bottom(12);
        behavior_group.add(&keep_tables);
        behavior_group.add(&keep_headings);
        let pdf_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        pdf_page.append(&page_group);
        pdf_page.append(&margin_summary);
        pdf_page.append(&custom_margins);
        pdf_page.append(&behavior_group);
        let pdf_header = header_footer_combo(&lang, tr(&lang, "页眉"));
        let pdf_footer = header_footer_combo(&lang, tr(&lang, "页脚"));
        let header_custom = adw::EntryRow::builder().title(tr(&lang, "页眉文字")).build();
        let footer_custom = adw::EntryRow::builder().title(tr(&lang, "页脚文字")).build();
        let placeholder_hint = dim_label(gtk::Label::builder()
            .label(tr(&lang, "支持 {title}、{page}、{pages}"))
            .halign(gtk::Align::Start).margin_start(12).margin_top(6).wrap(true));
        let margin_text = adw::PreferencesGroup::new();
        margin_text.add(&pdf_header);
        margin_text.add(&header_custom);
        margin_text.add(&pdf_footer);
        margin_text.add(&footer_custom);
        pdf_page.append(&margin_text);
        pdf_page.append(&placeholder_hint);

        // ---- HTML 页 ----
        let header = adw::EntryRow::builder().title(tr(&lang, "页眉")).build();
        let footer = adw::EntryRow::builder().title(tr(&lang, "页脚")).build();
        let html_group = adw::PreferencesGroup::new();
        let web_title = adw::EntryRow::builder().title(tr(&lang, "网页标题")).build();
        let reset = gtk::Button::builder().icon_name("edit-undo-symbolic")
            .tooltip_text(tr(&lang, "恢复自动标题")).valign(gtk::Align::Center).build();
        reset.add_css_class("flat");
        let entry = web_title.downgrade();
        reset.connect_clicked(move |_| {
            if let Some(entry) = entry.upgrade() {
                entry.set_text("");
            }
        });
        web_title.add_suffix(&reset);
        html_group.add(&web_title);
        html_group.add(&header);
        html_group.add(&footer);

        // ---- 图像页 ----
        let content_width = spin_row(&tr(&lang, "内容宽度"), f64::from(IMAGE_DEFAULT_CONTENT_WIDTH), f64::from(*IMAGE_CONTENT_WIDTH_RANGE.start()), f64::from(*IMAGE_CONTENT_WIDTH_RANGE.end()), 20.0, 200.0);
        let scale = adw::ComboRow::builder().title(tr(&lang, "输出倍率")).build();
        set_items(&scale, &IMAGE_SCALES.iter().map(|scale| format!("{scale}x")).collect::<Vec<_>>());
        let image_format = adw::ComboRow::builder().title(tr(&lang, "格式")).build();
        set_items(&image_format, &["PNG".to_string(), "JPG".to_string()]);
        let quality = spin_row(&tr(&lang, "JPEG 质量"), f64::from(IMAGE_DEFAULT_JPEG_QUALITY), f64::from(*IMAGE_JPEG_QUALITY_RANGE.start()), f64::from(*IMAGE_JPEG_QUALITY_RANGE.end()), 1.0, 10.0);
        let quality_label = gtk::Label::builder().margin_end(12).build();
        quality.add_suffix(&quality_label);
        let image_group = adw::PreferencesGroup::builder().title(tr(&lang, "图像设置")).build();
        image_group.add(&content_width);
        image_group.add(&scale);
        image_group.add(&image_format);
        image_group.add(&quality);
        let image_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        image_page.append(&image_group);

        let stack = adw::ViewStack::new();
        // 按当前格式测量高度，避免 HTML 和图像选项下方预留 PDF 页的空间。
        stack.set_vhomogeneous(false);
        stack.add_titled_with_icon(&pdf_page, Some("pdf"), "PDF", "document-export-pdf-symbolic");
        stack.add_titled_with_icon(&html_group, Some("html"), "HTML", "text-html-symbolic");
        stack.add_titled_with_icon(&image_page, Some("image"), &tr(&lang, "图像"), "image-x-generic-symbolic");
        let switcher = adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Wide).halign(gtk::Align::Center).build();

        // ---- 三种格式通用:排版样式 / 配色方案 ----
        let style = adw::ComboRow::builder().title(tr(&lang, "排版样式")).build();
        set_items(&style, &catalog.styles.iter().map(|style| tr(&lang, &style.display_name)).collect::<Vec<_>>());
        let theme = adw::ComboRow::builder().title(tr(&lang, "配色方案")).build();
        set_items(&theme, &catalog.color_themes.iter().map(|theme| tr(&lang, &theme.display_name)).collect::<Vec<_>>());
        let shared_group = adw::PreferencesGroup::new();
        shared_group.add(&style);
        shared_group.add(&theme);

        let options_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
        options_box.set_valign(gtk::Align::Start);
        options_box.set_margin_start(12);
        options_box.set_margin_end(12);
        options_box.set_margin_top(6);
        options_box.set_margin_bottom(6);
        options_box.append(&stack);
        options_box.append(&shared_group);
        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::Automatic)
            .hexpand(true)
            .vexpand(true)
            .child(&options_box)
            .build();

        // ---- 底部按钮:左「按上次设置导出」,右「导出…」「取消」 ----
        let last_button = gtk::Button::builder().label(tr(&lang, "按上次设置导出")).build();
        let export_button = gtk::Button::builder().label(tr(&lang, "导出…")).css_classes(["suggested-action"]).build();
        let cancel_button = gtk::Button::builder().label(tr(&lang, "取消")).build();
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        // 渲染位:本窗口里的 1×1 容器,预览的页数统计在这里离屏打印。
        let bay = Rc::new(RenderBay::new());
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.set_margin_top(6);
        buttons.set_margin_start(12);
        buttons.set_margin_bottom(12);
        buttons.append(&last_button);
        buttons.append(&spacer);
        buttons.append(&export_button);
        buttons.append(&cancel_button);
        let left = gtk::Box::new(gtk::Orientation::Vertical, 0);
        // 不继承滚动区和按钮间隔的横向扩展，剩余空间始终交给预览。
        left.set_hexpand(false);
        left.set_width_request(380);
        left.set_margin_top(6);
        left.set_margin_end(12);
        left.append(&switcher);
        left.append(&scrolled);
        let scroll = scrolled.vadjustment();
        stack.connect_visible_child_name_notify(move |_| scroll.set_value(scroll.lower()));
        left.append(&buttons);

        // ---- 右栏:预览 + 页数 / 图片尺寸标签 ----
        let status = dim_label(gtk::Label::builder().halign(gtk::Align::End).margin_end(12).ellipsize(gtk::pango::EllipsizeMode::End));
        let pdf_messages = webkit::UserContentManager::new();
        pdf_messages.register_script_message_handler("pdfPreview", None::<&str>);
        let preview = webkit::WebView::builder().user_content_manager(&pdf_messages).web_context(&source.context).hexpand(true).vexpand(true).build();
        let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
        right.set_hexpand(true);
        right.set_width_request(320);
        status.set_height_request(34);
        right.append(&status);

        // 首帧就画出预览区域。WebView 保持映射，加载层不参与尺寸测量。
        let pane = gtk::Overlay::new();
        pane.set_vexpand(true);
        pane.set_child(Some(&preview));
        let loading = gtk::Box::new(gtk::Orientation::Vertical, 10);
        loading.add_css_class("view");
        let spinner = gtk::Spinner::new();
        spinner.set_valign(gtk::Align::End);
        spinner.set_vexpand(true);
        spinner.set_size_request(24, 24);
        spinner.start();
        loading.append(&spinner);
        loading.append(&dim_label(gtk::Label::builder().label(tr(&lang, "正在生成预览…"))
            .valign(gtk::Align::Start).vexpand(true)));
        pane.add_overlay(&loading);
        let weak_loading = loading.downgrade();
        preview.connect_load_changed(move |_, event| {
            if event != webkit::LoadEvent::Finished { return; }
            if let Some(loading) = weak_loading.upgrade() {
                loading.set_visible(false);
            }
        });
        right.append(&pane);

        let content = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        content.append(&left);
        content.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        content.append(&right);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        // 离屏打印的 WebView 会请求纸张宽度。保持映射，但不参与窗口尺寸测量。
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&content));
        bay.widget().set_can_target(false);
        bay.widget().set_opacity(0.0);
        overlay.add_overlay(bay.widget());
        toolbar.set_content(Some(&overlay));
        window.set_content(Some(&toolbar));

        let dialog = Dialog {
            window,
            owner,
            lang,
            source,
            catalog,
            populating: Cell::new(false),
            options: RefCell::new(options),
            debounce: RefCell::new(None),
            generation: Cell::new(0),
            pdf_dir: RefCell::new(None),
            pdf_position: Cell::new(0.0),
            pdf_pages: Cell::new(0),
            pdf_messages,
            stack,
            paper,
            orientation,
            margins,
            margin_summary,
            custom_margins,
            keep_tables,
            keep_headings,
            web_title,
            header,
            footer,
            pdf_header,
            pdf_footer,
            header_custom,
            footer_custom,
            placeholder_hint,
            content_width,
            scale,
            image_format,
            quality,
            quality_label,
            style,
            theme,
            last_button,
            export_button,
            cancel_button,
            preview,
            status,
            bay,
        };
        dialog.write_options(&dialog.options.borrow());
        dialog
    }

    /// 把选项写回各控件(不触发变更信号)。
    fn write_options(&self, options: &ExportOptions) {
        self.populating.set(true);
        self.stack.set_visible_child_name(match options.format {
            ExportFormat::Pdf => "pdf",
            ExportFormat::Html => "html",
            ExportFormat::Image => "image",
        });
        if let Some(index) = PAPER_SIZES.iter().position(|paper| paper.id == options.paper_size) {
            self.paper.set_selected(index as u32);
        }
        self.orientation.set_selected(u32::from(options.landscape));
        self.margins.set_selected(margin_preset_index(&self.lang, options.margins) as u32);
        self.keep_tables.set_active(options.keep_tables_together);
        self.keep_headings.set_active(options.keep_headings_with_next_block);
        self.header.set_text(&options.html_header);
        self.footer.set_text(&options.html_footer);
        self.pdf_header.set_selected(preset_index(&options.header_preset));
        self.pdf_footer.set_selected(preset_index(&options.footer_preset));
        self.header_custom.set_text(&options.header_custom);
        self.footer_custom.set_text(&options.footer_custom);
        self.content_width.set_value(f64::from(options.image_content_width));
        if let Some(index) = IMAGE_SCALES.iter().position(|scale| *scale == options.image_scale) {
            self.scale.set_selected(index as u32);
        }
        self.image_format.set_selected(u32::from(options.image_format == ImageFormat::Jpg));
        self.quality.set_value(f64::from(options.image_jpeg_quality));
        self.style.set_selected(self.catalog.styles.iter().position(|style| style.id == options.style).unwrap_or(0) as u32);
        self.theme.set_selected(self.catalog.color_themes.iter().position(|theme| theme.id == options.color_theme).unwrap_or(0) as u32);
        self.populating.set(false);
        self.refresh_controls();
    }

    /// 从控件读出当前选项。
    fn read_options(&self) -> ExportOptions {
        let mut options = self.options.borrow().clone();
        options.format = match self.stack.visible_child_name().as_deref() {
            Some("html") => ExportFormat::Html,
            Some("image") => ExportFormat::Image,
            _ => ExportFormat::Pdf,
        };
        options.paper_size = PAPER_SIZES.get(self.paper.selected() as usize).map(|paper| paper.id.to_string()).unwrap_or_else(|| "A4".into());
        options.landscape = self.orientation.selected() == 1;
        // 选到「自定义」时保留四个具体值。
        options.margins = margin_preset_labels(&self.lang)
            .get(self.margins.selected() as usize)
            .and_then(|(id, _)| margin_preset(id))
            .unwrap_or(options.margins);
        options.keep_tables_together = self.keep_tables.is_active();
        options.keep_headings_with_next_block = self.keep_headings.is_active();
        options.web_title = self.web_title.text().trim().to_string();
        options.html_header = self.header.text().to_string();
        options.html_footer = self.footer.text().to_string();
        options.header_preset = selected_preset(&self.pdf_header).into();
        options.footer_preset = selected_preset(&self.pdf_footer).into();
        options.header_custom = self.header_custom.text().to_string();
        options.footer_custom = self.footer_custom.text().to_string();
        options.image_content_width = spin_u32(&self.content_width);
        options.image_scale = IMAGE_SCALES.get(self.scale.selected() as usize).copied().unwrap_or(2);
        options.image_format = if self.image_format.selected() == 1 { ImageFormat::Jpg } else { ImageFormat::Png };
        options.image_jpeg_quality = spin_u32(&self.quality);
        options.style = self.catalog.styles.get(self.style.selected() as usize).map(|style| style.id.clone()).unwrap_or_else(|| "serif".into());
        options.color_theme = self.catalog.color_themes.get(self.theme.selected() as usize).map(|theme| theme.id.clone()).unwrap_or_default();
        options
    }

    /// 按当前选项刷新说明文字、可见性与按钮状态。
    fn refresh_controls(&self) {
        let options = self.options.borrow();
        let margins = PdfDecoration::from_options(&options, &self.source.display_name).margins(options.margins);
        self.margin_summary.set_text(&margin_summary(&self.lang, margins));
        let header_custom = options.header_preset == "custom";
        let footer_custom = options.footer_preset == "custom";
        self.header_custom.set_visible(header_custom);
        self.footer_custom.set_visible(footer_custom);
        self.placeholder_hint.set_visible(header_custom || footer_custom);
        self.quality.set_visible(options.image_format == ImageFormat::Jpg);
        self.quality_label.set_text(&format!("{}%", options.image_jpeg_quality));
        self.export_button.set_sensitive(options.format != ExportFormat::Image || options.image_is_valid());
    }

    /// 任一选项变化:记下选项、刷新控件状态、安排预览。
    fn changed(self: &Rc<Self>) {
        if self.populating.get() {
            return;
        }
        let options = self.read_options();
        *self.options.borrow_mut() = options;
        self.refresh_controls();
        self.schedule_preview();
    }

    fn schedule_preview(self: &Rc<Self>) {
        self.generation.set(self.generation.get() + 1);
        self.pdf_dir.borrow_mut().take();
        self.pdf_pages.set(0);
        // 已触发过的定时器不能再次 remove(glib 会 panic):触发时先把槽位清空。
        if let Some(previous) = self.debounce.borrow_mut().take() {
            previous.remove();
        }
        let weak = Rc::downgrade(self);
        let source = glib::timeout_add_local(std::time::Duration::from_millis(PREVIEW_DEBOUNCE_MS), move || {
            if let Some(dialog) = weak.upgrade() {
                *dialog.debounce.borrow_mut() = None;
                dialog.refresh_preview();
            }
            glib::ControlFlow::Break
        });
        *self.debounce.borrow_mut() = Some(source);
    }

    /// 请求导出 HTML 并载入预览;选项又变了之后才到的回包直接丢弃。
    fn refresh_preview(self: &Rc<Self>) {
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        let options = self.options.borrow().clone();
        if options.format == ExportFormat::Image && !options.image_is_valid() {
            return;
        }
        if generation > 1 && options.format != ExportFormat::Html {
            self.status.set_text(&tr(&self.lang, "正在生成预览…"));
        }
        let weak = Rc::downgrade(self);
        let owner = self.owner.clone();
        let source = self.source.clone();
        let for_reply = options.clone();
        request_html(&owner, &options, source, Box::new(move |result| {
            let Some(dialog) = weak.upgrade() else { return };
            if generation != dialog.generation.get() {
                return;
            }
            match result {
                Ok(html) => dialog.show_preview(generation, &for_reply, html),
                Err(reason) => {
                    log::warn!("[export] 预览失败:{reason}");
                    dialog.preview_failed();
                }
            }
        }));
    }

    /// 把导出 HTML 载入预览,页面就绪后按格式显示页数或图片尺寸。
    fn show_preview(self: &Rc<Self>, generation: u64, options: &ExportOptions, html: String) {
        if generation != self.generation.get() {
            return;
        }
        if options.format == ExportFormat::Pdf {
            self.prepare_pdf(generation, options, html);
            return;
        }
        self.preview.load_html(&inject_style(&html, PREVIEW_SCROLLBAR_CSS), Some(EDITOR_BASE_URI));
        let weak = Rc::downgrade(self);
        let options = options.clone();
        when_page_settled(&self.preview, None, move || {
            let Some(dialog) = weak.upgrade() else { return };
            if generation != dialog.generation.get() {
                return;
            }
            match options.format {
                ExportFormat::Html => {
                    dialog.status.set_text("");
                    if dialog.web_title.text().is_empty() && !dialog.web_title.has_focus() {
                        dialog.populating.set(true);
                        dialog.web_title.set_text(dialog.preview.title().as_deref().unwrap_or_default());
                        dialog.populating.set(false);
                    }
                }
                ExportFormat::Image => dialog.measure_image_preview(generation, &options),
                ExportFormat::Pdf => unreachable!(),
            }
        });
    }

    /// 图像:量预览文档的高度(CSS px),按倍率估算整张图的大小。
    fn measure_image_preview(self: &Rc<Self>, generation: u64, options: &ExportOptions) {
        let weak = Rc::downgrade(self);
        let options = options.clone();
        self.preview.evaluate_javascript(
            &format!("(() => {{
                const h = Math.ceil(document.getElementById('export-root').getBoundingClientRect().height);
                return [h, window.__markleafImagePages(h * {0}, {0}, {DEFAULT_MAX_HEIGHT}).length];
            }})()", options.image_scale),
            None,
            None,
            None::<&gio::Cancellable>,
            move |result| {
                let Some(dialog) = weak.upgrade() else { return };
                if generation != dialog.generation.get() {
                    return;
                }
                let Some((height, count)) = result.ok().and_then(|value| value.to_json(0))
                    .and_then(|json| serde_json::from_str::<(f64, usize)>(&json).ok()) else {
                    return dialog.preview_failed();
                };
                let label = if count > 1 {
                    format_tr(&dialog.lang, "共 %d 张 · 宽 %d px", &[&count.to_string(), &options.image_output_width().to_string()])
                } else {
                    image_size_label(&options, height)
                };
                dialog.status.set_text(&label);
            },
        );
    }

    fn prepare_pdf(self: &Rc<Self>, generation: u64, options: &ExportOptions, html: String) {
        let Ok(dir) = tempfile::tempdir() else {
            return self.preview_failed();
        };
        // 精简系统可能未安装 Poppler。保留连续预览和真实页数。
        let continuous = !crate::export::pdf::preview_available();
        if continuous {
            self.preview.load_html(&inject_style(&html, PREVIEW_SCROLLBAR_CSS), Some(EDITOR_BASE_URI));
        }
        let request = PdfRequest {
            html,
            paper: paper_size(&options.paper_size).unwrap_or(&PAPER_SIZES[0]),
            landscape: options.landscape,
            margins: options.margins,
            out: dir.path().join("preview.pdf"),
            print_friendly: false,
            decoration: Some(PdfDecoration::from_options(options, &self.source.display_name)),
        };
        let weak = Rc::downgrade(self);
        let (w, h) = (request.paper.width_mm, request.paper.height_mm);
        let (width, height) = if request.landscape { (h, w) } else { (w, h) };
        render_pdf(&self.source.context, &self.bay, request, Box::new(move |outcome| {
            let Some(dialog) = weak.upgrade() else { return };
            if generation != dialog.generation.get() {
                return;
            }
            match outcome {
                Ok(output) => {
                    dialog.status.set_text(&page_count_label(&dialog.lang, output.pages));
                    if continuous {
                        dialog.status.set_text(&format!("HTML · {}", page_count_label(&dialog.lang, output.pages)));
                        return;
                    }
                    let pages = output.pages.max(1);
                    dialog.pdf_pages.set(pages);
                    *dialog.pdf_dir.borrow_mut() = Some(Rc::new(dir));
                    let html = include_str!("pdf_preview.html")
                        .replace("GENERATION", &generation.to_string())
                        .replace("COUNT", &pages.to_string())
                        .replace("WIDTH", &width.to_string())
                        .replace("HEIGHT", &height.to_string())
                        .replace("POSITION", &dialog.pdf_position.get().min((pages - 1) as f64).to_string());
                    dialog.preview.load_html(&html, None);
                }
                Err(reason) => {
                    log::warn!("[export] PDF preview: {reason}");
                    dialog.preview_failed();
                }
            }
        }));
    }

    fn preview_failed(&self) {
        self.status.set_text(&tr(&self.lang, "预览失败（仍可导出）"));
        self.preview.load_html("<html></html>", None);
    }

    // 预览页按可见范围串行请求，临时目录保留至后台读取完成。
    fn show_pdf_page(self: &Rc<Self>, generation: u64, page: i32, position: f64) {
        if generation != self.generation.get() || self.pdf_pages.get() == 0 {
            return;
        }
        self.pdf_position.set(position.max(0.0));
        if page <= 0 || page as usize > self.pdf_pages.get() {
            return;
        }
        let Some(dir) = self.pdf_dir.borrow().clone() else { return };
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let file = dir.path().join("preview.pdf");
            let result = gio::spawn_blocking(move || crate::export::pdf::preview_page(&file, page)).await;
            drop(dir);
            let Some(dialog) = weak.upgrade() else { return };
            if generation != dialog.generation.get() {
                return;
            }
            match result {
                Ok(Ok(src)) => {
                    let script = format!("window.receivePage?.({generation},{page},'{src}')");
                    dialog.preview.evaluate_javascript(&script, None, None, None::<&gio::Cancellable>, |_| {});
                }
                _ => dialog.preview_failed(),
            }
        });
    }

    /// 「导出…」:保存面板选路径后导出,成功即关闭窗口。
    fn start_export(self: &Rc<Self>) {
        let options = self.options.borrow().clone();
        let owner = self.owner.clone();
        let weak = Rc::downgrade(self);
        let lang = self.lang.clone();
        let for_alert = owner.clone();
        prompt_and_export(&owner, options, Box::new(move |outcome| match outcome {
            Ok(()) => {
                if let Some(dialog) = weak.upgrade() {
                    dialog.window.close();
                }
            }
            Err(reason) => present_alert(for_alert.gtk_window(), &lang, &format_tr(&lang, "导出失败：%@", &[&reason])),
        }));
    }

    /// 「按上次设置导出」:用保存的选项导出,保存面板取消时窗口留着。
    fn export_last(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let owner = self.owner.clone();
        let mut options = owner.settings().borrow().export.to_options();
        options.color_theme = resolve_theme(&owner, &options.color_theme);
        let lang = self.lang.clone();
        let for_alert = owner.clone();
        prompt_and_export(&owner, options, Box::new(move |outcome| {
            match outcome {
                Ok(()) => {
                    if let Some(dialog) = weak.upgrade() {
                        dialog.window.close();
                    }
                }
                Err(reason) => present_alert(for_alert.gtk_window(), &lang, &format_tr(&lang, "导出失败：%@", &[&reason])),
            }
        }));
    }

    /// 自定义边距:四个 0–100 mm 的数值,确定后预设落到「自定义」。
    fn prompt_custom_margins(self: &Rc<Self>) {
        let lang = self.lang.clone();
        let current = self.options.borrow().margins;
        let sub = adw::Window::builder().title(tr(&lang, "自定义边距")).modal(true).transient_for(&self.window).build();
        let top = spin_row(&tr(&lang, "上边距"), current.top, 0.0, 100.0, 1.0, 10.0);
        let bottom = spin_row(&tr(&lang, "下边距"), current.bottom, 0.0, 100.0, 1.0, 10.0);
        let left = spin_row(&tr(&lang, "左边距"), current.left, 0.0, 100.0, 1.0, 10.0);
        let right = spin_row(&tr(&lang, "右边距"), current.right, 0.0, 100.0, 1.0, 10.0);
        let group = adw::PreferencesGroup::new();
        for row in [&top, &bottom, &left, &right] {
            row.set_digits(1);
            group.add(row);
        }
        let ok = gtk::Button::builder().label(tr(&lang, "确定")).css_classes(["suggested-action"]).build();
        let cancel = gtk::Button::builder().label(tr(&lang, "取消")).build();
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.set_halign(gtk::Align::End);
        buttons.set_margin_start(12);
        buttons.set_margin_end(12);
        buttons.set_margin_bottom(12);
        buttons.append(&cancel);
        buttons.append(&ok);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
        content.set_margin_top(12);
        content.append(&group);
        content.append(&buttons);
        // 和主窗口一样带标题栏:libadwaita 下没有 HeaderBar 的窗口既没有标题也没有关闭按钮。
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&content));
        sub.set_content(Some(&toolbar));
        let sub_for_cancel = sub.clone();
        cancel.connect_clicked(move |_| sub_for_cancel.close());
        let weak = Rc::downgrade(self);
        let sub_for_ok = sub.clone();
        ok.connect_clicked(move |_| {
            if let Some(dialog) = weak.upgrade() {
                let margins = ExportMargins { top: top.value(), bottom: bottom.value(), left: left.value(), right: right.value() };
                dialog.set_margins(margins);
            }
            sub_for_ok.close();
        });
        sub.present();
    }

    fn set_margins(self: &Rc<Self>, margins: ExportMargins) {
        self.options.borrow_mut().margins = margins;
        self.populating.set(true);
        self.margins.set_selected(margin_preset_index(&self.lang, margins) as u32);
        self.populating.set(false);
        self.refresh_controls();
        self.schedule_preview();
    }

    /// 接线:闭包只持有 Dialog 的弱引用,窗口关闭、槽位清空后闭包自然失效。
    fn wire(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.pdf_messages.connect_script_message_received(Some("pdfPreview"), move |_, value| {
            let Some(dialog) = weak.upgrade() else { return };
            let Some(json) = value.to_json(0) else { return };
            if let Ok((generation, page, position)) = serde_json::from_str::<(u64, i32, f64)>(&json) {
                dialog.show_pdf_page(generation, page, position);
            }
        });
        macro_rules! on_change {
            ($widget:expr, $signal:ident) => {{
                let weak = Rc::downgrade(self);
                $widget.$signal(move |_| {
                    if let Some(dialog) = weak.upgrade() {
                        dialog.changed();
                    }
                });
            }};
        }
        on_change!(self.stack, connect_visible_child_name_notify);
        on_change!(self.paper, connect_selected_notify);
        on_change!(self.orientation, connect_selected_notify);
        on_change!(self.margins, connect_selected_notify);
        on_change!(self.keep_tables, connect_active_notify);
        on_change!(self.keep_headings, connect_active_notify);
        on_change!(self.web_title, connect_changed);
        on_change!(self.header, connect_changed);
        on_change!(self.footer, connect_changed);
        on_change!(self.pdf_header, connect_selected_notify);
        on_change!(self.pdf_footer, connect_selected_notify);
        on_change!(self.header_custom, connect_changed);
        on_change!(self.footer_custom, connect_changed);
        on_change!(self.content_width, connect_value_notify);
        on_change!(self.scale, connect_selected_notify);
        on_change!(self.image_format, connect_selected_notify);
        on_change!(self.quality, connect_value_notify);
        on_change!(self.style, connect_selected_notify);
        on_change!(self.theme, connect_selected_notify);

        let weak = Rc::downgrade(self);
        self.export_button.connect_clicked(move |_| {
            if let Some(dialog) = weak.upgrade() {
                dialog.start_export();
            }
        });
        let weak = Rc::downgrade(self);
        self.last_button.connect_clicked(move |_| {
            if let Some(dialog) = weak.upgrade() {
                dialog.export_last();
            }
        });
        let weak = Rc::downgrade(self);
        self.cancel_button.connect_clicked(move |_| {
            if let Some(dialog) = weak.upgrade() {
                dialog.window.close();
            }
        });
        let weak = Rc::downgrade(self);
        self.custom_margins.connect_clicked(move |_| {
            if let Some(dialog) = weak.upgrade() {
                dialog.prompt_custom_margins();
            }
        });
        // 关窗口:清掉主窗口里的槽位(强引用),Dialog 随之释放。
        let owner = Rc::downgrade(&self.owner);
        self.window.connect_close_request(move |_| {
            if let Some(owner) = owner.upgrade() {
                *owner.export_dialog_slot().borrow_mut() = None;
            }
            glib::Propagation::Proceed
        });
    }
}

