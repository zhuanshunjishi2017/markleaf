// 场景 tab_menu:标签的右键菜单(对齐 macOS TabBarController 的标签右键菜单)。
// 右键用合成指针,所以与拖放一样只在 Xvfb 的 X11 后端上可用。
//   右键不切换标签:菜单作用于被右键的那个标签,活动的照旧;条目、可点与否、快捷键提示
//   都对着那个标签的现状;菜单收起后键盘焦点回到活动标签的编辑器,选区还在;
//   在菜单之外点一下左键,菜单收起;
//   拷贝文件路径、保存、另存为(取消)、在工作区中显示、重新打开关闭的标签、关闭其他标签;
//   关闭右侧标签:一次只问一个,取消即停;「不保存」逐个问到底;
//   标签条里不是标签的地方(右端的新建标签按钮)右键不弹菜单;
//   标签多到溢出时,右键落在哪个标签上,菜单就是哪个标签的;
//   条目旁的快捷键提示:快捷键表里的写法经 GTK 转成显示文字,认不出的原样显示。
//
// 「点的是哪个标签」不取产品代码的几何命中:逐点问 GTK 那一点上画着的是哪个控件(pick),
// 再沿控件树往上找到带页面的那个。两边各算各的,对不上就是有一边错了。
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    activate_command, active_tab_index, click_file_chooser_response, find_active_editor, find_all_matching, find_of_type, js,
    message_dialog_headings, no_message_dialog_open, open_message_dialog, popovers_under, press_dialog_button, read_clipboard, select, step,
    tab_count, wait_file_chooser_closed, wait_focus_on, wait_message_dialogs_closed, wait_status, with_file_chooser,
};
use super::x11::{root_point, Pointer};
use super::{Scratch, Session};

macro_rules! expect_eq {
    ($session:expr, $actual:expr, $expected:expr, $($arg:tt)+) => {
        if $actual != $expected {
            $session.fail(format!("{}:实际 {:?},应为 {:?}", format!($($arg)+), $actual, $expected));
            return;
        }
    };
}

/// 活动编辑器里的正文(等文档载入用)。
const TEXT: &str = "document.querySelector('.ProseMirror')?.textContent ?? ''";

/// 活动编辑器此刻的样子:页面有没有焦点、编辑器是不是活动元素、页面上选中的文字,
/// 以及内核自己的选区(起-止;文档开头的四个字是 1-5)。
const SELECTION: &str = r#"(() => {
  const element = document.querySelector('.ProseMirror');
  const view = element && element.editor ? element.editor.view : null;
  return {
    focused: document.hasFocus(),
    editorFocused: document.activeElement === element && view ? view.hasFocus() : false,
    selected: window.getSelection().toString(),
    kernel: view ? view.state.selection.from + '-' + view.state.selection.to : null,
  };
})()"#;

/// 快捷键表里的写法(如 `<Control>s`)在菜单上显示出来的文字。修饰键的次序、各自的叫法
/// (Ctrl+Shift+S 还是 Shift+Ctrl+S)由 GTK 按它自己的规则和 locale 定,主菜单的提示是它画的,
/// 这里用同一个函数算期望值,不写死字面量。
fn accel_label(accel: &str) -> String {
    let (key, modifiers) = gtk::accelerator_parse(accel).unwrap_or_else(|| panic!("认不出的快捷键写法 {accel:?}"));
    gtk::accelerator_get_label(key, modifiers).to_string()
}

/// 默认键位表里出现在标签右键菜单上的快捷键。
const SAVE: &str = "<Control>s";
const SAVE_AS: &str = "<Control><Shift>S";
const CLOSE: &str = "<Control>w";
const CLOSE_OTHERS: &str = "<Control><Alt>w";
const REOPEN: &str = "<Control><Shift>T";

/// 一行菜单的样子(写法同 [`Menu::describe`]):`enabled` 为假时条目前有一个「·」,
/// `accel` 是快捷键表里的写法,没有绑定时是 None。
fn line(title: &str, enabled: bool, accel: Option<&str>) -> String {
    let mut text = if enabled { String::new() } else { "·".to_string() };
    text.push_str(title);
    if let Some(accel) = accel {
        text.push('‹');
        text.push_str(&accel_label(accel));
        text.push('›');
    }
    text
}

/// 右键一个有文件、干净的标签时的菜单(快捷键提示是默认键位表)。
/// 「保存」置灰:干净的、有文件的文档没什么可保存的。
fn menu_of(close_others: bool, close_right: bool, reopen: bool) -> Vec<String> {
    vec![
        line("保存", false, Some(SAVE)),
        line("另存为…", true, Some(SAVE_AS)),
        "—".to_string(),
        line("关闭标签", true, Some(CLOSE)),
        line("关闭其他标签", close_others, Some(CLOSE_OTHERS)),
        line("关闭右侧标签", close_right, None),
        line("重新打开关闭的标签", reopen, Some(REOPEN)),
        "—".to_string(),
        line("在工作区中显示", true, None),
        line("拷贝文件路径", true, None),
        line("在文件管理器中显示", true, None),
    ]
}

/// 关未保存的文档时确认框的标题。
const ASKS_B: &str = "是否保存对“b.md”的修改？";
const ASKS_C: &str = "是否保存对“c.md”的修改？";

struct Context {
    /// 临时目录(工作区在其中):要带到场景结束,提前 drop 会把开着的文档删掉。
    _scratch: Scratch,
    _app: adw::Application,
    _web_context: webkit::WebContext,
    window: Rc<AppWindow>,
    /// 三个标签依次是 a、b、c。
    docs: [PathBuf; 3],
    pointer: Rc<Pointer>,
    bar: Rc<adw::TabBar>,
}

fn workspace(context: &Context) -> PathBuf {
    context.docs[0].parent().expect("文档在目录里").to_path_buf()
}

fn shown(docs: &[PathBuf]) -> Vec<String> {
    docs.iter().map(|path| path.to_string_lossy().into_owned()).collect()
}

