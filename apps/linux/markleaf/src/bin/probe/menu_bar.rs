// 场景 menu_bar:主菜单的两种形态——汉堡按钮与菜单栏(视图 › 展开菜单栏)。
// 顶层菜单用合成指针去点,所以与拖放一样只在 Xvfb 的 X11 后端上可用。
//   默认是汉堡按钮;「展开菜单栏」不打勾。汉堡菜单打开后不选条目直接收起,焦点与选区都回来;
//   勾上之后菜单栏位于标题栏右端(顶层菜单依次是 文件 / 编辑 / 插入 / 格式 / 视图 / 帮助),
//     汉堡按钮收起,设置立刻存盘;
//   菜单栏的顶层菜单点得开,里面的条目作用在活动标签上(选中文字 › 格式 › 加粗),条目旁有
//     快捷键提示;菜单收起后键盘焦点回到编辑器、选区还在;
//   每次弹出都是按此刻的现状新建的:有未保存的修改时「保存」可点,最近项目是新近开的在前;
//     不选条目直接收起,焦点与选区也都回来;
//   指针扫过菜单栏(GTK 会把焦点交给指针下的顶层菜单):离开之后焦点与选区都回来;
//   开着一个顶层菜单时点另一个,结果是全都收起(GTK 自己的行为),之后焦点与选区都回来;只是把
//     指针移过去则直接换到新的那个;在菜单栏自己的「视图」里取消勾选,回到汉堡按钮;
//   设置是窗口共用的:新窗口按设置显示成菜单栏,在哪个窗口里换形态都对所有窗口生效。
//
// 「菜单栏在不在」只认控件树:它与汉堡按钮同在标题栏右端时才算显示着,不看产品代码记的状态。
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::{build_context, WebContext};
use markleaf::ui::window::AppWindow;

use super::widgets::{
    click_menu_item, close_main_menu, find_active_editor, find_all_matching, find_label, find_of_type, js, menu_item_is_shown, menu_look, select,
    step,
};
use super::x11::{root_center, Pointer};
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

/// 文档里的粗体文字。
const BOLD: &str = "[...document.querySelectorAll('strong, b')].map((node) => node.textContent)";

/// 菜单栏的顶层菜单,自左向右。
const TOP_MENUS: [&str; 6] = ["文件", "编辑", "插入", "格式", "视图", "帮助"];

struct Context {
    _scratch: Scratch,
    app: adw::Application,
    web_context: WebContext,
    /// 第一个窗口(形态在这里换来换去)。
    window: Rc<AppWindow>,
    windows: Rc<RefCell<Vec<Rc<AppWindow>>>>,
    settings: Rc<RefCell<AppSettings>>,
    docs: [PathBuf; 2],
    pointer: Rc<Pointer>,
}

// ---- 读界面 ----

/// 此刻活动的编辑器;找不到就结束场景。
fn active_webview(session: &Rc<Session>, context: &Context) -> Option<Rc<webkit::WebView>> {
    let found = find_active_editor(context.window.gtk_window()).map(Rc::new);
    if found.is_none() {
        session.fail("窗口里找不到活动标签的编辑器");
    }
    found
}

/// 窗口里挂着的菜单栏:收起时会移出控件树,找不到。
fn bar(window: &AppWindow) -> Option<gtk::PopoverMenuBar> {
    find_of_type(window.gtk_window(), gtk::PopoverMenuBar::static_type()).and_then(|widget| widget.downcast::<gtk::PopoverMenuBar>().ok())
}

/// 标题栏右端的汉堡按钮(不管显示没显示)。
fn hamburger(window: &AppWindow) -> Option<gtk::MenuButton> {
    find_all_matching(window.gtk_window(), &|widget| widget.type_() == gtk::MenuButton::static_type())
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::MenuButton>().ok())
        .find(|button| button.icon_name().as_deref() == Some("open-menu-symbolic"))
}

/// 菜单栏此刻是不是显示着:它在窗口的控件树里,与汉堡按钮同在标题栏末端。
fn menu_bar_shown(window: &AppWindow) -> bool {
    let Some(bar) = bar(window) else { return false };
    find_of_type(window.gtk_window(), gtk::HeaderBar::static_type())
        .and_then(|widget| widget.downcast::<gtk::HeaderBar>().ok())
        .is_some_and(|header| {
            bar.is_visible() && bar.is_ancestor(&header) && header.title_widget().is_none()
                && hamburger(window).is_some_and(|button| button.parent() == bar.parent())
        })
}

