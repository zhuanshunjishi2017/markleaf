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

/// 点状态栏弹出菜单(编码/换行)里文字为 `item` 的条目。
/// 条目是无边框按钮,文字在它的子标签上。菜单按钮当前正好显示这个值时产品不回调,
/// 这里也不点,返回 false;找不到条目同样返回 false。
pub fn pick_status_choice(button: &gtk::MenuButton, item: &str) -> bool {
    if button.label().as_deref() == Some(item) {
        return false;
    }
    // 弹出菜单的子控件在安装时就挂好了,不必等它映射出来。
    let popover = find_widget(button.upcast_ref::<gtk::Widget>(), &|widget| widget.type_() == gtk::Popover::static_type());
    let hit = popover.and_then(|popover| {
        find_widget(&popover, &|candidate| {
            candidate.type_() == gtk::Button::static_type() && find_label(candidate, item).is_some()
        })
    });
    let Some(hit) = hit.and_then(|widget| widget.downcast::<gtk::Button>().ok()) else {
        return false;
    };
    button.popup();
    hit.emit_clicked();
    true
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

/// 按条件找出全部满足 `matches` 的控件(递归,先序)。`find_all_of_type` 是按类型精确匹配,
/// 按基类找(比如所有 GtkWidget)要用自己的条件时用这个。
pub fn find_all_matching(root: &impl IsA<gtk::Widget>, matches: &dyn Fn(&gtk::Widget) -> bool) -> Vec<gtk::Widget> {
    fn collect(root: &gtk::Widget, matches: &dyn Fn(&gtk::Widget) -> bool, found: &mut Vec<gtk::Widget>) {
        if matches(root) {
            found.push(root.clone());
        }
        let mut child = root.first_child();
        while let Some(widget) = child {
            collect(&widget, matches, found);
            child = widget.next_sibling();
        }
    }
    let mut found = Vec::new();
    collect(root.upcast_ref::<gtk::Widget>(), matches, &mut found);
    found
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

/// 等键盘焦点回到 `widget` 上再继续(每 100ms 看一次),到头来不在它上面即场景失败。
///
/// 不在收起/点击的那一瞬间断言:菜单收起后把焦点交还给父控件,是 GTK 在主循环的下一轮
/// 做的——GTK 4.14 上量过,焦点在 100ms 之内回到 WebView,那一刻还停在菜单的按钮上;
/// 4.22 上则是当场就回来。要保证的是「焦点会回去」,不是「哪一帧回去」。
pub fn wait_focus_on(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    widget: Rc<webkit::WebView>,
    why: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if focus_is(window.gtk_window(), widget.as_ref()) {
        next(session);
        return;
    }
    if attempts == 0 {
        session.fail(format!("{why}:键盘焦点应回到 WebView,实际在 {}", focused_name(window.gtk_window())));
        return;
    }
    step(session, 100, move |session| wait_focus_on(session, window, widget, why, attempts - 1, next));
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
///
/// 顶层窗口不是活动窗口时先把它重新呈现一次。探针跑的 Xvfb 上没有窗口管理器:独立的顶层
/// 对话框(MessageDialog、文件选择框)关掉之后,激活不会自己回到主窗口,而页面只有活动窗口
/// 才拿得到焦点。真桌面上这件事归窗口管理器管。
pub fn focus_editor(session: &Rc<Session>, webview: Rc<webkit::WebView>, next: impl FnOnce(&Rc<Session>) + 'static) {
    if let Some(window) = webview.root().and_then(|root| root.downcast::<gtk::Window>().ok()) {
        // 先让出焦点再拿回来:对已经是活动窗口的情况没有影响。
        if !window.is_active() {
            window.present();
        }
    }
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
/// 摆好之后等到内核确实跟上了才继续(见 [`confirm_selection`]):紧接着发的命令、
/// 紧接着打开的菜单,看的都是内核的选区。
pub fn select(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    needle: &'static str,
    start: u32,
    end: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    let placement = Placement { needle, start, end };
    focus_editor(session, webview.clone(), move |session| {
        place_selection(session, webview.clone(), needle, start, end, move |session| {
            confirm_selection(session, webview, placement, Patience { places: PLACEMENTS, checks: CHECKS }, next)
        })
    });
}

/// 要摆的选区:在哪段文字上、相对它的起止。确认时按同样的参数重读、重摆。
#[derive(Clone, Copy)]
struct Placement {
    needle: &'static str,
    start: u32,
    end: u32,
}

/// 还剩多少次机会:选区被改掉时还能重摆几次(`places`);内核还没跟上时还能再看几次
/// (`checks`,每 150ms 一次)。
#[derive(Clone, Copy)]
struct Patience {
    places: u32,
    checks: u32,
}

/// 摆好的选区被改掉时,最多重摆这么多次。
const PLACEMENTS: u32 = 4;
/// 等内核跟上摆好的选区:最多看这么多次。
const CHECKS: u32 = 40;

/// 摆好选区之后确认两件事,都成立才继续:页面里的选区还停在摆的位置上,编辑器自己的选区
/// (内核的状态)与它一致。
///
/// 平时摆完的那一刻两件事就都成立,这里只是多读一次。机器吃紧时就不一定了:
///   内核靠页面的 selectionchange 跟着选区走,那条事件排在别的任务后面时,它要晚一会儿才跟上。
///   这时只能等,不然紧接着发的命令落在旧选区上;
///   对话框关掉之后 WebKitGTK 在页面层面补做一次「获得焦点」,把它记下的(折叠的)选区写回页面:
///   平时在拿到焦点之后的几毫秒内,吃紧时可能晚于探针摆选区。选区被改掉了就重摆。
fn confirm_selection(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    placement: Placement,
    patience: Patience,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    let script = FOLLOWED
        .replacen("__NEEDLE__", &serde_json::to_string(placement.needle).expect("字符串总能序列化成 JSON"), 1)
        .replacen("__START__", &placement.start.to_string(), 1)
        .replacen("__END__", &placement.end.to_string(), 1)
        .replace("__TEXT_POINTS__", TEXT_POINTS);
    js(session, webview.clone(), &script, move |session, value| {
        if value["followed"] == true {
            next(session);
        } else if value["why"] == "selection moved" {
            if patience.places <= 1 {
                session.fail(format!("摆好的选区留不住,最后一次读到:{value}"));
                return;
            }
            // 重摆之后重新计时:内核跟上这一回选区的时间从头算。
            place_selection(session, webview.clone(), placement.needle, placement.start, placement.end, move |session| {
                confirm_selection(session, webview, placement, Patience { places: patience.places - 1, checks: CHECKS }, next)
            });
        } else if patience.checks <= 1 {
            session.fail(format!("内核没有跟上摆好的选区:{value}"));
        } else {
            step(
                session,
                150,
                move |session| confirm_selection(session, webview, placement, Patience { places: patience.places, checks: patience.checks - 1 }, next),
            );
        }
    });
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
    let detour = detour.replacen(
        "__RANGE__",
        "const start = point(at); const end = point(at); range.setStart(start.node, start.offset); range.setEnd(end.node, end.offset);",
        1,
    );
    let target = target.replacen(
        "__RANGE__",
        &format!(
            "const start = point(at + {start}); const end = point(at + {end}); range.setStart(start.node, start.offset); range.setEnd(end.node, end.offset);"
        ),
        1,
    );
    let (detour, target) = (
        detour
            .replacen("__NEEDLE__", &serde_json::to_string(needle).expect("字符串总能序列化成 JSON"), 1)
            .replace("__TEXT_POINTS__", TEXT_POINTS),
        target
            .replacen("__NEEDLE__", &serde_json::to_string(needle).expect("字符串总能序列化成 JSON"), 1)
            .replace("__TEXT_POINTS__", TEXT_POINTS),
    );
    place(session, webview, detour, target, move |session, value| {
        expect!(session, value["placed"] == true, "没能在编辑器里定位「{needle}」:{value}");
        next(session);
    });
}

/// 先按文档顺序找文本节点,尽量把选区留在同一个节点里;只有代码高亮把文字拆成
/// token、单节点找不到时才跨节点拼接。块交界处的两个偏移是等价的,但选前一节点的末尾
/// 会把块间的换行也带进选区,所以能留在同一节点时就留在同一节点。
const TEXT_POINTS: &str = r#"
  const nodes = [];
  const walker = document.createTreeWalker(editor, NodeFilter.SHOW_TEXT);
  let node;
  let at = -1;
  let single = null;
  let length = 0;
  while ((node = walker.nextNode())) {
    const size = node.textContent.length;
    if (single === null) {
      const found = node.textContent.indexOf(needle);
      if (found >= 0) {
        single = { node, at: found };
        at = found;
      }
    }
    if (size === 0) continue;
    nodes.push({ node, start: length, end: length + size });
    length += size;
  }
  if (at < 0) at = nodes.map(part => part.node.textContent).join('').indexOf(needle);
  const point = (index) => {
    if (single) return { node: single.node, offset: single.at + index - at };
    for (const part of nodes) {
      if (index < part.end) return { node: part.node, offset: index - part.start };
    }
    const last = nodes[nodes.length - 1];
    return { node: last.node, offset: last.end - last.start };
  };
"#;

/// 选区落在第一个包含 __NEEDLE__ 的文字上(单节点优先,必要时跨 token 节点);__RANGE__ 处决定具体落在哪。
const PLACE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  const needle = __NEEDLE__;
__TEXT_POINTS__
  if (!single && at < 0) return { placed: false, reason: 'not found' };
  const range = document.createRange();
  __RANGE__
  const selection = window.getSelection();
  selection.removeAllRanges();
  selection.addRange(range);
  return { placed: true, selected: selection.toString() };
})()"#;

/// 此刻的选区是不是 [`PLACE`] 摆出来的那一个(边界节点与偏移都相同),编辑器自己的选区
/// 是不是与它一致。定位文本节点的办法与摆选区时相同;`posAtDOM` 把页面里的位置换算成文档位置。
const FOLLOWED: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  const view = editor && editor.editor ? editor.editor.view : null;
  const needle = __NEEDLE__;
__TEXT_POINTS__
  if (at < 0) return { followed: false, why: '页面上找不到这段文字' };
  const start = point(at + __START__);
  const end = point(at + __END__);
  const selection = window.getSelection();
  const range = selection && selection.rangeCount ? selection.getRangeAt(0) : null;
  if (!range || range.startContainer !== start.node || range.startOffset !== start.offset || range.endContainer !== end.node || range.endOffset !== end.offset) {
    return { followed: false, why: 'selection moved', selected: selection ? selection.toString() : null };
  }
  if (!view) return { followed: false, why: '编辑器实例不在根节点上' };
  let docFrom; let docTo;
  try {
    docFrom = view.posAtDOM(start.node, start.offset);
    docTo = view.posAtDOM(end.node, end.offset);
  } catch (error) {
    return { followed: false, why: String(error) };
  }
  const state = view.state.selection;
  return {
    followed: state.from === docFrom && state.to === docTo,
    why: '内核还没跟上',
    kernel: state.from + '-' + state.to,
    expected: docFrom + '-' + docTo,
    selected: selection.toString(),
    focused: view.hasFocus(),
  };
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

/// 点对话框上响应为 `wanted` 的按钮(「打开」「保存」「替换」是 Accept,「取消」是 Cancel)。
/// 按响应 id 找,不按文字找:按钮上的字跟着界面语言变,还带着助记符(「替换(_R)」)。
///
/// 要点按钮,不能只发 `response` 信号:`GtkDialog::response` 只通知「有人回应了」,窗口还开着;
/// 真正关掉它的是按钮自己的处理流程。找不到可用的按钮即场景失败,`describe` 报出当时的状态。
pub fn click_dialog_response(
    session: &Rc<Session>,
    dialog: &impl IsA<gtk::Dialog>,
    wanted: gtk::ResponseType,
    describe: impl Fn() -> String,
) {
    let dialog = dialog.as_ref();
    let button = find_widget(dialog.upcast_ref::<gtk::Widget>(), &|widget| {
        widget
            .downcast_ref::<gtk::Button>()
            .is_some_and(|button| dialog.response_for_widget(button) == wanted && button.is_sensitive())
    });
    match button.and_then(|widget| widget.downcast::<gtk::Button>().ok()) {
        Some(button) => button.emit_clicked(),
        None => session.fail(format!("对话框里没有响应为 {wanted:?} 的可用按钮({})", describe())),
    }
}

/// 点文件选择框上响应为 `wanted` 的按钮(「打开」「保存」是 Accept,「取消」是 Cancel)。
pub fn click_file_chooser_response(
    session: &Rc<Session>,
    dialog: &gtk::FileChooserDialog,
    wanted: gtk::ResponseType,
) {
    click_dialog_response(session, dialog, wanted, describe_file_chooser);
}

/// 此刻开着的「是否替换」确认:保存框在落点已存在时弹的 `GtkMessageDialog`(独立顶层)。
pub fn open_replace_confirmation() -> Option<gtk::MessageDialog> {
    gtk::Window::list_toplevels().into_iter().find_map(|widget| {
        widget
            .downcast::<gtk::MessageDialog>()
            .ok()
            .filter(|dialog| dialog.is_mapped())
    })
}

/// 等「是否替换」确认弹出(每 150ms 看一次,最多 `attempts` 次),把它交出去。
pub fn with_replace_confirmation(session: &Rc<Session>, attempts: u32, next: impl FnOnce(&Rc<Session>, gtk::MessageDialog) + 'static) {
    if attempts == 0 {
        session.fail("另存为到已存在的文件时,没有弹出「是否替换」的确认");
        return;
    }
    step(session, 150, move |session| match open_replace_confirmation() {
        Some(dialog) => next(session, dialog),
        None => with_replace_confirmation(session, attempts - 1, next),
    });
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
///
/// 主菜单逐层弹出,各层浮层的条目都在窗口的控件树里,同一个名字会出现多次(「图片」在
/// 「插入」和「格式」下各有一个):开着的几层上的条目是已映射的,先在已映射的里找;都没开时
/// (条目还没显示)退回到控件树里找,交给调用方判断可不可点。
pub fn find_menu_item(root: &impl IsA<gtk::Widget>, text: &str) -> Option<gtk::Widget> {
    let is_item = |widget: &gtk::Widget| {
        widget.type_().name() == "GtkModelButton" && widget.property::<Option<String>>("text").as_deref() == Some(text)
    };
    let root = root.upcast_ref::<gtk::Widget>();
    find_widget(root, &|widget| widget.is_mapped() && is_item(widget)).or_else(|| find_widget(root, &is_item))
}

/// 文字是 `text` 的菜单条目此刻是否显示着(在浮层的当前页上)。
pub fn menu_item_is_shown(root: &impl IsA<gtk::Widget>, text: &str) -> bool {
    find_widget(root.upcast_ref::<gtk::Widget>(), &|widget| {
        widget.type_().name() == "GtkModelButton"
            && widget.is_mapped()
            && widget.property::<Option<String>>("text").as_deref() == Some(text)
    })
    .is_some()
}

/// 点模型菜单里的条目(子菜单条目点了会展开下一级);找不到条目返回 false。
pub fn click_menu_item(root: &impl IsA<gtk::Widget>, text: &str) -> bool {
    let Some(item) = find_menu_item(root, text) else {
        return false;
    };
    item.emit_by_name::<()>("clicked", &[]);
    true
}

/// 标题栏的主菜单按钮(图标是 open-menu-symbolic 的那个);找不到时让场景失败。
pub fn main_menu_button(session: &Rc<Session>, window: &AppWindow) -> Option<gtk::MenuButton> {
    let found = find_all_of_type(window.gtk_window(), gtk::MenuButton::static_type())
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::MenuButton>().ok())
        .find(|button| button.icon_name().as_deref() == Some("open-menu-symbolic"));
    if found.is_none() {
        session.fail("标题栏里找不到主菜单按钮");
    }
    found
}

/// 打开主菜单并进到「视图」,稍等后交给 `next`。
///
/// 菜单的条目与它们的动作(win.menu-<id>)是菜单每次弹出时按此刻的现状重建的:
/// 没打开过菜单就没有这些动作。要看「某条目此刻可不可点」,得先打开菜单。
pub fn open_view_menu(session: &Rc<Session>, window: Rc<AppWindow>, next: impl FnOnce(&Rc<Session>) + 'static) {
    let Some(button) = main_menu_button(session, &window) else { return };
    button.popup();
    step(session, 500, move |session| {
        if !click_menu_item(window.gtk_window(), "视图") {
            session.fail("主菜单里没有「视图」");
            return;
        }
        step(session, 400, next);
    });
}

/// 收起主菜单,等界面安定下来再继续。场景摆过选区的话另需处理菜单的选区看护
/// (见 menu_state 场景的 close_menu);没摆过选区的场景用这个就够。
pub fn close_main_menu(session: &Rc<Session>, window: Rc<AppWindow>, next: impl FnOnce(&Rc<Session>) + 'static) {
    let Some(button) = main_menu_button(session, &window) else { return };
    if let Some(popover) = button.popover() {
        popover.popdown();
    }
    step(session, 700, next);
}

/// 菜单里一个条目此刻的样子:能不能点、有没有打勾。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuLook {
    pub sensitive: bool,
    pub checked: bool,
}

/// 文字是 `text` 的菜单条目此刻的样子(菜单没打开、或没有这个条目时为 None)。
pub fn menu_look(window: &AppWindow, text: &str) -> Option<MenuLook> {
    let item = find_menu_item(window.gtk_window(), text)?;
    Some(MenuLook { sensitive: item.property::<bool>("sensitive"), checked: item.property::<bool>("active") })
}

/// 状态栏缩放按钮上的百分比(比如 150%);没有活动文档时为 None。
pub fn zoom_label(window: &AppWindow) -> Option<String> {
    find_all_matching(window.gtk_window(), &|widget| {
        widget.type_() == gtk::MenuButton::static_type()
            && widget.downcast_ref::<gtk::MenuButton>().is_some_and(|button| button.label().is_some_and(|label| label.ends_with('%')))
    })
    .into_iter()
    .filter_map(|widget| widget.downcast::<gtk::MenuButton>().ok())
    .find_map(|button| button.label().map(|label| label.to_string()))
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

// ---- MessageDialog(文件已在外部修改、检测到外部修改、更改文档编码……)----
// libadwaita 把 MessageDialog 作为独立顶层呈现,不在主窗口的控件树里,从 GTK 的顶层列表里找。

/// 此刻开着的、标题为 `heading` 的 MessageDialog。只认已经映射出来的。
pub fn open_message_dialog(heading: &str) -> Option<adw::MessageDialog> {
    gtk::Window::list_toplevels().into_iter().find_map(|widget| {
        widget
            .downcast::<adw::MessageDialog>()
            .ok()
            .filter(|dialog| dialog.is_mapped() && dialog.heading().as_deref() == Some(heading))
    })
}

/// 此刻开着的全部 MessageDialog 的标题(断言失败时一并报出)。
pub fn message_dialog_headings() -> Vec<String> {
    gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|widget| widget.downcast::<adw::MessageDialog>().ok())
        .filter(|dialog| dialog.is_mapped())
        .map(|dialog| dialog.heading().map(|heading| heading.to_string()).unwrap_or_default())
        .collect()
}

/// 此刻没有任何 MessageDialog 开着。
pub fn no_message_dialog_open() -> bool {
    message_dialog_headings().is_empty()
}

/// 等标题为 `heading` 的 MessageDialog 弹出,把对话框交出去。`status` 报出此刻的状态栏,
/// 失败时好分清「没走到弹框那一步」和「框没弹出来」。
pub fn with_message_dialog(
    session: &Rc<Session>,
    heading: &'static str,
    status: impl Fn() -> String + 'static,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, adw::MessageDialog) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("对话框「{heading}」没有弹出;开着的:{:?};状态栏:{}", message_dialog_headings(), status()));
        return;
    }
    step(session, 150, move |session| match open_message_dialog(heading) {
        Some(dialog) => next(session, dialog),
        None => with_message_dialog(session, heading, status, attempts - 1, next),
    });
}

