// 场景 dialogs:带参数的宿主命令在真实窗口里的闭环(工具栏与菜单走的都是 win.command 动作)。
//   插入超链接:地址空着或 scheme 不在白名单时「确定」不可用;填了合法地址才能确认,
//             链接落在刚才的选区上(对话框抢走焦点也不会丢选区:native-shim.js 的选区看护);
//   取消对话框:选区照样恢复,内核状态里还是刚才的那段文字;
//   编辑超链接:输入框带着当前地址,改掉后链接跟着变;
//   插入表格:初始 3×3,标题随数字框报出尺寸;改成 2×3 后文档里是 2 行、首行 3 格;
//   编辑表格标题:标题出现在表格上方,状态栏报「标题已更新」;
//   插入脚注:编号与正文都合法才能确认;内核确认后状态栏报「已插入脚注」;
//             同一个编号再用一次,内核拒绝,窗口弹出「脚注编号已存在或无效…」;
//   重设脚注编号:输入框带着旧编号,改成新编号后引用跟着变;
//   声明代码语言:当前语言不在常用表里,填在自定义框;清掉它并选 rust,代码块的语言声明变成 rust;
//   公式编号:光标不在块级公式里时不弹对话框;
//   每个对话框关闭后键盘焦点都回到编辑器。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    caret_in, find_all_of_type, find_button, find_editor, find_label, find_of_type, js, open_alert, select, step, wait_closed,
    with_dialog,
};
use super::Session;

const MARKDOWN: &str = "第一段正文与第二段正文。\n\n第三段正文。\n\n```js\nconsole.log(1);\n```\n";

/// 编辑器里与这些命令相关的全部可见结果。
const STATE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor) return { loaded: false };
  const firstRow = editor.querySelector('table tr');
  return {
    loaded: true,
    paragraphs: [...editor.querySelectorAll('p')].map((paragraph) => paragraph.textContent),
    links: [...editor.querySelectorAll('a[href]')].map((link) => [link.getAttribute('href'), link.textContent]),
    tableRows: editor.querySelectorAll('table tr').length,
    firstRowCells: firstRow ? firstRow.children.length : 0,
    tableCaptions: [...editor.querySelectorAll('.markleaf-caption-table')].map((caption) => caption.textContent),
    footnotes: [...editor.querySelectorAll('sup.markleaf-footnote-ref')].map((note) => note.getAttribute('data-footnote-ref')),
    // 内核把代码块的语言声明写在 data-language 属性上(不是 class)。
    codeLanguages: [...editor.querySelectorAll('pre code')].map((code) => code.getAttribute('data-language') ?? ''),
    // 内核状态里的选区与页面里的选区(断言失败时一并报出)。
    selection: editor.editor ? editor.editor.state.selection.toJSON() : null,
    domSelection: window.getSelection().toString(),
    active: document.activeElement === editor,
  };
})()"#;

macro_rules! button {
    ($session:expr, $dialog:expr, $label:expr) => {{
        match find_button(&$dialog, $label) {
            Some(button) => button,
            None => {
                $session.fail(format!("对话框里没有「{}」按钮", $label));
                return;
            }
        }
    }};
}

macro_rules! entry_row {
    ($session:expr, $dialog:expr) => {{
        match entry_row(&$dialog) {
            Some(field) => field,
            None => {
                $session.fail("对话框里没有输入框");
                return;
            }
        }
    }};
}

/// 触发窗口的一条命令(与工具栏、菜单同一条路:win.command 动作)。
fn activate(window: &AppWindow, command: &str) {
    let action = window.gtk_window().lookup_action("command").expect("窗口没有 command 动作");
    action.activate(Some(&command.to_variant()));
}

/// 对话框里的单行输入框。
fn entry_row(dialog: &adw::AlertDialog) -> Option<adw::EntryRow> {
    find_of_type(dialog, adw::EntryRow::static_type()).and_then(|widget| widget.downcast::<adw::EntryRow>().ok())
}

