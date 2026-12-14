// 场景 find_replace:查找替换面板(对齐 macOS)。
//   打开面板即聚焦查找框;边输入边查(防抖后自动 findText),计数「当前 / 总数」;
//   回车 / 下一个、Shift+回车 / 上一个;
//   区分大小写与全字匹配改选项后立刻按新选项重查;
//   「替换」展开替换行,替换一处后计数与正文都变;「全部替换」一次换完,计数清空;
//   只读文档里两个替换按钮置灰;
//   Esc 收起面板并清掉内核高亮。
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

macro_rules! expect {
    ($session:expr, $condition:expr, $($arg:tt)+) => {
        if !($condition) {
            $session.fail(format!($($arg)+));
            return;
        }
    };
}

const DOCUMENT: &str = "alpha Alpha alpha\n\n**第二**段 alpha 结束。\n\n```js\nalpha();\n```\n";

/// 编辑器正文(判断替换结果)。
const TEXT: &str = "document.querySelector('.ProseMirror')?.textContent ?? ''";

struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    locked: PathBuf,
}

fn find_by_name(root: &impl IsA<gtk::Widget>, name: &str) -> Option<gtk::Widget> {
    super::widgets::find_all_matching(root, &|widget| widget.widget_name() == name).into_iter().next()
}

fn find_label_name(window: &AppWindow, name: &str) -> Option<gtk::Label> {
    find_by_name(window.gtk_window(), name).and_then(|widget| widget.downcast::<gtk::Label>().ok())
}

/// 查找 / 替换输入框(按 placeholder 认;两个都是 SearchEntry)。
fn search_entry(window: &AppWindow, placeholder: &str) -> Option<gtk::SearchEntry> {
    super::widgets::find_all_matching(window.gtk_window(), &|widget| {
        widget
            .downcast_ref::<gtk::SearchEntry>()
            .is_some_and(|entry| entry.placeholder_text().as_deref() == Some(placeholder))
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<gtk::SearchEntry>().ok())
}

fn toggle_labeled(window: &AppWindow, label: &str) -> Option<gtk::ToggleButton> {
    super::widgets::find_all_matching(window.gtk_window(), &|widget| {
        widget.type_() == gtk::ToggleButton::static_type()
            && widget
                .downcast_ref::<gtk::ToggleButton>()
                .is_some_and(|toggle| toggle.label().as_deref() == Some(label))
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<gtk::ToggleButton>().ok())
}

fn button_icon(window: &AppWindow, icon: &str) -> Option<gtk::Button> {
    super::widgets::find_all_matching(window.gtk_window(), &|widget| {
        widget
            .downcast_ref::<gtk::Button>()
            .is_some_and(|button| button.icon_name().as_deref() == Some(icon))
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<gtk::Button>().ok())
}

/// 等计数标签等于 `expected` 再继续。
fn wait_count(
    session: &Rc<Session>,
    context: Rc<Context>,
    expected: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        let actual = find_label_name(&context.window, "find-count").map(|label| label.text().to_string()).unwrap_or_default();
        session.fail(format!("查找计数没有变成「{expected}」,现在是「{actual}」"));
        return;
    }
    let actual = find_label_name(&context.window, "find-count").map(|label| label.text().to_string()).unwrap_or_default();
    if actual == expected {
        next(session, context);
    } else {
        step(session, 150, move |session| wait_count(session, context, expected, attempts - 1, next));
    }
}

/// 等正文里不再有小写 alpha(全部替换的回包先到、页面渲染稍后)。
fn wait_no_alpha(
    session: &Rc<Session>,
    context: Rc<Context>,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        session.fail("全部替换之后正文里仍有 alpha");
        return;
    }
    let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
        step(session, 150, move |session| wait_no_alpha(session, context, attempts - 1, next));
        return;
    };
    js(session, webview, TEXT, move |session, text| {
        let text = text.as_str().unwrap_or_default().to_string();
        if !text.contains("alpha") && text.contains("Alpha") {
            next(session, context);
        } else {
            step(session, 150, move |session| wait_no_alpha(session, context, attempts - 1, next));
        }
    });
}

/// 1. 打开面板、输入即查、计数。
fn open_and_type(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 查找替换:打开并输入");
    activate_command(&context.window, "find");
    let Some(entry) = search_entry(&context.window, "查找") else {
        session.fail("找不到查找输入框");
        return;
    };
    expect!(session, context.window.gtk_window().is_visible(), "窗口应显示");
    activate_command(&context.window, "replace");
    let toggle = toggle_labeled(&context.window, "替换").unwrap();
    expect!(session, toggle.is_active(), "替换入口应展开替换行");
    expect!(session, entry.selection_bounds() == Some((0, 3)), "应选中工作区同步的查找词");
    activate_command(&context.window, "find");
    expect!(session, !toggle.is_active(), "查找入口应收起替换行");
    entry.set_text("**第二**");
    step(session, 550, move |session| {
        activate_command(&context.window, "sourceMode");
        wait_count(session, context, "1 / 1", 40, move |session, context| {
            activate_command(&context.window, "sourceMode");
            wait_count(session, context, "", 40, move |session, context| {
                wait_loaded(session, context, 40, search_visual);
            });
        });
    });
}