// ---- 读界面 ----

/// 窗口里的标签视图。
fn tab_view(window: &AppWindow) -> Option<adw::TabView> {
    find_of_type(window.gtk_window(), adw::TabView::static_type()).and_then(|widget| widget.downcast::<adw::TabView>().ok())
}

/// 窗口里的标签条。
fn tab_bar(window: &AppWindow) -> Option<adw::TabBar> {
    find_of_type(window.gtk_window(), adw::TabBar::static_type()).and_then(|widget| widget.downcast::<adw::TabBar>().ok())
}

/// 第 `index` 个标签的标题(未保存的修改在标题末尾是一个圆点)。
fn page_title(window: &AppWindow, index: usize) -> Option<String> {
    Some(tab_view(window)?.nth_page(index as i32).title().to_string())
}

/// 自左向右每个标签的标题。
fn titles(window: &AppWindow) -> Vec<String> {
    let Some(view) = tab_view(window) else { return Vec::new() };
    (0..view.n_pages()).map(|index| view.nth_page(index).title().to_string()).collect()
}

/// 此刻活动的编辑器;找不到就结束场景(场景里会切标签,每次都现找)。
fn active_webview(session: &Rc<Session>, context: &Context) -> Option<Rc<webkit::WebView>> {
    let found = find_active_editor(context.window.gtk_window()).map(Rc::new);
    if found.is_none() {
        session.fail("窗口里找不到活动标签的编辑器");
    }
    found
}

/// 工作区的树里选中的那一行(相对工作区根的路径);没选中时为 None。
fn tree_selection(window: &AppWindow) -> Option<String> {
    let tree = find_all_matching(window.gtk_window(), &|widget| {
        widget.type_() == gtk::TreeView::static_type() && widget.has_css_class("markleaf-tree")
    })
    .into_iter()
    .next()?;
    let tree = tree.downcast::<gtk::TreeView>().ok()?;
    let (model, iter) = tree.selection().selected()?;
    model.get_value(&iter, 1).get::<String>().ok()
}

// ---- 「点的是哪个标签」:问 GTK,不问产品代码 ----

/// 标签条自己的坐标系里 (x, y) 处画着的标签:GTK 说这一点上是哪个控件(pick),再沿控件树
/// 往上找到带页面的那个。这一点上没有标签时为 None。
fn page_at(bar: &adw::TabBar, x: f64, y: f64) -> Option<adw::TabPage> {
    let mut widget = bar.pick(x, y, gtk::PickFlags::DEFAULT);
    while let Some(current) = widget {
        let is_tab = current.find_property("page").is_some_and(|spec| spec.value_type() == adw::TabPage::static_type());
        if is_tab {
            return current.property::<Option<adw::TabPage>>("page");
        }
        widget = current.parent();
    }
    None
}

/// 第 `index` 个标签看得见的那一部分正中的那一点(标签条的坐标系):从左到右逐点问过去,
/// 取属于它的最长一段的中点。标签被裁掉一半时落在看得见的那一半上。
fn tab_point(context: &Context, index: usize) -> Option<(f64, f64)> {
    let page = tab_view(&context.window)?.nth_page(index as i32);
    let (width, height) = (context.bar.width(), context.bar.height());
    let y = f64::from(height) / 2.0;
    let mut runs: Vec<(i32, i32)> = Vec::new();
    let mut start: Option<i32> = None;
    for x in 0..=width {
        let on_page = x < width && page_at(&context.bar, f64::from(x), y).is_some_and(|found| found == page);
        match (on_page, start) {
            (true, None) => start = Some(x),
            (false, Some(from)) => {
                runs.push((from, x));
                start = None;
            }
            _ => {}
        }
    }
    let (from, to) = runs.into_iter().max_by_key(|(from, to)| to - from)?;
    Some((f64::from(from + to) / 2.0, y))
}

// ---- 合成点击 ----

/// 在标签条的 (x, y)(它自己的坐标系)上点右键,稍等后交给 `next`。
fn right_click_at(session: &Rc<Session>, context: Rc<Context>, x: f64, y: f64, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let Some((screen_x, screen_y)) = root_point(&context.pointer, context.bar.upcast_ref(), x, y) else {
        session.fail(format!("取不到标签条 ({x:.0}, {y:.0}) 的屏幕坐标"));
        return;
    };
    let pointer = context.pointer.clone();
    pointer.move_to(screen_x, screen_y);
    step(session, 150, move |session| {
        pointer.secondary_button(true);
        let context = context.clone();
        step(session, 150, move |session| {
            pointer.secondary_button(false);
            step(session, 400, move |session| next(session, context));
        });
    });
}

/// 右键第 `index` 个标签看得见的那一部分。
fn right_click_tab(session: &Rc<Session>, context: Rc<Context>, index: usize, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let Some((x, y)) = tab_point(&context, index) else {
        session.fail(format!("标签条上看不到第 {index} 个标签"));
        return;
    };
    right_click_at(session, context, x, y, next);
}

/// 在菜单之外点一下左键:标题栏的正中(那里什么都没有)。
fn click_outside(session: &Rc<Session>, context: Rc<Context>, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let Some(header) = find_of_type(context.window.gtk_window(), gtk::HeaderBar::static_type()) else {
        session.fail("窗口里找不到标题栏");
        return;
    };
    let (x, y) = (f64::from(header.width()) / 2.0, f64::from(header.height()) / 2.0);
    let Some((screen_x, screen_y)) = root_point(&context.pointer, &header, x, y) else {
        session.fail("取不到标题栏正中的屏幕坐标");
        return;
    };
    let pointer = context.pointer.clone();
    pointer.move_to(screen_x, screen_y);
    step(session, 150, move |session| {
        pointer.main_button(true);
        step(session, 150, move |session| {
            pointer.main_button(false);
            next(session, context);
        });
    });
}

// ---- 菜单 ----

