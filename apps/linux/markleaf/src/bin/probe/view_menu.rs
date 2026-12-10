// 场景 view_menu:视图菜单(对齐 macOS viewMenu)的结构与几个新接上的命令。
//   第一层从上到下的次序,与两个子菜单(侧栏设置、设置缩放)里的条目;
//   侧栏设置:选「工作区」之后侧栏显示工作区那一页并打勾,改一次文档(大纲刷新)还停在那儿;
//   设置缩放:打勾的是活动标签此刻的缩放;选 150% 之后状态栏报 150%、勾选跟着走;
//   全屏幕模式:进出全屏,勾选跟着窗口的现状走。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{activate_command, click_menu_item, find_active_editor, js, menu_item_is_shown, step};
use super::{Scratch, Session};

const MARKDOWN: &str = "# 第一节\n\n第一段正文。\n\n第二段正文。\n";

/// 编辑器里的正文(等文档载入用)。
const TEXT: &str = "document.querySelector('.ProseMirror')?.textContent ?? ''";

/// 视图菜单在控件树上的样子(先序:条目之后紧跟它的子条目),与 ui::menus 建出的模型一致
/// (那边有单测钉住模型;这里核对 GTK 照模型建出来的条目不缺、次序不错)。
const VIEW_TREE: &[&str] = &[
    "视图",
    "显示侧栏",
    "侧栏设置",
    "工作区",
    "大纲",
    "显示状态栏",
    "标签页管理",
    "上一个标签",
    "下一个标签",
    "关闭当前标签页",
    "关闭其他标签",
    "重新打开关闭的标签",
    "源码模式",
    "只读模式",
    "段落专注模式",
    "打字机模式",
    "最简模式",
    "全屏幕模式",
    "设置缩放",
    "50%",
    "75%",
    "90%",
    "100%",
    "110%",
    "125%",
    "150%",
    "175%",
    "200%",
    "放大",
    "缩小",
    "重置为100%",
    "主题设置…",
    "重新渲染所有 Mermaid 图表",
    "偏好设置…",
];

struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    webview: Rc<webkit::WebView>,
}

macro_rules! expect {
    ($session:expr, $condition:expr, $($arg:tt)+) => {
        if !($condition) {
            $session.fail(format!($($arg)+));
            return;
        }
    };
}

/// 主菜单按钮(图标是 open-menu-symbolic 的那个)。
fn menu_button(session: &Rc<Session>, window: &AppWindow) -> Option<gtk::MenuButton> {
    let found = super::widgets::find_all_of_type(window.gtk_window(), gtk::MenuButton::static_type())
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::MenuButton>().ok())
        .find(|button| button.icon_name().as_deref() == Some("open-menu-symbolic"));
    if found.is_none() {
        session.fail("标题栏里找不到主菜单按钮");
    }
    found
}

/// 打开主菜单并进到「视图」,稍等后交给 `next`(条目此时都已映射,可以找、可以点)。
fn open_view_menu(session: &Rc<Session>, window: Rc<AppWindow>, next: impl FnOnce(&Rc<Session>) + 'static) {
    let Some(button) = menu_button(session, &window) else { return };
    button.popup();
    step(session, 500, move |session| {
        expect!(session, click_menu_item(window.gtk_window(), "视图"), "主菜单里没有「视图」");
        step(session, 400, next);
    });
}

/// 收起主菜单,等界面安定下来再继续:这个场景不摆选区,不用管选区看护,留一段让浮层
/// 收起、焦点回到窗口就够了。
fn close_menu(session: &Rc<Session>, window: Rc<AppWindow>, _webview: Rc<webkit::WebView>, next: impl FnOnce(&Rc<Session>) + 'static) {
    let Some(button) = menu_button(session, &window) else { return };
    if let Some(popover) = button.popover() {
        popover.popdown();
    }
    step(session, 700, next);
}