fn search_visual(session: &Rc<Session>, context: Rc<Context>) {
    let entry = search_entry(&context.window, "查找").unwrap();
    entry.set_text("alpha");
    wait_count(session, context.clone(), "1 / 5", 80, move |session, context| {
        // 不区分大小写时 alpha / Alpha 都算:第一行 3 处、第二段 1 处、代码块 1 处。
        entry.set_text("");
        step(session, 500, move |session| {
            expect!(session, find_label_name(&context.window, "find-count").is_some_and(|l| l.text().is_empty()), "清空关键词后仍显示旧计数");
            let view = Rc::new(find_active_editor(context.window.gtk_window()).unwrap());
            js(session, view, "document.querySelectorAll('.markleaf-find-match-current').length", move |session, count| {
                expect!(session, count.as_u64() == Some(0), "清空后仍有匹配高亮");
                entry.set_text("alpha");
                entry.emit_by_name::<()>("activate", &[]);
                step(session, 550, move |session| wait_count(session, context, "1 / 5", 40, navigate));
            });
        });
    });
}

/// 2. 下一个 / 上一个。
fn navigate(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 查找替换:下一个 / 上一个");
    let Some(next) = button_icon(&context.window, "go-down-symbolic") else {
        session.fail("找不到「下一个」按钮");
        return;
    };
    next.emit_clicked();
    wait_count(session, context.clone(), "2 / 5", 60, move |session, context| {
        let Some(prev) = button_icon(&context.window, "go-up-symbolic") else {
            session.fail("找不到「上一个」按钮");
            return;
        };
        prev.emit_clicked();
        wait_count(session, context.clone(), "1 / 5", 60, move |session, context| {
            options(session, context);
        });
    });
}

/// 3. 区分大小写与全字匹配。
fn options(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 查找替换:选项");
    let Some(case) = toggle_labeled(&context.window, "Aa") else {
        session.fail("找不到「区分大小写」开关");
        return;
    };
    case.set_active(true);
    wait_count(session, context.clone(), "1 / 4", 60, move |session, context| {
        // 只剩小写 alpha 4 处。
        let Some(whole) = toggle_labeled(&context.window, "W") else {
            session.fail("找不到「全字匹配」开关");
            return;
        };
        whole.set_active(true);
        // alpha 都是独立的词:仍是 4 处。
        wait_count(session, context.clone(), "1 / 4", 60, move |session, context| {
            replace_one(session, context);
        });
    });
}

/// 4. 替换一处。
fn replace_one(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 查找替换:替换一处");
    let Some(toggle) = toggle_labeled(&context.window, "替换") else {
        session.fail("找不到「替换」展开按钮");
        return;
    };
    activate_command(&context.window, "replace");
    expect!(session, toggle.is_active(), "替换命令未展开替换栏");
    let Some(entry) = search_entry(&context.window, "替换为") else {
        session.fail("找不到替换输入框");
        return;
    };
    entry.set_text("beta");
    let Some(replace) = find_by_name(context.window.gtk_window(), "find-replace-one")
        .and_then(|widget| widget.downcast::<gtk::Button>().ok())
    else {
        session.fail("找不到「替换」按钮");
        return;
    };
    replace.emit_clicked();
    wait_count(session, context.clone(), "1 / 3", 60, move |session, context| {
        let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
            session.fail("窗口里找不到编辑器");
            return;
        };
        js(session, webview, TEXT, move |session, text| {
            let text = text.as_str().unwrap_or_default();
            expect!(session, text.contains("beta") && text.contains("Alpha"), "替换一处之后正文应只有一个 beta:{text}");
            replace_all(session, context);
        });
    });
}

/// 5. 全部替换。
fn replace_all(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 查找替换:全部替换");
    let Some(replace) = find_by_name(context.window.gtk_window(), "find-replace-all")
        .and_then(|widget| widget.downcast::<gtk::Button>().ok())
    else {
        session.fail("找不到「全部替换」按钮");
        return;
    };
    replace.emit_clicked();
    wait_no_alpha(session, context.clone(), 80, move |session, context| {
        let count = find_label_name(&context.window, "find-count").map(|label| label.text().to_string()).unwrap_or_default();
        expect!(session, count.contains("3"), "全部替换后应报替换了 3 处:{count:?}");
        workspace_match(session, context, |session, context| {
            let webview = Rc::new(find_active_editor(context.window.gtk_window()).unwrap());
            js(session, webview, TEXT, move |session, text| {
                expect!(session, text.as_str().is_some_and(|s| s.contains("beta")), "命中已打开文档时应保留未保存的替换");
                read_only(session, context);
            });
        });
    });
}

