// 通过主菜单动作打开内置文档,检查实际 WebView 与练习副本。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;
use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{activate_command, find_active_editor, find_all_of_type, js, step, tab_count, wait_status};
use super::Session;

pub fn run(session: &Rc<Session>) {
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.help-documents")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败: {error}"));
        return;
    }
    let root = markleaf::app::editor_resources_root();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    let context = build_context(&root);
    let settings = Rc::new(RefCell::new(AppSettings {
        display_language: "zh-Hans".into(),
        ..AppSettings::default()
    }));
    let windows = Rc::new(RefCell::new(Vec::new()));
    let window = AppWindow::new(&app, &context, settings, windows.clone());
    windows.borrow_mut().push(window.clone());
    window.present();
    let Some(menu) = find_all_of_type(window.gtk_window(), gtk::MenuButton::static_type())
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::MenuButton>().ok())
        .find(|button| button.icon_name().as_deref() == Some("open-menu-symbolic"))
    else {
        session.fail("找不到主菜单");
        return;
    };
    menu.popup();
    for command in [
        "openWelcome", "openChangelog", "openSampleMarkdownBasics", "openSampleTypography",
        "showShortcuts", "learnMarkdown", "openHelp",
    ] {
        let action = window.gtk_window().lookup_action(&format!("menu-{command}"));
        expect!(session, action.is_some_and(|action| action.is_enabled()), "空窗口中的 {command} 不可用");
    }
    menu.popdown();
    let welcome_action = window.gtk_window().lookup_action("menu-openWelcome").expect("菜单动作");
    welcome_action.activate(None);
    let welcome = windows.borrow().last().cloned().expect("welcome window");
    expect!(session, windows.borrow().len() == 2 && tab_count(&window) == 0, "欢迎页必须单独打开");
    welcome_action.activate(None);
    expect!(session, windows.borrow().len() == 2 && tab_count(&welcome) == 1, "欢迎页重复打开");
    check_document(session, welcome, "欢迎使用 MarkLeaf", false, move |session, _| {
        activate_command(&window, "openChangelog");
        check_document(session, window, "MarkLeaf Linux 更新内容", false, |session, window| {
            activate_command(&window, "openSampleMarkdownBasics");
            check_document(session, window, "Markdown 基础示例", true, check_sample_copy);
        });
    });
}

fn check_document(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    heading: &'static str,
    editable: bool,
    next: impl FnOnce(&Rc<Session>, Rc<AppWindow>) + 'static,
) {
    wait_status(session, window.clone(), "已加载", 50, move |session| {
        let Some(view) = find_active_editor(window.gtk_window()) else {
            session.fail("找不到已加载的编辑器");
            return;
        };
        js(session, Rc::new(view), r#"(() => {
            const root = document.querySelector('.ProseMirror');
            return { heading: root?.querySelector('h1')?.textContent, editable: root?.isContentEditable };
        })()"#, move |session, state| {
            expect!(session, state["heading"].as_str() == Some(heading), "预期打开 {heading}，实际 {state}");
            expect!(session, state["editable"].as_bool() == Some(editable), "文档编辑权限不符: {state}");
            next(session, window);
        });
    });
}

fn check_sample_copy(session: &Rc<Session>, window: Rc<AppWindow>) {
    let marker = "Linux 示例练习";
    let source = markleaf::app::editor_resources_root().with_file_name("help").join("samples/markdown-basics.md");
    let path = markleaf::app::storage_dirs().1.join("help-documents/samples/markdown-basics.md");
    let Ok(original) = std::fs::read(&source) else {
        session.fail("无法读取内置示例");
        return;
    };
    expect!(session, std::fs::read(&path).is_ok_and(|bytes| bytes == original), "示例副本初次打开时必须与内置内容相同");
    let view = Rc::new(find_active_editor(window.gtk_window()).expect("sample editor"));
    js(session, view, "document.querySelector('.ProseMirror').editor.commands.insertContent('Linux 示例练习')", move |session, result| {
        expect!(session, result == true, "示例必须能直接编辑");
        step(session, 150, move |session| {
            let tabs = tab_count(&window);
            activate_command(&window, "openSampleMarkdownBasics");
            expect!(session, tab_count(&window) == tabs, "再次打开示例时必须复用原标签");
            activate_command(&window, "save");
            wait_status(session, window, "已保存", 50, move |session| {
                expect!(session, std::fs::read_to_string(&path).is_ok_and(|text| text.contains(marker)), "练习内容没有写入副本");
                expect!(session, std::fs::read(&source).is_ok_and(|bytes| bytes == original), "练习修改污染了内置示例");
                session.finish(Ok(()));
            });
        });
    });
}