/// 「视图」菜单在控件树上的全貌:先序遍历「视图」条目的子树,每到一条目记下它的文字,
/// 它的子菜单(嵌套形态下挂在它底下的浮层)紧跟在它后面。读到的是「条目 › 它的子条目…」
/// 的次序,与菜单模型的结构一一对应(子菜单展开与否都是同一个次序)。
///
/// 例:侧栏设置 › 工作区、大纲;设置缩放 › 50%…200%。主菜单的其它顶层项(文件、编辑……)
/// 不在这个子树里。
fn view_tree(session: &Rc<Session>, window: &AppWindow) -> Option<Vec<String>> {
    let root = super::widgets::find_menu_item(window.gtk_window(), "视图")?;
    let mut items = Vec::new();
    fn walk(widget: &gtk::Widget, items: &mut Vec<String>) {
        if widget.type_().name() == "GtkModelButton" {
            if let Some(text) = widget.property::<Option<String>>("text") {
                items.push(text);
            }
        }
        let mut child = widget.first_child();
        while let Some(child_widget) = child {
            walk(&child_widget, items);
            child = child_widget.next_sibling();
        }
    }
    walk(&root, &mut items);
    if items.len() < 20 {
        session.fail(format!("「视图」的子树里条目太少:{items:?}"));
        return None;
    }
    Some(items)
}

/// 侧栏此刻显示的是哪一页:空态页上「暂未打开工作区」这行字显示着就是工作区那一边。
fn sidebar_shows_empty_state(window: &AppWindow) -> bool {
    super::widgets::find_label(window.gtk_window(), "暂未打开工作区").is_some_and(|label| label.is_mapped())
}

/// 侧栏的大纲此刻有几条。
///
/// 大纲视图是侧栏里带 markleaf-tree 样式类的树视图之一:工作区的树在前、大纲在后
/// (侧栏先建工作区页,再建大纲页),没有工作区时工作区的树是空的。
fn outline_rows(window: &AppWindow) -> Option<usize> {
    let trees = super::widgets::find_all_matching(window.gtk_window(), &|widget| {
        widget.type_() == gtk::TreeView::static_type() && widget.has_css_class("markleaf-tree")
    });
    let counts: Vec<usize> = trees
        .iter()
        .filter_map(|widget| widget.downcast_ref::<gtk::TreeView>())
        .filter_map(|view| view.model())
        .map(|model| model.iter_n_children(None).max(0) as usize)
        .collect();
    // 两棵树里非空的那一棵就是大纲(没有工作区时工作区的树是空的)。
    counts.iter().copied().max()
}

/// 侧栏此刻展开着没有:分隔条的位置大于 0 就是展开(窗口自己也是按这个判断的,
/// 见 ui::window 的 collect_menu_snapshot)。窗口里只有一个水平分隔条,侧栏在它的左边。
fn sidebar_is_open(window: &AppWindow) -> Option<bool> {
    let paned = super::widgets::find_all_matching(window.gtk_window(), &|widget| {
        widget.type_() == gtk::Paned::static_type()
            && widget.downcast_ref::<gtk::Paned>().is_some_and(|paned| paned.orientation() == gtk::Orientation::Horizontal)
    })
    .into_iter()
    .next()?;
    let position = paned.downcast_ref::<gtk::Paned>()?.position();
    Some(position > 0)
}

/// 状态栏缩放按钮上的百分比(比如 150%)。
fn zoom_label(window: &AppWindow) -> Option<String> {
    super::widgets::find_all_matching(window.gtk_window(), &|widget| {
        widget.type_() == gtk::MenuButton::static_type()
            && widget.downcast_ref::<gtk::MenuButton>().is_some_and(|button| button.label().is_some_and(|label| label.ends_with('%')))
    })
    .into_iter()
    .filter_map(|widget| widget.downcast::<gtk::MenuButton>().ok())
    .find_map(|button| button.label().map(|label| label.to_string()))
}

/// 一个菜单条目此刻的样子:能不能点、有没有打勾。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    sensitive: bool,
    checked: bool,
}

