// 探针共用的小工具:在控件树里找东西、稍后执行一步。
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;

use markleaf::ui::window::AppWindow;

use super::{eval_js, Session};

/// 稍后执行一步,并把会话交给它;场景已经结束就不再执行。
pub fn step(session: &Rc<Session>, ms: u64, run: impl FnOnce(&Rc<Session>) + 'static) {
    let session = session.clone();
    gtk::glib::timeout_add_local_once(Duration::from_millis(ms), move || {
        if !session.is_finished() {
            run(&session);
        }
    });
}

/// 控件树的先序遍历,取第一个满足 `matches` 的控件。
fn find_widget(root: &gtk::Widget, matches: &dyn Fn(&gtk::Widget) -> bool) -> Option<gtk::Widget> {
    if matches(root) {
        return Some(root.clone());
    }
    let mut child = root.first_child();
    while let Some(widget) = child {
        if let Some(found) = find_widget(&widget, matches) {
            return Some(found);
        }
        child = widget.next_sibling();
    }
    None
}

/// `root` 的控件树里挂着的浮层。浮层是父控件的子控件:菜单弹出后会出现在这里,
/// 关闭并摘掉后消失。
pub fn popovers_under(root: &impl IsA<gtk::Widget>) -> Vec<gtk::Popover> {
    let root = root.upcast_ref::<gtk::Widget>();
    let mut found = Vec::new();
    let mut child = root.first_child();
    while let Some(widget) = child {
        if let Ok(popover) = widget.clone().downcast::<gtk::Popover>() {
            found.push(popover);
        }
        child = widget.next_sibling();
    }
    found
}

fn button_labeled(widget: &gtk::Widget, label: &str) -> bool {
    widget.clone().downcast::<gtk::Button>().ok().is_some_and(|button| button.label().as_deref() == Some(label))
}

fn menu_button_labeled(widget: &gtk::Widget, label: &str) -> bool {
    widget.clone().downcast::<gtk::MenuButton>().ok().is_some_and(|button| button.label().as_deref() == Some(label))
}

/// 按 label 找普通按钮(递归;子菜单浮层里的也算)。
pub fn find_button(root: &impl IsA<gtk::Widget>, label: &str) -> Option<gtk::Button> {
    find_widget(root.upcast_ref::<gtk::Widget>(), &|widget| button_labeled(widget, label))
        .and_then(|widget| widget.downcast::<gtk::Button>().ok())
}

/// 按 label 找带弹出菜单的按钮。
pub fn find_menu_button(root: &impl IsA<gtk::Widget>, label: &str) -> Option<gtk::MenuButton> {
    find_widget(root.upcast_ref::<gtk::Widget>(), &|widget| menu_button_labeled(widget, label))
        .and_then(|widget| widget.downcast::<gtk::MenuButton>().ok())
}

/// 按类型找第一个该类型的控件(递归)。
pub fn find_of_type(root: &impl IsA<gtk::Widget>, type_: gtk::glib::types::Type) -> Option<gtk::Widget> {
    find_widget(root.upcast_ref::<gtk::Widget>(), &|widget| widget.type_() == type_)
}

/// 按类型找出全部该类型的控件(递归,先序)。
pub fn find_all_of_type(root: &impl IsA<gtk::Widget>, type_: gtk::glib::types::Type) -> Vec<gtk::Widget> {
    let mut found = Vec::new();
    collect_of_type(root.upcast_ref::<gtk::Widget>(), type_, &mut found);
    found
}

fn collect_of_type(root: &gtk::Widget, type_: gtk::glib::types::Type, found: &mut Vec<gtk::Widget>) {
    if root.type_() == type_ {
        found.push(root.clone());
    }
    let mut child = root.first_child();
    while let Some(widget) = child {
        collect_of_type(&widget, type_, found);
        child = widget.next_sibling();
    }
}

/// 文本正好是 `text` 的第一个标签(递归)。
pub fn find_label(root: &impl IsA<gtk::Widget>, text: &str) -> Option<gtk::Label> {
    find_widget(root.upcast_ref::<gtk::Widget>(), &|widget| {
        widget.clone().downcast::<gtk::Label>().ok().is_some_and(|label| label.text() == text)
    })
    .and_then(|widget| widget.downcast::<gtk::Label>().ok())
}

/// 窗口当前拿着键盘焦点的控件。
pub fn focused(root: &adw::ApplicationWindow) -> Option<gtk::Widget> {
    RootExt::focus(root)
}

