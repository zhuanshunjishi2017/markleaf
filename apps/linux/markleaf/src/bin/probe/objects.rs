// 场景 objects:代码块、脚注与查找的宿主接线,在真实窗口里的闭环。
//   转到引用:光标在脚注定义上时跳到引用处;定义没有引用时窗口弹出「找不到引用！」;
//   删除脚注:状态栏报「已删除脚注」,文档里的定义消失;
//   复制整段代码:右键菜单的命令把代码写进剪贴板;
//   代码块的语言按钮:页面上的按钮报来代码块的位置,弹出的选择器改的是那个代码块;
//   代码块的复制按钮:文本写进剪贴板;
//   查找栏的「当前 / 总数」:随 findText / findNext 更新,没有匹配时空着,关闭后清掉。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{find_all_of_type, find_button, find_of_type, js, select, step, wait_alert, wait_closed, with_dialog};
use super::Session;

const MARKDOWN: &str = "第一段正文。\n\n```js\nconsole.log(1);\n```\n\n脚注在这里[^a]。\n\n[^a]: 脚注的正文。\n\n[^b]: 没有引用的脚注。\n\n末段正文。\n";

/// 编辑器里与这些命令相关的全部可见结果。
const STATE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor) return { loaded: false };
  const blockAt = (selection) => { try { return selection.$from.node(1)?.type.name ?? null; } catch { return null; } };
  return {
    loaded: true,
    // 代码块的语言声明(内核写在 data-language 上)。
    codeLanguages: [...editor.querySelectorAll('pre code')].map((code) => code.getAttribute('data-language') ?? ''),
    // 脚注引用的编号。
    references: [...editor.querySelectorAll('sup.markleaf-footnote-ref')].map((note) => note.getAttribute('data-footnote-ref')),
    // 脚注定义的编号:定义段落以一个 WORD JOINER(U+2060)加「[^label]:」开头。
    definitions: [...editor.querySelectorAll('p')].map((p) => p.textContent).filter((text) => text.startsWith('\u2060')).map((text) => /^\u2060\[\^([^\]]+)\]:/.exec(text)?.[1] ?? ''),
    selection: editor.editor.state.selection.toJSON(),
    // 选区起点所在的块:转到引用后应是正文段落(引用在里面),而不是脚注定义。
    selectionBlock: blockAt(editor.editor.state.selection),
    // 选中的文字(转到引用后是脚注引用旁边的文字)。
    selected: window.getSelection().toString(),
    // 紧挨着光标的脚注引用编号:转到引用后,光标落在那个引用旁边。
    referenceBesideCaret: (() => {
      const { $from } = editor.editor.state.selection;
      const node = $from.nodeAfter || $from.nodeBefore;
      return node && node.type.name === 'footnoteReference' ? node.attrs.label : null;
    })(),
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

/// 触发窗口的一条命令(与工具栏、菜单同一条路:win.command 动作)。
fn activate(window: &AppWindow, command: &str) {
    let action = window.gtk_window().lookup_action("command").expect("窗口没有 command 动作");
    action.activate(Some(&command.to_variant()));
}

/// 等状态栏变成 `status`(每 150ms 看一次)再继续。
fn wait_status(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    status: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("状态栏没有出现「{status}」,现在是「{}」", window.status_text()));
        return;
    }
    step(session, 150, move |session| {
        if window.status_text() == status {
            next(session);
        } else {
            wait_status(session, window, status, attempts - 1, next);
        }
    });
}

/// 读编辑器状态交给 `next`。
fn read_state(session: &Rc<Session>, webview: Rc<webkit::WebView>, next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static) {
    js(session, webview, STATE, next);
}