fn look(window: &AppWindow, text: &str) -> Option<Look> {
    let item = super::widgets::find_menu_item(window.gtk_window(), text)?;
    Some(Look { sensitive: item.property::<bool>("sensitive"), checked: item.property::<bool>("active") })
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
    let scratch = Scratch::new("view-menu");
    let document = scratch.path().join("doc.md");
    if std::fs::write(&document, MARKDOWN.as_bytes()).is_err() {
        session.fail("写测试文档失败");
        return;
    }

    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.view-menu")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    // 没有工作区:侧栏停在一页还是另一页,全看「侧栏设置」选了什么。
    let settings = Rc::new(RefCell::new(AppSettings::default()));
    settings.borrow_mut().display_language = "zh-Hans".to_string();
    let windows = Rc::new(RefCell::new(Vec::new()));
    let window = AppWindow::new(&app, &context, settings, windows.clone());
    window.open_document_in_tab(&document);
    window.present();
    windows.borrow_mut().push(window.clone());
    std::mem::forget(windows);

    step(session, 1500, move |session| {
        let Some(webview) = find_active_editor(window.gtk_window()).map(Rc::new) else {
            session.fail("窗口里找不到活动标签的编辑器");
            return;
        };
        let context = Rc::new(Context { _scratch: scratch, window: window.clone(), webview });
        wait_loaded(session, context, 60, structure);
    });
}

/// 等编辑器载入文档再继续。
fn wait_loaded(session: &Rc<Session>, context: Rc<Context>, attempts: u32, next: fn(&Rc<Session>, Rc<Context>)) {
    if attempts == 0 {
        session.fail("编辑器没有在限定时间内载入文档");
        return;
    }
    js(session, context.webview.clone(), TEXT, move |session, value| {
        if value.as_str().is_some_and(|text| text.contains("第二段正文")) {
            next(session, context);
        } else {
            step(session, 150, move |session| wait_loaded(session, context, attempts - 1, next));
        }
    });
}

/// 1. 视图菜单的结构:控件树上条目的文字与次序,与菜单模型(ui::menus,单测钉住的那张表)一致。
///    模型对、GTK 建出来的条目却少了或错了次序的话,在这里露出来。
fn structure(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 视图菜单:结构");
    let window = context.window.clone();
    open_view_menu(session, context.window.clone(), move |session| {
        let Some(items) = view_tree(session, &window) else { return };
        println!("[probe] 视图菜单的条目:{items:?}");
        expect!(session, items == VIEW_TREE, "控件树上的视图菜单与模型不一致:\n  控件树:{items:?}\n  应为:{VIEW_TREE:?}");
        let shown = |text: &str| look(&window, text);
        // 「侧栏设置」与文档无关、一直可点;「设置缩放」要有文档才可点。
        expect!(session, shown("侧栏设置").is_some_and(|look| look.sensitive), "「侧栏设置」应可点");
        expect!(session, shown("设置缩放").is_some_and(|look| look.sensitive), "有文档时「设置缩放」应可点");

        // 侧栏设置里的条目。
        expect!(session, click_menu_item(window.gtk_window(), "侧栏设置"), "点不到「侧栏设置」");
        step(session, 400, move |session| {
            let workspace = look(&window, "工作区");
            let outline = look(&window, "大纲");
            println!("[probe] 侧栏设置子菜单:工作区 {workspace:?} 大纲 {outline:?}");
            // 没有工作区、刚打开文档:侧栏停在大纲页(起始页),大纲打勾。
            expect!(session, workspace.is_some_and(|look| look.sensitive && !look.checked), "「工作区」应可点、不打勾:{workspace:?}");
            expect!(session, outline.is_some_and(|look| look.sensitive && look.checked), "侧栏停在大纲页时「大纲」应打勾:{outline:?}");
            // 逐层弹出:进了侧栏设置之后,上面两层(主菜单的「视图」、视图层的条目)还显示着。
            let stacked = menu_item_is_shown(window.gtk_window(), "视图") && menu_item_is_shown(window.gtk_window(), "显示侧栏");
            expect!(session, stacked, "进了侧栏设置之后,上面两层的条目应还显示着");
            expect!(session, click_menu_item(window.gtk_window(), "工作区"), "点不到「工作区」");
            step(session, 500, move |session| sidebar_workspace_chosen(session, context.clone()));
        });
    });
}

