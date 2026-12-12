use std::cell::RefCell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::{load_settings, AppSettings};
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    activate_command, find_active_editor, find_all_matching, find_button, js, select, step,
    wait_status,
};
use super::{Scratch, Session};

const ORIGINAL: &str = "fn main(){let answer=42;}";
const FORMATTED: &str = "fn main() {\n    let answer = 42;\n}";
const FIXTURE: &str = r#"#!/bin/sh
if [ "$1" = "--version" ]; then
    printf 'rustfmt fixture\n'
    exit 0
fi
input=$(cat)
case "$input" in
  *slowprobe*) while [ ! -f "$0.release" ]; do sleep 0.025; done ;;
esac
printf 'fn main() {\n    let answer = 42;\n}\n'
"#;

struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    executable: PathBuf,
    simulated: bool,
}

fn wait_probe(
    session: &Rc<Session>,
    rust: adw::ExpanderRow,
    remaining: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    let ready = !find_all_matching(&rust, &|widget| {
        widget.downcast_ref::<adw::ActionRow>().is_some_and(|row| {
            row.subtitle()
                .as_deref()
                .is_some_and(|subtitle| subtitle.starts_with("rustfmt "))
        })
    })
    .is_empty();
    if ready {
        next(session);
    } else if remaining == 0 {
        session.fail("rustfmt 版本探测没有返回");
    } else {
        step(session, 100, move |session| {
            wait_probe(session, rust, remaining - 1, next)
        });
    }
}

fn manage(session: &Rc<Session>, context: Rc<Context>) {
    activate_command(&context.window, "codeFormatterManager");
    let manager = gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|entry| entry.downcast::<adw::Window>().ok())
        .find(|window| window.is_visible() && window.title().as_deref() == Some("代码格式化器"));
    let Some(manager) = manager else {
        session.fail("没有打开代码格式化器管理窗口");
        return;
    };
    let rust = find_all_matching(&manager, &|widget| {
        widget
            .downcast_ref::<adw::ExpanderRow>()
            .is_some_and(|row| row.title() == "rustfmt")
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<adw::ExpanderRow>().ok());
    let Some(rust) = rust else {
        session.fail("没有 rustfmt 设置行");
        return;
    };
    rust.set_expanded(true);
    let entry = find_all_matching(&rust, &|widget| widget.is::<adw::EntryRow>())
        .into_iter()
        .find_map(|widget| widget.downcast::<adw::EntryRow>().ok());
    let Some(entry) = entry else {
        session.fail("没有工具路径输入框");
        return;
    };
    entry.set_text(&context.executable.to_string_lossy());
    entry.emit_by_name::<()>("apply", &[]);
    let settings = load_settings(&markleaf::app::settings_path());
    if settings
        .code_formatter_paths
        .get("rustfmt")
        .map(String::as_str)
        != context.executable.to_str()
    {
        session.fail("自定义格式化器路径没有写入设置");
        return;
    }
    let sql = find_all_matching(&manager, &|widget| {
        widget
            .downcast_ref::<adw::ComboRow>()
            .is_some_and(|row| row.title() == "SQL 方言")
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<adw::ComboRow>().ok());
    let Some(sql) = sql else {
        session.fail("没有 SQL 方言选择");
        return;
    };
    sql.set_selected(1);
    if load_settings(&markleaf::app::settings_path()).sql_formatter_dialect != "postgres" {
        session.fail("SQL 方言没有写入设置");
        return;
    }
    let Some(probe) = find_button(&rust, "探测") else {
        session.fail("没有探测按钮");
        return;
    };
    probe.emit_clicked();
    wait_probe(session, rust, 55, move |session| {
        manager.close();
        let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
            session.fail("没有活动 WebView");
            return;
        };
        select(session, webview.clone(), ORIGINAL, 10, 10, move |session| {
            activate_command(&context.window, "formatCodeBlock");
            wait_status(
                session,
                context.window.clone(),
                "已格式化",
                50,
                move |session| {
                    read_code(session, webview.clone(), move |session, text| {
                        if text != FORMATTED {
                            session.fail(format!("WebKit 中的代码格式化结果不匹配 {text:?}"));
                        } else if context.simulated {
                            verify_stale_reply(session, context, webview);
                        } else {
                            session.finish(Ok(()));
                        }
                    });
                },
            );
        });
    });
}

