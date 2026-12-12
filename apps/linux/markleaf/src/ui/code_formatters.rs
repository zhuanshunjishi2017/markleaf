use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Value};

use crate::data::code_formatters::{
    self as service, FormatError, ProcessError, ResolveError, Tool,
};
use crate::ui::window::AppWindow;

pub(crate) fn show(owner: &Rc<AppWindow>) {
    let window = adw::Window::builder()
        .title(owner.tr_text("代码格式化器"))
        .transient_for(&owner.settings_dialog_parent())
        .modal(true)
        .default_width(640)
        .default_height(675)
        .build();
    let body = gtk::Box::new(gtk::Orientation::Vertical, 14);
    body.set_margin_top(16);
    body.set_margin_bottom(16);
    body.set_margin_start(16);
    body.set_margin_end(16);

    let tools = adw::PreferencesGroup::new();
    tools.set_description(Some(
        &owner.tr_text("可选择本机已安装的格式化器。留空时，MarkLeaf 会自动查找。"),
    ));
    for tool in service::TOOLS {
        tools.add(&tool_row(owner, &window, tool));
    }
    body.append(&tools);

    let names: Vec<_> = service::DIALECTS.iter().map(|(_, name)| *name).collect();
    let dialect = owner.settings().borrow().sql_formatter_dialect.clone();
    let selected = service::DIALECTS
        .iter()
        .position(|(id, _)| *id == dialect)
        .unwrap_or(0);
    let sql = adw::ComboRow::builder()
        .title(owner.tr_text("SQL 方言"))
        .model(&gtk::StringList::new(&names))
        .selected(selected as u32)
        .build();
    let settings_owner = Rc::downgrade(owner);
    sql.connect_selected_notify(move |row| {
        let Some(owner) = settings_owner.upgrade() else {
            return;
        };
        if let Some((dialect, _)) = service::DIALECTS.get(row.selected() as usize) {
            owner.settings().borrow_mut().sql_formatter_dialect = (*dialect).into();
            persist(&owner);
        }
    });
    let options = adw::PreferencesGroup::new();
    options.add(&sql);
    body.append(&options);

    let scroller = gtk::ScrolledWindow::builder()
        .child(&body)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&scroller));
    window.set_content(Some(&toolbar));
    owner.refresh_code_formatters();
    window.present();
}

fn tool_row(owner: &Rc<AppWindow>, window: &adw::Window, tool: &'static Tool) -> adw::ExpanderRow {
    let expander = adw::ExpanderRow::builder().title(tool.name).build();
    refresh_summary(owner, &expander, tool);
    let path = adw::EntryRow::builder()
        .title(owner.tr_text("可执行文件路径"))
        .show_apply_button(true)
        .build();
    let configured = owner
        .settings()
        .borrow()
        .code_formatter_paths
        .get(tool.id)
        .cloned()
        .unwrap_or_default();
    path.set_text(&configured);
    expander.add_row(&path);

    let status = adw::ActionRow::builder()
        .title(owner.tr_text("格式化器探针"))
        .subtitle_lines(2)
        .build();
    let probe = gtk::Button::with_label(&owner.tr_text("探测"));
    probe.set_valign(gtk::Align::Center);
    let website = gtk::LinkButton::with_label(tool.homepage, &owner.tr_text("官网"));
    website.set_valign(gtk::Align::Center);
    status.add_suffix(&website);
    status.add_suffix(&probe);
    expander.add_row(&status);

    let browse = gtk::Button::with_label(&owner.tr_text("浏览…"));
    browse.set_valign(gtk::Align::Center);
    path.add_suffix(&browse);
    let window_ref = window.downgrade();
    let entry_ref = path.downgrade();
    let title = owner.tr_text("选择格式化器");
    browse.connect_clicked(move |_| {
        let (Some(window), Some(entry)) = (window_ref.upgrade(), entry_ref.upgrade()) else {
            return;
        };
        let dialog = gtk::FileDialog::builder().title(&title).build();
        dialog.open(Some(&window), None::<&gio::Cancellable>, move |result| {
            if let Some(path) = result.ok().and_then(|result| result.path()) {
                entry.set_text(&path.to_string_lossy());
                entry.emit_by_name::<()>("apply", &[]);
            }
        });
    });

    let settings_owner = Rc::downgrade(owner);
    let summary_ref = expander.downgrade();
    let status_ref = status.downgrade();
    path.connect_apply(move |row| {
        let (Some(owner), Some(summary)) = (settings_owner.upgrade(), summary_ref.upgrade()) else {
            return;
        };
        let value = row.text();
        let value = value.trim();
        let settings = owner.settings();
        if value.is_empty() {
            settings.borrow_mut().code_formatter_paths.remove(tool.id);
        } else {
            settings
                .borrow_mut()
                .code_formatter_paths
                .insert(tool.id.into(), value.into());
        }
        persist(&owner);
        owner.refresh_code_formatters();
        refresh_summary(&owner, &summary, tool);
        if let Some(status) = status_ref.upgrade() {
            status.set_subtitle("");
        }
    });

    let settings_owner = Rc::downgrade(owner);
    let summary_ref = expander.downgrade();
    let status_ref = status.downgrade();
    probe.connect_clicked(move |button| {
        let (Some(owner), Some(summary), Some(status)) = (
            settings_owner.upgrade(),
            summary_ref.upgrade(),
            status_ref.upgrade(),
        ) else {
            return;
        };
        refresh_summary(&owner, &summary, tool);
        owner.refresh_code_formatters();
        let settings = owner.settings();
        let settings = settings.borrow();
        let saved = settings.code_formatter_paths.get(tool.id).cloned();
        let launch = service::resolve(tool, &settings.code_formatter_paths);
        drop(settings);
        let launch = match launch {
            Ok(launch) => launch,
            Err(error) => {
                status.set_subtitle(&resolve_message(&owner, error));
                return;
            }
        };
        button.set_sensitive(false);
        status.set_subtitle(&owner.tr_text("探测中…"));
        let owner = Rc::downgrade(&owner);
        let status = status.downgrade();
        let button = button.downgrade();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || service::probe(tool, &launch)).await;
            let (Some(owner), Some(status), Some(button)) =
                (owner.upgrade(), status.upgrade(), button.upgrade())
            else {
                return;
            };
            button.set_sensitive(true);
            if owner.settings().borrow().code_formatter_paths.get(tool.id) != saved.as_ref() {
                return;
            }
            let message = match result {
                Ok(Ok(version)) if version.is_empty() => owner.tr_text("已安装"),
                Ok(Ok(version)) => version,
                Ok(Err(error)) => process_message(&owner, error),
                Err(_) => owner.tr_text("探测失败。"),
            };
            status.set_subtitle(&glib::markup_escape_text(&message));
        });
    });
    expander
}