/// 等标题为 `heading` 的对话框弹出(每 150ms 看一次,最多 `attempts` 次)再继续。
/// 回包之后才弹的提示框(内核拒绝了一次操作)要走这里。
fn wait_alert(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    heading: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, adw::AlertDialog) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("对话框「{heading}」没有弹出"));
        return;
    }
    step(session, 150, move |session| {
        let found = find_all_of_type(window.gtk_window(), adw::AlertDialog::static_type())
            .into_iter()
            .filter_map(|widget| widget.downcast::<adw::AlertDialog>().ok())
            .find(|dialog| dialog.is_mapped() && dialog.heading().as_deref() == Some(heading));
        match found {
            Some(dialog) => next(session, dialog),
            None => wait_alert(session, window, heading, attempts - 1, next),
        }
    });
}

/// 轮询编辑器状态直到 `ready` 成立(每 150ms 一次,最多 `attempts` 次)再继续。
fn wait_state(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    what: &'static str,
    ready: impl Fn(&serde_json::Value) -> bool + 'static,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("编辑器没有在限定时间内出现:{what}"));
        return;
    }
    js(
        session,
        webview.clone(),
        STATE,
        move |session, state| {
            if !ready(&state) {
                expect!(session, attempts > 1, "编辑器里没有出现应有的结果({what}):{state}");
                step(session, 150, move |session| wait_state(session, webview, what, ready, attempts - 1, next));
                return;
            }
            next(session);
        },
    );
}

/// 等状态栏出现 `status`(每 150ms 看一次)再继续。
fn wait_status(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    status: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("状态栏没有出现「{status}」"));
        return;
    }
    step(session, 150, move |session| {
        if find_label(window.gtk_window(), status).is_some() {
            next(session);
        } else {
            wait_status(session, window, status, attempts - 1, next);
        }
    });
}

/// 1. 插入超链接。
fn insert_link(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对话框场景:插入超链接");
    // 选中第一段里的「第二段正文」。
    select(session, webview.clone(), "第二段正文", 0, 5, move |session| {
        activate(&window, "insertLink");
        with_dialog(
            session,
            window.clone(),
            move |session, dialog| {
                expect!(session, dialog.heading().as_deref() == Some("插入超链接"), "对话框标题应是「插入超链接」:{:?}", dialog.heading());
                let field = entry_row!(session, dialog);
                let ok = button!(session, dialog, "确定");
                expect!(session, field.text().is_empty(), "新链接的地址框应是空的:{}", field.text());
                expect!(session, !ok.is_sensitive(), "地址空着时「确定」不该可用");
                // 白名单之外的 scheme 不可用(不含冒号的相对地址是本地链接,合法)。
                field.set_text("ftp://example.com/");
                expect!(session, !ok.is_sensitive(), "地址的 scheme 不在白名单时「确定」不该可用");
                field.set_text(" https://example.com/ ");
                expect!(session, ok.is_sensitive(), "地址合法后「确定」应可用");
                ok.emit_clicked();
                wait_closed(session, window.clone(), webview.clone(), 15, move |session| {
                    wait_state(
                        session,
                        webview.clone(),
                        "选中的文字变成指向 example.com 的链接",
                        |state| state["links"] == serde_json::json!([["https://example.com/", "第二段正文"]]),
                        10,
                        move |session| edit_link(session, window, webview),
                    );
                });
            },
        );
    });
}

/// 2. 编辑超链接:输入框带着当前地址。
fn edit_link(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对话框场景:编辑超链接");
    // 光标落在链接文字里。
    select(session, webview.clone(), "第二段正文", 2, 2, move |session| {
        activate(&window, "editLink");
        with_dialog(
            session,
            window.clone(),
            move |session, dialog| {
                let field = entry_row!(session, dialog);
                expect!(session, field.text() == "https://example.com/", "编辑链接时地址框应带着当前地址:{}", field.text());
                field.set_text("https://example.org/");
                button!(session, dialog, "确定").emit_clicked();
                wait_closed(session, window.clone(), webview.clone(), 15, move |session| {
                    wait_state(
                        session,
                        webview.clone(),
                        "链接地址改成 example.org",
                        |state| state["links"][0][0] == "https://example.org/",
                        10,
                        move |session| cancel_restores_selection(session, window, webview),
                    );
                });
            },
        );
    });
}