/// 菜单栏的顶层菜单与它们的标题(快捷键的下划线前缀去掉),自左向右。
fn top_items(bar: &gtk::PopoverMenuBar) -> Vec<(gtk::Widget, String)> {
    let mut found = Vec::new();
    let mut item = bar.first_child();
    while let Some(entry) = item {
        let title = find_all_matching(&entry, &|widget| widget.type_() == gtk::Label::static_type())
            .into_iter()
            .find_map(|widget| widget.downcast::<gtk::Label>().ok())
            .map(|label| label.label().trim_start_matches('_').to_string())
            .unwrap_or_default();
        found.push((entry.clone(), title));
        item = entry.next_sibling();
    }
    found
}

fn top_titles(bar: &gtk::PopoverMenuBar) -> Vec<String> {
    top_items(bar).into_iter().map(|(_, title)| title).collect()
}

/// 标题是 `title` 的顶层菜单。
fn top_item(bar: &gtk::PopoverMenuBar, title: &str) -> Option<gtk::Widget> {
    top_items(bar).into_iter().find(|(_, text)| text == title).map(|(item, _)| item)
}

/// 顶层菜单 `item` 自己的浮层:直接挂在它底下的那一个(子菜单的浮层在更深一层)。
fn top_popover(item: &gtk::Widget) -> Option<gtk::PopoverMenu> {
    let mut child = item.first_child();
    while let Some(widget) = child {
        if let Some(popover) = widget.downcast_ref::<gtk::PopoverMenu>() {
            return Some(popover.clone());
        }
        child = widget.next_sibling();
    }
    None
}

/// 菜单栏里此刻开着的顶层菜单的个数。
fn open_top_menus(bar: &gtk::PopoverMenuBar) -> usize {
    top_items(bar).iter().filter(|(item, _)| top_popover(item).is_some_and(|popover| popover.is_mapped())).count()
}

fn selection_is_back(state: &serde_json::Value, selected: &str) -> bool {
    state["focused"] == true && state["editorFocused"] == true && state["kernel"] == "1-5" && state["selected"] == selected
}

fn read_selection(session: &Rc<Session>, context: Rc<Context>, next: impl FnOnce(&Rc<Session>, Rc<Context>, serde_json::Value) + 'static) {
    let Some(webview) = active_webview(session, &context) else { return };
    js(session, webview, SELECTION, move |session, state| next(session, context, state))
}

/// 等活动编辑器的正文里出现 `needle` 再继续。
fn wait_text(session: &Rc<Session>, context: Rc<Context>, needle: &'static str, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let Some(webview) = active_webview(session, &context) else { return };
    js(session, webview, TEXT, move |session, value| {
        let loaded = value.as_str().is_some_and(|text| text.contains(needle));
        if !loaded && attempts > 0 {
            step(session, 150, move |session| wait_text(session, context, needle, attempts - 1, next));
        } else if loaded {
            next(session, context);
        } else {
            session.fail(format!("文档没载入(正文里找不到「{needle}」)"));
        }
    });
}

// ---- 操作 ----

/// 点 `widget` 的正中,稍等后交给 `next`。
fn click(session: &Rc<Session>, context: Rc<Context>, widget: gtk::Widget, ms: u64, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let Some((x, y)) = root_center(&context.pointer, &widget) else {
        session.fail(format!("取不到 {} 的屏幕坐标", widget.type_().name()));
        return;
    };
    let pointer = context.pointer.clone();
    pointer.move_to(x, y);
    step(session, 150, move |session| {
        pointer.main_button(true);
        let context = context.clone();
        step(session, 150, move |session| {
            pointer.main_button(false);
            step(session, ms, move |session| next(session, context));
        });
    });
}

/// 用指针点开菜单栏的顶层菜单 `title`。
fn open_top(session: &Rc<Session>, context: Rc<Context>, title: &'static str, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let Some(bar) = bar(&context.window) else {
        session.fail("窗口里没有菜单栏");
        return;
    };
    let Some(item) = top_item(&bar, title) else {
        session.fail(format!("菜单栏里没有「{title}」:{}", top_titles(&bar).join(" / ")));
        return;
    };
    click(session, context, item, 600, next);
}

