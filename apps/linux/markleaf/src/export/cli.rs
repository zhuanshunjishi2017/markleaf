//! Isolated command-line export. No desktop registration, session or preference writes.
use super::{
    html::embed_local_images,
    image::{snapshot_image, write_image},
    options::*,
    pdf::{render_pdf, PdfDecoration, PdfRequest},
    render::RenderBay,
    styles,
};
use crate::{
    app,
    bridge::messages::{EditorMessageType, HostMessage},
    data::settings::{load_settings, AppSettings},
    documents::{encoding::detect, store::read_document},
    editor::webview::{build_context, EditorWebView},
};
use gtk::{glib, prelude::*};
use serde::Deserialize;
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

const USAGE: &str = "markleaf export INPUT [-o OUTPUT] [-c CONFIG.json] [--format pdf|html|png|jpg] [--overwrite]\nmarkleaf --export-config CONFIG.json\nmarkleaf --open INPUT --export-pdf OUTPUT";
type Result<T> = std::result::Result<T, String>;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Config {
    input: String,
    output: String,
    format: Option<String>,
    style: Option<String>,
    colorscheme: Option<String>,
    paper: Paper,
    header: Band,
    footer: Band,
    html: Html,
    layout: Layout,
    image: Image,
    runtime: Runtime,
    report: Option<String>,
    overwrite: bool,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Paper {
    size: Option<String>,
    orientation: Option<String>,
    margin: Margin,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Margin {
    top: Option<f64>,
    bottom: Option<f64>,
    left: Option<f64>,
    right: Option<f64>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Html {
    title: Option<String>,
    header: String,
    footer: String,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Band {
    text: String,
    alignment: Option<String>,
}
impl Band {
    fn preset(&self) -> Result<String> {
        Ok(match self
            .alignment
            .as_deref()
            .unwrap_or("center")
            .to_ascii_lowercase()
            .as_str()
        {
            "center" => "custom-center",
            "left" => "custom",
            "right" => "custom-right",
            _ => return Err("invalid alignment".into()),
        }
        .into())
    }
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Layout {
    keeptablestogether: bool,
    keepheadingswithnextblock: bool,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Image {
    maxheight: Option<u32>,
    format: Option<String>,
    contentwidth: Option<u32>,
    scale: Option<f64>,
    jpegquality: Option<u32>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Runtime {
    timeoutseconds: Option<u64>,
}

fn config(file: &Path) -> Result<Config> {
    fn fold(value: &mut serde_json::Value) {
        if let Some(obj) = value.as_object_mut() {
            for (key, mut child) in std::mem::take(obj) {
                fold(&mut child);
                obj.insert(key.to_ascii_lowercase(), child);
            }
        }
    }
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    let mut value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    fold(&mut value);
    serde_json::from_value(value).map_err(|e| e.to_string())
}

struct Job {
    input: PathBuf,
    output: PathBuf,
    report: Option<PathBuf>,
    title: String,
    options: ExportOptions,
    overwrite: bool,
    timeout: u64,
    max_height: u32,
    scale: f64,
    config_path: Option<PathBuf>,
}

fn parse(args: &[String], settings: &AppSettings) -> Result<Job> {
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let mut base = cwd.clone();
    let mut iter = args.iter().peekable();
    let mut input = None;
    let mut output = None;
    let mut format = None;
    let mut overwrite = false;
    let mut cfg = None;
    let mut config_path = None;
    if iter.peek().is_some_and(|a| a.as_str() == "export") {
        iter.next();
    }
    while let Some(arg) = iter.next() {
        let mut value = || {
            iter.next()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("missing value for {arg}"))
        };
        match arg.as_str() {
            "--overwrite" => overwrite = true,
            "-o" | "--output" => output = Some(cwd.join(value()?)),
            "--open" => input = Some(cwd.join(value()?)),
            "--format" => format = Some(value()?.clone()),
            "--export-pdf" => {
                output = Some(cwd.join(value()?));
                format = Some("pdf".into());
            }
            "--export-config" | "-c" | "--config" => {
                let path = cwd.join(value()?);
                cfg = Some(config(&path)?);
                config_path = Some(path.clone());
                base = path.parent().ok_or("invalid config path")?.into();
            }
            _ if input.is_none() && !arg.starts_with('-') && !arg.is_empty() => {
                input = Some(cwd.join(arg))
            }
            _ => return Err(format!("unexpected argument: {arg}")),
        }
    }
    let mut opts = if cfg.is_some() {
        ExportOptions {
            style: settings.markdown_style.clone(),
            ..Default::default()
        }
    } else {
        settings.export.to_options()
    };
    let mut title = None;
    let mut report = None;
    let mut timeout = 120;
    let mut max_height = 12000;
    let mut scale = f64::from(opts.image_scale);
    if let Some(c) = cfg {
        if !c.input.is_empty() {
            input.get_or_insert_with(|| base.join(c.input));
        }
        if !c.output.is_empty() {
            output.get_or_insert_with(|| base.join(c.output));
        }
        report = c.report.filter(|s| !s.is_empty()).map(|s| base.join(s));
        timeout = c.runtime.timeoutseconds.unwrap_or(120).clamp(10, 1800);
        overwrite |= c.overwrite;
        format = format.or(c.format);
        if let Some(style) = c.style {
            opts.style = style;
        }
        opts.color_theme = c.colorscheme.unwrap_or_default();
        opts.paper_size = c.paper.size.unwrap_or(opts.paper_size);
        opts.landscape = match c
            .paper
            .orientation
            .as_deref()
            .unwrap_or("portrait")
            .to_ascii_lowercase()
            .as_str()
        {
            "landscape" => true,
            "portrait" => false,
            _ => return Err("invalid orientation".into()),
        };
        let m = c.paper.margin;
        opts.margins = ExportMargins {
            top: m.top.unwrap_or(25.4),
            bottom: m.bottom.unwrap_or(25.4),
            left: m.left.unwrap_or(31.7),
            right: m.right.unwrap_or(31.7),
        };
        opts.header_preset = c.header.preset()?;
        opts.footer_preset = c.footer.preset()?;
        opts.header_custom = c.header.text;
        opts.footer_custom = c.footer.text;
        opts.html_header = c.html.header;
        opts.html_footer = c.html.footer;
        title = c.html.title;
        opts.keep_tables_together = c.layout.keeptablestogether;
        opts.keep_headings_with_next_block = c.layout.keepheadingswithnextblock;
        opts.image_content_width = c.image.contentwidth.unwrap_or(1200).clamp(320, 4000);
        scale = c.image.scale.unwrap_or(2.0).clamp(1.0, 4.0);
        max_height = c.image.maxheight.unwrap_or(12000).clamp(1000, 30000);
        opts.image_jpeg_quality = c.image.jpegquality.unwrap_or(90).clamp(1, 100);
        opts.image_format = match c
            .image
            .format
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "jpg" | "jpeg" => ImageFormat::Jpg,
            "png" | "" => ImageFormat::Png,
            _ => return Err("invalid image format".into()),
        };
    }
    let input = input.ok_or("missing input")?;
    if !input.is_file() {
        return Err(format!("not a file: {}", input.display()));
    }
    if let Some(f) = format {
        opts.format = match f.trim().to_ascii_lowercase().as_str() {
            "pdf" => ExportFormat::Pdf,
            "html" => ExportFormat::Html,
            "image" => ExportFormat::Image,
            "png" => {
                opts.image_format = ImageFormat::Png;
                ExportFormat::Image
            }
            "jpg" | "jpeg" => {
                opts.image_format = ImageFormat::Jpg;
                ExportFormat::Image
            }
            _ => return Err(format!("unsupported format: {f}")),
        };
    }
    let paper = paper_size(&opts.paper_size).ok_or("unknown paper size")?;
    let (w, h) = if opts.landscape {
        (paper.height_mm, paper.width_mm)
    } else {
        (paper.width_mm, paper.height_mm)
    };
    let m = PdfDecoration::from_options(&opts, "").margins(opts.margins);
    if !m.is_valid() || m.left + m.right >= w || m.top + m.bottom >= h {
        return Err("invalid margins".into());
    }
    let ext = file_extension(opts.format, opts.image_format);
    let mut output = output.unwrap_or_else(|| input.with_extension(ext));
    if output.is_dir() || output.as_os_str().as_encoded_bytes().ends_with(b"/") {
        output = output.join(
            input
                .with_extension(ext)
                .file_name()
                .ok_or("missing filename")?,
        );
    } else if output.extension().is_none() {
        output.set_extension(ext);
    }
    let title = title.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
        input
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    });
    Ok(Job {
        input,
        output,
        title,
        options: opts,
        overwrite,
        timeout,
        max_height,
        scale,
        config_path,
        report,
    })
}

fn prepare(path: &Path, input: &Path, overwrite: bool) -> Result<tempfile::TempPath> {
    let parent = path.parent().ok_or("invalid output")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    if let Ok(meta) = path.symlink_metadata() {
        use std::os::unix::fs::MetadataExt;
        let source = input.metadata().map_err(|e| e.to_string())?;
        if !overwrite || !meta.is_file() || (meta.dev(), meta.ino()) == (source.dev(), source.ino())
        {
            return Err(format!("refusing to replace {}", path.display()));
        }
    }
    tempfile::NamedTempFile::new_in(parent)
        .map(|f| f.into_temp_path())
        .map_err(|e| e.to_string())
}
fn publish(tmp: tempfile::TempPath, path: &Path, overwrite: bool) -> Result<()> {
    if overwrite {
        tmp.persist(path)
    } else {
        tmp.persist_noclobber(path)
    }
    .map_err(|e| e.to_string())
}

fn key(p: &Path) -> Result<PathBuf> {
    Ok(p.parent()
        .ok_or("invalid destination")?
        .canonicalize()
        .map_err(|e| e.to_string())?
        .join(p.file_name().ok_or("invalid filename")?))
}

impl Job {
    fn stage(&self, path: &Path) -> Result<tempfile::TempPath> {
        let tmp = prepare(path, &self.input, self.overwrite)?;
        if let Some(cfg) = &self.config_path {
            if key(path)? == cfg.canonicalize().map_err(|e| e.to_string())? {
                return Err("cannot overwrite export config".into());
            }
        }
        Ok(tmp)
    }

    fn write_chunks(&self, texture: gdk::Texture) -> Result<Vec<PathBuf>> {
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
        let stem = self
            .output
            .file_stem()
            .ok_or("missing filename")?
            .to_string_lossy();
        let mut staged = Vec::new();
        for (i, chunk) in pixels.chunks(stride * self.max_height as usize).enumerate() {
            let path = self.output.with_file_name(format!(
                "{stem}-{:02}.{}",
                i + 1,
                self.options.image_format.id()
            ));
            let tmp = self.stage(&path)?;
            if let Some(report) = &self.report {
                if key(report)? == key(&path)? {
                    return Err("report conflicts with image".into());
                }
            }
            let part = gdk::MemoryTexture::new(
                width,
                (chunk.len() / stride) as i32,
                gdk::MemoryFormat::B8g8r8a8Premultiplied,
                &glib::Bytes::from(chunk),
                stride,
            );
            write_image(
                part.upcast_ref(),
                self.options.image_format,
                self.options.image_jpeg_quality as u8,
                &tmp,
            )?;
            staged.push((path, tmp));
        }
        staged
            .into_iter()
            .map(|(path, tmp)| {
                publish(tmp, &path, self.overwrite)?;
                Ok(path)
            })
            .collect()
    }
}

fn execute(job: Job, settings: AppSettings) -> Result<()> {
    let temp = job.stage(&job.output)?;
    let report = if let Some(path) = &job.report {
        let tmp = job.stage(path)?;
        if key(path)? == key(&job.output)? {
            return Err("report and output must be different files".into());
        }
        Some(tmp)
    } else {
        None
    };
    let markdown = detect(&read_document(&job.input).map_err(|e| e.to_string())?.bytes).decoded;
    adw::init().map_err(|e| e.to_string())?;
    // WebKit derives its accessibility bus name from the default application.
    // Flatpak checks this prefix even for an invisible export window.
    let application = gtk::gio::Application::new(
        Some(app::APP_ID),
        gtk::gio::ApplicationFlags::NON_UNIQUE,
    );
    application.set_default();
    let root = app::editor_resources_root();
    if !root.join("index.html").is_file() {
        return Err(format!("missing editor resources: {}", root.display()));
    }
    styles::init(&[app::styles_root(), app::user_themes_dir()]);
    let options = &job.options;
    let catalog = styles::global();
    let current = styles::resolve_theme_id(
        &catalog,
        settings.follow_system_theme,
        adw::StyleManager::default().is_dark(),
        &settings.color_theme,
        &settings.default_light_theme_id,
        &settings.default_dark_theme_id,
    );
    let theme = catalog
        .theme(options.resolve_color_theme(current.as_deref()))
        .map(|t| t.css.as_str())
        .unwrap_or("");
    let mut style = catalog.apply_styles_payload(&options.style, theme, false);
    crate::ui::editor_settings::apply_host_style_overrides(&mut style);
    if let Some(serde_json::Value::String(css)) = style.get_mut("baseCss") {
        css.push_str(&crate::fonts::css());
    }
    let payload = export_request_payload(
        options,
        &default_typography(settings.visual_cjk_auto_spacing),
        theme,
        &job.title,
    );
    drop(catalog);
    let context = build_context(&root);
    let editor = EditorWebView::new(&context);
    let bay = Rc::new(RenderBay::new());
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(editor.widget()));
    overlay.add_overlay(bay.widget());
    let window = gtk::Window::builder()
        .child(&overlay)
        .default_width(800)
        .default_height(600)
        .decorated(false)
        .opacity(0.0)
        .focusable(false)
        .build();
    let loop_ = glib::MainLoop::new(None, false);
    let outcome = Rc::new(RefCell::new(None));
    let warnings = Rc::new(RefCell::new(Vec::new()));
    let id = "cli";
    let end = {
        let result = outcome.clone();
        let main = loop_.clone();
        move |status: Result<()>| {
            *result.borrow_mut() = Some(status);
            main.quit();
        }
    };
    let view = editor.clone();
    let path = temp.to_path_buf();
    let input = job.input.clone();
    let title = job.title.clone();
    let opts = options.clone();
    let notes = warnings.clone();
    let image = Rc::new(RefCell::new(None));
    let captured = image.clone();
    let scale = job.scale;
    let phase = Cell::new(0);
    let handle = move |msg: crate::bridge::messages::EditorMessage| match (
        phase.get(),
        msg.message_type,
    ) {
        (0, EditorMessageType::Ready) => {
            phase.set(1);
            view.post_to_editor(&HostMessage::apply_styles(id, style.clone()));
        }
        (1, EditorMessageType::StylesApplied) => {
            phase.set(2);
            view.post_to_editor(&HostMessage::load_document(id,json!({"markdown":markdown,"documentType":"markdown","readOnly":true,"initialDirty":false,"restoreViewState":false})));
        }
        (2, EditorMessageType::DocumentLoaded) if msg.document_id == id => {
            phase.set(3);
            view.post_to_editor(&HostMessage::command_with_request(
                id,
                0,
                json!({"command":"exportDocument","text":payload}),
                Some(id),
            ));
        }
        (3, EditorMessageType::ExportContent) if msg.request_id.as_deref() == Some(id) => {
            phase.set(4);
            let Some(html) = msg
                .payload
                .as_ref()
                .and_then(|p| p["html"].as_str())
                .filter(|h| !h.is_empty())
            else {
                return end(Err("empty editor response".into()));
            };
            let embedded = embed_local_images(html, input.parent());
            if embedded.unresolved > 0 {
                notes
                    .borrow_mut()
                    .push(format!("{} unresolved local images", embedded.unresolved));
            }
            let html = embedded.html;
            let done = end.clone();
            match opts.format {
                ExportFormat::Html => done(std::fs::write(&path, html).map_err(|e| e.to_string())),
                ExportFormat::Pdf => render_pdf(
                    &context,
                    &bay,
                    PdfRequest {
                        html,
                        paper: paper_size(&opts.paper_size).unwrap(),
                        landscape: opts.landscape,
                        margins: opts.margins,
                        out: path.clone(),
                        print_friendly: false,
                        decoration: Some(PdfDecoration::from_options(&opts, &title)),
                    },
                    Box::new(move |r| done(r.map(|_| ()))),
                ),
                ExportFormat::Image => {
                    let captured = captured.clone();
                    snapshot_image(
                        &context,
                        &bay,
                        html,
                        &opts,
                        scale,
                        Box::new(move |result| {
                            done(result.map(|texture| *captured.borrow_mut() = Some(texture)));
                        }),
                    );
                }
            }
        }
        _ => {}
    };
    editor.connect_message(handle);
    let timer = loop_.clone();
    let deadline =
        glib::timeout_add_local_once(std::time::Duration::from_secs(job.timeout), move || {
            timer.quit()
        });
    window.present();
    editor.load_editor_page();
    loop_.run();
    window.close();
    let Some(status) = outcome.take() else {
        return Err("export timed out".into());
    };
    deadline.remove();
    status?;
    let outputs = match image.take() {
        Some(texture) if texture.height() as u32 > job.max_height => job.write_chunks(texture)?,
        other => {
            if let Some(texture) = other {
                write_image(
                    &texture,
                    options.image_format,
                    options.image_jpeg_quality as u8,
                    &temp,
                )?;
            }
            publish(temp, &job.output, job.overwrite)?;
            vec![job.output.clone()]
        }
    };
    let warnings = warnings.take();
    for warning in &warnings {
        eprintln!("{warning}");
    }
    let summary = json!({"success":true,"input":job.input,"output":job.output,"outputs":outputs,"format":options.format.id(),"warnings":warnings});
    if let (Some(path), Some(tmp)) = (job.report, report) {
        std::fs::write(&tmp, summary.to_string()).map_err(|e| e.to_string())?;
        publish(tmp, &path, job.overwrite)?;
    }
    println!("{summary}");
    Ok(())
}

pub(crate) fn run(args: &[String]) -> glib::ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return glib::ExitCode::SUCCESS;
    }
    let settings = load_settings(&app::settings_path());
    let job = match parse(args, &settings) {
        Ok(job) => job,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return glib::ExitCode::FAILURE;
        }
    };
    match execute(job, settings) {
        Ok(()) => glib::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            glib::ExitCode::new(if e == "export timed out" { 7 } else { 5 })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_relative_paths_and_explicit_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("测试.md");
        std::fs::write(&input, "内容").unwrap();
        let cfg = dir.path().join("job.json");
        std::fs::write(&cfg,r#"{"Input":"测试.md","Output":"images/","format":"pdf","image":{"scale":1.5,"MaxHeight":2000},"report":"result.json"}"#).unwrap();
        let job = parse(
            &[
                "export".into(),
                "-c".into(),
                cfg.display().to_string(),
                "--format".into(),
                "jpg".into(),
            ],
            &AppSettings::default(),
        )
        .unwrap();
        assert_eq!(job.input, input);
        assert_eq!(job.output, dir.path().join("images/测试.jpg"));
        assert_eq!(job.report, Some(dir.path().join("result.json")));
        assert_eq!(job.scale, 1.5);
        assert_eq!(job.max_height, 2000);
    }

    #[test]
    fn never_overwrite_source_alias_or_late_destination() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.md");
        let out = dir.path().join("result.html");
        std::fs::write(&input, "source").unwrap();
        let staged = prepare(&out, &input, false).unwrap();
        std::fs::hard_link(&input, &out).unwrap();
        assert!(prepare(&out, &input, true).is_err());
        assert!(publish(staged, &out, false).is_err());
        assert_eq!(std::fs::read(&out).unwrap(), b"source");
    }

    #[test]
    fn rejects_invalid_export_arguments() {
        let input = tempfile::NamedTempFile::new().unwrap();
        for extra in [
            vec!["--format", "typo"],
            vec!["--config"],
            vec!["--output"],
            vec!["--unknown"],
        ] {
            let mut args = vec!["export".into(), input.path().display().to_string()];
            args.extend(extra.into_iter().map(String::from));
            assert!(parse(&args, &AppSettings::default()).is_err());
        }
    }
}