/// 探针从浮层上读出来的菜单:自上而下的每一行。
struct Menu {
    popover: gtk::Popover,
    lines: Vec<Line>,
}

enum Line {
    Item { button: gtk::Button, title: String, enabled: bool, hint: Option<String> },
    Separator,
}

impl Menu {
    /// 自上而下每一行的样子:条目是「标题 ‹提示›」,不可点的条目前有一个「·」,分隔线是「—」。
    fn describe(&self) -> Vec<String> {
        self.lines
            .iter()
            .map(|line| match line {
                Line::Item { title, enabled, hint, .. } => {
                    let mut text = if *enabled { String::new() } else { "·".to_string() };
                    text.push_str(title);
                    if let Some(hint) = hint {
                        text.push('‹');
                        text.push_str(hint);
                        text.push('›');
                    }
                    text
                }
                Line::Separator => "—".to_string(),
            })
            .collect()
    }

    /// 标题为 `title` 的条目此刻可不可点、旁边的提示是什么;没有这个条目时为 None。
    fn look(&self, title: &str) -> Option<(bool, Option<String>)> {
        self.lines.iter().find_map(|line| match line {
            Line::Item { title: name, enabled, hint, .. } if name == title => Some((*enabled, hint.clone())),
            _ => None,
        })
    }

    /// 点标题为 `title` 的条目;没有这个条目即场景失败。
    fn click(&self, session: &Rc<Session>, title: &str) {
        let found = self.lines.iter().find_map(|line| match line {
            Line::Item { button, title: name, .. } if name == title => Some(button.clone()),
            _ => None,
        });
        match found {
            Some(button) => button.emit_clicked(),
            None => session.fail(format!("标签右键菜单里没有「{title}」:{}", self.describe().join(" | "))),
        }
    }
}

/// 浮层里的条目,自上而下。条目是无边框按钮:没有快捷键的,文字是按钮自己的 label;
/// 有快捷键的,文字在按钮里的第一个标签上,提示在第二个标签上。
fn read_lines(popover: &gtk::Popover) -> Vec<Line> {
    let mut lines = Vec::new();
    let Some(child) = popover.child() else { return lines };
    let mut widget = child.first_child();
    while let Some(current) = widget {
        if let Some(button) = current.downcast_ref::<gtk::Button>() {
            let labels = find_all_matching(&current, &|node| node.type_() == gtk::Label::static_type());
            let label_text = |index: usize| {
                labels.get(index).and_then(|label| label.downcast_ref::<gtk::Label>()).map(|label| label.text().to_string())
            };
            let hint = if button.label().is_none() { label_text(1) } else { None };
            let title = button.label().map(|label| label.to_string()).or_else(|| label_text(0)).unwrap_or_default();
            lines.push(Line::Item { button: button.clone(), title, enabled: button.is_sensitive(), hint });
        } else if current.type_() == gtk::Separator::static_type() {
            lines.push(Line::Separator);
        }
        widget = current.next_sibling();
    }
    lines
}

/// 标签条上此刻显示着的右键菜单;没有、或者不止一个,即场景失败。
fn open_menu(session: &Rc<Session>, context: &Context) -> Option<Menu> {
    let showing: Vec<gtk::Popover> = popovers_under(context.bar.as_ref()).into_iter().filter(|popover| popover.is_mapped()).collect();
    if showing.len() != 1 {
        session.fail(format!(
            "右键之后标签条上应有一个显示着的菜单,实际 {} 个;标签条自己的坐标系 {:?}",
            showing.len(),
            (context.bar.width(), context.bar.height())
        ));
        return None;
    }
    let popover = showing.into_iter().next().expect("上面断言过恰好一个");
    let lines = read_lines(&popover);
    let menu = Menu { popover, lines };
    println!("[probe] 标签右键菜单:{}", menu.describe().join(" | "));
    Some(menu)
}

/// 菜单收起之后:标签条上不再留着菜单,键盘焦点回到活动标签的编辑器;再留一段让选区看护
/// 把选区盯完(它在编辑器拿到焦点后的 50 / 200 / 600ms 各看一次),然后继续。
fn after_menu(session: &Rc<Session>, context: Rc<Context>, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    step(session, 300, move |session| {
        expect!(session, popovers_under(context.bar.as_ref()).is_empty(), "菜单收起后不应留在标签条下");
        let Some(webview) = active_webview(session, &context) else { return };
        let window = context.window.clone();
        wait_focus_on(session, window, webview, "标签菜单收起后", 30, move |session| {
            step(session, 900, move |session| next(session, context));
        });
    });
}

// ---- 走一步 ----

/// 等窗口里正好有 `count` 个标签(打开、关闭、重新打开之后)。
fn wait_tab_count(
    session: &Rc<Session>,
    context: Rc<Context>,
    count: usize,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("标签数没有变成 {count},现在是 {}:{}", tab_count(&context.window), context.window.tab_paths().join(", ")));
        return;
    }
    if tab_count(&context.window) == count {
        next(session, context);
    } else {
        step(session, 150, move |session| wait_tab_count(session, context, count, attempts - 1, next));
    }
}

/// 等活动标签里出现 `needle`:文档真的载入了才算。
fn wait_text(session: &Rc<Session>, context: Rc<Context>, needle: &'static str, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    if attempts == 0 {
        session.fail(format!("活动标签里没有在限定时间内出现「{needle}」"));
        return;
    }
    let Some(webview) = active_webview(session, &context) else { return };
    js(session, webview, TEXT, move |session, value| {
        if value.as_str().is_some_and(|text| text.contains(needle)) {
            next(session, context);
        } else {
            step(session, 150, move |session| wait_text(session, context, needle, attempts - 1, next));
        }
    });
}

/// 切到第 `position` 个标签(从 1 起,与 Alt+N 同一个编号),稍等后核对再继续。
fn switch_to(session: &Rc<Session>, context: Rc<Context>, position: usize, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    activate_command(&context.window, &format!("switchToTab{position}"));
    step(session, 600, move |session| {
        expect!(
            session,
            active_tab_index(&context.window) == Some(position - 1),
            "切到第 {position} 个标签之后活动的应是它,实际 {:?}",
            active_tab_index(&context.window)
        );
        next(session, context);
    });
}