/// 收起顶层菜单 `title` 的浮层,不点任何条目(点一下是手势,会把选区放到点的地方去)。
fn popdown_top(session: &Rc<Session>, context: Rc<Context>, title: &'static str, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let Some(bar) = bar(&context.window) else {
        session.fail("窗口里没有菜单栏");
        return;
    };
    let Some(popover) = top_item(&bar, title).and_then(|item| top_popover(&item)) else {
        session.fail(format!("菜单栏的「{title}」底下没有浮层"));
        return;
    };
    popover.popdown();
    step(session, 700, move |session| next(session, context));
}

/// 汉堡形态下打开主菜单、进到「视图」。
fn open_hamburger_view(session: &Rc<Session>, context: Rc<Context>, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let Some(button) = hamburger(&context.window) else {
        session.fail("标题栏里找不到汉堡按钮");
        return;
    };
    button.popup();
    step(session, 500, move |session| {
        expect!(session, click_menu_item(context.window.gtk_window(), "视图"), "主菜单里没有「视图」");
        step(session, 400, move |session| next(session, context));
    });
}

/// 换形态之后该有的样子:状态栏说明了,设置变了并且已经存盘。
fn expect_switched(session: &Rc<Session>, context: &Context, shown: bool) {
    let status = context.window.status_text();
    let wanted = if shown { "已显示菜单栏" } else { "已隐藏菜单栏" };
    expect!(session, status.starts_with(wanted), "状态栏应以「{wanted}」开头:{status:?}");
    expect_eq!(session, context.settings.borrow().menu_bar_visible, shown, "设置里的 menuBarVisible");
    let path = markleaf::app::settings_path();
    let saved = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .map(|value| value["menuBarVisible"].clone());
    expect_eq!(session, saved, Some(serde_json::json!(shown)), "换形态之后设置应立刻存盘({})", path.display());
}

/// 菜单栏形态该有的样子。
fn expect_menu_bar_form(session: &Rc<Session>, context: &Context) {
    expect!(session, menu_bar_shown(&context.window), "菜单栏应在标题栏右端，保留窗口标题");
    expect!(session, hamburger(&context.window).is_some_and(|button| !button.is_visible()), "菜单栏形态下汉堡按钮应收起");
    let Some(bar) = bar(&context.window) else { return };
    expect_eq!(session, top_titles(&bar), TOP_MENUS.to_vec(), "菜单栏的顶层菜单");
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    // 界面语言定死,菜单文案、状态栏的说明才有确定的名字。
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let scratch = Scratch::new("menu-bar");
    let written = std::fs::create_dir_all(scratch.path()).and_then(|()| {
        for (name, body) in [("a.md", "甲段正文"), ("b.md", "乙段正文")] {
            std::fs::write(scratch.path().join(name), format!("{body},后面还有半句。\n"))?;
        }
        Ok(())
    });
    if let Err(error) = written {
        session.fail(format!("写测试文档失败:{error}"));
        return;
    }
    let docs = [scratch.path().join("a.md"), scratch.path().join("b.md")];

    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.menu-bar")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    let settings = Rc::new(RefCell::new(AppSettings::default()));
    settings.borrow_mut().display_language = "zh-Hans".to_string();
    let windows = Rc::new(RefCell::new(Vec::new()));
    let web_context = build_context(&root);
    let window = AppWindow::new(&app, &web_context, settings.clone(), windows.clone());
    window.open_document_in_tab(&docs[0]);
    window.present();
    windows.borrow_mut().push(window.clone());

    step(session, 1000, move |session| {
        // 顶层菜单要用指针点:不是 X11 后端就没办法测。
        let Some(display) = gtk::gdk::Display::default() else {
            session.fail("没有显示");
            return;
        };
        let Some(pointer) = Pointer::open(&display) else {
            session.fail("这个显示上没有 XTest(菜单栏只能在 Xvfb 的 X11 后端上测)");
            return;
        };
        let context = Rc::new(Context {
            _scratch: scratch,
            app,
            web_context,
            window,
            windows,
            settings,
            docs,
            pointer: Rc::new(pointer),
        });
        default_form(session, context);
    });
}

