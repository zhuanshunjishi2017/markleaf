// 场景 preferences:五页偏好设置窗口(文件 / 编辑器 / 外观 / 通用 / 图片)。
//   窗口从「文件 › 首选项…」打开,五页齐全、停在「文件」;
//   开关立即生效并存盘(自动保存文件 → settings.json 的 autoSaveEnabled);
//   外观页关掉代码高亮,活动标签的页面里代码 token 跟着消失(设置发到所有标签);
//   图片页的默认目录用输入行写入,存盘;
//   「恢复默认设置」先确认,确认后所有页面回到默认(自动保存关掉),窗口在同一页重开;
//   切标签保存:改脏第一个标签后切走,文件按设置写出去;
//   自动保存:打开后按快照间隔把脏文档写盘;
//   显示语言切到 English:偏好窗口按新语言重建,标题与页面名都是英文。
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{activate_command, find_active_editor, js, step};
use super::{Scratch, Session};

macro_rules! expect_eq {
    ($session:expr, $actual:expr, $expected:expr, $($arg:tt)+) => {
        if $actual != $expected {
            $session.fail(format!("{}:实际 {:?},应为 {:?}", format!($($arg)+), $actual, $expected));
            return;
        }
    };
}

macro_rules! expect {
    ($session:expr, $condition:expr, $($arg:tt)+) => {
        if !($condition) {
            $session.fail(format!($($arg)+));
            return;
        }
    };
}

const DOCUMENT: &str = "# 偏好设置\n\n正文段落,用来加粗。\n\n```js\nconst answer = 42;\n```\n";

/// 页面里能看到的状态:代码高亮 token 数。
const STATE: &str = r#"(() => ({
  codeTokens: document.querySelectorAll('.ProseMirror .ml-code-keyword, .ProseMirror .ml-code-string, .ProseMirror .ml-code-number').length,
  text: document.querySelector('.ProseMirror')?.textContent ?? '',
}))()"#;

struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    document: PathBuf,
    second: PathBuf,
    pictures: PathBuf,
    settings_path: PathBuf,
}

/// 偏好设置窗口(独立顶层,和主窗口并列)。
fn preferences_window() -> Option<adw::PreferencesWindow> {
    gtk::Window::list_toplevels().into_iter().find_map(|widget| {
        widget
            .downcast::<adw::PreferencesWindow>()
            .ok()
            .filter(|window| window.is_mapped())
    })
}