/// 把第 `position` 个标签里 `needle` 那几个字改成斜体:它从此是未保存的。
fn dirty(session: &Rc<Session>, context: Rc<Context>, position: usize, needle: &'static str, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    switch_to(session, context, position, move |session, context| {
        wait_text(session, context.clone(), needle, 60, move |session, context| {
            let Some(webview) = active_webview(session, &context) else { return };
            select(session, webview, needle, 0, 4, move |session| {
                activate_command(&context.window, "toggleItalic");
                step(session, 700, move |session| {
                    let title = page_title(&context.window, position - 1);
                    expect!(session, title.as_deref().is_some_and(|title| title.ends_with(" •")), "改成斜体之后第 {position} 个标签应是未保存的状态:{title:?}");
                    next(session, context);
                });
            });
        });
    });
}

/// 等标题为 `heading` 的确认框成为这时唯一开着的确认框(一个一个问时,前一个要等它关掉),
/// 把它交出去。
fn with_lone_prompt(session: &Rc<Session>, heading: &'static str, attempts: u32, next: impl FnOnce(&Rc<Session>, adw::MessageDialog) + 'static) {
    if attempts == 0 {
        session.fail(format!("「{heading}」应是这时唯一开着的确认框;开着的:{:?}", message_dialog_headings()));
        return;
    }
    if message_dialog_headings() == [heading] {
        if let Some(dialog) = open_message_dialog(heading) {
            next(session, dialog);
            return;
        }
    }
    step(session, 150, move |session| with_lone_prompt(session, heading, attempts - 1, next));
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    shortcut_hints(session);
    if session.is_finished() {
        // 主循环还没跑起来就失败了:让它起来后立刻退出,别等到死线把原因盖掉。
        let session = session.clone();
        gtk::glib::idle_add_local_once(move || session.main_loop.quit());
        return;
    }
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    // 界面语言定死,菜单文案、确认框的标题才有确定的名字。
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let scratch = Scratch::new("tab-menu");
    let workspace = scratch.path().join("ws");
    let written = std::fs::create_dir_all(&workspace).and_then(|()| {
        for (name, body) in [("a.md", "甲段正文"), ("b.md", "乙段正文"), ("c.md", "丙段正文")] {
            std::fs::write(workspace.join(name), format!("{body},后面还有半句。\n\n第二段是凑数的。\n"))?;
        }
        Ok(())
    });
    if let Err(error) = written {
        session.fail(format!("写测试文档失败:{error}"));
        return;
    }
    let docs = ["a.md", "b.md", "c.md"].map(|name| workspace.join(name));

    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.tab-menu")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    let settings = Rc::new(RefCell::new(AppSettings {
        display_language: "zh-Hans".to_string(),
        // 这个场景验的是标签右键菜单;切标签自动保存会把脏文档先存掉。
        save_on_document_switch: false,
        ..AppSettings::default()
    }));
    let windows = Rc::new(RefCell::new(Vec::new()));
    let web_context = build_context(&root);
    let window = AppWindow::new(&app, &web_context, settings, windows.clone());
    // 工作区先开:「在工作区中显示」的前提。
    window.open_workspace(&workspace);
    window.present();
    windows.borrow_mut().push(window.clone());
    std::mem::forget(windows);

    step(session, 1000, move |session| {
        // 右键要合成指针:不是 X11 后端就没办法测。
        let Some(display) = gtk::gdk::Display::default() else {
            session.fail("没有显示");
            return;
        };
        let Some(pointer) = Pointer::open(&display) else {
            session.fail("这个显示上没有 XTest(标签的右键菜单只能在 Xvfb 的 X11 后端上测)");
            return;
        };
        let Some(bar) = tab_bar(&window) else {
            session.fail("窗口里找不到标签条");
            return;
        };
        let context = Rc::new(Context {
            _scratch: scratch,
            _app: app,
            _web_context: web_context,
            window: window.clone(),
            docs,
            pointer: Rc::new(pointer),
            bar: Rc::new(bar),
        });
        open_one_by_one(session, context, 0, started);
    });
}

/// 快捷键的提示文字:快捷键表里的写法交给 GTK 转成用户看到的文字,认不出的写法原样显示。
///
/// 放在探针里而不是单测里:GTK 的这一对函数要初始化过才能问,单测没有显示环境。
/// 修饰键的次序与叫法不写死(各版本、各 locale 的 GTK 自己定),只看它不再是解析写法、
/// 带着该有的修饰键、以按键结尾。
fn shortcut_hints(session: &Rc<Session>) {
    let cases: [(&str, &str, &[&str]); 5] = [
        (SAVE, "S", &["Ctrl"]),
        (SAVE_AS, "S", &["Ctrl", "Shift"]),
        (CLOSE, "W", &["Ctrl"]),
        (CLOSE_OTHERS, "W", &["Ctrl", "Alt"]),
        (REOPEN, "T", &["Ctrl", "Shift"]),
    ];
    for (accel, key, modifiers) in cases {
        let text = markleaf::ui::tab_menu::shortcut_text(accel);
        expect!(
            session,
            text.ends_with(&format!("+{key}")) && modifiers.iter().all(|name| text.contains(name)) && !text.contains(['<', '>']),
            "快捷键 {accel} 的提示应带着 {:?}、以 +{key} 结尾,实际 {text:?}",
            modifiers
        );
    }
    expect_eq!(session, markleaf::ui::tab_menu::shortcut_text("鼠标右键"), "鼠标右键", "认不出的快捷键写法原样显示");
}