/// 2b. 取消对话框:选区也要恢复(与 macOS 一致),下一次作用于选区的命令仍然有效。
fn cancel_restores_selection(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对话框场景:取消对话框后选区仍在");
    select(session, webview.clone(), "第二段正文", 0, 5, move |session| {
        activate(&window, "insertLink");
        with_dialog(
            session,
            window.clone(),
            move |session, dialog| {
                button!(session, dialog, "取消").emit_clicked();
                wait_closed(session, window.clone(), webview.clone(), 15, move |session| {
                    wait_state(
                        session,
                        webview.clone(),
                        "取消后内核里的选区还是刚才选中的文字",
                        |state| state["selection"]["anchor"] == 7 && state["selection"]["head"] == 12,
                        10,
                        move |session| insert_table(session, window, webview),
                    );
                });
            },
        );
    });
}

/// 3. 插入表格。
fn insert_table(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对话框场景:插入表格");
    select(session, webview.clone(), "第三段正文", 3, 3, move |session| {
        activate(&window, "insertTable");
        with_dialog(
            session,
            window.clone(),
            move |session, dialog| {
                let spins = find_all_of_type(&dialog, adw::SpinRow::static_type());
                expect!(session, spins.len() == 2, "表格尺寸对话框应有行数、列数两个数字框,实际 {} 个", spins.len());
                let (rows, columns) = (spins[0].clone(), spins[1].clone());
                let (rows, columns) = (rows.downcast::<adw::SpinRow>().expect("按类型找到的"), columns.downcast::<adw::SpinRow>().expect("按类型找到的"));
                expect!(session, rows.value() == 3.0 && columns.value() == 3.0, "表格尺寸的初始值应是 3×3,实际 {}×{}", rows.value(), columns.value());
                expect!(session, dialog.heading().as_deref() == Some("插入表格"), "表格尺寸对话框的标题应是「插入表格」:{:?}", dialog.heading());
                rows.set_value(2.0);
                expect!(session, dialog.heading().as_deref() == Some("2×3 表格"), "改了行数后标题应报出当前尺寸:{:?}", dialog.heading());
                button!(session, dialog, "确定").emit_clicked();
                wait_closed(session, window.clone(), webview.clone(), 15, move |session| {
                    wait_state(
                        session,
                        webview.clone(),
                        "2 行、首行 3 格的表格",
                        |state| state["tableRows"] == 2 && state["firstRowCells"] == 3,
                        10,
                        move |session| table_caption(session, window, webview),
                    );
                });
            },
        );
    });
}

/// 4. 编辑表格标题。
fn table_caption(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对话框场景:编辑表格标题");
    caret_in(session, webview.clone(), ".ProseMirror table td p, .ProseMirror table th p", 0, move |session| {
        activate(&window, "editTableCaption");
        with_dialog(
            session,
            window.clone(),
            move |session, dialog| {
                expect!(session, dialog.heading().as_deref() == Some("编辑表格标题"), "对话框标题应是「编辑表格标题」:{:?}", dialog.heading());
                entry_row!(session, dialog).set_text("表题");
                button!(session, dialog, "确定").emit_clicked();
                wait_closed(session, window.clone(), webview.clone(), 15, move |session| {
                    wait_state(
                        session,
                        webview.clone(),
                        "表格上方的标题",
                        |state| state["tableCaptions"] == serde_json::json!(["表题"]),
                        10,
                        move |session| {
                            expect!(session, find_label(window.gtk_window(), "标题已更新").is_some(), "设置标题后状态栏应报「标题已更新」");
                            insert_footnote(session, window, webview);
                        },
                    );
                });
            },
        );
    });
}