fn read_code(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static,
) {
    js(
        session,
        webview,
        "document.querySelector('.ProseMirror')?.editor.state.doc.firstChild?.textContent ?? null",
        next,
    );
}

const EDIT_AT_BLOCK_END: &str = r#"((text) => {
  const editor = document.querySelector('.ProseMirror').editor;
  const end = editor.state.selection.$from.end();
  editor.view.dispatch(editor.state.tr.insertText(text, end));
  return true;
})"#;

fn edit_at_block_end(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    text: &str,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    let script = format!(
        "{EDIT_AT_BLOCK_END}({})",
        serde_json::to_string(text).unwrap()
    );
    js(session, webview, &script, move |session, _| next(session));
}

fn verify_stale_reply(session: &Rc<Session>, context: Rc<Context>, webview: Rc<webkit::WebView>) {
    edit_at_block_end(session, webview.clone(), "\n// slowprobe", move |session| {
        select(
            session,
            webview.clone(),
            "slowprobe",
            1,
            1,
            move |session| {
                let window = context.window.clone();
                activate_command(&window, "formatCodeBlock");
                wait_status(
                    session,
                    window.clone(),
                    "正在格式化代码…",
                    25,
                    move |session| {
                        edit_at_block_end(
                            session,
                            webview.clone(),
                            "\n// latest edit",
                            move |session| {
                                step(session, 180, move |session| {
                                    let release = context.executable.with_extension("release");
                                    fs::write(release, "")
                                        .expect("release the simulated formatter");
                                    wait_status(
                                        session,
                                        window,
                                        "格式化失败",
                                        40,
                                        move |session| {
                                            read_code(session, webview, move |session, text| {
                                                let _keep_fixture = context;
                                                if text.as_str().is_some_and(|code| {
                                                    code.ends_with("// latest edit")
                                                }) {
                                                    session.finish(Ok(()));
                                                } else {
                                                    session.fail(format!(
                                                        "格式化旧结果覆盖了编辑中的代码 {text:?}"
                                                    ));
                                                }
                                            });
                                        },
                                    );
                                });
                            },
                        );
                    },
                );
            },
        );
    });
}

pub fn run(session: &Rc<Session>) {
    let scratch = Scratch::new("code-formatters");
    let real_formatter = std::env::var_os("MARKLEAF_PROBE_RUSTFMT");
    let simulated = real_formatter.is_none();
    let executable = if let Some(path) = real_formatter {
        PathBuf::from(path)
    } else {
        let path = scratch.path().join("test formatter");
        fs::write(&path, FIXTURE).expect("write formatter fixture");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
            .expect("make formatter fixture executable");
        path
    };

    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.code-formatters")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(None::<&gio::Cancellable>)
        .expect("register probe");
    let settings = Rc::new(RefCell::new(AppSettings {
        display_language: "zh-Hans".into(),
        ..AppSettings::default()
    }));
    settings
        .borrow_mut()
        .code_formatter_paths
        .insert("rustfmt".into(), "/nonexistent/formatter".into());
    let windows = Rc::new(RefCell::new(Vec::new()));
    let web = build_context(&markleaf::app::editor_resources_root());
    let window = AppWindow::new(&app, &web, settings, windows.clone());
    windows.borrow_mut().push(window.clone());
    let fence = "\x60\x60\x60";
    window.open_document_recovered(None, format!("{fence}rust\n{ORIGINAL}\n{fence}\n"));
    window.present();

    let context = Rc::new(Context {
        _scratch: scratch,
        window: window.clone(),
        executable,
        simulated,
    });
    wait_status(session, window, "已加载", 60, move |session| {
        manage(session, context)
    });
}
