// 场景 theme_settings:主题设置窗口(对齐 macOS 的 ThemeSettingsWindowController)。
//   两个分页;点选颜色主题立刻应用并取消跟随系统;跟随系统时默认浅色 / 深色主题可选、
//   手动主题不可选;排版样式点选立刻应用到编辑器;完成后窗口关闭。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{activate_command, find_active_editor, find_all_matching, find_button, find_of_type, js, step};
use super::{Scratch, Session};

macro_rules! expect {
    ($session:expr, $condition:expr, $($arg:tt)+) => {
        if !($condition) {
            $session.fail(format!($($arg)+));
            return;
        }
    };
}

const DOCUMENT: &str = "# 主题\n\n正文。\n";

/// 编辑器文档的配色与字体。
const STYLE_STATE: &str = "(() => {
  const document_ = document.querySelector('.markleaf-document');
  if (!document_) return null;
  const computed = getComputedStyle(document_);
  return { background: computed.backgroundColor, font: computed.fontFamily };
})()";

struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    settings: Rc<RefCell<AppSettings>>,
}

fn tr(lang: &str, key: &str) -> String {
    markleaf::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

fn theme_window() -> Option<adw::Window> {
    gtk::Window::list_toplevels().into_iter().find_map(|widget| {
        widget
            .downcast::<adw::Window>()
            .ok()
            .filter(|window| window.title().as_deref() == Some("主题设置"))
    })
}

fn find_row(root: &impl IsA<gtk::Widget>, title: &str) -> Option<adw::ActionRow> {
    find_all_matching(root, &|widget| {
        widget
            .downcast_ref::<adw::ActionRow>()
            .is_some_and(|row| row.title() == title)
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<adw::ActionRow>().ok())
}

fn find_switch(root: &impl IsA<gtk::Widget>, title: &str) -> Option<adw::SwitchRow> {
    find_all_matching(root, &|widget| {
        widget
            .downcast_ref::<adw::SwitchRow>()
            .is_some_and(|row| row.title() == title)
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<adw::SwitchRow>().ok())
}

fn find_combo(root: &impl IsA<gtk::Widget>, title: &str) -> Option<adw::ComboRow> {
    find_all_matching(root, &|widget| {
        widget
            .downcast_ref::<adw::ComboRow>()
            .is_some_and(|row| row.title() == title)
    })
    .into_iter()
    .find_map(|widget| widget.downcast::<adw::ComboRow>().ok())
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

/// 读一次编辑器里的配色与字体,交给 `next`。
fn read_style(
    session: &Rc<Session>,
    context: Rc<Context>,
    next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static,
) {
    let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    js(session, webview, STYLE_STATE, next);
}

/// 等文档背景色包含 `rgb`(每 150ms 一次)。
fn wait_background(
    session: &Rc<Session>,
    context: Rc<Context>,
    rgb: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("文档背景色没有变成 {rgb}"));
        return;
    }
    let context_for_check = context.clone();
    read_style(session, context.clone(), move |session, state| {
        let background = state.get("background").and_then(|value| value.as_str()).unwrap_or_default().to_string();
        if background.contains(rgb) { next(session, context_for_check); } else {
            let context = context_for_check;
            step(session, 150, move |session| wait_background(session, context, rgb, attempts - 1, next));
        }
    });
}

/// 1. 打开窗口,检查两页与默认页。
fn open_scene(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 主题设置:打开窗口");
    activate_command(&context.window, "showThemeSettings");
    let ready = context.clone();
    wait_for(
        session,
        "主题设置窗口",
        40,
        move || theme_window().is_some(),
        move |session| {
            let context = ready;
            step(session, 200, move |session| {
                let Some(window) = theme_window() else {
                    session.fail("找不到主题设置窗口");
                    return;
                };
                let Some(stack) = find_of_type(&window, adw::ViewStack::static_type())
                    .and_then(|widget| widget.downcast::<adw::ViewStack>().ok())
                else {
                    session.fail("主题设置窗口里没有分页");
                    return;
                };
                let pages = stack.pages().n_items();
                expect!(session, pages == 2, "应有颜色主题与排版样式两页,实际 {pages}");
                expect!(session, stack.visible_child_name().as_deref() == Some("colors"), "默认应停在颜色主题页");
                // 两个默认主题下拉与跟随开关都在颜色页。
                for title in ["与操作系统同步", "默认浅色主题", "默认深色主题"] {
                    let found = find_switch(&window, title).is_some() || find_combo(&window, title).is_some();
                    expect!(session, found, "颜色页缺少「{title}」");
                }
                for title in ["添加主题…", "打开主题文件夹…"] {
                    expect!(session, find_row(&window, &tr("zh-Hans", title)).is_some(), "颜色页缺少「{title}」");
                }
                let cyan = find_row(&window, "莫兰迪青").unwrap();
                let contrast = find_row(&window, "浅色高对比").unwrap();
                cyan.emit_activate();
                step(session, 200, move |session| {
                    let shell = window.style_context();
                    expect!(session, shell.lookup_color("sidebar_bg_color").unwrap().to_string() == "rgb(239,243,241)", "莫兰迪青侧栏颜色未同步");
                    let before = contrast.compute_bounds(&window).unwrap();
                    contrast.emit_activate();
                    step(session, 200, move |session| {
                        expect!(session, shell.lookup_color("sidebar_bg_color").unwrap().to_string() == "rgb(251,251,251)", "浅色高对比侧栏颜色未同步");
                        let after = contrast.compute_bounds(&window).unwrap();
                        println!("[probe] 浅色高对比 {before:?} -> {after:?}");
                        expect!(session, before == after && after.width() > 0.0, "切换主题后卡片位置或大小改变");
                        apply_theme(session, context, window);
                    });
                });
            });
        },
    );
}

/// 2. 点选深色主题:立刻应用,跟随系统关掉。
fn apply_theme(session: &Rc<Session>, context: Rc<Context>, window: adw::Window) {
    println!("[probe] 主题设置:应用颜色主题");
    let Some(row) = find_row(&window, &tr("zh-Hans", "旧版深色")) else {
        session.fail("找不到「旧版深色」");
        return;
    };
    row.emit_activate();
    let display = gtk::gdk::Display::default().unwrap();
    expect!(session, adw::StyleManager::for_display(&display).is_dark(), "外壳未切换深色模式");
    for widget in [window.upcast_ref::<gtk::Widget>(), context.window.gtk_window().upcast_ref()] {
        let bg = widget.style_context().lookup_color("window_bg_color").unwrap();
        println!("[probe] GTK window background {bg}");
        expect!(session, bg.to_string() == "rgb(34,34,34)", "外壳未应用旧版深色背景");
    }
    expect!(
        session,
        context.settings.borrow().color_theme == "colors-dark" && !context.settings.borrow().follow_system_theme,
        "点选主题后应是 colors-dark 且不再跟随系统"
    );
    let Some(light) = find_combo(&window, &tr("zh-Hans", "默认浅色主题")) else {
        session.fail("找不到「默认浅色主题」");
        return;
    };
    expect!(session, !light.is_sensitive(), "手动选主题后默认浅色主题应置灰");
    wait_background(session, context.clone(), "rgb(30, 30, 30)", 60, move |session, context| {
        follow_system(session, context);
    });
}

/// 3. 打开跟随系统:默认主题可选,手动主题置灰。
fn follow_system(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 主题设置:跟随系统");
    let Some(window) = theme_window() else {
        session.fail("找不到主题设置窗口");
        return;
    };
    let Some(follow) = find_switch(&window, &tr("zh-Hans", "与操作系统同步")) else {
        session.fail("找不到「与操作系统同步」");
        return;
    };
    follow.set_active(true);
    expect!(session, context.settings.borrow().follow_system_theme, "打开跟随之后设置应是跟随系统");
    let Some(light) = find_combo(&window, &tr("zh-Hans", "默认浅色主题")) else {
        session.fail("找不到「默认浅色主题」");
        return;
    };
    let Some(dark) = find_combo(&window, &tr("zh-Hans", "默认深色主题")) else {
        session.fail("找不到「默认深色主题」");
        return;
    };
    expect!(session, light.is_sensitive() && dark.is_sensitive(), "跟随系统时两个默认主题应可选");
    let Some(row) = find_row(&window, &tr("zh-Hans", "旧版深色")) else {
        session.fail("找不到「旧版深色」");
        return;
    };
    expect!(session, !row.is_sensitive(), "跟随系统时手动主题应置灰");
    let is_dark = adw::StyleManager::default().is_dark();
    let combo = if is_dark { &dark } else { &light };
    let next = if combo.selected() == 0 { 1 } else { 0 };
    let expected = markleaf::export::styles::global().color_themes.iter()
        .filter(|theme| theme.is_dark == is_dark)
        .nth(next as usize).expect("至少两项同模式配色").clone();
    combo.set_selected(next);
    let selected = find_row(&window, &tr("zh-Hans", &expected.display_name)).unwrap();
    expect!(session, !find_all_matching(&selected, &|widget| {
        widget.downcast_ref::<gtk::Image>().is_some_and(|image| {
            image.icon_name().as_deref() == Some("object-select-symbolic") && image.is_visible() && image.opacity() > 0.0
        })
    }).is_empty(), "修改默认主题后未更新勾选");
    let follow = find_switch(&window, &tr("zh-Hans", "与操作系统同步")).unwrap();
    follow.set_active(false);
    expect!(session, context.settings.borrow().color_theme == expected.id, "解除同步后应保留当前配色");
    styles_page(session, context, window);
}

/// 4. 排版样式页:点选「杂志」应用到编辑器。
fn styles_page(session: &Rc<Session>, context: Rc<Context>, window: adw::Window) {
    println!("[probe] 主题设置:排版样式");
    let Some(stack) = find_of_type(&window, adw::ViewStack::static_type())
        .and_then(|widget| widget.downcast::<adw::ViewStack>().ok())
    else {
        session.fail("主题设置窗口里没有分页");
        return;
    };
    stack.set_visible_child_name("styles");
    // Xvfb may not deliver a frame after switching pages. Measure the page at the actual viewport size.
    stack.visible_child().unwrap().allocate(stack.width(), stack.height(), -1, None);
    step(session, 350, move |session| {
        let samples = find_all_matching(&stack, &|widget| {
            widget.downcast_ref::<gtk::Label>().is_some_and(|label| label.text().starts_with("山川与湖泊"))
        });
        expect!(session, samples.len() >= 2, "排版预览不足两项");
        let mut starts = Vec::new();
        for sample in samples {
            let bounds = sample.compute_bounds(&window).unwrap();
            let preview_has_width = bounds.width() > 0.0;
            expect!(session, preview_has_width, "排版预览未布局");
            starts.push(bounds.x());
        }
        println!("[probe] 排版预览起点 {starts:?}");
        expect!(session, starts.iter().all(|x| *x == starts[0]), "排版预览未对齐");
        apply_magazine(session, context, window);
    });
}

fn apply_magazine(session: &Rc<Session>, context: Rc<Context>, window: adw::Window) {
    let Some(row) = find_all_matching(&window, &|widget| {
        widget.downcast_ref::<gtk::Label>().is_some_and(|label| label.text() == "杂志")
    }).into_iter().find_map(|widget| widget.ancestor(gtk::ListBoxRow::static_type()))
        .and_downcast::<gtk::ListBoxRow>() else {
        session.fail("找不到「杂志」");
        return;
    };
    row.emit_activate();
    expect!(session, context.settings.borrow().markdown_style == "magazine", "点选样式后应是 magazine");
    let context_for_check = context.clone();
    wait_font(session, context.clone(), "Georgia", 60, move |session, _context| {
        close_window(session, context_for_check, window);
    });
}

/// 等文档字体包含 `family`。
fn wait_font(
    session: &Rc<Session>,
    context: Rc<Context>,
    family: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("文档字体没有变成 {family}"));
        return;
    }
    let context_for_check = context.clone();
    read_style(session, context.clone(), move |session, state| {
        let font = state.get("font").and_then(|value| value.as_str()).unwrap_or_default().to_string();
        if font.contains(family) { next(session, context_for_check); } else {
            let context = context_for_check;
            step(session, 150, move |session| wait_font(session, context, family, attempts - 1, next));
        }
    });
}

/// 5. 完成:窗口关闭。
fn close_window(session: &Rc<Session>, _context: Rc<Context>, window: adw::Window) {
    println!("[probe] 主题设置:关闭");
    let Some(done) = find_button(&window, &tr("zh-Hans", "完成")) else {
        session.fail("找不到「完成」");
        return;
    };
    done.emit_clicked();
    wait_for(
        session,
        "主题设置窗口关闭",
        40,
        || theme_window().is_none(),
        move |session| {
            println!("[probe] 主题设置:全部通过");
            session.finish(Ok(()));
        },
    );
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
    js(session, webview, "document.querySelector('.ProseMirror')?.textContent ?? ''", move |session, text| {
        if text.as_str().is_some_and(|text| text.contains("主题")) {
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
    let scratch = Scratch::new("theme-settings");
    let document = scratch.path().join("theme.md");
    if let Err(error) = std::fs::write(&document, DOCUMENT) {
        session.fail(format!("写测试文档失败:{error}"));
        return;
    }

    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.theme-settings")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    let settings = Rc::new(RefCell::new(AppSettings {
        display_language: "zh-Hans".into(),
        follow_system_theme: false,
        color_theme: "colors-apple-blue".into(),
        markdown_style: "serif".into(),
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