/// 依次打开 a、b、c:每个等它建出标签再开下一个(一口气全发出去的话,标签顺序取决于谁先读完)。
fn open_one_by_one(session: &Rc<Session>, context: Rc<Context>, index: usize, next: fn(&Rc<Session>, Rc<Context>)) {
    let Some(path) = context.docs.get(index) else {
        next(session, context);
        return;
    };
    context.window.open_document_in_tab(path);
    wait_tab_count(session, context, index + 1, 80, move |session, context| open_one_by_one(session, context, index + 1, next));
}

/// 起点:三个标签 a、b、c,活动的切到 a,里面选中一段。
fn started(session: &Rc<Session>, context: Rc<Context>) {
    expect!(session, context.window.tab_paths() == shown(&context.docs), "三个标签应依次是 a、b、c:{}", context.window.tab_paths().join(", "));
    expect!(session, context.window.workspace_path().as_deref() == Some(workspace(&context).as_path()), "前提:工作区开着:{:?}", context.window.workspace_path());
    // 连开三个之后活动的是 c;等它载入,再切到 a:后面每一步都有已知的起点。
    wait_text(session, context.clone(), "丙段正文", 60, |session, context| {
        switch_to(session, context.clone(), 1, |session, context| {
            let Some(webview) = active_webview(session, &context) else { return };
            // 在 a 里选中一段:标签菜单弹出、收起之后它要还在。
            let context = context.clone();
            select(session, webview, "甲段正文", 0, 4, move |session| non_active_tab(session, context));
        });
    });
}

/// 1. 右键非活动的标签 b:菜单的样子;活动的标签不变。收起后键盘焦点回到活动标签的编辑器,
///    选区还在(选区看护,见 native-shim.js 的 armSelection)。
///
/// 这里用 popdown 收起,不用点击:看护恢复选区之后只在没有更新的鼠标手势时才把被清掉的选区
/// 写回去,而收起菜单的那次点击就是一次手势——点了菜单之外,选区归用户放,是另一回事(见 1b)。
///
/// 看两样东西:内核自己的选区,和页面上实际选中的文字。只看后者不够——只把 GTK 焦点交给
/// WebView 时,内核的选区是对的、页面上画的却是光标(编辑器并没有真的拿回焦点),打字没反应。
fn non_active_tab(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 标签右键菜单:右键非活动的标签");
    right_click_tab(session, context.clone(), 1, |session, context| {
        let Some(menu) = open_menu(session, &context) else { return };
        expect_eq!(session, menu.describe(), menu_of(true, true, false), "右键一个干净的、非活动的标签");
        expect!(session, active_tab_index(&context.window) == Some(0), "右键别的标签之后活动的标签应不变:{:?}", titles(&context.window));
        menu.popover.popdown();
        after_menu(session, context, |session, context| {
            expect!(session, titles(&context.window) == ["a.md", "b.md", "c.md"], "收起之后标签应不变:{:?}", titles(&context.window));
            let Some(webview) = active_webview(session, &context) else { return };
            js(session, webview, SELECTION, move |session, value| {
                println!("[probe] 标签菜单收起后:{value}");
                expect!(session, value["focused"] == true, "标签菜单收起后页面应拿着焦点:{value}");
                expect!(session, value["editorFocused"] == true, "标签菜单收起后编辑器应真的拿回焦点(只把 GTK 焦点交给 WebView 时活动元素是 body,打字没反应):{value}");
                expect_eq!(session, value["kernel"], serde_json::json!("1-5"), "标签菜单收起后内核的选区应还在");
                expect_eq!(session, value["selected"], serde_json::json!("甲段正文"), "标签菜单收起后选中的文字应还在");
                click_outside_closes(session, context);
            });
        });
    });
}

/// 1b. 再右键一次,在菜单之外点一下左键:菜单收起,标签不变。
fn click_outside_closes(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 标签右键菜单:点菜单之外收起");
    right_click_tab(session, context.clone(), 1, |session, context| {
        let Some(menu) = open_menu(session, &context) else { return };
        let shown = menu.popover.clone();
        click_outside(session, context.clone(), move |session, context| {
            step(session, 400, move |session| {
                expect!(session, !shown.is_mapped(), "在菜单之外点一下左键,菜单应收起");
                expect!(session, titles(&context.window) == ["a.md", "b.md", "c.md"], "点菜单之外收起后标签应不变:{:?}", titles(&context.window));
                after_menu(session, context, copy_path_of_non_active);
            });
        });
    });
}

/// 2. 右键非活动的标签 b 点「拷贝文件路径」:拷的是 b 的路径,活动的还是 a。
fn copy_path_of_non_active(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 标签右键菜单:拷贝文件路径");
    let expected = shown(&context.docs)[1].clone();
    right_click_tab(session, context, 1, move |session, context| {
        let Some(menu) = open_menu(session, &context) else { return };
        menu.click(session, "拷贝文件路径");
        expect!(session, !menu.popover.is_visible(), "点了条目菜单应立刻收起");
        // read_clipboard 的回包要能克隆,里面不能拿所有权值:上下文单独接一份。
        read_clipboard(session, 20, {
            let context = context.clone();
            move |session, text| {
                expect_eq!(session, text, expected, "拷贝文件路径拷的应是被右键的标签 b 的路径");
                expect!(session, context.window.status_text().starts_with("路径已复制"), "状态栏应说明路径已复制:{:?}", context.window.status_text());
                expect!(session, active_tab_index(&context.window) == Some(0), "拷贝别的标签的路径之后活动的标签应不变");
                after_menu(session, context, save_non_active);
            }
        });
    });
}