/// 1. 默认是汉堡按钮。选中文字后打开主菜单、不选条目直接收起:焦点与选区都回来。
fn default_form(session: &Rc<Session>, context: Rc<Context>) {
    expect!(session, bar(&context.window).is_none(), "默认形态下窗口里不该有菜单栏");
    expect!(session, hamburger(&context.window).is_some_and(|button| button.is_visible()), "默认形态下标题栏右端是汉堡按钮");
    expect!(session, !context.settings.borrow().menu_bar_visible, "设置的默认值应是汉堡按钮");
    wait_text(session, context.clone(), "甲段正文", 60, |session, context| {
        let Some(webview) = active_webview(session, &context) else { return };
        select(session, webview, "甲段正文", 0, 4, move |session| hamburger_closed(session, context));
    });
}

fn hamburger_closed(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 菜单栏:默认是汉堡按钮;打开后不选条目直接收起");
    open_hamburger_view(session, context.clone(), |session, context| {
        let look = menu_look(&context.window, "展开菜单栏");
        expect_eq!(session, look.map(|look| (look.sensitive, look.checked)), Some((true, false)), "汉堡菜单的「视图」里「展开菜单栏」应可点、不打勾");
        close_main_menu(session, context.window.clone(), move |session| {
            read_selection(session, context, |session, context, state| {
                expect!(session, selection_is_back(&state, "甲段正文"), "汉堡菜单直接收起之后键盘焦点应回到编辑器、选区还在:{}", state);
                println!("[probe] 汉堡菜单直接收起之后焦点与选区都回来了");
                // 2. 勾上「展开菜单栏」。
                open_hamburger_view(session, context, |session, context| {
                    expect!(session, click_menu_item(context.window.gtk_window(), "展开菜单栏"), "「视图」里点不到「展开菜单栏」");
                    step(session, 600, |session| menu_bar_on(session, context));
                });
            });
        });
    });
}

/// 此刻开着的顶层菜单的标题,自左向右。
fn open_titles(bar: &gtk::PopoverMenuBar) -> Vec<String> {
    top_items(bar)
        .iter()
        .filter(|(item, _)| top_popover(item).is_some_and(|popover| popover.is_mapped()))
        .map(|(_, title)| title.clone())
        .collect()
}

/// 指针移到顶层菜单 `title` 上,不点。开着一个顶层菜单时这样移过去,GTK 直接换到新的那个。
fn hover_top(session: &Rc<Session>, context: Rc<Context>, title: &'static str, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let Some(bar) = bar(&context.window) else {
        session.fail("窗口里没有菜单栏");
        return;
    };
    let Some(item) = top_item(&bar, title) else {
        session.fail(format!("菜单栏里没有「{title}」"));
        return;
    };
    let Some((x, y)) = root_center(&context.pointer, &item) else {
        session.fail(format!("取不到「{title}」的屏幕坐标"));
        return;
    };
    let pointer = context.pointer.clone();
    pointer.move_to(x, y);
    step(session, 700, move |session| next(session, context));
}

/// 指针离开菜单栏:移到窗口正中(编辑器里;只是移动,不点)。
fn leave_bar(session: &Rc<Session>, context: Rc<Context>, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let Some((x, y)) = root_center(&context.pointer, context.window.gtk_window().upcast_ref::<gtk::Widget>()) else {
        session.fail("取不到窗口正中的屏幕坐标");
        return;
    };
    let pointer = context.pointer.clone();
    pointer.move_to(x, y);
    step(session, 700, move |session| next(session, context));
}

fn menu_bar_on(session: &Rc<Session>, context: Rc<Context>) {
    expect_menu_bar_form(session, &context);
    expect_switched(session, &context, true);
    for name in ["menu-showPreferences", "menu-showAbout", "menu-find"] {
        let action = context.window.gtk_window().lookup_action(name);
        expect!(session, action.is_some_and(|a| a.is_enabled()), "菜单动作 {name} 应已注册且可用");
    }
    let settings = context.window.gtk_window().settings();
    let model = context.app.menubar().expect("缺少应用级菜单");
    expect!(session, model.n_items() == TOP_MENUS.len() as i32, "应用级菜单应包含六组");
    settings.set_gtk_shell_shows_menubar(true);
    let hidden = !menu_bar_shown(&context.window)
        && hamburger(&context.window).is_some_and(|button| !button.is_visible());
    settings.set_gtk_shell_shows_menubar(false);
    expect!(session, hidden, "桌面接管菜单时窗口内菜单应收起");
    expect_menu_bar_form(session, &context);
    println!("[probe] 桌面接管和恢复菜单栏通过");
    println!("[probe] 菜单栏:勾上之后位于标题栏右端,汉堡按钮收起,设置已存盘");
    // 3. 指针扫过菜单栏(没点):GTK 把焦点交给了指针下的顶层菜单;离开之后焦点与选区都回来。
    let Some(webview) = active_webview(session, &context) else { return };
    select(session, webview, "甲段正文", 0, 4, move |session| {
        hover_top(session, context.clone(), "编辑", |session, context| {
            let Some(bar) = bar(&context.window) else { return };
            expect_eq!(session, open_titles(&bar), Vec::<String>::new(), "只是悬停不应打开菜单");
            leave_bar(session, context, |session, context| {
                read_selection(session, context, |session, context, state| {
                    expect!(session, selection_is_back(&state, "甲段正文"), "指针扫过菜单栏之后键盘焦点应回到编辑器、选区还在:{}", state);
                    println!("[probe] 菜单栏:指针扫过之后焦点与选区都回来了");
                    command_from_bar(session, context);
                });
            });
        });
    });
}