/// 窗口当前的键盘焦点是否在 `widget` 上。
pub fn focus_is(window: &adw::ApplicationWindow, widget: &impl IsA<gtk::Widget>) -> bool {
    let widget = widget.upcast_ref::<gtk::Widget>();
    focused(window).is_some_and(|focused| std::ptr::eq(focused.as_ptr() as *const (), widget.as_ptr() as *const ()))
}

/// 窗口当前拿着键盘焦点的控件类型(断言消息用)。
pub fn focused_name(window: &adw::ApplicationWindow) -> String {
    focused(window).map_or_else(|| "无".to_string(), |widget| widget.type_().to_string())
}

/// 求值一段 JS,把结果(必须是 JSON 值)交给 `done`;求值失败即场景失败。
pub fn js(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    script: &str,
    done: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static,
) {
    let session = session.clone();
    // 失败时把脚本的开头一起报出来:场景里求值的地方多,只报错误认不出是哪一处。
    let head = script.chars().take(400).collect::<String>();
    eval_js(&webview, script, move |result| match result {
        Ok(raw) => match serde_json::from_str::<serde_json::Value>(&raw) {
            Ok(value) => done(&session, value),
            Err(error) => session.fail(format!("页面求值结果不是 JSON({error}):{raw}")),
        },
        Err(error) => session.fail(format!("页面求值失败:{error};脚本:{head}")),
    })
}

fn system_clipboard() -> Option<gtk::gdk::Clipboard> {
    gtk::gdk::Display::default().map(|display| display.clipboard())
}

/// 把文字写进系统剪贴板。
pub fn set_clipboard_text(text: &str) {
    if let Some(clipboard) = system_clipboard() {
        clipboard.set_text(text);
    }
}

/// 读系统剪贴板里的文字交给 `next`。写入要经主循环才对读取方可见,所以每 150ms 试一次;
/// 试完还读不到就判场景失败:探针只跑 Xvfb 的 X11 后端,那里本进程写的剪贴板读得回来
/// (无焦点的 Wayland 客户端写的内容会被合成器丢掉,所以无头运行必须指定 X11 后端)。
pub fn read_clipboard(session: &Rc<Session>, attempts: u32, next: impl FnOnce(&Rc<Session>, String) + Clone + 'static) {
    let Some(clipboard) = system_clipboard() else {
        session.fail("这个显示上没有系统剪贴板");
        return;
    };
    if attempts == 0 {
        session.fail(format!("剪贴板里读不到文字(它声明的格式:{:?})", clipboard.formats().mime_types()));
        return;
    }
    step(session, 150, move |session| {
        let session = session.clone();
        let retry_with = next.clone();
        clipboard.read_text_async(None::<&gtk::gio::Cancellable>, move |result| match result {
            Ok(Some(text)) => next(&session, text.to_string()),
            Ok(None) | Err(_) => read_clipboard(&session, attempts - 1, retry_with),
        });
    });
}

/// 系统剪贴板此刻声明的 MIME 类型。
pub fn clipboard_mime_types() -> Vec<String> {
    system_clipboard()
        .map(|clipboard| clipboard.formats().mime_types().iter().map(|mime| mime.to_string()).collect())
        .unwrap_or_default()
}

/// 把一个内容提供者放进系统剪贴板。
pub fn set_clipboard_content(content: Option<&gtk::gdk::ContentProvider>) {
    if let Some(clipboard) = system_clipboard() {
        clipboard.set_content(content).expect("写系统剪贴板");
    }
}

/// 读剪贴板里 text/html 的内容(剪贴板不提供或读不到时为 None)交给 `next`。
pub fn read_clipboard_html(session: &Rc<Session>, attempts: u32, next: impl FnOnce(&Rc<Session>, Option<String>) + Clone + 'static) {
    let Some(clipboard) = system_clipboard() else {
        session.fail("这个显示上没有系统剪贴板");
        return;
    };
    step(session, 150, move |session| {
        let session = session.clone();
        let retry_with = next.clone();
        clipboard.read_async(&["text/html"], gtk::glib::Priority::DEFAULT, None::<&gtk::gio::Cancellable>, move |result| {
            let Ok((stream, _mime)) = result else {
                retry_or_finish(session, attempts, retry_with, None);
                return;
            };
            let session = session.clone();
            let retry_with = retry_with.clone();
            stream.read_bytes_async(64 * 1024 * 1024, gtk::glib::Priority::DEFAULT, None::<&gtk::gio::Cancellable>, move |bytes| {
                let html = bytes.ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
                retry_or_finish(session, attempts, retry_with, html);
            });
        });
    });
}