/// 点 MessageDialog 上文字为 `label` 的按钮;没有这个按钮即场景失败。
pub fn press_dialog_button(session: &Rc<Session>, dialog: &adw::MessageDialog, label: &str) {
    let Some(button) = find_button(dialog.upcast_ref::<gtk::Widget>(), label) else {
        session.fail(format!("对话框里没有「{label}」按钮"));
        return;
    };
    button.emit_clicked();
}

/// 等所有 MessageDialog 都关掉再继续。
pub fn wait_message_dialogs_closed(session: &Rc<Session>, attempts: u32, next: impl FnOnce(&Rc<Session>) + 'static) {
    if attempts == 0 {
        session.fail(format!("对话框没有在限定时间内关闭;开着的:{:?}", message_dialog_headings()));
        return;
    }
    step(session, 150, move |session| {
        if no_message_dialog_open() {
            next(session);
        } else {
            wait_message_dialogs_closed(session, attempts - 1, next);
        }
    });
}

/// 报活动标签状态栏的闭包。
pub fn status_of(window: Rc<AppWindow>) -> impl Fn() -> String + 'static {
    move || window.status_text()
}

/// 窗口里的标签视图。
fn tab_view(window: &AppWindow) -> Option<adw::TabView> {
    find_of_type(window.gtk_window(), adw::TabView::static_type()).and_then(|widget| widget.downcast::<adw::TabView>().ok())
}

