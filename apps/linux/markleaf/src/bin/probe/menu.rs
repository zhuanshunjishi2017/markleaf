// 场景 menu:真实窗口里的右键菜单闭环。
//   在页面的第一段上合成一次 contextmenu → 窗口在 WebView 下弹出菜单,内核进入右键会话;
//   点「段落 › 重复该段」(子菜单里的条目)→ 第一段多出一份,整个菜单收起,窗口向内核发了
//   endContextMenu(右键时打上的「保留选区」标记被清除),键盘焦点回到 WebView;
//   再开一次直接收起(点到别处走的是同一条 closed 路径);
//   连开两次只留一个菜单,旧菜单的关闭不会提前结束内核的右键会话。
use std::cell::RefCell;
use std::rc::Rc;

use gtk::gio;
use gtk::prelude::*;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{find_button, find_editor, find_menu_button, focused, popovers_under, step};
use super::{eval_js, Session};

/// 两段正文;第一段用来右键,重复后应出现两次。
const MARKDOWN: &str = "第一段正文。\n\n第二段正文。\n";

/// 内核在右键时给编辑器根节点打上 data-markleaf-preserve-selection,收到 endContextMenu
/// 才清除:这个标记就是「右键会话还在不在」的指示灯。
const STATE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor) return { loaded: false };
  return {
    loaded: true,
    paragraphs: [...editor.querySelectorAll('p')].map((paragraph) => paragraph.textContent),
    session: editor.hasAttribute('data-markleaf-preserve-selection'),
  };
})()"#;

macro_rules! expect {
    ($session:expr, $condition:expr, $($arg:tt)+) => {
        if !($condition) {
            $session.fail(format!($($arg)+));
            return;
        }
    };
}

/// 求值一段 JS,把结果(必须是 JSON 值)交给 `done`;求值失败即场景失败。
fn js(session: &Rc<Session>, webview: Rc<webkit::WebView>, script: &str, done: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static) {
    let session = session.clone();
    eval_js(&webview, script, move |result| match result {
        Ok(raw) => match serde_json::from_str::<serde_json::Value>(&raw) {
            Ok(value) => done(&session, value),
            Err(error) => session.fail(format!("页面求值结果不是 JSON({error}):{raw}")),
        },
        Err(error) => session.fail(format!("页面求值失败:{error}")),
    });
}

/// 在第一段上合成 `times` 次 contextmenu;稍等后把 WebView 下的菜单交给 `next`。
fn request_context_menu(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    times: usize,
    next: impl FnOnce(&Rc<Session>, Vec<gtk::Popover>) + 'static,
) {
    js(
        session,
        webview.clone(),
        &format!(
            r#"(() => {{
  const paragraph = document.querySelector('.ProseMirror p');
  if (!paragraph) return {{ opened: false }};
  const rect = paragraph.getBoundingClientRect();
  for (let i = 0; i < {times}; i += 1) {{
    paragraph.dispatchEvent(new MouseEvent('contextmenu', {{
      bubbles: true, cancelable: true, button: 2,
      clientX: rect.left + 20, clientY: rect.top + rect.height / 2,
    }}));
  }}
  return {{ opened: true }};
}})()"#
        ),
        move |session, value| {
            expect!(session, value["opened"] == true, "页面上找不到第一段:{value}");
            step(session, 400, move |session| next(session, popovers_under(webview.as_ref())));
        },
    );
}

fn focus_is_editor(window: &AppWindow, webview: &webkit::WebView) -> bool {
    focused(window.gtk_window()).is_some_and(|widget| std::ptr::eq(widget.as_ptr() as *const (), webview.as_ptr() as *const ()))
}

fn focused_name(window: &AppWindow) -> String {
    focused(window.gtk_window()).map_or_else(|| "无".to_string(), |widget| widget.type_().to_string())
}