/// 剪贴板读不到 HTML:还有次数就再读一次,用完就把 None 交给 `next`(它可能本来就不提供 HTML)。
fn retry_or_finish(session: Rc<Session>, attempts: u32, next: impl FnOnce(&Rc<Session>, Option<String>) + Clone + 'static, html: Option<String>) {
    if html.is_some() || attempts <= 1 {
        next(&session, html);
    } else {
        read_clipboard_html(&session, attempts - 1, next);
    }
}

/// 让编辑器拿着键盘焦点,等页面安定下来再继续。
/// 内核有焦点时才会跟随页面里的选区变化。焦点回到 WebView 之后,WebKitGTK 在页面层面处理
/// 「获得焦点」要晚上几百毫秒,还会把失焦时记下的选区写回来:先等页面拿到焦点、编辑器拿到焦点,
/// 再留一小段让它写完,之后摆的选区才不会被盖掉。
pub fn focus_editor(session: &Rc<Session>, webview: Rc<webkit::WebView>, next: impl FnOnce(&Rc<Session>) + 'static) {
    webview.grab_focus();
    wait_page_focus(session, webview, 12, next);
}

fn wait_page_focus(session: &Rc<Session>, webview: Rc<webkit::WebView>, attempts: u32, next: impl FnOnce(&Rc<Session>) + 'static) {
    js(
        session,
        webview.clone(),
        r#"(() => ({ focused: document.hasFocus() }))()"#,
        move |session, value| {
            expect!(session, value["focused"] == true || attempts > 1, "页面拿不到焦点");
            if value["focused"] != true {
                step(session, 150, move |session| wait_page_focus(session, webview, attempts - 1, next));
                return;
            }
            js(
                session,
                webview,
                r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor) return { focused: false };
  editor.focus();
  return { focused: document.activeElement === editor };
})()"#,
                move |session, value| {
                    expect!(session, value["focused"] == true, "编辑器拿不到焦点");
                    step(session, 450, next);
                },
            )
        },
    )
}

/// 把选区放到编辑器里第一个包含 `needle` 的文本节点上:`[start, end)` 相对 `needle` 的起点。
/// 先让编辑器拿着键盘焦点:内核有焦点时才会跟随页面里的选区变化。
pub fn select(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    needle: &'static str,
    start: u32,
    end: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    focus_editor(session, webview.clone(), move |session| place_selection(session, webview, needle, start, end, next));
}

/// 同 [`select`],但不强求键盘焦点:只读的编辑器不接受焦点,文字照样能选。
/// 内核没有焦点时不会跟随页面里的选区,所以要拷贝这段文字得先让页面把选区报上去。
pub fn select_without_focus(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    needle: &'static str,
    start: u32,
    end: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    place_selection(session, webview, needle, start, end, next);
}

/// 摆选区(见 [`select`])。
fn place_selection(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    needle: &'static str,
    start: u32,
    end: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    let (detour, target) = (PLACE.to_owned(), PLACE.to_owned());
    let detour = detour.replacen("__RANGE__", "range.setStart(node, at); range.setEnd(node, at);", 1);
    let target = target.replacen(
        "__RANGE__",
        &format!("range.setStart(node, at + {start}); range.setEnd(node, at + {end});"),
        1,
    );
    let (detour, target) = (
        detour.replacen("__NEEDLE__", &serde_json::to_string(needle).expect("字符串总能序列化成 JSON"), 1),
        target.replacen("__NEEDLE__", &serde_json::to_string(needle).expect("字符串总能序列化成 JSON"), 1),
    );
    place(session, webview, detour, target, move |session, value| {
        expect!(session, value["placed"] == true, "没能在编辑器里定位「{needle}」:{value}");
        next(session);
    });
}

/// 选区落在第一个包含 __NEEDLE__ 的文本节点上;__RANGE__ 处决定具体落在哪。
const PLACE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  const needle = __NEEDLE__;
  const walker = document.createTreeWalker(editor, NodeFilter.SHOW_TEXT);
  let node;
  while ((node = walker.nextNode())) {
    const at = node.textContent.indexOf(needle);
    if (at < 0) continue;
    const range = document.createRange();
    __RANGE__
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    return { placed: true, selected: selection.toString() };
  }
  return { placed: false, reason: 'not found' };
})()"#;