/// 5. 插入脚注:成功与否由内核说了算,回包到达后状态栏才报「已插入脚注」。
fn insert_footnote(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对话框场景:插入脚注");
    // 光标放在第一段「第一段」之后。
    select(session, webview.clone(), "第一段正文与", 3, 3, move |session| {
        activate(&window, "insertFootnote");
        with_dialog(
            session,
            window.clone(),
            move |session, dialog| {
                expect!(session, dialog.heading().as_deref() == Some("插入脚注"), "对话框标题应是「插入脚注」:{:?}", dialog.heading());
                let label = entry_row!(session, dialog);
                let note = find_of_type(&dialog, gtk::TextView::static_type()).and_then(|widget| widget.downcast::<gtk::TextView>().ok());
                let Some(note) = note else {
                    session.fail("插入脚注的对话框里没有正文输入框");
                    return;
                };
                let ok = button!(session, dialog, "确定");
                expect!(session, !ok.is_sensitive(), "编号与正文都空着时「确定」不该可用");
                // 编号含方括号:即使有正文也不能提交。
                label.set_text("a]b");
                note.buffer().set_text("注释正文");
                expect!(session, !ok.is_sensitive(), "编号含方括号时「确定」不该可用");
                label.set_text("1");
                note.buffer().set_text("");
                expect!(session, !ok.is_sensitive(), "正文为空时「确定」不该可用");
                note.buffer().set_text("  注释正文  ");
                expect!(session, ok.is_sensitive(), "编号与正文都合法时「确定」应可用");
                ok.emit_clicked();
                wait_closed(session, window.clone(), webview.clone(), 15, move |session| {
                    wait_status(session, window.clone(), "已插入脚注", 20, move |session| {
                        wait_state(
                            session,
                            webview.clone(),
                            "编号为 1 的脚注引用",
                            |state| state["footnotes"] == serde_json::json!(["1"]),
                            10,
                            move |session| duplicate_footnote(session, window, webview),
                        );
                    });
                });
            },
        );
    });
}

/// 6. 同一个编号再用一次:内核拒绝,窗口把失败告诉用户。
fn duplicate_footnote(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对话框场景:重复的脚注编号");
    select(session, webview.clone(), "第三段", 1, 1, move |session| {
        activate(&window, "insertFootnote");
        with_dialog(
            session,
            window.clone(),
            move |session, dialog| {
                entry_row!(session, dialog).set_text("1");
                let note = find_of_type(&dialog, gtk::TextView::static_type()).and_then(|widget| widget.downcast::<gtk::TextView>().ok());
                let Some(note) = note else {
                    session.fail("插入脚注的对话框里没有正文输入框");
                    return;
                };
                note.buffer().set_text("再来一次");
                button!(session, dialog, "确定").emit_clicked();
                // 内核拒绝后窗口弹出提示:它要等回包到达才出现,而且会一直开着直到用户点「好」。
                wait_alert(
                    session,
                    window.clone(),
                    "脚注编号已存在或无效，请使用其他编号。",
                    20,
                    move |session, alert| {
                        button!(session, alert, "好").emit_clicked();
                        wait_closed(session, window.clone(), webview.clone(), 15, move |session| reset_footnote_label(session, window, webview));
                    },
                );
            },
        );
    });
}

/// 7. 重设脚注编号:输入框带着旧编号。
fn reset_footnote_label(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对话框场景:重设脚注编号");
    // 光标放进文末的脚注定义行。
    select(session, webview.clone(), "[^1]", 2, 2, move |session| {
        activate(&window, "resetFootnoteLabel");
        with_dialog(
            session,
            window.clone(),
            move |session, dialog| {
                expect!(session, dialog.heading().as_deref() == Some("重设脚注编号"), "对话框标题应是「重设脚注编号」:{:?}", dialog.heading());
                let field = entry_row!(session, dialog);
                expect!(session, field.text() == "1", "重设编号时输入框应带着旧编号:{}", field.text());
                field.set_text("2");
                button!(session, dialog, "确定").emit_clicked();
                wait_closed(session, window.clone(), webview.clone(), 15, move |session| {
                    wait_status(session, window.clone(), "已重设脚注编号", 20, move |session| {
                        wait_state(
                            session,
                            webview.clone(),
                            "引用改成新编号",
                            |state| state["footnotes"] == serde_json::json!(["2"]),
                            10,
                            move |session| code_language(session, window, webview),
                        );
                    });
                });
            },
        );
    });
}