/// 6. 只读文档:替换按钮置灰。
fn read_only(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 查找替换:只读");
    let mut permissions = std::fs::metadata(&context.locked).expect("读锁定文件").permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(0o444);
    }
    let _ = std::fs::set_permissions(&context.locked, permissions);
    // 以只读方式打开,新标签成为活动标签(权限只读的文件打开即只读)。
    context.window.open_document_in_tab(&context.locked);
    step(session, 800, move |session| {
        let Some(button) = find_by_name(context.window.gtk_window(), "find-replace-one")
            .and_then(|widget| widget.downcast::<gtk::Button>().ok())
        else {
            session.fail("找不到「替换」按钮");
            return;
        };
        expect!(session, !button.is_sensitive(), "只读文档里「替换」应置灰");
        close_panel(session, context);
    });
}

/// 7. Esc 收起:面板关、计数清空。
fn close_panel(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 查找替换:关闭");
    if let Some(entry) = search_entry(&context.window, "查找") {
        // 与用户按 Esc 等价:收起面板(内核收到 findClose)。
        let Some(close) = button_icon(&context.window, "window-close-symbolic") else {
            session.fail("找不到查找栏的关闭按钮");
            return;
        };
        entry.set_text("alpha");
        close.emit_clicked();
    }
    step(session, 300, move |session| {
        let count = find_label_name(&context.window, "find-count").map(|label| label.text().to_string()).unwrap_or_default();
        expect!(session, count.is_empty(), "收起之后计数应清空:{count:?}");
        println!("[probe] 查找替换:全部通过");
        session.finish(Ok(()));
    });
}

/// 等文档载入(页面正文里出现「第二段」)。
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
        if text.as_str().is_some_and(|text| text.contains("第二段")) {
            next(session, context);
        } else {
            step(session, 150, move |session| wait_loaded(session, context, attempts - 1, next));
        }
    });
}

fn workspace_match(
    session: &Rc<Session>,
    context: Rc<Context>,
    next: fn(&Rc<Session>, Rc<Context>),
) {
    let root = context.window.gtk_window();
    let entry = find_by_name(root, "workspace-search").unwrap().downcast::<gtk::SearchEntry>().unwrap();
    entry.set_text("  第二段  ");
    step(session, 900, move |session| {
        let view = find_by_name(context.window.gtk_window(), "workspace-results").unwrap()
            .downcast::<gtk::TreeView>().unwrap();
        expect!(session, view.model().unwrap().iter_n_children(None) == 1, "正文应自动命中一份文档");
        view.row_activated(&gtk::TreePath::from_indices(&[0]), view.column(0).as_ref());
        expect!(session, entry.text().is_empty(), "打开后应退出工作区搜索");
        wait_count(session, context, "1 / 1", 90, move |session, context| {
            let paths = context.window.tab_paths();
            expect!(session, paths.len() == 1 && paths[0].ends_with("find.md"), "工作区应原位打开且重复命中不另开标签:{paths:?}");
            let find = search_entry(&context.window, "查找").unwrap();
            expect!(session, find.text() == "第二段" && find.is_mapped(), "正文命中应打开文内查找");
            next(session, context);
        });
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
    let scratch = Scratch::new("find-replace");
    let document = scratch.path().join("find.md");
    let locked = scratch.path().join("locked.md");
    if let Err(error) = std::fs::write(&document, DOCUMENT) {
        session.fail(format!("写测试文档失败:{error}"));
        return;
    }
    if let Err(error) = std::fs::write(&locked, "alpha alpha\n") {
        session.fail(format!("写只读文档失败:{error}"));
        return;
    }

    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.find-replace")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    let settings = Rc::new(RefCell::new(AppSettings {
        display_language: "zh-Hans".into(),
        workspace_open_in_new_tab: false,
        ..AppSettings::default()
    }));
    let windows = Rc::new(RefCell::new(Vec::new()));
    let web_context = build_context(&root);
    let window = AppWindow::new(&app, &web_context, settings, windows.clone());
    window.open_workspace(scratch.path());
    // 先开一个不同的文档，工作区正文命中应原位替换它并定位到匹配处。
    window.open_document_in_tab(&locked);
    window.present();
    windows.borrow_mut().push(window.clone());

    let context = Rc::new(Context { _scratch: scratch, window, locked });
    let started = context.clone();
    step(session, 600, move |session| {
        let entry = find_by_name(started.window.gtk_window(), "workspace-search").unwrap()
            .downcast::<gtk::SearchEntry>().unwrap();
        entry.set_text("外部修改");
        step(session, 900, move |session| {
            let view = find_by_name(started.window.gtk_window(), "workspace-results").unwrap()
                .downcast::<gtk::TreeView>().unwrap();
            expect!(session, view.model().unwrap().iter_n_children(None) == 0, "写入前应无结果");
            std::fs::write(&started.locked, "alpha alpha\n外部修改\n").unwrap();
            step(session, 1800, move |session| {
                expect!(session, view.model().unwrap().iter_n_children(None) == 1,
                    "工作区文档只改正文时也应刷新当前搜索结果");
                workspace_match(session, started, |session, context| {
                    wait_loaded(session, context, 80, open_and_type);
                });
            });
        });
    });
}