/// 把光标放到编辑器里第 `index` 个 `selector` 元素的内容末尾(空表格单元这类没有文本节点的地方:
/// 选区要落在单元格里面的段落上,落在单元格自身会被内核归到表格外的相邻段落)。
pub fn caret_in(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    selector: &'static str,
    index: usize,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    focus_editor(session, webview.clone(), move |session| {
        let (detour, target) = (CARET.to_owned(), CARET.to_owned());
        let detour = detour.replacen("__HOST__", "editor", 1);
        let target = target.replacen(
            "__HOST__",
            &format!("document.querySelectorAll({})[{index}]", serde_json::to_string(selector).expect("字符串总能序列化成 JSON")),
            1,
        );
        place(session, webview, detour, target, move |session, value| {
            expect!(session, value["placed"] == true, "没能在编辑器里定位 {selector} 的第 {index} 个:{value}");
            next(session);
        });
    });
}

/// 把选区放到 __HOST__ 元素的内容末尾。
const CARET: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  const host = __HOST__;
  if (!host) return { placed: false, reason: 'not found' };
  const range = document.createRange();
  range.setStart(host, host.childNodes.length);
  range.collapse(true);
  const selection = window.getSelection();
  selection.removeAllRanges();
  selection.addRange(range);
  return { placed: true };
})()"#;

/// 先执行一段「绕道」脚本把选区挪到别处,再执行 `target` 摆到目标。
/// 内核靠「页面选区变了」来跟随:如果目标选区和它上次记录的一模一样(探针里重选同一段文字),
/// 它会当成没有变化;真实用户不可能在选区丢失后原地重选,所以先挪开再挪回来。
/// 摆好后等内核跟上(它随后把新的命令状态报给窗口,对话框的初始值取自那里)。
fn place(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    detour: String,
    target: String,
    next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static,
) {
    js(session, webview.clone(), &detour, move |session, _value| {
        step(session, 100, move |session| {
            js(session, webview, &target, move |session, value| step(session, 350, move |session| next(session, value)));
        })
    });
}

/// 窗口里开着的对话框。
pub fn open_alert(window: &AppWindow) -> Option<adw::AlertDialog> {
    find_of_type(window.gtk_window(), adw::AlertDialog::static_type())
        .and_then(|widget| widget.downcast::<adw::AlertDialog>().ok())
}

/// 进程里正开着的文件选择框。`gtk::FileDialog` 回落成进程内的 `GtkFileChooserDialog`
/// (探针启动时关掉了 portal,见 probe.rs 的 `disable_portals`):它是一个独立的顶层窗口,
/// 不在主窗口的控件树里,从 GTK 的顶层列表里找。只认已经映射出来的:内嵌对话框是随
/// `GtkFileChooserNative` 预先建好的,没开的时候也在列表里,只是没显示。
pub fn open_file_chooser() -> Option<gtk::FileChooserDialog> {
    gtk::Window::list_toplevels().into_iter().find_map(|widget| {
        widget
            .downcast::<gtk::FileChooserDialog>()
            .ok()
            .filter(|dialog| dialog.is_mapped())
    })
}

/// 文件选择框此刻的状态(断言失败时一并报出,分清「还没出现」「开着没关」「关了」)。
fn describe_file_chooser() -> String {
    match open_file_chooser() {
        Some(dialog) => format!("开着(title={:?}, action={:?})", dialog.title(), dialog.action()),
        None => "没有映射出来的文件选择框".to_string(),
    }
}

/// 点文件选择框上响应为 `wanted` 的按钮(「打开」「保存」是 Accept,「取消」是 Cancel)。
/// 按响应 id 找,不按文字找:按钮上的字跟着界面语言变。
///
/// 要点按钮,不能只发 `response` 信号:`GtkDialog::response` 只通知「有人回应了」,窗口还开着;
/// 真正关掉它的是按钮自己的处理流程。
pub fn click_file_chooser_response(
    session: &Rc<Session>,
    dialog: &gtk::FileChooserDialog,
    wanted: gtk::ResponseType,
) {
    let button = find_widget(dialog.upcast_ref::<gtk::Widget>(), &|widget| {
        widget
            .downcast_ref::<gtk::Button>()
            .is_some_and(|button| dialog.response_for_widget(button) == wanted && button.is_sensitive())
    });
    match button.and_then(|widget| widget.downcast::<gtk::Button>().ok()) {
        Some(button) => button.emit_clicked(),
        None => session.fail(format!(
            "文件选择框里没有响应为 {wanted:?} 的可用按钮({})",
            describe_file_chooser()
        )),
    }
}