/// 4. 菜单栏里的命令作用在活动标签的选区上。
fn command_from_bar(session: &Rc<Session>, context: Rc<Context>) {
    let Some(webview) = active_webview(session, &context) else { return };
    select(session, webview, "甲段正文", 0, 4, move |session| {
        open_top(session, context.clone(), "格式", |session, context| {
            let look = menu_look(&context.window, "加粗");
            expect_eq!(session, look.map(|look| (look.sensitive, look.checked)), Some((true, false)), "菜单栏「格式」里的「加粗」应可点、不打勾");
            expect!(session, find_label(context.window.gtk_window(), "Ctrl+B").is_some(), "菜单栏的「加粗」旁应显示快捷键提示");
            let Some(bar) = bar(&context.window) else { return };
            expect_eq!(session, open_titles(&bar), ["格式"].to_vec(), "点开「格式」后应只开着它一个");
            expect!(session, click_menu_item(context.window.gtk_window(), "加粗"), "菜单栏的「格式」里点不到「加粗」");
            step(session, 700, |session| bold_applied(session, context));
        });
    });
}

fn bold_applied(session: &Rc<Session>, context: Rc<Context>) {
    let Some(webview) = active_webview(session, &context) else { return };
    js(session, webview, BOLD, move |session, bold| {
        expect_eq!(session, bold, serde_json::json!(["甲段正文"]), "菜单栏里的「加粗」应落在刚才的选区上");
        expect_eq!(session, bar(&context.window).map(|bar| open_titles(&bar)), Some(Vec::<String>::new()), "点了条目之后菜单栏的浮层应收起");
        read_selection(session, context.clone(), |session, context, state| {
            expect!(session, selection_is_back(&state, "甲段正文"), "菜单收起之后键盘焦点应回到编辑器、选区还在:{}", state);
            println!("[probe] 菜单栏:格式 › 加粗 落在了选区上,收起之后焦点与选区都回来了");
            // 5. 每次弹出都按此刻的现状新建。
            open_top(session, context, "文件", |session, context| {
                let look = menu_look(&context.window, "保存");
                expect_eq!(session, look.map(|look| (look.sensitive, look.checked)), Some((true, false)), "有未保存的修改时菜单栏「文件」里的「保存」应可点");
                expect!(session, click_menu_item(context.window.gtk_window(), "最近项目"), "「文件」里点不到「最近项目」");
                step(session, 400, |session| file_menu_fresh(session, context));
            });
        });
    });
}