/// 3. b 有了未保存的修改:右键它,「保存」可点了;存下去的是 b 的内容,活动的还是 a。
fn save_non_active(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 标签右键菜单:保存非活动的标签");
    // 先把 b 改成未保存的(切过去改斜体一段),再切回 a。
    dirty(session, context.clone(), 2, "乙段正文", |session, context| {
        switch_to(session, context.clone(), 1, |session, context| {
            right_click_tab(session, context.clone(), 1, |session, context| {
                let Some(menu) = open_menu(session, &context) else { return };
                expect_eq!(session, menu.look("保存"), Some((true, Some(accel_label(SAVE)))), "有未保存的修改时「保存」应可点");
                menu.click(session, "保存");
                // wait_status 的回包不带场景上下文:先把它接住,再一路带下去。
                let settled = context.clone();
                wait_status(session, context.window.clone(), "已保存", 40, move |session| {
                    step(session, 400, move |session| {
                        let saved = std::fs::read_to_string(&settled.docs[1]).unwrap_or_default();
                        println!("[probe] 保存之后 b.md 的头一行:{:?}", saved.lines().next());
                        // dirty() 改的是斜体:Markdown 里写成 *…* 或 _…_。
                        let marked = saved.contains("*乙段正文*") || saved.contains("_乙段正文_");
                        expect!(session, marked, "存下去的应是 b 的内容,带着刚才的斜体:{saved:?}");
                        expect_eq!(session, page_title(&settled.window, 1).as_deref(), Some("b.md"), "保存之后 b 应不再是未保存的状态");
                        expect!(session, active_tab_index(&settled.window) == Some(0), "保存别的标签之后活动的标签应不变");
                        after_menu(session, settled, last_tab);
                    });
                });
            });
        });
    });
}

/// 4. 右键最后一个标签 c:右边没有标签可关;「另存为」为 c 弹保存框,取消它什么都不变。
fn last_tab(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 标签右键菜单:右键最后一个标签,另存为");
    right_click_tab(session, context, 2, move |session, context| {
        let Some(menu) = open_menu(session, &context) else { return };
        expect_eq!(session, menu.describe(), menu_of(true, false, false), "右键最后一个标签");
        menu.click(session, "另存为…");
        with_file_chooser(session, 30, move |session, dialog| {
            click_file_chooser_response(session, &dialog, gtk::ResponseType::Cancel);
            wait_file_chooser_closed(session, 30, move |session| {
                expect!(session, titles(&context.window) == ["a.md", "b.md", "c.md"], "取消另存为之后标签应不变:{:?}", titles(&context.window));
                expect!(session, active_tab_index(&context.window) == Some(0), "取消另存为之后活动的标签应不变");
                after_menu(session, context, batch_close);
            });
        });
    });
}

/// 5. b、c 都未保存时右键 a 点「关闭右侧标签」:先只问 b;取消之后不再问 c,三个标签都在。
fn batch_close(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 批量关闭:逐个问,取消即停");
    dirty(session, context.clone(), 2, "乙段正文", |session, context| {
        dirty(session, context.clone(), 3, "丙段正文", |session, context| {
            switch_to(session, context.clone(), 1, |session, context| {
                expect!(session, titles(&context.window) == ["a.md", "b.md •", "c.md •"], "前提:a 干净,b、c 未保存:{:?}", titles(&context.window));
                right_click_tab(session, context.clone(), 0, move |session, context| {
                    let Some(menu) = open_menu(session, &context) else { return };
                    menu.click(session, "关闭右侧标签");
                    // 这时只有一个确认框,问的是 b。
                    with_lone_prompt(session, ASKS_B, 30, move |session, dialog| {
                        expect!(session, tab_count(&context.window) == 3, "被问的时候标签都应还在");
                        press_dialog_button(session, &dialog, "取消");
                        // 取消:这一批到此为止。等一会儿,c 不该再被问。
                        wait_message_dialogs_closed(session, 30, {
                            let context = context.clone();
                            move |session| {
                                step(session, 900, move |session| {
                                    expect!(session, no_message_dialog_open(), "取消之后不该再弹第二个确认框:{:?}", message_dialog_headings());
                                    expect!(session, titles(&context.window) == ["a.md", "b.md •", "c.md •"], "取消之后三个标签都应还在,未保存的修改也留着:{:?}", titles(&context.window));
                                    println!("[probe] 关闭右侧标签:只问 b,取消之后 c 不再被问");
                                    batch_discard(session, context);
                                });
                            }
                        });
                    });
                });
            });
        });
    });
}

/// 6. 再来一次,都答「不保存」:b 关掉了才问 c,问完 c 也关掉,只剩 a。
fn batch_discard(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 批量关闭:不保存,逐个问到底");
    right_click_tab(session, context.clone(), 0, move |session, context| {
        let Some(menu) = open_menu(session, &context) else { return };
        menu.click(session, "关闭右侧标签");
        with_lone_prompt(session, ASKS_B, 30, move |session, dialog| {
            press_dialog_button(session, &dialog, "不保存");
            with_lone_prompt(session, ASKS_C, 40, move |session, dialog| {
                expect!(session, titles(&context.window) == ["a.md", "c.md •"], "问到 c 的时候 b 应已经关掉:{:?}", titles(&context.window));
                press_dialog_button(session, &dialog, "不保存");
                wait_message_dialogs_closed(session, 30, {
                    let context = context.clone();
                    move |session| {
                        step(session, 800, move |session| {
                            expect!(session, titles(&context.window) == ["a.md"], "两个都不保存之后应只剩 a:{:?}", titles(&context.window));
                            expect!(session, active_tab_index(&context.window) == Some(0), "关完之后活动的应是 a");
                            expect!(session, context.window.closed_tab_count() == 2, "关掉的两个标签都应进「已关闭」:{}", context.window.closed_tab_count());
                            println!("[probe] 关闭右侧标签:不保存,逐个问到底,最后只剩 a");
                            after_menu(session, context, not_a_tab);
                        });
                    }
                });
            });
        });
    });
}