fn find_switch(root: &impl IsA<gtk::Widget>, title: &str) -> Option<adw::SwitchRow> {
    super::widgets::find_all_matching(root, &|widget| {
        widget
            .downcast_ref::<adw::SwitchRow>()
            .is_some_and(|row| row.title() == title)
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<adw::SwitchRow>().ok())
}

fn find_action(root: &impl IsA<gtk::Widget>, title: &str) -> Option<adw::ActionRow> {
    super::widgets::find_all_matching(root, &|widget| {
        widget
            .downcast_ref::<adw::ActionRow>()
            .is_some_and(|row| row.title() == title)
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<adw::ActionRow>().ok())
}

fn find_combo(root: &impl IsA<gtk::Widget>, title: &str) -> Option<adw::ComboRow> {
    super::widgets::find_all_matching(root, &|widget| {
        widget
            .downcast_ref::<adw::ComboRow>()
            .is_some_and(|row| row.title() == title)
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<adw::ComboRow>().ok())
}

fn find_entry(root: &impl IsA<gtk::Widget>, title: &str) -> Option<adw::EntryRow> {
    super::widgets::find_all_matching(root, &|widget| {
        widget
            .downcast_ref::<adw::EntryRow>()
            .is_some_and(|row| row.title() == title)
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<adw::EntryRow>().ok())
}

fn find_spin(root: &impl IsA<gtk::Widget>, title: &str) -> Option<adw::SpinRow> {
    super::widgets::find_all_matching(root, &|widget| {
        widget
            .downcast_ref::<adw::SpinRow>()
            .is_some_and(|row| row.title() == title)
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<adw::SpinRow>().ok())
}

fn page_names(window: &adw::PreferencesWindow) -> Vec<String> {
    super::widgets::find_all_matching(window, &|widget| widget.type_() == adw::PreferencesPage::static_type())
        .into_iter()
        .filter_map(|widget| widget.downcast::<adw::PreferencesPage>().ok())
        .filter_map(|page| page.name().map(|name| name.to_string()))
        .collect()
}

fn visible_page_name(window: &adw::PreferencesWindow) -> String {
    window
        .visible_page()
        .and_then(|page| page.name().map(|name| name.to_string()))
        .unwrap_or_default()
}

/// 等 `ready` 成立(每 120ms 一次)再继续。
fn wait_for(
    session: &Rc<Session>,
    what: &'static str,
    attempts: u32,
    ready: impl Fn() -> bool + 'static,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("没有在限定时间内等到:{what}"));
        return;
    }
    if ready() {
        next(session);
    } else {
        step(session, 120, move |session| wait_for(session, what, attempts - 1, ready, next));
    }
}

/// 读活动标签页面里的状态交给 `next`。
fn read_state(session: &Rc<Session>, window: Rc<AppWindow>, next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static) {
    let Some(webview) = find_active_editor(window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    js(session, webview, STATE, next);
}

/// 在活动编辑器里执行一段脚本,把结果交给 `next`。
fn edit_js(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    script: &'static str,
    next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static,
) {
    let Some(webview) = find_active_editor(window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    js(session, webview, script, next);
}

/// 在文档开头插入一个字符(直接走内核的 ProseMirror 事务,不依赖键盘焦点)。
const TYPE_MARK: &str = r#"(() => {
  const element = document.querySelector('.ProseMirror');
  const view = element && element.editor ? element.editor.view : null;
  if (!view) return { edited: false };
  view.dispatch(view.state.tr.insertText(__MARK__, 1));
  return { edited: true };
})()"#;

/// 等页面里的布尔表达式为 true(每 150ms 一次)。
fn wait_js(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    script: &'static str,
    what: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("没有在限定时间内等到:{what}"));
        return;
    }
    let Some(webview) = find_active_editor(window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    js(session, webview, script, move |session, value| {
        if value == true {
            next(session);
        } else {
            step(session, 150, move |session| wait_js(session, window, script, what, attempts - 1, next));
        }
    });
}

/// 打开偏好窗口并检查五页。
fn open_preferences(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 偏好设置:打开");
    activate_command(&context.window, "showPreferences");
    wait_for(session, "偏好设置窗口", 60, || preferences_window().is_some(), move |session| {
        let window = preferences_window().expect("偏好窗口已出现");
        expect_eq!(session, window.title().map(|title| title.to_string()).unwrap_or_default(), "首选项", "偏好窗口标题");
        expect_eq!(session, visible_page_name(&window), "file", "默认停在文件页");
        expect_eq!(session, page_names(&window), ["file", "editor", "appearance", "general", "images"], "五页齐全");
        toggle_autosave(session, context);
    });
}

/// 打开「自动保存文件」,设置立刻存盘。
fn toggle_autosave(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 偏好设置:自动保存开关");
    let window = preferences_window().expect("偏好窗口");
    let Some(switch) = find_switch(&window, "自动保存文件") else {
        session.fail("文件页里找不到「自动保存文件」");
        return;
    };
    let mode = find_combo(&window, "外部文件打开方式").expect("文件页外部文件打开方式");
    expect!(session, mode.selected() == 0, "默认应在新窗口中打开");
    let multi = find_switch(&window, "启用多标签页").expect("多标签开关");
    let page = multi.ancestor(adw::PreferencesPage::static_type()).and_downcast::<adw::PreferencesPage>();
    expect!(session, page.and_then(|page| page.name()).as_deref() == Some("editor"), "多标签开关应在编辑器页");
    let workspace = find_combo(&window, "工作区文件打开方式").expect("工作区打开方式");
    expect!(session, multi.is_active() && workspace.selected() == 0, "默认应启用多标签和工作区新标签");
    workspace.set_selected(1);
    mode.set_selected(1);
    let bar = super::widgets::find_of_type(context.window.gtk_window(), adw::TabBar::static_type()).unwrap();
    multi.set_active(false);
    expect!(session, !bar.is_visible() && context.window.gtk_window().title().is_some_and(|title| title.contains(".md")),
        "关闭多标签应隐藏标签栏并显示当前文档标题");
    expect!(session, !workspace.is_sensitive() && workspace.selected() == 0, "单文档模式应禁用工作区选项");
    expect!(session, mode.model().unwrap().n_items() == 2 && mode.selected() == 1, "新标签应回退到当前标签");
    multi.set_active(true);
    expect!(session, bar.is_visible() && context.window.gtk_window().title().as_deref() == Some("MarkLeaf"),
        "启用多标签应恢复标签栏和应用标题");
    expect!(session, workspace.is_sensitive() && workspace.selected() == 1 && mode.selected() == 2, "应保留工作区选择和外部打开回退");

    expect!(session, !switch.is_active(), "自动保存默认应关着");
    switch.set_active(true);
    let settings_path = context.settings_path.clone();
    wait_for(session, "自动保存写入设置文件", 40, move || {
        std::fs::read_to_string(&settings_path).is_ok_and(|text| text.contains("\"autoSaveEnabled\": true") && text.contains("\"externalFileOpenMode\": \"currentWindow\""))
    }, move |session| code_highlight(session, context));
}

/// 外观页关掉代码高亮:设置发到活动标签,代码 token 消失。
fn code_highlight(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 偏好设置:代码高亮");
    let Some(window) = preferences_window() else {
        session.fail("偏好窗口不见了");
        return;
    };
    window.set_visible_page_name("appearance");
    let Some(switch) = find_switch(&window, "显示代码高亮") else {
        session.fail("外观页里找不到「显示代码高亮」");
        return;
    };
    expect!(session, switch.is_active(), "代码高亮默认应开着");
    read_state(session, context.window.clone(), move |session, state| {
        expect!(session, state["codeTokens"].as_u64().unwrap_or(0) > 0, "前提:代码块应有高亮 token:{state}");
        switch.set_active(false);
        wait_js(
            session,
            context.window.clone(),
            "document.querySelectorAll('.ProseMirror .ml-code-keyword, .ProseMirror .ml-code-string, .ProseMirror .ml-code-number').length === 0",
            "代码 token 消失",
            60,
            move |session| visual_settings(session, context),
        );
    });
}


/// 标题为 `title` 的子窗口(可视化 / 字体 / Markdown 行为;与偏好窗口同为 AdwWindow)。
fn subwindow(title: &str) -> Option<adw::Window> {
    gtk::Window::list_toplevels().into_iter().find_map(|widget| {
        widget
            .downcast::<adw::Window>()
            .ok()
            .filter(|window| window.is_mapped() && window.title().is_some_and(|value| value == title))
    })
}

/// 点子窗口的「完成」。
fn click_done(session: &Rc<Session>, window: &adw::Window) {
    let done = super::widgets::find_all_matching(window, &|widget| {
        widget
            .downcast_ref::<gtk::Button>()
            .is_some_and(|button| button.label().as_deref() == Some("完成"))
    });
    match done.into_iter().find_map(|widget| widget.downcast::<gtk::Button>().ok()) {
        Some(button) => button.emit_clicked(),
        None => session.fail("子窗口里找不到「完成」"),
    }
}

/// 等设置文件包含 `needle`。
fn wait_settings(session: &Rc<Session>, context: Rc<Context>, needle: &'static str, what: &'static str, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let path = context.settings_path.clone();
    wait_for(session, what, 60, move || {
        std::fs::read_to_string(&path).is_ok_and(|text| text.contains(needle))
    }, move |session| next(session, context));
}

/// 可视化子窗口:把行高调到 2.5,完成后写入设置并下发。
fn visual_settings(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 偏好设置:可视化子窗口");
    let Some(preferences) = preferences_window() else {
        session.fail("偏好窗口不见了");
        return;
    };
    preferences.set_visible_page_name("editor");
    let Some(row) = find_action(&preferences, "可视化设置…") else {
        session.fail("编辑器页里找不到「可视化设置…」");
        return;
    };
    adw::prelude::ActionRowExt::activate(&row);
    wait_for(session, "可视化设置窗口", 60, || subwindow("可视化设置…").is_some(), move |session| {
        let window = subwindow("可视化设置…").expect("可视化窗口");
        let Some(spin) = find_spin(&window, "行高") else {
            session.fail("可视化窗口里找不到「行高」");
            return;
        };
        expect!(session, gtk::prelude::GtkWindowExt::focus(&window).is_none(), "可视化设置不应有初始焦点");
        expect!(session, window.child_focus(gtk::DirectionType::TabForward)
            && gtk::prelude::GtkWindowExt::focus(&window).is_some(), "Tab 应能进入设置窗口");
        spin.set_value(2.5);
        click_done(session, &window);
        wait_settings(session, context.clone(), "\"visualLineHeight\": 2.5", "行高写入设置", |session, context| {
            wait_js(
                session,
                context.window.clone(),
                "document.documentElement.style.getPropertyValue('--ml-line-height') === '2.50'",
                "页面行高按 2.5 生效",
                60,
                move |session| fonts_settings(session, context),
            );
        });
    });
}

/// 字体子窗口:源码字号改成 20。
fn fonts_settings(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 偏好设置:字体子窗口");
    let Some(preferences) = preferences_window() else {
        session.fail("偏好窗口不见了");
        return;
    };
    let Some(row) = find_action(&preferences, "字体设置…") else {
        session.fail("编辑器页里找不到「字体设置…」");
        return;
    };
    adw::prelude::ActionRowExt::activate(&row);
    wait_for(session, "字体设置窗口", 60, || subwindow("字体设置…").is_some(), move |session| {
        let window = subwindow("字体设置…").expect("字体窗口");
        let Some(spin) = find_spin(&window, "源码字号") else {
            session.fail("字体窗口里找不到「源码字号」");
            return;
        };
        spin.set_value(20.0);
        click_done(session, &window);
        wait_settings(session, context.clone(), "\"sourceFontSize\": 20", "源码字号写入设置", move |session, context| {
            markdown_settings(session, context);
        });
    });
}

/// Markdown 行为子窗口:代码围栏改成波浪号。
fn markdown_settings(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 偏好设置:Markdown 行为子窗口");
    let Some(preferences) = preferences_window() else {
        session.fail("偏好窗口不见了");
        return;
    };
    let Some(row) = find_action(&preferences, "Markdown 行为…") else {
        session.fail("编辑器页里找不到「Markdown 行为…」");
        return;
    };
    adw::prelude::ActionRowExt::activate(&row);
    wait_for(session, "Markdown 行为窗口", 60, || subwindow("Markdown 行为…").is_some(), move |session| {
        let window = subwindow("Markdown 行为…").expect("Markdown 窗口");
        let Some(combo) = find_combo(&window, "代码围栏") else {
            session.fail("Markdown 窗口里找不到「代码围栏」");
            return;
        };
        combo.set_selected(1);
        click_done(session, &window);
        wait_settings(session, context.clone(), "\"markdownCodeFence\": \"tilde\"", "代码围栏写入设置", move |session, context| {
            images_directory(session, context);
        });
    });
}

/// 图片页写默认目录。
fn images_directory(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 偏好设置:图片默认目录");
    let Some(window) = preferences_window() else {
        session.fail("偏好窗口不见了");
        return;
    };
    window.set_visible_page_name("images");
    let Some(row) = find_entry(&window, "默认目录") else {
        session.fail("图片页里找不到「默认目录」");
        return;
    };
    let default = AppSettings::default().clipboard_image_default_directory();
    expect!(session, row.text().as_str() == default.to_string_lossy(), "未自定义时应显示实际图片目录");
    expect!(session, find_action(&window, "将窗口置于顶层").is_none()
        && find_switch(&window, "将窗口置于顶层").is_none(), "外观页不应显示置顶项");
    row.set_text("");
    row.emit_by_name::<()>("apply", &[]);
    expect!(session, row.text().as_str() == default.to_string_lossy(), "清空后应显示默认路径");
    let pictures = context.pictures.to_string_lossy().into_owned();
    row.set_text(&pictures);
    row.emit_by_name::<()>("apply", &[]);
    let settings_path = context.settings_path.clone();
    wait_for(session, "默认目录写入设置文件", 40, move || {
        std::fs::read_to_string(&settings_path)
            .is_ok_and(|text| text.contains(&format!("\"imageDefaultDirectory\": \"{}\"", pictures.replace('\\', "\\\\"))))
    }, move |session| reset_defaults(session, context));
}

/// 「恢复默认设置」:确认后所有页面回到默认,窗口在同一页重开。
fn reset_defaults(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 偏好设置:恢复默认");
    let Some(window) = preferences_window() else {
        session.fail("偏好窗口不见了");
        return;
    };
    for name in ["file", "editor", "appearance", "images", "general"] {
        window.set_visible_page_name(name);
        let page = window.visible_page().unwrap();
        expect_eq!(session, find_action(&page, "恢复默认设置").is_some(), name == "general", "仅通用页提供恢复入口");
    }
    let Some(row) = find_action(&window, "恢复默认设置") else {
        session.fail("通用页里找不到「恢复默认设置」");
        return;
    };
    adw::prelude::ActionRowExt::activate(&row);
    wait_for(session, "恢复默认的确认框", 40, || {
        gtk::Window::list_toplevels().into_iter().any(|widget| {
            widget.downcast::<adw::MessageDialog>().ok().is_some_and(|dialog| dialog.is_mapped())
        })
    }, move |session| {
        let dialog = gtk::Window::list_toplevels().into_iter().find_map(|widget| {
            widget.downcast::<adw::MessageDialog>().ok().filter(|dialog| dialog.is_mapped())
        });
        let Some(dialog) = dialog else {
            session.fail("恢复默认的确认框不见了");
            return;
        };
        let confirm = super::widgets::find_all_matching(&dialog, &|widget| {
            widget
                .downcast_ref::<gtk::Button>()
                .is_some_and(|button| button.label().as_deref() == Some("确定"))
        });
        let Some(confirm) = confirm.into_iter().find_map(|widget| widget.downcast::<gtk::Button>().ok()) else {
            session.fail("确认框里找不到「确定」");
            return;
        };
        confirm.emit_clicked();
        let settings_path = context.settings_path.clone();
        wait_for(session, "恢复默认写入设置文件", 60, move || {
            std::fs::read_to_string(&settings_path).is_ok_and(|text| text.contains("\"autoSaveEnabled\": false"))
        }, move |session| {
            // 关闭旧窗口、在同一页重开。
            wait_for(session, "偏好窗口在原页重开", 60, || {
                preferences_window().is_some_and(|window| visible_page_name(&window) == "general"
                    && find_switch(&window, "自动保存文件").is_some_and(|row| !row.is_active()))
            }, move |session| {
                let window = preferences_window().expect("偏好窗口");
                expect!(session, markleaf::data::settings::load_settings(&context.settings_path).image_default_directory.is_empty(), "图片设置应一并恢复");
                window.set_visible_page_name("file");
                let Some(switch) = find_switch(&window, "自动保存文件") else {
                    session.fail("重开的文件页里找不到「自动保存文件」");
                    return;
                };
                expect!(session, find_combo(&window, "外部文件打开方式").is_some_and(|row| row.selected() == 0), "外部文件应恢复为新窗口");
                expect!(session, !switch.is_active(), "恢复默认后自动保存应关着");
                save_on_switch(session, context);
            });
        });
    });
}

/// 切标签保存:弄脏第一个标签再切走,文件写出去。
fn save_on_switch(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 偏好设置:切换标签保存");
    // 关闭偏好窗口,免得它挡在主窗口前面。
    if let Some(window) = preferences_window() {
        window.close();
    }
    context.window.open_document_in_tab(&context.second);
    wait_for(session, "第二个标签", 80, {
        let window = context.window.clone();
        move || super::widgets::tab_count(&window) == 2
    }, move |session| {
        let window = context.window.clone();
        window.select_tab(0);
        step(session, 300, move |session| {
            let script = TYPE_MARK.replace("__MARK__", "'X'");
            edit_js(session, window.clone(), Box::leak(script.into_boxed_str()), move |session, value| {
                expect!(session, value["edited"] == true, "没能改到文档:{value}");
                step(session, 400, move |session| {
                    let document = context.document.clone();
                    let text = std::fs::read_to_string(&document).unwrap_or_default();
                    expect!(session, !text.contains("X偏好设置"), "前提:修改还没写盘:{text}");
                    context.window.select_tab(1);
                    let document = context.document.clone();
                    wait_for(session, "切换标签时保存", 60, move || {
                        std::fs::read_to_string(&document).is_ok_and(|text| text.contains("X偏好设置"))
                    }, move |session| periodic_autosave(session, context));
                });
            });
        });
    });
}

/// 自动保存:打开开关、间隔调到 10 秒,把脏文档写盘。
fn periodic_autosave(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 偏好设置:定时自动保存");
    activate_command(&context.window, "showPreferences");
    wait_for(session, "偏好窗口", 60, || preferences_window().is_some(), move |session| {
        let window = preferences_window().expect("偏好窗口");
        window.set_visible_page_name("file");
        let Some(switch) = find_switch(&window, "自动保存文件") else {
            session.fail("文件页里找不到「自动保存文件」");
            return;
        };
        switch.set_active(true);
        if let Some(spin) = find_spin(&window, "快照保存间隔") {
            spin.set_value(10.0);
        }
        if let Some(window) = preferences_window() {
            window.close();
        }
        // 先切回第一个标签,再改一个字(变成脏),等自动保存写回。
        context.window.select_tab(0);
        let window = context.window.clone();
        step(session, 300, move |session| {
            let script = TYPE_MARK.replace("__MARK__", "'Y'");
            edit_js(session, window.clone(), Box::leak(script.into_boxed_str()), move |session, value| {
                expect!(session, value["edited"] == true, "没能改到文档:{value}");
                let document = context.document.clone();
                wait_for(session, "定时自动保存写回", 120, move || {
                    std::fs::read_to_string(&document).is_ok_and(|text| text.contains("YX偏好设置"))
                }, move |session| language_switch(session, context));
            });
        });
    });
}

/// 显示语言切到 English:偏好窗口按新语言重建。
fn language_switch(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 偏好设置:切换语言");
    activate_command(&context.window, "showPreferences");
    wait_for(session, "偏好窗口", 60, || preferences_window().is_some(), move |session| {
        let window = preferences_window().expect("偏好窗口");
        window.set_visible_page_name("general");
        verify_log_actions(session, &window, move |session, window| switch_language_in_window(session, window, context));
    });
}

fn verify_log_actions(
    session: &Rc<Session>,
    window: &adw::PreferencesWindow,
    next: impl FnOnce(&Rc<Session>, adw::PreferencesWindow) + 'static,
) {
    use super::widgets::{open_message_dialog, wait_message_dialogs_closed};

    expect!(session, find_action(window, "打开日志目录…").is_some(), "通用页应提供日志目录入口");
    let Some(clear) = find_action(window, "清除日志") else {
        session.fail("通用页应提供清除日志入口");
        return;
    };
    let folder = markleaf::app::storage_dirs().1.join("logs");
    std::fs::create_dir_all(&folder).expect("建测试日志目录");
    let active = folder.join("markleaf.log");
    let archived = folder.join("markleaf.log.1");
    let other = folder.join("keep.log");
    for path in [&active, &archived, &other] {
        std::fs::write(path, "日志样本").expect("写测试日志");
    }

    clear.emit_activate();
    let window = window.clone();
    let heading = "确定要清除日志吗？";
    wait_for(session, "清除日志确认框", 40, move || open_message_dialog(heading).is_some(), move |session| {
        open_message_dialog(heading).unwrap().response("cancel");
        wait_message_dialogs_closed(session, 30, move |session| {
            expect!(session, active.is_file() && archived.is_file(), "取消后日志应保留");
            clear.emit_activate();
            wait_for(session, "再次打开清除日志确认框", 40, move || open_message_dialog(heading).is_some(), move |session| {
                open_message_dialog(heading).unwrap().response("clear");
                wait_for(session, "日志清除完成", 40, || open_message_dialog("日志已清除").is_some(), move |session| {
                    expect!(session, !active.exists() && !archived.exists(), "当前与归档日志应一起清除");
                    expect!(session, other.is_file(), "清除日志时不能删除无关文件");
                    open_message_dialog("日志已清除").unwrap().response("close");
                    wait_message_dialogs_closed(session, 30, move |session| next(session, window));
                });
            });
        });
    });
}

fn switch_language_in_window(session: &Rc<Session>, window: adw::PreferencesWindow, context: Rc<Context>) {
    let Some(update) = find_switch(&window, "自动检查更新") else {
        session.fail("通用页里找不到「自动检查更新」");
        return;
    };
    expect!(session, update.is_active(), "自动检查更新默认打开");
    expect!(session, find_action(&window, "检查更新…").is_some(), "通用页应提供手动检查");
    update.set_active(false);
    expect!(session, !markleaf::data::settings::load_settings(&context.settings_path).auto_check_for_updates,
        "关闭自动更新检查后应立即保存");
    let Some(combo) = find_combo(&window, "显示语言") else {
        session.fail("通用页里找不到「显示语言」");
        return;
    };
    combo.set_selected(3);
    let settings_path = context.settings_path.clone();
    wait_for(session, "语言写入设置文件", 60, move || {
        std::fs::read_to_string(&settings_path).is_ok_and(|text| text.contains("\"displayLanguage\": \"en-US\""))
    }, move |session| {
        wait_for(session, "偏好窗口按英文重建", 80, || {
            preferences_window().is_some_and(|window| window.title().is_some_and(|title| title == "Preferences"))
        }, move |session| {
            let window = preferences_window().expect("偏好窗口");
            expect_eq!(session, visible_page_name(&window), "general", "重建后仍停在通用页");
            let page_title = window
                .visible_page()
                .map(|page| page.title().to_string())
                .unwrap_or_default();
            expect_eq!(session, page_title, "General", "页面标题是英文");
            let language = find_combo(&window, "Language").expect("英文界面语言选项");
            expect!(session, language.selected() == 3, "英文选项应保留");
            language.set_selected(0);
            wait_for(session, "回到跟随系统并保留通用页", 80, || {
                preferences_window().is_some_and(|window| {
                    visible_page_name(&window) == "general"
                        && find_combo(&window, "显示语言").is_some_and(|combo| combo.selected() == 0)
                })
            }, move |session| {
                expect!(session, markleaf::data::settings::load_settings(&context.settings_path).display_language.is_empty(),
                    "跟随系统应保存为空串");
                println!("[probe] 偏好设置:全部通过");
                session.finish(Ok(()));
            });
        });
    });
}

pub fn run(session: &Rc<Session>) {
    // 恢复默认后跟随系统语言，保持探针后续的中文控件定位稳定。
    std::env::set_var("LANGUAGE", "zh_CN");
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let scratch = Scratch::new("preferences");
    let document = scratch.path().join("first.md");
    let second = scratch.path().join("second.md");
    let pictures = scratch.path().join("pictures");
    if let Err(error) = std::fs::write(&document, DOCUMENT) {
        session.fail(format!("写测试文档失败:{error}"));
        return;
    }
    if let Err(error) = std::fs::write(&second, "# 第二个标签\n") {
        session.fail(format!("写第二个测试文档失败:{error}"));
        return;
    }
    let _ = std::fs::create_dir_all(&pictures);

    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.preferences")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    let settings = Rc::new(RefCell::new(AppSettings {
        display_language: "zh-Hans".into(),
        ..AppSettings::default()
    }));
    let windows = Rc::new(RefCell::new(Vec::new()));
    let web_context = build_context(&root);
    let window = AppWindow::new(&app, &web_context, settings.clone(), windows.clone());
    window.open_document_in_tab(&document);
    window.present();
    windows.borrow_mut().push(window.clone());

    let context = Rc::new(Context {
        _scratch: scratch,
        window,
        document,
        second,
        pictures,
        settings_path: markleaf::app::settings_path(),
    });
    let started = context.clone();
    step(session, 600, move |session| {
        wait_js(
            session,
            started.window.clone(),
            "document.querySelector('.ProseMirror')?.textContent?.includes('正文段落') ?? false",
            "第一个文档载入",
            80,
            move |session| open_preferences(session, started.clone()),
        );
    });
}