/// 第一步:点子菜单里的条目。
fn pick_nested_item(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    request_context_menu(
        session,
        webview.clone(),
        1,
        move |session, popovers| {
            expect!(session, popovers.len() == 1 && popovers[0].is_mapped(), "右键后 WebView 下应有 1 个菜单,实际 {} 个", popovers.len());
            js(
                session,
                webview.clone(),
                STATE,
                move |session, state| {
                    expect!(session, state["session"] == true, "菜单打开期间内核应在右键会话里:{state}");
                    let submenu = find_menu_button(webview.as_ref(), "段落");
                    expect!(session, submenu.is_some(), "普通段落的右键菜单里没有「段落」子菜单");
                    submenu.expect("上面已断言").set_active(true);
                    step(
                        session,
                        300,
                        move |session| {
                            let item = find_button(webview.as_ref(), "重复该段");
                            expect!(session, item.is_some(), "「段落」子菜单里没有「重复该段」");
                            // 启用态取自内核的 actions 表:普通段落里的「重复该段」应当可用。
                            expect!(session, item.as_ref().is_some_and(|button| button.is_sensitive()), "「重复该段」不该是灰的");
                            item.expect("上面已断言").emit_clicked();

                            // 点的瞬间:整个菜单(连子菜单)已隐藏,键盘焦点已经回到编辑器。
                            expect!(
                                session,
                                popovers_under(webview.as_ref()).iter().all(|popover| !popover.is_visible()),
                                "点了子菜单条目后整个菜单应收起"
                            );
                            expect!(session, focus_is_editor(&window, &webview), "菜单收起后键盘焦点应回到 WebView,实际在 {}", focused_name(&window));
                            step(
                                session,
                                300,
                                move |session| {
                                    expect!(session, popovers_under(webview.as_ref()).is_empty(), "关闭通知到达时菜单应已从 WebView 下摘掉");
                                    js(
                                        session,
                                        webview.clone(),
                                        STATE,
                                        move |session, state| {
                                            let copies = state["paragraphs"].as_array().map(|paragraphs| {
                                                paragraphs.iter().filter(|paragraph| paragraph.as_str() == Some("第一段正文。")).count()
                                            }).unwrap_or(0);
                                            expect!(session, copies == 2, "点「重复该段」后第一段应出现两次,实际 {copies} 次:{state}");
                                            expect!(session, state["session"] == false, "菜单关闭后窗口应发 endContextMenu 结束右键会话:{state}");
                                            dismiss_from_outside(session, window, webview);
                                        },
                                    );
                                },
                            );
                        },
                    );
                },
            );
        },
    );
}

/// 第二步:菜单开着时直接收起。
fn dismiss_from_outside(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    request_context_menu(
        session,
        webview.clone(),
        1,
        move |session, popovers| {
            expect!(session, popovers.len() == 1 && popovers[0].is_mapped(), "再右键一次应有 1 个菜单,实际 {} 个", popovers.len());
            popovers[0].popdown();
            expect!(session, !popovers[0].is_visible(), "popdown 应立刻隐藏菜单");
            expect!(session, focus_is_editor(&window, &webview), "菜单收起后键盘焦点应回到 WebView,实际在 {}", focused_name(&window));
            step(
                session,
                300,
                move |session| {
                    expect!(session, popovers_under(webview.as_ref()).is_empty(), "收起的菜单应从 WebView 下摘掉");
                    js(
                        session,
                        webview.clone(),
                        STATE,
                        move |session, state| {
                            expect!(session, state["session"] == false, "菜单关闭后右键会话应结束:{state}");
                            replace_with_new_menu(session, window, webview);
                        },
                    );
                },
            );
        },
    );
}

/// 第三步:连着两次右键请求,新菜单顶掉旧菜单。
fn replace_with_new_menu(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    request_context_menu(
        session,
        webview.clone(),
        2,
        move |session, popovers| {
            expect!(session, popovers.len() == 1 && popovers[0].is_mapped(), "连开两次后应只剩 1 个菜单,实际 {} 个", popovers.len());
            // 旧菜单的关闭通知这时已经送到窗口:它不应结束内核的会话,因为新菜单还开着。
            js(
                session,
                webview.clone(),
                STATE,
                move |session, state| {
                    expect!(session, state["session"] == true, "新菜单还开着,右键会话不应被旧菜单的关闭提前结束:{state}");
                    popovers[0].popdown();
                    step(
                        session,
                        300,
                        move |session| {
                            expect!(session, popovers_under(webview.as_ref()).is_empty(), "最后一个菜单关闭后 WebView 下不应留浮层");
                            expect!(session, focus_is_editor(&window, &webview), "菜单收起后键盘焦点应回到 WebView,实际在 {}", focused_name(&window));
                            js(
                                session,
                                webview.clone(),
                                STATE,
                                move |session, state| {
                                    expect!(session, state["session"] == false, "最后一个菜单关闭后右键会话应结束:{state}");
                                    println!("[probe] 右键菜单闭环通过:子菜单条目生效,三次关闭都结束了内核的右键会话,焦点都回到了编辑器");
                                    session.finish(Ok(()));
                                },
                            );
                        },
                    );
                },
            );
        },
    );
}

/// 等编辑器把文档画出来(每次间隔 250ms,最多 `attempts` 次)。
fn wait_loaded(session: &Rc<Session>, webview: Rc<webkit::WebView>, attempts: u32, next: impl FnOnce(&Rc<Session>) + 'static) {
    if attempts == 0 {
        session.fail("编辑器没有在限定时间内载入文档");
        return;
    }
    js(
        session,
        webview.clone(),
        STATE,
        move |session, state| {
            if state["paragraphs"].as_array().is_some_and(|paragraphs| paragraphs.len() == 2) {
                step(session, 300, next);
            } else {
                step(
                    session,
                    250,
                    move |session| wait_loaded(session, webview, attempts - 1, next),
                );
            }
        },
    );
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    // 界面语言定死,菜单文案才有确定的名字。
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.menu")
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
    wait_loaded(
        session,
        webview.clone(),
        40,
        move |session| pick_nested_item(session, window.clone(), webview.clone()),
    );
}