/// 7. 标签条里不是标签的地方:宿主挂在标签条末端的两个按钮(「新建标签」与「所有标签」)。
///    右键它们不弹标签的菜单,也不新建标签。
///
///    标签条上另有一个「新建标签」加号是 libadwaita 画在标签里面的(只有一个标签时标签撑满整行,
///    加号就在它里面);右键那个加号就是右键这个标签,弹出标签的菜单。
fn not_a_tab(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 标签条里不是标签的地方:末端的动作按钮");
    // 从标签条自己的末端动作控件往下找:这两个按钮是宿主建的(ui::window 的 install_tab_bar_actions)。
    let Some(actions) = context.bar.end_action_widget() else {
        session.fail("标签条上没有末端的动作控件");
        return;
    };
    let buttons: Vec<gtk::Button> = find_all_matching(&actions, &|widget| widget.type_() == gtk::Button::static_type())
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::Button>().ok())
        .collect();
    expect!(session, buttons.len() == 1, "末端动作控件里应有一个「新建标签」按钮(「所有标签」是 MenuButton):{}", buttons.len());
    let button = buttons[0].clone();
    let Some(point) = button.compute_point(context.bar.upcast_ref::<gtk::Widget>(), &graphene::Point::new(f64::from(button.width()) as f32 / 2.0, f64::from(button.height()) as f32 / 2.0)) else {
        session.fail("取不到「新建标签」按钮在标签条里的位置");
        return;
    };
    let (x, y) = (f64::from(point.x()), f64::from(point.y()));
    println!("[probe] 末端「新建标签」按钮 {}x{},在标签条 ({x:.0}, {y:.0});标签条 {}x{}", button.width(), button.height(), context.bar.width(), context.bar.height());
    // 前提:这一点在标签条的范围里。
    expect!(session, x >= 0.0 && x < f64::from(context.bar.width()), "前提:「新建标签」按钮应在标签条的范围里,实际在 ({x:.0}, {y:.0}),标签条宽 {}", context.bar.width());
    // 右键落在这里不算右键标签。
    expect!(session, markleaf::ui::tab_menu::tab_at(&context.bar, x, y).is_none(), "右键命中不该把末端的「新建标签」按钮算成标签");
    right_click_at(session, context.clone(), x, y, move |session, context| {
        expect!(session, popovers_under(context.bar.as_ref()).is_empty(), "右键标签条末端的按钮不该弹标签的菜单");
        expect!(session, titles(&context.window) == ["a.md"], "右键「新建标签」按钮不该新建标签:{:?}", titles(&context.window));
        builtin_new_tab(session, context);
    });
}

/// 7b. 标签里面 libadwaita 画的「新建标签」加号(只有一个标签时它在标签的右端):它是标签的一部分,
///     右键它就是右键这个标签,弹出标签的菜单。
///
///     位置不靠遍历控件树去找(标签里还有没分配尺寸的按钮):先量出标签占的那一块,在它的右端
///     从右往左逐点问 GTK,找到第一个「那一点上是一个按钮」的位置。
fn builtin_new_tab(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 标签里面的新建标签加号:右键它算右键标签");
    let Some((_, rect)) = markleaf::ui::tab_menu::tab_rects(&context.bar).into_iter().next() else {
        session.fail("量不到标签占的那一块");
        return;
    };
    let y = f64::from(rect.y() + rect.height() / 2);
    let mut plus: Option<(f64, f64)> = None;
    for x in (rect.x()..rect.x() + rect.width()).rev() {
        // 那一点上画的是一个不带宿主标记的按钮(或它里面的图标)。
        let in_button = context.bar.pick(f64::from(x), y, gtk::PickFlags::DEFAULT).is_some_and(|top| {
            let widget = if top.type_() == gtk::Button::static_type() { top.clone() } else { top.parent().unwrap_or(top) };
            widget.type_() == gtk::Button::static_type() && !widget.has_css_class(markleaf::ui::tab_menu::TAB_BAR_BUTTON_MARK)
        });
        if in_button {
            plus = Some((f64::from(x), y));
            break;
        }
    }
    let Some((x, y)) = plus else {
        session.fail(format!("标签的右端 {rect:?} 里找不到新建标签加号"));
        return;
    };
    println!("[probe] 标签 {rect:?};里面的新建标签加号在标签条 ({x:.0}, {y:.0})");
    // 这一点上是一个按钮,在标签里面;产品的命中认定它是这个标签。
    expect!(session, markleaf::ui::tab_menu::tab_at(&context.bar, x, y).is_some_and(|(page, _)| page == tab_view(&context.window).map(|view| view.nth_page(0)).expect("有一个标签")), "右键标签里的加号应算成右键这个标签");
    right_click_at(session, context, x, y, |session, context| {
        let Some(menu) = open_menu(session, &context) else { return };
        expect_eq!(session, menu.describe(), menu_of(false, false, true), "右键唯一的标签(点在它里面的加号上),关过别的标签");
        // 收起菜单,接着往下走。
        menu.popover.popdown();
        reopen_closed(session, context);
    });
}


/// 8. 只剩一个标签、关过别的:右键它,「重新打开关闭的标签」可点了;后关的(c)先回来。
fn reopen_closed(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 标签右键菜单:重新打开关闭的标签");
    right_click_tab(session, context.clone(), 0, move |session, context| {
        let Some(menu) = open_menu(session, &context) else { return };
        expect_eq!(session, menu.describe(), menu_of(false, false, true), "右键唯一的标签,关过别的标签");
        menu.click(session, "重新打开关闭的标签");
        wait_tab_count(session, context, 2, 60, |session, context| {
            expect!(session, titles(&context.window) == ["a.md", "c.md"], "重新打开的应是后关的 c:{:?}", titles(&context.window));
            expect!(session, context.window.closed_tab_count() == 1, "重新打开之后应剩一条记录:{}", context.window.closed_tab_count());
            close_others(session, context.clone());
        });
    });
}