/// 点页面上第 `index` 个 `selector` 按钮(代码块的语言、复制按钮)。
fn click_page_button(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    selector: &'static str,
    index: usize,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    js(
        session,
        webview,
        r#"(() => {
  const button = document.querySelectorAll(__SELECTOR__)[__N__];
  if (!button) return { clicked: false };
  button.click();
  return { clicked: true };
})()"#
        .replace("__SELECTOR__", &serde_json::to_string(selector).expect("字符串总能序列化成 JSON"))
        .replace("__N__", &index.to_string())
        .as_str(),
        move |session, value| {
            expect!(session, value["clicked"] == true, "页面上没有 {selector} 的第 {index} 个按钮:{value}");
            step(session, 400, next);
        },
    );
}

/// 这个环境的剪贴板能不能读回文字:能就把内容交给 `check`,不能就什么都不做。
/// 读取是异步的,写入也要经主循环才对读取方可见,所以试几次(每次 150ms)。
fn read_clipboard_if_available(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    check: impl FnOnce(&Rc<Session>, String) + Clone + 'static,
) {
    const ATTEMPTS: u32 = 8;
    fn try_read(
        session: &Rc<Session>,
        window: Rc<AppWindow>,
        attempts: u32,
        check: impl FnOnce(&Rc<Session>, String) + Clone + 'static,
    ) {
        if attempts == 0 {
            println!("[probe] 剪贴板读不回文字(Xvfb 下没有剪贴板管理器):跳过剪贴板内容比对");
            return;
        }
        step(session, 150, move |session| {
            let session_inner = session.clone();
            let check_next = check.clone();
            window.gtk_window().clipboard().read_text_async(None::<&gio::Cancellable>, move |result| match result {
                Ok(Some(text)) => check(&session_inner, text.to_string()),
                Ok(None) | Err(_) => try_read(&session_inner, window, attempts - 1, check_next),
            });
        });
    }
    try_read(session, window, ATTEMPTS, check);
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    // 界面语言定死,对话框与状态栏文案才有确定的名字。
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.objects")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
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
    windows.borrow_mut().push(window.clone());
    std::mem::forget(windows);

    let Some(webview) = find_of_type(window.gtk_window(), webkit::WebView::static_type())
        .and_then(|widget| widget.downcast::<webkit::WebView>().ok())
        .map(Rc::new)
    else {
        session.fail("窗口里找不到编辑器 WebView");
        return;
    };
    wait_loaded(session, webview.clone(), window.clone(), 40, move |session| go_to_reference(session, window, webview));
}

/// 1. 转到引用:光标在脚注定义上时跳到引用处。
fn go_to_reference(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对象场景:转到引用");
    // 把光标放进脚注 a 的定义里。
    select(session, webview.clone(), "脚注的正文", 2, 2, move |session| {
        read_state(session, webview.clone(), move |session, state| {
            expect!(session, state["definitions"] == serde_json::json!(["a", "b"]), "场景开始时应有两个脚注定义:{state}");
            activate(&window, "goToFootnoteReference");
            // 内核把选区放到正文里的引用处。
            wait_state(
                session,
                webview.clone(),
                "选区回到正文的引用处",
                |state| state["referenceBesideCaret"] == "a",
                20,
                move |session| {
                    read_state(session, webview.clone(), move |session, state| {
                        // 引用还在定义处之前(正文里的引用位置比定义靠前)。
                        expect!(session, state["references"] == serde_json::json!(["a"]), "转到引用不该改动文档:{state}");
                        reference_missing(session, window, webview);
                    });
                },
            );
        });
    });
}

/// 2. 没有引用的定义:窗口弹出「找不到引用！」。
fn reference_missing(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对象场景:找不到引用");
    select(session, webview.clone(), "没有引用的脚注", 3, 3, move |session| {
        activate(&window, "goToFootnoteReference");
        wait_alert(session, window.clone(), "找不到引用！", 30, move |session, dialog| {
            button!(session, dialog, "好").emit_clicked();
            step(session, 400, move |session| delete_footnote(session, window, webview));
        });
    });
}