/// 标签总数。
pub fn tab_count(window: &AppWindow) -> usize {
    tab_view(window).map(|view| view.n_pages() as usize).unwrap_or(0)
}

/// 活动标签的序号(从 0 起);没有标签时为 None。
pub fn active_tab_index(window: &AppWindow) -> Option<usize> {
    let view = tab_view(window)?;
    let selected = view.selected_page()?;
    (0..view.n_pages()).find(|index| view.nth_page(*index) == selected).map(|index| index as usize)
}

/// 活动标签的标题。
pub fn tab_title(window: &AppWindow) -> String {
    find_of_type(window.gtk_window(), adw::TabView::static_type())
        .and_then(|widget| widget.downcast::<adw::TabView>().ok())
        .and_then(|view| view.selected_page())
        .map(|page| page.title().to_string())
        .unwrap_or_default()
}

/// 触发一条菜单命令(与汉堡菜单同一条路)。
pub fn activate_command(window: &AppWindow, command: &str) {
    let action = window.gtk_window().lookup_action("command").expect("窗口没有 command 动作");
    action.activate(Some(&command.to_variant()));
}

/// 等状态栏以 `status` 开头(每 150ms 看一次)再继续。「已保存」后面跟着完整路径,只比开头。
pub fn wait_status(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    status: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("状态栏没有出现「{status}…」,现在是 {:?}", window.status_text()));
        return;
    }
    step(session, 150, move |session| {
        if window.status_text().starts_with(status) {
            next(session);
        } else {
            wait_status(session, window, status, attempts - 1, next);
        }
    });
}