fn refresh_summary(owner: &AppWindow, row: &adw::ExpanderRow, tool: &Tool) {
    let settings = owner.settings();
    let availability = match service::resolve(tool, &settings.borrow().code_formatter_paths) {
        Ok(launch) => {
            row.set_tooltip_text(Some(&launch.path().to_string_lossy()));
            owner.tr_text("已安装")
        }
        Err(error) => {
            row.set_tooltip_text(None);
            resolve_message(owner, error)
        }
    };
    row.set_subtitle(&glib::markup_escape_text(&format!(
        "{} · {availability}",
        tool.languages.join(", ")
    )));
}

fn persist(owner: &AppWindow) {
    crate::app::persist_settings(&owner.settings().borrow());
}

fn resolve_message(owner: &AppWindow, error: ResolveError) -> String {
    match error {
        ResolveError::NotInstalled => owner.tr_text("未安装"),
        ResolveError::InvalidCustomPath => owner.tr_text("自定义路径无效"),
        ResolveError::MissingJava => owner.tr_text("已配置 JAR，但缺少 Java 运行时"),
    }
}

fn process_message(owner: &AppWindow, error: ProcessError) -> String {
    match error {
        ProcessError::Timeout => owner.tr_text("格式化器运行超时。"),
        ProcessError::InvalidOutput => owner.tr_text("格式化器返回的内容无效。"),
        ProcessError::OutputLimit => owner.tr_text("格式化结果超过大小限制。"),
        ProcessError::Io(error) => owner.tr_fmt("无法运行格式化器：%@", &[&error]),
        ProcessError::Exit(message) => {
            let normalized = message.to_ascii_lowercase();
            if normalized.contains("can't locate file/homedir.pm") {
                owner.tr_text("缺少 Perl 模块 File::HomeDir，无法格式化 LaTeX 代码。")
            } else if normalized.contains("no java runtime")
                || normalized.contains("java runtime could not be located")
            {
                owner.tr_text("Java 运行时不可用，无法格式化 Java 代码。")
            } else {
                message
            }
        }
    }
}

pub(super) fn result_payload(
    owner: &AppWindow,
    result: Option<Result<Option<String>, FormatError>>,
    stale: bool,
) -> (String, Value) {
    let failure = |message: String| {
        (
            owner.tr_text("格式化失败"),
            json!({ "status": "failed", "message": message }),
        )
    };
    if stale {
        return failure(owner.tr_text("文档已更改，请重新格式化。"));
    }
    match result {
        Some(Ok(Some(code))) => {
            let payload = json!({ "status": "formatted", "code": code });
            // Escaping control characters can expand valid UTF-8 before transmission.
            // Leave space for the request/document IDs and envelope fields.
            if serde_json::to_vec(&payload)
                .is_ok_and(|bytes| bytes.len() <= crate::bridge::protocol::MAX_MESSAGE_BYTES - 1024)
            {
                (owner.tr_text("已格式化"), payload)
            } else {
                failure(owner.tr_text("格式化结果超过大小限制。"))
            }
        }
        Some(Ok(None)) => (
            owner.tr_text("代码格式已是最新"),
            json!({ "status": "unchanged" }),
        ),
        Some(Err(FormatError::Unsupported)) => failure(owner.tr_text("此语言没有可用的格式化器。")),
        Some(Err(FormatError::Resolve(error))) => failure(resolve_message(owner, error)),
        Some(Err(FormatError::Process(error))) => failure(process_message(owner, error)),
        None => failure(owner.tr_text("格式化失败")),
    }
}