/// 2. 选了「工作区」:侧栏显示工作区那一页;之后大纲刷新了,还停在那儿。
///
/// 大纲刷新不该动侧栏停在哪一页(与 macOS 的 outlineChanged 相同):侧栏的页由用户决定。
/// 原先每次大纲刷新都无条件跳到大纲页,选了「工作区」之后一改文档就被拽回去。
///
/// 触发刷新要走一条内核确实会发 outlineChanged 的路:切换一次模式(源码模式开、再关)。
/// 在折叠的光标上「加粗」不改文档、不发这条消息,拿它当触发是空转的。
fn sidebar_workspace_chosen(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 视图菜单:侧栏设置");
    let window = context.window.clone();
    // 没有工作区时「工作区」是空态页。
    expect!(session, sidebar_shows_empty_state(&window), "选了「工作区」之后侧栏应显示工作区那一页(没有工作区时是空态页)");
    // 点条目之后菜单自己收起了;等一等再发命令。
    step(session, 700, move |session| {
        activate_command(&window, "sourceMode");
        step(session, 900, move |session| {
            activate_command(&window, "sourceMode");
            // 内核发 outlineChanged 有 250ms 的防抖,再留出消息往返的时间。
            step(session, 1500, move |session| {
                let rows = outline_rows(&window);
                println!("[probe] 切换模式之后:大纲 {} 条,侧栏显示空态页 = {}", rows.map(|count| count.to_string()).unwrap_or_else(|| "?".into()), sidebar_shows_empty_state(&window));
                // 前提要自己成立:大纲确实有内容(文档带一个标题),刷新才真的发生过。
                expect!(session, rows.is_some_and(|count| count > 0), "切换模式之后大纲应有条目:{rows:?}");
                expect!(session, sidebar_shows_empty_state(&window), "大纲刷新之后侧栏应仍停在工作区那一页");
                open_view_menu(session, window.clone(), move |session| {
                    expect!(session, click_menu_item(window.gtk_window(), "侧栏设置"), "点不到「侧栏设置」");
                    step(session, 400, move |session| {
                        let workspace = look(&window, "工作区");
                        let outline = look(&window, "大纲");
                        println!("[probe] 大纲刷新之后:工作区 {workspace:?} 大纲 {outline:?}");
                        expect!(session, workspace.is_some_and(|look| look.checked), "大纲刷新之后「工作区」应仍打勾:{workspace:?}");
                        expect!(session, outline.is_some_and(|look| !look.checked), "大纲刷新之后「大纲」不该打勾:{outline:?}");
                        // 选回大纲:侧栏跟着切回去。
                        expect!(session, click_menu_item(window.gtk_window(), "大纲"), "点不到「大纲」");
                        step(session, 500, move |session| {
                            expect!(session, !sidebar_shows_empty_state(&window), "选了「大纲」之后侧栏不该再显示空态页");
                            open_view_menu(session, window.clone(), move |session| {
                                let outline = look(&window, "大纲");
                                expect!(session, outline.is_some_and(|look| look.checked), "选了「大纲」之后「大纲」应打勾:{outline:?}");
                                close_menu(session, window.clone(), context.webview.clone(), move |session| sidebar_collapsed(session, context.clone()));
                            });
                        });
                    });
                });
            });
        });
    });
}

