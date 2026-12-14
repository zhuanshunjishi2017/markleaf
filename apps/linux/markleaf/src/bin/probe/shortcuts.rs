// 场景 shortcuts:快捷键窗口(对齐 macOS)。
//   打开后列出默认表全部命令与当前键位;录制新键立刻生效并重挂加速键,动作真的能跑;
//   撞上别人的键留在框里提示;清除后该命令不再占键;恢复默认回到默认表;完成后窗口关闭。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::shortcuts::resolve_accel;
use markleaf::ui::window::AppWindow;

use super::widgets::{activate_command, find_active_editor, find_all_matching, find_button, js, step};
use super::{Scratch, Session};

macro_rules! expect {
    ($session:expr, $condition:expr, $($arg:tt)+) => {
        if !($condition) {
            $session.fail(format!($($arg)+));
            return;
        }
    };
}

const DOCUMENT: &str = "# 快捷键\n\n正文。\n";

/// 编辑器正文(判断文档已载入)。
const TEXT: &str = "document.querySelector('.ProseMirror')?.textContent ?? ''";

struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    settings: Rc<RefCell<AppSettings>>,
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

/// 顶层窗口里标题为 `title` 的那个(快捷键窗口与录制框都是独立的 adw::Window)。
fn window_titled(title: &str) -> Option<adw::Window> {
    gtk::Window::list_toplevels().into_iter().find_map(|widget| {
        widget
            .downcast::<adw::Window>()
            .ok()
            .filter(|window| window.title().as_deref() == Some(title))
    })
}

fn shortcuts_window() -> Option<adw::Window> {
    window_titled("快捷键…")
}

/// 列表里的某一行:第一列文字正好是 `title` 的横向盒子。
fn row_for(window: &adw::Window, title: &str) -> Option<gtk::Box> {
    find_all_matching(window, &|widget| widget.type_() == gtk::Box::static_type())
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::Box>().ok())
        .find(|row| {
            row.first_child()
                .and_then(|child| child.downcast::<gtk::Label>().ok())
                .is_some_and(|label| label.text() == title)
        })
}

/// 一行的第二列:当前键位的显示文字(没有键位时为空)。
fn key_text(row: &gtk::Box) -> String {
    let mut texts = Vec::new();
    let mut child = row.first_child();
    while let Some(widget) = child {
        if let Ok(label) = widget.clone().downcast::<gtk::Label>() {
            texts.push(label.text().to_string());
        }
        child = widget.next_sibling();
    }
    texts.get(1).cloned().unwrap_or_default()
}

/// 窗口里的 key-pressed 控制器(录制框靠它收键)。
fn key_controller(window: &adw::Window) -> Option<gtk::EventControllerKey> {
    let controllers = window.observe_controllers();
    for index in 0..controllers.n_items() {
        if let Some(controller) = controllers.item(index).and_then(|object| object.downcast::<gtk::EventControllerKey>().ok()) {
            return Some(controller);
        }
    }
    None
}

/// 在录制框里按一次组合键(直接发 key-pressed 信号,和真实按键走同一条闭包)。
fn press_key(dialog: &adw::Window, key: gtk::gdk::Key, modifiers: gtk::gdk::ModifierType) -> bool {
    let Some(controller) = key_controller(dialog) else {
        return false;
    };
    controller.emit_by_name::<bool>("key-pressed", &[&key, &0u32, &modifiers])
}

fn accels_for(window: &AppWindow, action: &str) -> Vec<String> {
    window
        .gtk_window()
        .application()
        .and_then(|app| app.downcast::<adw::Application>().ok())
        .map(|app| app.accels_for_action(action).into_iter().map(|accel| accel.to_string()).collect())
        .unwrap_or_default()
}

/// 加速键列表里是否有 `wanted`(规范化后比较修饰键顺序)。
fn has_accel(accels: &[String], wanted: &str) -> bool {
    accels.iter().any(|accel| resolve_accel(accel).map(|(normalized, _)| normalized).as_deref() == Some(wanted))
}