/// 8. 声明代码语言。
fn code_language(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对话框场景:声明代码语言");
    select(session, webview.clone(), "console.log(1)", 7, 7, move |session| {
        activate(&window, "declareCodeLanguage");
        with_dialog(
            session,
            window.clone(),
            move |session, dialog| {
                let popup = find_of_type(&dialog, adw::ComboRow::static_type()).and_then(|widget| widget.downcast::<adw::ComboRow>().ok());
                let Some(popup) = popup else {
                    session.fail("代码语言对话框里没有常用语言下拉框");
                    return;
                };
                let custom = entry_row!(session, dialog);
                // 文档里的语言是 js,不在常用表里:填进自定义框。
                expect!(session, custom.text() == "js", "当前语言不在常用表里时应填在自定义框:{}", custom.text());
                // rust 在常用表里排第 24 项(下拉的第 0 项是「未指定」)。
                popup.set_selected(24);
                custom.set_text("");
                button!(session, dialog, "确定").emit_clicked();
                wait_closed(session, window.clone(), webview.clone(), 15, move |session| {
                    wait_state(
                        session,
                        webview.clone(),
                        "代码块的语言声明",
                        |state| state["codeLanguages"][0].as_str().is_some_and(|language| language.contains("rust")),
                        10,
                        move |session| {
                            expect!(session, find_label(window.gtk_window(), "代码语言已更新").is_some(), "声明语言后状态栏应报「代码语言已更新」");
                            math_number_guard(session, window, webview);
                        },
                    );
                });
            },
        );
    });
}

/// 9. 光标不在块级公式里:公式编号不弹对话框。
fn math_number_guard(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对话框场景:公式编号的前提");
    select(session, webview.clone(), "第一段", 1, 1, move |session| {
        activate(&window, "setMathNumber");
        step(session, 400, move |session| {
            expect!(session, open_alert(&window).is_none(), "光标不在块级公式里时不弹公式编号对话框");
            println!(
                "[probe] 带参数的宿主命令闭环通过:超链接、表格、标题、脚注、代码语言都经对话框拿到参数并落到文档里,内核的回包能报出成功与失败,取消后选区仍在,对话框关闭后焦点都回到编辑器"
            );
            session.finish(Ok(()));
        });
    });
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    // 界面语言定死,对话框文案才有确定的名字。
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.dialogs")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    // 走一遍注册(发出 startup):GTK 只允许在 startup 之后往应用里加窗口。
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    let settings = Rc::new(RefCell::new(AppSettings::default()));
    settings.borrow_mut().display_language = "zh-Hans".to_string();
    let windows = Rc::new(RefCell::new(Vec::new()));
    let window = AppWindow::new(&app, &context, settings, windows.clone());
    // 未命名文档 + 给定正文:不碰磁盘,直接得到一个载入好的标签。
    window.open_document_recovered(None, MARKDOWN.to_string());
    window.present();
    // 窗口表按普通启动的流程持有窗口;探针进程退出即释放。
    windows.borrow_mut().push(window.clone());
    std::mem::forget(windows);

    let Some(webview) = find_editor(window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到编辑器 WebView");
        return;
    };
    wait_state(
        session,
        webview.clone(),
        "载入的文档(两段正文 + 一个代码块)",
        |state| {
            state["paragraphs"].as_array().is_some_and(|paragraphs| paragraphs.len() == 2)
                && state["codeLanguages"].as_array().is_some_and(|languages| languages.len() == 1)
        },
        40,
        move |session| insert_link(session, window, webview),
    );
}