/// 等文件选择框开起来(每 150ms 看一次,最多 `attempts` 次)再继续。
pub fn with_file_chooser(
    session: &Rc<Session>,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, gtk::FileChooserDialog) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("命令没有弹出文件选择框({})", describe_file_chooser()));
        return;
    }
    step(session, 150, move |session| match open_file_chooser() {
        Some(dialog) => next(session, dialog),
        None => with_file_chooser(session, attempts - 1, next),
    });
}

/// 等文件选择框关掉(每 150ms 看一次)再继续。
pub fn wait_file_chooser_closed(
    session: &Rc<Session>,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("文件选择框没有在限定时间内关闭({})", describe_file_chooser()));
        return;
    }
    step(session, 150, move |session| {
        if open_file_chooser().is_some() {
            wait_file_chooser_closed(session, attempts - 1, next);
            return;
        }
        next(session);
    });
}

/// 等对话框弹出再继续;没弹出即场景失败。
pub fn with_dialog(session: &Rc<Session>, window: Rc<AppWindow>, next: impl FnOnce(&Rc<Session>, adw::AlertDialog) + 'static) {
    step(session, 400, move |session| match open_alert(&window) {
        Some(dialog) => next(session, dialog),
        None => session.fail("命令没有弹出对话框"),
    });
}

/// 等标题为 `heading` 的对话框弹出(每 150ms 看一次,最多 `attempts` 次)再继续。
/// 回包之后才弹的提示框(内核拒绝了一次操作)要走这里。
pub fn wait_alert(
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

/// 等对话框关掉(每 200ms 看一次)再继续;关掉后键盘焦点应回到编辑器。
pub fn wait_closed(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    webview: Rc<webkit::WebView>,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("对话框没有在限定时间内关闭;焦点在 {}", focused_name(window.gtk_window())));
        return;
    }
    step(session, 200, move |session| {
        if open_alert(&window).is_some_and(|dialog| dialog.is_mapped()) {
            wait_closed(session, window, webview, attempts - 1, next);
            return;
        }
        expect!(
            session,
            focus_is(window.gtk_window(), webview.as_ref()),
            "对话框关闭后键盘焦点应回到编辑器,实际在 {}",
            focused_name(window.gtk_window())
        );
        next(session);
    });
}

/// 模型菜单(gio::Menu 弹出的菜单)里的条目:类型是 GtkModelButton,文案在 text 属性上。
pub fn find_menu_item(root: &impl IsA<gtk::Widget>, text: &str) -> Option<gtk::Widget> {
    find_widget(root.upcast_ref::<gtk::Widget>(), &|widget| {
        widget.type_().name() == "GtkModelButton"
            && widget.property::<String>("text") == text
    })
}

/// 点模型菜单里的条目(子菜单条目点了会展开下一级);找不到条目返回 false。
pub fn click_menu_item(root: &impl IsA<gtk::Widget>, text: &str) -> bool {
    let Some(item) = find_menu_item(root, text) else {
        return false;
    };
    item.emit_by_name::<()>("clicked", &[]);
    true
}

/// 窗口里的编辑器 WebView(递归找第一个)。
pub fn find_editor(root: &adw::ApplicationWindow) -> Option<webkit::WebView> {
    find_widget(root.upcast_ref::<gtk::Widget>(), &|widget| widget.type_() == webkit::WebView::static_type())
        .and_then(|widget| widget.downcast::<webkit::WebView>().ok())
}

/// 选中标签里的编辑器 WebView(多标签时 `find_editor` 拿到的是第一个标签的)。
pub fn find_active_editor(root: &adw::ApplicationWindow) -> Option<webkit::WebView> {
    let view = find_widget(root.upcast_ref::<gtk::Widget>(), &|widget| widget.type_() == adw::TabView::static_type())
        .and_then(|widget| widget.downcast::<adw::TabView>().ok())?;
    let page = view.selected_page()?;
    let child = page.child();
    find_widget(&child, &|widget| widget.type_() == webkit::WebView::static_type())
        .and_then(|widget| widget.downcast::<webkit::WebView>().ok())
}