/// 2b. 侧栏收着的时候点「侧栏设置 › 工作区」:侧栏先展开,再切到工作区那一页。
///    只切页不展开的话,点了没反应——侧栏看不见,勾选却变了。
fn sidebar_collapsed(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 视图菜单:侧栏收着的时候切页");
    let window = context.window.clone();
    expect!(session, sidebar_is_open(&window) == Some(true), "收起之前侧栏应是展开的:{:?}", sidebar_is_open(&window));
    // 用菜单上的「显示侧栏」收起侧栏(与用户同一条路)。
    open_view_menu(session, window.clone(), move |session| {
        let sidebar = look(&window, "显示侧栏");
        expect!(session, sidebar.is_some_and(|look| look.sensitive && look.checked), "侧栏展开时「显示侧栏」应可点、打勾:{sidebar:?}");
        expect!(session, click_menu_item(window.gtk_window(), "显示侧栏"), "点不到「显示侧栏」");
        // 展开与收起是 180ms 的动画。
        step(session, 900, move |session| {
            expect!(session, sidebar_is_open(&window) == Some(false), "点了「显示侧栏」之后侧栏应收起:{:?}", sidebar_is_open(&window));
            open_view_menu(session, window.clone(), move |session| {
                let sidebar = look(&window, "显示侧栏");
                expect!(session, sidebar.is_some_and(|look| !look.checked), "侧栏收起时「显示侧栏」不该打勾:{sidebar:?}");
                expect!(session, click_menu_item(window.gtk_window(), "侧栏设置"), "点不到「侧栏设置」");
                step(session, 400, move |session| {
                    expect!(session, click_menu_item(window.gtk_window(), "工作区"), "点不到「工作区」");
                    step(session, 1200, move |session| {
                        expect!(session, sidebar_is_open(&window) == Some(true), "侧栏收着时点「侧栏设置 › 工作区」应把侧栏展开:{:?}", sidebar_is_open(&window));
                        expect!(session, sidebar_shows_empty_state(&window), "展开之后应停在工作区那一页(没有工作区时是空态页)");
                        open_view_menu(session, window.clone(), move |session| {
                            let sidebar = look(&window, "显示侧栏");
                            let workspace = look(&window, "工作区");
                            expect!(session, sidebar.is_some_and(|look| look.checked), "展开之后「显示侧栏」应打勾:{sidebar:?}");
                            expect!(session, workspace.is_some_and(|look| look.checked), "展开之后「工作区」应打勾:{workspace:?}");
                            println!("[probe] 侧栏收着时点「侧栏设置」:先展开,再切页");
                            close_menu(session, window.clone(), context.webview.clone(), move |session| zoom_options(session, context.clone()));
                        });
                    });
                });
            });
        });
    });
}

/// 3. 设置缩放:打勾的是活动标签此刻的缩放;选 150% 之后状态栏报 150%,勾选跟着走。
fn zoom_options(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 视图菜单:设置缩放");
    let window = context.window.clone();
    open_view_menu(session, context.window.clone(), move |session| {
        expect!(session, click_menu_item(window.gtk_window(), "设置缩放"), "点不到「设置缩放」");
        step(session, 400, move |session| {
            let at_100 = look(&window, "100%");
            let at_150 = look(&window, "150%");
            println!("[probe] 设置缩放子菜单(此刻 100%):100% {at_100:?} 150% {at_150:?}");
            expect!(session, at_100.is_some_and(|look| look.sensitive && look.checked), "缩放为 100% 时「100%」应打勾:{at_100:?}");
            expect!(session, at_150.is_some_and(|look| look.sensitive && !look.checked), "缩放为 100% 时「150%」不该打勾:{at_150:?}");
            // 九档都在。
            for percent in ["50%", "75%", "90%", "110%", "125%", "175%", "200%"] {
                expect!(session, look(&window, percent).is_some(), "设置缩放里应有「{percent}」");
            }
            expect!(session, zoom_label(&window).as_deref() == Some("100%"), "状态栏此刻应报 100%:{:?}", zoom_label(&window));
            expect!(session, click_menu_item(window.gtk_window(), "150%"), "点不到「150%」");
            step(session, 500, move |session| {
                expect!(session, zoom_label(&window).as_deref() == Some("150%"), "选了 150% 之后状态栏应报 150%:{:?}", zoom_label(&window));
                open_view_menu(session, window.clone(), move |session| {
                    expect!(session, click_menu_item(window.gtk_window(), "设置缩放"), "点不到「设置缩放」");
                    step(session, 400, move |session| {
                        let at_100 = look(&window, "100%");
                        let at_150 = look(&window, "150%");
                        println!("[probe] 设置缩放子菜单(此刻 150%):100% {at_100:?} 150% {at_150:?}");
                        expect!(session, at_150.is_some_and(|look| look.sensitive && look.checked), "缩放为 150% 时「150%」应打勾:{at_150:?}");
                        expect!(session, at_100.is_some_and(|look| look.sensitive && !look.checked), "缩放为 150% 时「100%」不该打勾:{at_100:?}");
                        close_menu(session, window.clone(), context.webview.clone(), move |session| fullscreen(session, context.clone()));
                    });
                });
            });
        });
    });
}