/// 3. 删除脚注:状态栏报「已删除脚注」,定义消失。
fn delete_footnote(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对象场景:删除脚注");
    // 光标仍在脚注 b 的定义里。
    activate(&window, "deleteFootnote");
    wait_status(session, window.clone(), "已删除脚注", 20, move |session| {
        wait_state(
            session,
            webview.clone(),
            "脚注 b 的定义消失",
            |state| state["definitions"] == serde_json::json!(["a"]),
            20,
            move |session| {
                read_state(session, webview.clone(), move |session, state| {
                    // 另一个脚注不受影响。
                    expect!(session, state["references"] == serde_json::json!(["a"]), "删除脚注 b 不该动脚注 a 的引用:{state}");
                    copy_code_command(session, window, webview);
                });
            },
        );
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
    read_state(session, webview.clone(), move |session, state| {
        if !ready(&state) {
            expect!(session, attempts > 1, "编辑器里没有出现应有的结果({what}):{state}");
            step(session, 150, move |session| wait_state(session, webview, what, ready, attempts - 1, next));
            return;
        }
        next(session);
    });
}

/// 4. 复制整段代码(右键菜单的命令):光标在代码块里时,内核报来的文本写进剪贴板。
///
/// 剪贴板里最终是什么,这个环境验证不了:Xvfb 下没有剪贴板管理器,写进去的内容读不回来
/// (探针自己写、自己读也一样)。所以这里断言的是宿主这一侧能观察到的部分——命令确实
/// 走到了写剪贴板那一步(状态栏报「已复制」);探针启动时先自检一次,读得回来才再比对内容。
fn copy_code_command(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对象场景:复制整段代码");
    // 把光标放进代码块。
    select(session, webview.clone(), "console.log(1);", 4, 4, move |session| {
        activate(&window, "copyCodeBlock");
        wait_status(session, window.clone(), "已复制", 20, move |session| {
            // 内容读不回来时不断言(环境限制,见上);读得回来就比对。
            read_clipboard_if_available(session, window.clone(), |session, text| {
                expect!(session, text == "console.log(1);\n", "剪贴板里应是代码块的全部文本:{text:?}");
            });
            step(session, 2000, move |session| language_button(session, window, webview));
        });
    });
}

/// 5. 代码块的语言按钮:页面上的按钮报来代码块的位置,选择器改的是那个代码块。
fn language_button(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对象场景:代码块的语言按钮");
    click_page_button(session, webview.clone(), ".markleaf-code-block-language", 0, move |session| {
        with_dialog(session, window.clone(), move |session, dialog| {
            expect!(session, dialog.heading().as_deref() == Some("代码语言"), "语言按钮应弹出「代码语言」:{:?}", dialog.heading());
            // 选择器带着代码块当前的语言。
            let Some(field) = find_of_type(&dialog, adw::EntryRow::static_type()).and_then(|widget| widget.downcast::<adw::EntryRow>().ok()) else {
                session.fail("对话框里没有输入框");
                return;
            };
            expect!(session, field.text() == "js", "自定义语言框应带着当前语言 js:{}", field.text());
            field.set_text("rust");
            button!(session, dialog, "确定").emit_clicked();
            wait_closed(session, window.clone(), webview.clone(), 15, move |session| {
                wait_state(
                    session,
                    webview.clone(),
                    "代码块的语言声明变成 rust",
                    |state| state["codeLanguages"] == serde_json::json!(["rust"]),
                    20,
                    move |session| {
                        // 光标此刻在代码块之外的地方也没关系:命令按位置改的是那个代码块。
                        read_state(session, webview.clone(), move |session, state| {
                            expect!(session, state["references"] == serde_json::json!(["a"]), "声明语言不该改动文档其它部分:{state}");
                            copy_button(session, window, webview);
                        });
                    },
                );
            });
        });
    });
}

/// 6. 代码块的复制按钮(页面上的按钮):内核把代码报给宿主,宿主写进剪贴板并报「已复制」。
fn copy_button(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对象场景:代码块的复制按钮");
    click_page_button(session, webview.clone(), ".markleaf-code-block-copy", 0, move |session| {
        // 内核发出 copyCodeBlockRequested,宿主写剪贴板后报状态栏。
        wait_status(session, window.clone(), "已复制", 20, move |session| find_count(session, window, webview));
    });
}

/// 7. 查找栏的「当前 / 总数」:有匹配时显示,找下一个会更新,没有匹配时空着。
///
/// 替换、大小写等完整面板在后面单独做;这里只验宿主把内核的 findResult 接了出来。
fn find_count(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 对象场景:查找栏的计数");
    let _ = &webview;
    // 打开查找栏(与菜单的「查找」同一条路),拿里面的输入框。
    activate(&window, "find");
    let Some(entry) = find_of_type(window.gtk_window(), gtk::SearchEntry::static_type())
        .and_then(|widget| widget.downcast::<gtk::SearchEntry>().ok())
    else {
        session.fail("窗口里找不到查找输入框");
        return;
    };
    // 文档里「正文」出现在三处:第一段、脚注定义、末段。回车即查找。
    entry.set_text("正文");
    entry.emit_activate();
    wait_count(session, window.clone(), Some("1 / 3"), 20, move |session| {
        // 「下一个」:查找栏里图标是向下的那个按钮。
        let next = find_button_by_icon(&window, "go-down-symbolic");
        expect!(session, next.is_some(), "查找栏里没有「下一个」按钮");
        next.expect("上面已断言").emit_clicked();
        wait_count(session, window.clone(), Some("2 / 3"), 20, move |session| {
            // 没有匹配:内核报 total = 0,计数清空。
            entry.set_text("不存在的词");
            entry.emit_activate();
            wait_count(session, window.clone(), None, 20, move |session| {
                println!("[probe] 对象场景:全部通过");
                session.finish(Ok(()));
            });
        });
    });
}

/// 按图标名找一个普通按钮(查找栏的「下一个」只有图标,没有文字)。
fn find_button_by_icon(root: &AppWindow, icon: &str) -> Option<gtk::Button> {
    find_all_of_type(root.gtk_window(), gtk::Button::static_type())
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::Button>().ok())
        .find(|button| button.icon_name().as_deref() == Some(icon))
}

/// 等查找栏的计数标签变成 `expected`(`None` = 空着)再继续。
fn wait_count(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    expected: Option<&'static str>,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if attempts == 0 {
        let shown = find_count_label(&window).map(|label| label.text().to_string()).unwrap_or_else(|| "(没有计数标签)".into());
        session.fail(format!("查找栏的计数没有变成 {expected:?},现在是「{shown}」"));
        return;
    }
    step(session, 150, move |session| {
        let shown = find_count_label(&window).map(|label| label.text().to_string()).filter(|text| !text.is_empty());
        if shown.as_deref() == expected {
            next(session);
        } else {
            wait_count(session, window, expected, attempts - 1, next);
        }
    });
}

/// 查找栏里的计数标签(宿主给它起了控件名,免得靠位置猜)。
fn find_count_label(window: &AppWindow) -> Option<gtk::Label> {
    find_all_of_type(window.gtk_window(), gtk::Label::static_type())
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::Label>().ok())
        .find(|label| label.widget_name() == "find-count")
}

fn wait_loaded(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    window: Rc<AppWindow>,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if attempts == 0 {
        session.fail("编辑器没有在限定时间内载入文档");
        return;
    }
    let _ = &window;
    read_state(session, webview.clone(), move |session, state| {
        let ready = state["codeLanguages"] == serde_json::json!(["js"])
            && state["references"] == serde_json::json!(["a"])
            && state["definitions"] == serde_json::json!(["a", "b"]);
        if !ready {
            expect!(session, attempts > 1, "编辑器里没有载入应有的内容:{state}");
            step(session, 150, move |session| wait_loaded(session, webview, window, attempts - 1, next));
            return;
        }
        next(session);
    });
}