fn file_menu_fresh(session: &Rc<Session>, context: Rc<Context>) {
    expect!(session, menu_item_is_shown(context.window.gtk_window(), "1  a.md"), "最近项目的第一项应是 a.md");
    popdown_top(session, context.clone(), "文件", |session, context| {
        read_selection(session, context.clone(), |session, context, state| {
            expect!(session, selection_is_back(&state, "甲段正文"), "菜单栏的菜单直接收起之后键盘焦点应回到编辑器、选区还在:{}", state);
            println!("[probe] 菜单栏:文件菜单是按现状新建的(「保存」可点、最近项目里有 a.md);直接收起之后焦点与选区都回来了");
            // 再开一个文档:下一次弹出看到的是新的现状(干净的文档「保存」置灰,最近项目新近开的在前)。
            context.window.open_document_in_tab(&context.docs[1]);
            wait_text(session, context.clone(), "乙段正文", 60, |session, context| {
                let Some(webview) = active_webview(session, &context) else { return };
                select(session, webview, "乙段正文", 0, 4, move |session| {
                    open_top(session, context.clone(), "文件", |session, context| {
                        let look = menu_look(&context.window, "保存");
                        expect_eq!(session, look.map(|look| (look.sensitive, look.checked)), Some((false, false)), "没有未保存的修改时「保存」应置灰");
                        expect!(session, click_menu_item(context.window.gtk_window(), "最近项目"), "「文件」里点不到「最近项目」");
                        step(session, 400, |session| {
                            let window = context.window.gtk_window();
                            expect!(
                                session,
                                menu_item_is_shown(window, "1  b.md") && menu_item_is_shown(window, "2  a.md"),
                                "最近项目应是新近开的在前(1 b.md、2 a.md)"
                            );
                            println!("[probe] 菜单栏:再开一个文档之后,文件菜单是新的(「保存」置灰,最近项目 b.md 在前)");
                            clicked_neighbour(session, context);
                        });
                    });
                });
            });
        });
    });
}

/// 6. 开着「文件 › 最近项目」时点「视图」:GTK 按悬停换过去,那一下点击又把它收起——结果是
///    全都收起;之后焦点与选区都回来。再点一下「文件」把它打开。
fn clicked_neighbour(session: &Rc<Session>, context: Rc<Context>) {
    open_top(session, context.clone(), "视图", |session, context| {
        let Some(bar) = bar(&context.window) else { return };
        expect_eq!(session, open_titles(&bar), Vec::<String>::new(), "开着一个顶层菜单时点另一个,结果是全都收起(GTK 自己的行为)");
        read_selection(session, context.clone(), |session, context, state| {
            expect!(session, selection_is_back(&state, "乙段正文"), "菜单全都收起之后键盘焦点应回到编辑器、选区还在:{}", state);
            println!("[probe] 菜单栏:开着「文件」时点「视图」,全都收起;焦点与选区都回来了");
            // 7. 开着「文件 › 最近项目」时把指针移到「视图」上(不点):直接换到新的那个。
            open_top(session, context.clone(), "文件", |session, context| {
                expect!(session, click_menu_item(context.window.gtk_window(), "最近项目"), "「文件」里点不到「最近项目」");
                step(session, 400, |session| hovered_neighbour(session, context));
            });
        });
    });
}

fn hovered_neighbour(session: &Rc<Session>, context: Rc<Context>) {
    hover_top(session, context.clone(), "视图", |session, context| {
        let Some(bar) = bar(&context.window) else { return };
        expect_eq!(session, open_titles(&bar), ["视图"].to_vec(), "开着「文件 › 最近项目」时把指针移到「视图」上,应只开着「视图」");
        expect!(session, !menu_item_is_shown(context.window.gtk_window(), "最近项目"), "上一个顶层菜单(文件)应收起");
        let look = menu_look(&context.window, "展开菜单栏");
        expect_eq!(session, look.map(|look| (look.sensitive, look.checked)), Some((true, true)), "菜单栏的「视图」里「展开菜单栏」应可点、打勾");
        expect!(session, click_menu_item(context.window.gtk_window(), "展开菜单栏"), "菜单栏的「视图」里点不到「展开菜单栏」");
        step(session, 700, |session| menu_bar_off(session, context));
    });
}

fn menu_bar_off(session: &Rc<Session>, context: Rc<Context>) {
    expect!(session, bar(&context.window).is_none(), "取消勾选之后菜单栏应从标题栏里撤掉");
    expect!(session, hamburger(&context.window).is_some_and(|button| button.is_visible()), "取消勾选之后汉堡按钮应回来");
    expect_switched(session, &context, false);
    read_selection(session, context.clone(), |session, context, state| {
        expect!(session, selection_is_back(&state, "乙段正文"), "菜单栏收起之后键盘焦点应回到编辑器、选区还在:{}", state);
        println!("[probe] 菜单栏:悬停切换到「视图」,在菜单栏自己的「视图」里取消勾选,回到汉堡按钮;焦点与选区都回来了");
        new_window_follows_setting(session, context);
    });
}