/// 9. 活动的是 c(刚重开,工作区的树选中的也是它)。右键 a:「在工作区中显示」选中树里的 a,
///    活动的标签不变;「关闭其他标签」关的是 c,留下被右键的 a。
fn close_others(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 标签右键菜单:在工作区中显示、关闭其他标签(都对着被右键的标签)");
    expect!(session, tree_selection(&context.window).as_deref() == Some("c.md"), "前提:刚打开 c,工作区的树选中的是它:{:?}", tree_selection(&context.window));
    right_click_tab(session, context.clone(), 0, |session, context| {
        expect!(session, active_tab_index(&context.window) == Some(1), "前提:活动的是 c");
        let Some(menu) = open_menu(session, &context) else { return };
        expect_eq!(session, menu.look("在工作区中显示"), Some((true, None::<String>)), "a 在工作区里,应能在工作区中显示");
        menu.click(session, "在工作区中显示");
        step(session, 400, {
            let context = context.clone();
            move |session| {
                expect_eq!(session, tree_selection(&context.window).as_deref(), Some("a.md"), "在工作区中显示应选中被右键的标签 a");
                expect!(session, active_tab_index(&context.window) == Some(1), "在工作区中显示不该切换标签");
                after_menu(session, context, |session, context| {
                    right_click_tab(session, context, 0, |session, context| {
                        let Some(menu) = open_menu(session, &context) else { return };
                        menu.click(session, "关闭其他标签");
                        wait_tab_count(session, context, 1, 60, |session, context| {
                            expect!(session, titles(&context.window) == ["a.md"], "关闭其他标签应留下被右键的 a:{:?}", titles(&context.window));
                            expect!(session, active_tab_index(&context.window) == Some(0), "c 关掉之后活动的应是 a");
                            expect!(session, context.window.closed_tab_count() == 2, "c 再次进「已关闭」:{}", context.window.closed_tab_count());
                            reveal_in_file_manager(session, context);
                        });
                    });
                });
            }
        });
    });
}

/// 10. 在文件管理器中显示:交给系统去开文件夹。没有能开文件夹的程序、也没有会话总线(桌面
///     门户)的环境里打不开是确定的——状态栏要说明;有文件管理器的桌面上会真的开一个窗口,
///     那里只看菜单收起、标签不受影响。
fn reveal_in_file_manager(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 标签右键菜单:在文件管理器中显示");
    let can_open_folder = gio::AppInfo::default_for_type("inode/directory", false).is_some() || std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some();
    right_click_tab(session, context.clone(), 0, move |session, context| {
        let Some(menu) = open_menu(session, &context) else { return };
        expect_eq!(session, menu.look("在文件管理器中显示"), Some((true, None::<String>)), "a 有文件,应能在文件管理器中显示");
        menu.click(session, "在文件管理器中显示");
        if can_open_folder {
            let context = context.clone();
            step(session, 1500, move |session| {
                println!("[probe] 这个环境能打开文件夹;点过之后的状态栏:{:?}", context.window.status_text());
                expect!(session, titles(&context.window) == ["a.md"], "在文件管理器中显示不该动标签:{:?}", titles(&context.window));
                after_menu(session, context, overflow);
            });
        } else {
            let context_after = context.clone();
            wait_status(session, context.window.clone(), "无法打开文件管理器：", 20, move |session| {
                let context = context_after;
                println!("[probe] 没有文件管理器时状态栏的说明:{:?}", context.window.status_text());
                after_menu(session, context, overflow);
            });
        }
    });
}

/// 溢出时取样的位置(标签条宽度的占比):右端是新建标签与「所有标签」按钮,只取左半边。
const SAMPLES: [f64; 4] = [0.08, 0.16, 0.24, 0.32];

/// 11. 标签多到溢出:标签条里看得见的位置上,右键落在哪个标签上,菜单就是哪个标签的。
fn overflow(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 标签右键菜单:标签多到溢出");
    let extra: Vec<PathBuf> = (1..=12).map(|index| {
        let path = workspace(&context).join(format!("d{index:02}.md"));
        let _ = std::fs::write(&path, format!("第 {index} 份补位文档,正文只有一个段落。\n\n第二段是凑数的。\n"));
        path
    }).collect();
    // 一起发出去:这一步不在意标签的先后。
    for path in &extra {
        context.window.open_document_in_tab(path);
    }
    wait_tab_count(session, context.clone(), extra.len() + 1, 200, |session, context| {
        // 标签建出来不等于画出来:再留一段让标签条滚到最后打开的那个标签上。
        step(session, 2500, move |session| {
            let width = context.bar.width();
            expect!(session, context.bar.is_overflowing(), "前提:{} 个标签应多到溢出(标签条宽 {width} px);没溢出的话这一步什么也没验", extra.len() + 1);
            overflow_at(session, context, 0);
        });
    });
}

fn overflow_at(session: &Rc<Session>, context: Rc<Context>, sample: usize) {
    let Some(fraction) = SAMPLES.get(sample).copied() else {
        println!("[probe] 标签右键菜单:全部通过");
        session.finish(Ok(()));
        return;
    };
    let (x, y) = (f64::from(context.bar.width()) * fraction, f64::from(context.bar.height()) / 2.0);
    let Some(page) = page_at(&context.bar, x, y) else {
        println!("[probe] 标签条 {:.0}% 处没有标签,换下一个位置", fraction * 100.0);
        overflow_at(session, context, sample + 1);
        return;
    };
    // 这个标签是第几个:标签的顺序取自标签视图,路径取自窗口——都不经产品代码的命中。
    let position = tab_view(&context.window).map(|view| view.page_position(&page)).unwrap_or(-1);
    let Some(path) = context.window.tab_paths().get(position.max(0) as usize).cloned() else {
        session.fail(format!("标签条 {:.0}% 处的标签(第 {position} 个)没有路径", fraction * 100.0));
        return;
    };
    right_click_at(session, context, x, y, move |session, context| {
        let Some(menu) = open_menu(session, &context) else { return };
        menu.click(session, "拷贝文件路径");
        read_clipboard(session, 20, {
            let context = context.clone();
            move |session, text| {
                expect_eq!(session, text, path, "溢出时标签条 {:.0}% 处是第 {position} 个标签,菜单应是它的", fraction * 100.0);
                after_menu(session, context, move |session, context| overflow_at(session, context, sample + 1));
            }
        });
    });
}