/// 4. 全屏幕模式:进出全屏,勾选跟着窗口的现状走。
///
/// 全屏要窗口管理器配合(GTK 发 _NET_WM_STATE_FULLSCREEN 的请求,由它改窗口状态)。探针的
/// Xvfb 上没有窗口管理器,请求发出去没人应答,窗口不会真的全屏——裸的 AdwApplicationWindow
/// 在同一台 Xvfb 上也是这样。所以这里分两种情形:窗口真的全屏了,就核对「进全屏打勾、
/// 退出取消勾选」的完整效果;没全屏,只核对勾选与窗口的现状一致(不勾),完整效果留给真机验收
/// (README 的验收清单)。点了两下之后窗口回到原样,不会把全屏留给后面的步骤。
fn fullscreen(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 视图菜单:全屏幕模式");
    let window = context.window.clone();
    let was_fullscreen = window.gtk_window().is_fullscreen();
    open_view_menu(session, context.window.clone(), move |session| {
        let before = look(&window, "全屏幕模式");
        println!("[probe] 全屏之前:全屏幕模式 {before:?},窗口此刻全屏 = {was_fullscreen}");
        expect!(session, !was_fullscreen, "场景开始时窗口不该是全屏");
        expect!(session, before.is_some_and(|look| look.sensitive && !look.checked), "没全屏时「全屏幕模式」应可点、不打勾:{before:?}");
        expect!(session, click_menu_item(window.gtk_window(), "全屏幕模式"), "点不到「全屏幕模式」");
        step(session, 1200, move |session| {
            let now_fullscreen = window.gtk_window().is_fullscreen();
            println!("[probe] 点了一次之后:窗口此刻全屏 = {now_fullscreen}");
            open_view_menu(session, window.clone(), move |session| {
                let after = look(&window, "全屏幕模式");
                println!("[probe] 点了一次之后:全屏幕模式 {after:?}");
                expect!(session, after.is_some_and(|look| look.checked == now_fullscreen), "「全屏幕模式」的勾选应与窗口此刻是不是全屏一致(全屏 = {now_fullscreen}):{after:?}");
                if !now_fullscreen {
                    println!("[probe] 这台 Xvfb 上没有窗口管理器,窗口没有真的全屏;进出全屏的效果留给真机验收");
                }
                expect!(session, click_menu_item(window.gtk_window(), "全屏幕模式"), "点不到「全屏幕模式」");
                step(session, 1200, move |session| {
                    let still = window.gtk_window().is_fullscreen();
                    println!("[probe] 又点了一次之后:窗口此刻全屏 = {still}");
                    expect!(session, !still, "再点一次「全屏幕模式」应退出全屏");
                    open_view_menu(session, window.clone(), move |session| {
                        let back = look(&window, "全屏幕模式");
                        println!("[probe] 点了两次之后:全屏幕模式 {back:?}");
                        expect!(session, back.is_some_and(|look| !look.checked), "没全屏的时候「全屏幕模式」不该打勾:{back:?}");
                        if now_fullscreen {
                            println!("[probe] 全屏幕模式:进全屏打勾,退出取消勾选");
                        }
                        println!("[probe] 视图菜单的结构、侧栏设置、设置缩放与全屏幕模式都按现状行事");
                        session.finish(Ok(()));
                    });
                });
            });
        });
    });
}