fn label_containing(root: &impl IsA<gtk::Widget>, needle: &str) -> Option<String> {
    find_all_matching(root, &|widget| {
        widget
            .downcast_ref::<gtk::Label>()
            .is_some_and(|label| label.text().contains(needle))
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<gtk::Label>().ok())
    .map(|label| label.text().to_string())
}

/// 1. 打开窗口,检查列表与默认键位。
fn open_scene(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 快捷键:打开窗口");
    activate_command(&context.window, "showShortcuts");
    let ready = context.clone();
    wait_for(
        session,
        "快捷键窗口",
        40,
        move || shortcuts_window().is_some(),
        move |session| {
            let context = ready;
            wait_for(
                session,
                "快捷键窗口映射",
                40,
                || shortcuts_window().is_some_and(|window| window.is_mapped()),
                move |session| inspect(session, context),
            );
        },
    );
}

fn inspect(session: &Rc<Session>, context: Rc<Context>) {
    let Some(window) = shortcuts_window() else {
        session.fail("找不到快捷键窗口");
        return;
    };
    let records = find_all_matching(&window, &|widget| {
        widget
            .downcast_ref::<gtk::Button>()
            .is_some_and(|button| button.label().as_deref() == Some("录制"))
    });
    expect!(session, records.len() == 78, "快捷键窗口应列出 78 条命令,实际 {}", records.len());
    expect!(session, has_accel(&accels_for(&context.window, "win.command::toggleFullScreen"), "F11"), "全屏未绑定 F11");
    expect!(session, accels_for(&context.window, "win.command::quit").is_empty(), "退出键被重复绑定");
    for (title, expected) in [("替换", "Ctrl+H"), ("全屏幕模式", "F11"), ("保存", "Ctrl+S"), ("加粗", "Ctrl+B"), ("关闭当前标签页", "Ctrl+W")] {
        let Some(row) = row_for(&window, title) else {
            session.fail(format!("找不到「{title}」这一行"));
            return;
        };
        expect!(session, key_text(&row) == expected, "「{title}」的键位应显示 {expected},实际「{}」", key_text(&row));
    }
    let Some(record) = row_for(&window, "全屏幕模式").and_then(|row| find_button(&row, "录制")) else {
        session.fail("找不到全屏录制按钮");
        return;
    };
    record.emit_clicked();
    wait_for(session, "全屏录制框", 40, || window_titled("录制").is_some(), move |session| {
        let dialog = window_titled("录制").unwrap();
        let none = gtk::gdk::ModifierType::empty();
        expect!(session, press_key(&dialog, gtk::gdk::Key::a, none), "无法发送普通按键");
        expect!(session, window_titled("录制").is_some(), "不应允许单独录制字母");
        expect!(session, press_key(&dialog, gtk::gdk::Key::F12, none), "无法发送 F12");
        wait_for(session, "功能键录制完成", 40, || window_titled("录制").is_none(), move |session| {
            let keys = accels_for(&context.window, "win.command::toggleFullScreen");
            expect!(session, keys == ["F12"], "全屏快捷键没有替换为 F12: {keys:?}");
            record_new(session, context, window);
        });
    });
}

/// 2. 录制 Ctrl+Alt+Y 给「显示状态栏」:保存、重挂、动作生效。
fn record_new(session: &Rc<Session>, context: Rc<Context>, window: adw::Window) {
    println!("[probe] 快捷键:录制");
    let Some(row) = row_for(&window, "显示状态栏") else {
        session.fail("找不到「显示状态栏」这一行");
        return;
    };
    let Some(record) = find_button(&row, "录制") else {
        session.fail("找不到「显示状态栏」的录制按钮");
        return;
    };
    record.emit_clicked();
    wait_for(
        session,
        "录制框",
        40,
        || window_titled("录制").is_some(),
        move |session| {
            let Some(dialog) = window_titled("录制") else {
                session.fail("录制框没有出现");
                return;
            };
            let handlers = gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::ALT_MASK;
            expect!(session, press_key(&dialog, gtk::gdk::Key::y, handlers), "录制框没有安装按键控制器");
            let ready_context = context.clone();
            wait_for(
                session,
                "录制框关闭",
                40,
                || window_titled("录制").is_none(),
                move |session| {
                    let context = ready_context;
                    expect!(
                        session,
                        context.settings.borrow().shortcuts.get("toggleStatusBar").is_some_and(|accel| !accel.is_empty()),
                        "录制之后设置里没有 toggleStatusBar 的键位"
                    );
                    let accels = accels_for(&context.window, "win.command::toggleStatusBar");
                    expect!(session, has_accel(&accels, "<Control><Alt>y"), "新键位没有挂到动作上:{accels:?}");
                    let Some(window) = shortcuts_window() else {
                        session.fail("快捷键窗口不见了");
                        return;
                    };
                    let Some(row) = row_for(&window, "显示状态栏") else {
                        session.fail("找不到「显示状态栏」这一行");
                        return;
                    };
                    expect!(session, key_text(&row) == "Ctrl+Alt+Y", "行上的键位没更新:「{}」", key_text(&row));
                    // 键位对应的动作真的能跑:状态栏从显示变为隐藏。
                    activate_command(&context.window, "toggleStatusBar");
                    expect!(session, context.window.status_text().starts_with("已隐藏状态栏"), "动作没有生效:{}", context.window.status_text());
                    conflict(session, context);
                },
            );
        },
    );
}

/// 3. 撞键:录制 Ctrl+S 给「加粗」,框里提示被「保存」占用,设置不动。
fn conflict(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 快捷键:冲突");
    let Some(window) = shortcuts_window() else {
        session.fail("找不到快捷键窗口");
        return;
    };
    let Some(row) = row_for(&window, "加粗") else {
        session.fail("找不到「加粗」这一行");
        return;
    };
    let Some(record) = find_button(&row, "录制") else {
        session.fail("找不到「加粗」的录制按钮");
        return;
    };
    record.emit_clicked();
    wait_for(
        session,
        "录制框",
        40,
        || window_titled("录制").is_some(),
        move |session| {
            let Some(dialog) = window_titled("录制") else {
                session.fail("录制框没有出现");
                return;
            };
            expect!(
                session,
                press_key(&dialog, gtk::gdk::Key::s, gtk::gdk::ModifierType::CONTROL_MASK),
                "录制框没有安装按键控制器"
            );
            let message = label_containing(&dialog, "快捷键已被");
            expect!(session, message.as_ref().is_some_and(|text| text.contains("保存")), "冲突提示不对:{message:?}");
            expect!(session, !context.settings.borrow().shortcuts.contains_key("toggleBold"), "冲突时不应写入设置");
            let mods = gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::SHIFT_MASK;
            expect!(session, press_key(&dialog, gtk::gdk::Key::s, mods), "录制 Ctrl+Shift+S 失败");
            let message = label_containing(&dialog, "快捷键已被");
            expect!(session, message.is_some_and(|text| text.contains("另存为")), "未识别另存为快捷键冲突");
            let Some(cancel) = find_button(&dialog, "取消") else {
                session.fail("录制框找不到「取消」");
                return;
            };
            cancel.emit_clicked();
            wait_for(
                session,
                "录制框关闭",
                40,
                || window_titled("录制").is_none(),
                move |session| {
                    let Some(window) = shortcuts_window() else {
                        session.fail("快捷键窗口不见了");
                        return;
                    };
                    let Some(row) = row_for(&window, "加粗") else {
                        session.fail("找不到「加粗」这一行");
                        return;
                    };
                    expect!(session, key_text(&row) == "Ctrl+B", "冲突之后「加粗」仍是 Ctrl+B:「{}」", key_text(&row));
                    clear(session, context);
                },
            );
        },
    );
}

/// 4. 清除「加粗」:设置里留空串,动作上不再有键位。
fn clear(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 快捷键:清除");
    let Some(window) = shortcuts_window() else {
        session.fail("找不到快捷键窗口");
        return;
    };
    let Some(row) = row_for(&window, "加粗") else {
        session.fail("找不到「加粗」这一行");
        return;
    };
    let Some(clear) = find_button(&row, "清除") else {
        session.fail("找不到「加粗」的清除按钮");
        return;
    };
    clear.emit_clicked();
    step(session, 200, move |session| {
        expect!(
            session,
            context.settings.borrow().shortcuts.get("toggleBold").is_some_and(String::is_empty),
            "清除之后设置里应留下空串"
        );
        let accels = accels_for(&context.window, "win.command::toggleBold");
        expect!(session, accels.is_empty(), "清除之后动作上不该还有键位:{accels:?}");
        let Some(window) = shortcuts_window() else {
            session.fail("快捷键窗口不见了");
            return;
        };
        let Some(row) = row_for(&window, "加粗") else {
            session.fail("找不到「加粗」这一行");
            return;
        };
        expect!(session, key_text(&row).is_empty(), "清除之后行上应没有键位:「{}」", key_text(&row));
        restore(session, context);
    });
}

/// 5. 恢复默认:自定义清空,「加粗」回到 Ctrl+B;完成后关窗。
fn restore(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 快捷键:恢复默认");
    let Some(window) = shortcuts_window() else {
        session.fail("找不到快捷键窗口");
        return;
    };
    let Some(reset) = find_button(&window, "恢复默认") else {
        session.fail("找不到「恢复默认」");
        return;
    };
    reset.emit_clicked();
    step(session, 200, move |session| {
        expect!(session, context.settings.borrow().shortcuts.is_empty(), "恢复默认之后自定义表应为空");
        let Some(window) = shortcuts_window() else {
            session.fail("快捷键窗口不见了");
            return;
        };
        let Some(row) = row_for(&window, "加粗") else {
            session.fail("找不到「加粗」这一行");
            return;
        };
        expect!(session, key_text(&row) == "Ctrl+B", "恢复默认之后「加粗」应是 Ctrl+B:「{}」", key_text(&row));
        let accels = accels_for(&context.window, "win.command::toggleBold");
        expect!(session, has_accel(&accels, "<Control>b"), "恢复默认之后 Ctrl+B 没有挂回去:{accels:?}");
        let Some(done) = find_button(&window, "完成") else {
            session.fail("找不到「完成」");
            return;
        };
        done.emit_clicked();
        wait_for(
            session,
            "快捷键窗口关闭",
            40,
            || shortcuts_window().is_none(),
            move |session| {
                println!("[probe] 快捷键:全部通过");
                session.finish(Ok(()));
            },
        );
    });
}

/// 等文档载入(页面正文里出现标题)。
fn wait_loaded(
    session: &Rc<Session>,
    context: Rc<Context>,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        session.fail("文档没有在限定时间内载入");
        return;
    }
    let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
        step(session, 150, move |session| wait_loaded(session, context, attempts - 1, next));
        return;
    };
    js(session, webview, TEXT, move |session, text| {
        if text.as_str().is_some_and(|text| text.contains("快捷键")) {
            next(session, context);
        } else {
            step(session, 150, move |session| wait_loaded(session, context, attempts - 1, next));
        }
    });
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let scratch = Scratch::new("shortcuts");
    let document = scratch.path().join("shortcuts.md");
    if let Err(error) = std::fs::write(&document, DOCUMENT) {
        session.fail(format!("写测试文档失败:{error}"));
        return;
    }

    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.shortcuts")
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

    let context = Rc::new(Context { _scratch: scratch, window, settings });
    let started = context.clone();
    step(session, 600, move |session| {
        wait_loaded(session, started, 80, open_scene);
    });
}