fn new_window_follows_setting(session: &Rc<Session>, context: Rc<Context>) {
    // 6. 设置是窗口共用的:新窗口按设置显示,在哪个窗口里换形态都对所有窗口生效。
    open_hamburger_view(session, context.clone(), |session, context| {
        expect!(session, click_menu_item(context.window.gtk_window(), "展开菜单栏"), "「视图」里点不到「展开菜单栏」");
        step(session, 600, |session| second_window(session, context));
    });
}

fn second_window(session: &Rc<Session>, context: Rc<Context>) {
    expect_menu_bar_form(session, &context);
    let second = AppWindow::new(&context.app, &context.web_context, context.settings.clone(), context.windows.clone());
    second.present();
    context.windows.borrow_mut().push(second.clone());
    step(session, 800, move |session| {
        expect!(session, menu_bar_shown(&second), "设置是展开菜单栏时,新窗口也应显示成菜单栏");
        expect!(session, hamburger(&second).is_some_and(|button| !button.is_visible()), "新窗口里汉堡按钮应收起");
        let Some(second_bar) = bar(&second) else {
            session.fail("新窗口里没有菜单栏");
            return;
        };
        expect_eq!(session, top_titles(&second_bar), TOP_MENUS.to_vec(), "新窗口菜单栏的顶层菜单");
        finish_second_window(session, context, second, second_bar);
    });
}

fn finish_second_window(session: &Rc<Session>, context: Rc<Context>, second: Rc<AppWindow>, second_bar: gtk::PopoverMenuBar) {
    let Some(item) = top_item(&second_bar, "视图") else {
        session.fail("新窗口的菜单栏里没有「视图」");
        return;
    };
    click(session, context, item, 600, move |session, context| {
        expect_eq!(session, open_top_menus(&second_bar), 1, "新窗口里点开「视图」");
        expect!(session, click_menu_item(second.gtk_window(), "展开菜单栏"), "新窗口的「视图」里点不到「展开菜单栏」");
        step(session, 700, move |session| {
            expect!(session, bar(&second).is_none() && bar(&context.window).is_none(), "在新窗口里取消勾选,两个窗口都应回到汉堡按钮");
            expect!(
                session,
                hamburger(&second).is_some_and(|button| button.is_visible()) && hamburger(&context.window).is_some_and(|button| button.is_visible()),
                "两个窗口的汉堡按钮都应回来"
            );
            expect_switched(session, &context, false);
            println!("[probe] 菜单栏:新窗口按设置显示成菜单栏;换形态对所有窗口生效");
            second.gtk_window().close();
            step(session, 600, move |session| {
                let Some(button) = hamburger(&context.window) else {
                    session.fail("找不到主菜单");
                    return;
                };
                button.popup();
                step(session, 500, move |session| {
                    expect!(session, !menu_item_is_shown(context.window.gtk_window(), "窗口"), "主菜单不应显示窗口列表");
                    button.popdown();
                    let root = context.window.gtk_window();
                    root.lookup_action("menu-showAbout").expect("关于菜单动作").activate(None);
                    let about = root.visible_dialog().filter(|d| d.title() == "关于 MarkLeaf");
                    expect!(session, about.is_some(), "关于窗口未打开");
                    let dialog = about.unwrap();
                    step(session, 450, move |session| {
                        expect!(session, find_label(&dialog, "由 fcz & NaBian 制作").is_some(), "关于窗口署名不完整");
                        if let Some(build) = markleaf::data::updates::current_build() {
                            let version = format!("版本 {}（构建 {build}）", env!("CARGO_PKG_VERSION"));
                            expect!(session, find_label(&dialog, &version).is_some(), "关于窗口缺少版本或构建号");
                        }
                        expect!(session, find_label(&dialog, "Markdown without Distraction").is_some(), "关于窗口缺少标语");
                        expect!(session, find_label(&dialog, "GitHub 仓库").is_some(), "关于窗口缺少仓库链接");
                        let Some(close) = super::widgets::find_all_of_type(&dialog, gtk::Button::static_type())
                            .into_iter().filter_map(|w| w.downcast::<gtk::Button>().ok())
                            .find(|b| b.has_css_class("close")) else {
                            return session.fail("关于窗口缺少关闭按钮");
                        };
                        close.emit_clicked();
                        step(session, 350, move |session| {
                            expect!(session, !dialog.is_mapped() && context.window.gtk_window().visible_dialog().is_none(), "单击关闭后关于窗口仍然可见");
                            session.finish(Ok(()));
                        });
                    });
                });
            });
        });
    });
}
