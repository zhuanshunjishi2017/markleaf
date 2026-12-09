// 场景 menu_state:主菜单条目此刻可不可点、勾不勾选(对齐 macOS MenuRouter.validateMenuItem)。
// 菜单每次弹出时按现状重建,可点落在动作的 enabled 上,勾选落在有状态动作的状态上。
//   有文档、有选区:拷贝、剪切可点;加粗没有勾选;
//   有文档、没有选区:拷贝、剪切置灰,粘贴看剪贴板;
//   加粗之后「加粗」打勾;再点一次取消勾选;
//   关闭全部标签(空窗口):保存、另存为、导出、加粗置灰,新建、打开、偏好设置可点。
//   条目旁的快捷键提示:条目改指各自的动作之后,提示要写在条目上才不会丢;保存、打开、查找
//   这些专用动作的条目同理(它们的按键登记在 win.command::<id> 上)。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    activate_command, click_menu_item, clipboard_mime_types, find_editor, find_menu_item, focus_editor, js, select, set_clipboard_content, set_clipboard_text,
    step, wait_focus_on, wait_status,
};
use super::{Scratch, Session};

const MARKDOWN: &str = "第一段正文,后面是[链接文字](https://example.com/a)。\n\n第二段正文。\n";

/// 编辑器里选中的文字与加粗的文字。
const STATE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor) return { loaded: false };
  const selection = window.getSelection();
  return {
    loaded: true,
    text: editor.textContent,
    selected: selection ? selection.toString() : '',
    bold: [...editor.querySelectorAll('strong, b')].map((node) => node.textContent),
  };
})()"#;

/// 页面里此刻选中的文字。
const SELECTED: &str = "window.getSelection().toString()";

struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    webview: Rc<webkit::WebView>,
}

/// 一个菜单条目此刻的样子:能不能点、有没有打勾。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    sensitive: bool,
    checked: bool,
}

fn look(root: &adw::ApplicationWindow, text: &str) -> Option<Look> {
    let item = find_menu_item(root, text)?;
    Some(Look {
        sensitive: item.property::<bool>("sensitive"),
        checked: item.property::<bool>("active"),
    })
}

macro_rules! expect {
    ($session:expr, $condition:expr, $($arg:tt)+) => {
        if !($condition) {
            $session.fail(format!($($arg)+));
            return;
        }
    };
}

/// 菜单条目旁的快捷键提示应与 `expected` 一致。
///
/// 提示写在条目自己的 accel 属性上(条目指向各自的 `win.menu-<id>` 动作或 `win.save` 这类专用动作,
/// 那里都不挂加速键),GTK 把它交给条目控件的 accel 属性。条目控件没有这个属性时(个别的 GTK 版本)
/// 不置可否:这里要看的是「宿主把提示写到条目上了,GTK 交给了条目控件」,不是 GTK 画不画它。
fn shown_shortcut(session: &Rc<Session>, root: &adw::ApplicationWindow, text: &str, expected: &str) {
    let Some(item) = find_menu_item(root, text) else {
        session.fail(format!("菜单里没有「{text}」"));
        return;
    };
    if item.find_property("accel").is_none() {
        return;
    }
    let shown = item.property::<Option<String>>("accel");
    expect!(session, shown.as_deref() == Some(expected), "「{text}」旁的快捷键提示应是 {expected}:{shown:?}");
}

/// 标题栏的主菜单按钮(图标是 open-menu-symbolic 的那个)。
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

/// 打开标题栏的主菜单,稍等后交给 `next`。菜单每次弹出都重建模型,所以打开之后才是现状。
fn open_menu(session: &Rc<Session>, window: Rc<AppWindow>, next: impl FnOnce(&Rc<Session>) + 'static) {
    let Some(button) = menu_button(session, &window) else { return };
    button.popup();
    step(session, 500, next);
}

/// 收起主菜单,等界面安定下来再继续。
///
/// 菜单的选区看护在关闭之后恢复选区(native-shim.js 的 restoreGuardedSelection),并在编辑器
/// 下一次拿到焦点后的 50 / 200 / 600ms 盯着它:没有新的手势(鼠标、键盘)就把它写回去
/// (keepSelectionAfterRefocus)。真实用户随手一点就作罢;探针摆选区用的不是手势,所以要
/// 先让编辑器拿一次焦点、等这三下都过去,之后再摆的选区才不会被写回成菜单打开前的样子。
fn close_menu(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>, next: impl FnOnce(&Rc<Session>) + 'static) {
    let Some(button) = menu_button(session, &window) else { return };
    if let Some(popover) = button.popover() {
        popover.popdown();
    }
    wait_focus_on(session, window.clone(), webview.clone(), "主菜单收起后", 30, move |session| {
        // focus_editor 等焦点真正落到编辑器上(450ms);再留一段让最后一写(600ms)过去。
        focus_editor(session, webview, move |session| step(session, 600, next));
    });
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
    let scratch = Scratch::new("menu-state");
    let document = scratch.path().join("notes").join("doc.md");
    if let Err(error) = std::fs::create_dir_all(document.parent().expect("文档有目录")).and_then(|()| std::fs::write(&document, MARKDOWN.as_bytes())) {
        session.fail(format!("写测试文档失败:{error}"));
        return;
    }

    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.menu-state")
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
    window.open_document_in_tab(&document);
    window.present();
    windows.borrow_mut().push(window.clone());
    std::mem::forget(windows);

    step(session, 1500, move |session| {
        let Some(webview) = find_editor(window.gtk_window()).map(Rc::new) else {
            session.fail("窗口里找不到编辑器 WebView");
            return;
        };
        let context = Rc::new(Context { _scratch: scratch, window: window.clone(), webview });
        wait_loaded(session, context, 60, with_selection);
    });
}

/// 等编辑器载入文档再继续。
fn wait_loaded(session: &Rc<Session>, context: Rc<Context>, attempts: u32, next: fn(&Rc<Session>, Rc<Context>)) {
    if attempts == 0 {
        session.fail("编辑器没有在限定时间内载入文档");
        return;
    }
    read_state(session, context.clone(), move |session, state| {
        if state["text"].as_str().is_some_and(|text| text.contains("第二段正文。")) {
            next(session, context);
        } else {
            step(session, 150, move |session| wait_loaded(session, context, attempts - 1, next));
        }
    });
}

fn read_state(session: &Rc<Session>, context: Rc<Context>, next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static) {
    js(session, context.webview.clone(), STATE, next);
}

/// 1. 有选区(文档刚打开,还没编辑过):拷贝、剪切可点;粘贴与撤销置灰。
fn with_selection(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 主菜单状态:有选区");
    select(session, context.webview.clone(), "第二段正文", 0, 4, move |session| {
        let window = context.window.clone();
        open_menu(session, context.window.clone(), move |session| {
            expect!(session, click_menu_item(window.gtk_window(), "编辑"), "主菜单里没有「编辑」");
            step(session, 400, move |session| {
                let cut = look(window.gtk_window(), "剪切");
                let copy = look(window.gtk_window(), "拷贝");
                let paste = look(window.gtk_window(), "粘贴");
                let undo = look(window.gtk_window(), "撤销");
                let redo = look(window.gtk_window(), "重做");
                println!("[probe] 有选区时:剪切 {cut:?} 拷贝 {copy:?} 粘贴 {paste:?} 撤销 {undo:?} 重做 {redo:?}");
                expect!(session, cut.is_some_and(|look| look.sensitive), "有选区时「剪切」应可点:{cut:?}");
                expect!(session, copy.is_some_and(|look| look.sensitive), "有选区时「拷贝」应可点:{copy:?}");
                // 剪贴板是空的;文档还没编辑过,没有可撤销的操作。
                expect!(session, paste.is_some_and(|look| !look.sensitive), "剪贴板为空时「粘贴」应置灰:{paste:?}");
                expect!(session, undo.is_some_and(|look| !look.sensitive), "还没编辑过时「撤销」应置灰:{undo:?}");
                expect!(session, redo.is_some_and(|look| !look.sensitive), "「重做」应置灰:{redo:?}");
                shown_shortcut(session, window.gtk_window(), "拷贝", "<Control>c");
                shown_shortcut(session, window.gtk_window(), "撤销", "<Control>z");
                shown_shortcut(session, window.gtk_window(), "查找与替换", "<Control>f");
                close_menu(session, window.clone(), context.webview.clone(), move |session| without_selection(session, context.clone()));
            });
        });
    });
}

/// 2. 没有选区、剪贴板是空的:拷贝、剪切、粘贴置灰。
///
/// 两个前提都要自己建立并核对:选中文字之后 X11 的剪贴板里可能留着东西(所以显式清空),
/// 光标挪走之后页面里的选区要确实没了(所以先读一次),不然菜单如实反映的就是另一个状态。
fn without_selection(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 主菜单状态:没有选区,剪贴板是空的");
    set_clipboard_content(None);
    // 光标放到第一段里(起止相同就是折叠选区),走与摆选区同一条经过验证的路,等内核跟上。
    select(session, context.webview.clone(), "第一段正文", 2, 2, move |session| {
        js(session, context.webview.clone(), SELECTED, move |session, selected| {
            expect!(session, selected.as_str() == Some(""), "光标挪走之后页面里不应再有选区:{selected:?}");
            let formats = clipboard_mime_types();
            expect!(session, formats.is_empty(), "剪贴板应已清空,它声明的格式:{formats:?}");
            let window = context.window.clone();
            open_menu(session, context.window.clone(), move |session| {
                expect!(session, click_menu_item(window.gtk_window(), "编辑"), "主菜单里没有「编辑」");
                step(session, 400, move |session| {
                    let copy = look(window.gtk_window(), "拷贝");
                    let cut = look(window.gtk_window(), "剪切");
                    let paste = look(window.gtk_window(), "粘贴");
                    let undo = look(window.gtk_window(), "撤销");
                    let redo = look(window.gtk_window(), "重做");
                    println!("[probe] 没有选区、剪贴板是空的:拷贝 {copy:?} 剪切 {cut:?} 粘贴 {paste:?} 撤销 {undo:?} 重做 {redo:?}");
                    expect!(session, copy.is_some_and(|look| !look.sensitive), "没有选区时「拷贝」应置灰:{copy:?}");
                    expect!(session, cut.is_some_and(|look| !look.sensitive), "没有选区时「剪切」应置灰:{cut:?}");
                    expect!(session, paste.is_some_and(|look| !look.sensitive), "剪贴板为空时「粘贴」应置灰:{paste:?}");
                    // 还没编辑过:没有可撤销的操作。
                    expect!(session, undo.is_some_and(|look| !look.sensitive), "还没编辑过时「撤销」应置灰:{undo:?}");
                    expect!(session, redo.is_some_and(|look| !look.sensitive), "「重做」应置灰:{redo:?}");
                    close_menu(session, window.clone(), context.webview.clone(), move |session| paste_with_clipboard(session, context.clone()));
                });
            });
        });
    });
}

/// 3. 剪贴板里有内容:粘贴可点。
fn paste_with_clipboard(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 主菜单状态:剪贴板有内容");
    set_clipboard_text("剪贴板里的字");
    let window = context.window.clone();
    open_menu(session, context.window.clone(), move |session| {
        expect!(session, click_menu_item(window.gtk_window(), "编辑"), "主菜单里没有「编辑」");
        step(session, 400, move |session| {
            let paste = look(window.gtk_window(), "粘贴");
            let paste_plain = look(window.gtk_window(), "粘贴为纯文本");
            println!("[probe] 剪贴板有内容时:粘贴 {paste:?} 粘贴为纯文本 {paste_plain:?}");
            expect!(session, paste.is_some_and(|look| look.sensitive), "剪贴板有内容时「粘贴」应可点:{paste:?}");
            expect!(session, paste_plain.is_some_and(|look| look.sensitive), "剪贴板有内容时「粘贴为纯文本」应可点:{paste_plain:?}");
            close_menu(session, window.clone(), context.webview.clone(), move |session| bold_unchecked(session, context.clone()));
        });
    });
}

/// 4. 加粗之前「加粗」不打勾;加粗之后再打开菜单,它打勾。
fn bold_unchecked(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 主菜单状态:加粗的勾选");
    select(session, context.webview.clone(), "第二段正文", 0, 4, move |session| {
        let window = context.window.clone();
        open_menu(session, context.window.clone(), move |session| {
            expect!(session, click_menu_item(window.gtk_window(), "格式"), "主菜单里没有「格式」");
            step(session, 400, move |session| {
                let bold = look(window.gtk_window(), "加粗");
                let paragraph = look(window.gtk_window(), "正文");
                println!("[probe] 加粗之前:加粗 {bold:?} 正文 {paragraph:?}");
                expect!(session, bold.is_some_and(|look| look.sensitive && !look.checked), "加粗之前「加粗」应可点、不打勾:{bold:?}");
                expect!(session, paragraph.is_some_and(|look| look.sensitive && look.checked), "光标在正文里时「正文」应打勾:{paragraph:?}");
                shown_shortcut(session, window.gtk_window(), "加粗", "<Control>b");
                expect!(session, click_menu_item(window.gtk_window(), "加粗"), "点不到「加粗」");
                step(session, 500, move |session| bold_checked(session, context.clone()));
            });
        });
    });
}

fn bold_checked(session: &Rc<Session>, context: Rc<Context>) {
    read_state(session, context.clone(), move |session, state| {
        expect!(session, state["bold"] == serde_json::json!(["第二段正"]), "点了菜单里的「加粗」之后选区应变成粗体:{state}");
        println!("[probe] 菜单里的「加粗」落在了刚才的选区上");
        // 再选中这段粗体(加粗之后它是独立的一个节点):内核报 toggleBold 勾选,菜单随之打勾。
        select(session, context.webview.clone(), "第二段正", 0, 4, move |session| {
            let window = context.window.clone();
            open_menu(session, context.window.clone(), move |session| {
                expect!(session, click_menu_item(window.gtk_window(), "格式"), "主菜单里没有「格式」");
                step(session, 400, move |session| {
                    let bold = look(window.gtk_window(), "加粗");
                    println!("[probe] 加粗之后:加粗 {bold:?}");
                    expect!(session, bold.is_some_and(|look| look.sensitive && look.checked), "加粗之后「加粗」应打勾:{bold:?}");
                    // 收起再打开,进编辑菜单:做过一次编辑之后撤销可点,没撤销过所以重做置灰。
                    close_menu(session, window.clone(), context.webview.clone(), move |session| undo_after_edit(session, context.clone()));
                });
            });
        });
    });
}

/// 4b. 加粗之后的编辑菜单:撤销可点。
fn undo_after_edit(session: &Rc<Session>, context: Rc<Context>) {
    let window = context.window.clone();
    open_menu(session, context.window.clone(), move |session| {
        expect!(session, click_menu_item(window.gtk_window(), "编辑"), "主菜单里没有「编辑」");
        step(session, 400, move |session| {
            let undo = look(window.gtk_window(), "撤销");
            let redo = look(window.gtk_window(), "重做");
            println!("[probe] 加粗之后:撤销 {undo:?} 重做 {redo:?}");
            expect!(session, undo.is_some_and(|look| look.sensitive), "加粗之后「撤销」应可点:{undo:?}");
            expect!(session, redo.is_some_and(|look| !look.sensitive), "没有撤销过时「重做」应置灰:{redo:?}");
            close_menu(session, window.clone(), context.webview.clone(), move |session| save_then_close(session, context.clone()));
        });
    });
}

/// 5. 先保存,再关闭唯一的标签:空窗口里需要文档的命令置灰。
fn save_then_close(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 主菜单状态:空窗口");
    // 保存是异步的:等状态栏报「已保存」再关标签,否则会弹出「是否保存」的对话框。
    activate_command(&context.window, "save");
    wait_status(session, context.window.clone(), "已保存", 40, move |session| {
        activate_command(&context.window, "closeCurrentTab");
        step(session, 800, move |session| empty_window(session, context.clone()));
    });
}

fn empty_window(session: &Rc<Session>, context: Rc<Context>) {
    let window = context.window.clone();
    expect!(session, super::widgets::find_editor(window.gtk_window()).is_none(), "关闭标签之后窗口里不应再有编辑器");
    open_menu(session, context.window.clone(), move |session| {
        // 文件菜单:保存、另存为、导出置灰;新建窗口、打开可点。
        expect!(session, click_menu_item(window.gtk_window(), "文件"), "主菜单里没有「文件」");
        step(session, 400, move |session| {
            let save = look(window.gtk_window(), "保存");
            let save_as = look(window.gtk_window(), "另存为…");
            let export = look(window.gtk_window(), "导出…");
            let new_window = look(window.gtk_window(), "新建窗口");
            let open = look(window.gtk_window(), "打开…");
            println!("[probe] 空窗口的文件菜单:保存 {save:?} 另存为 {save_as:?} 导出 {export:?} 新建窗口 {new_window:?} 打开 {open:?}");
            expect!(session, save.is_some_and(|look| !look.sensitive), "空窗口里「保存」应置灰:{save:?}");
            expect!(session, save_as.is_some_and(|look| !look.sensitive), "空窗口里「另存为」应置灰:{save_as:?}");
            expect!(session, export.is_some_and(|look| !look.sensitive), "空窗口里「导出…」应置灰:{export:?}");
            expect!(session, new_window.is_some_and(|look| look.sensitive), "空窗口里「新建窗口」应可点:{new_window:?}");
            expect!(session, open.is_some_and(|look| look.sensitive), "空窗口里「打开…」应可点:{open:?}");
            // 专用动作的条目带快捷键提示;置灰的条目提示也还在。
            shown_shortcut(session, window.gtk_window(), "保存", "<Control>s");
            shown_shortcut(session, window.gtk_window(), "另存为…", "<Control><Shift>S");
            shown_shortcut(session, window.gtk_window(), "打开…", "<Control>o");
            // 子菜单里需要文档的命令也置灰。
            expect!(session, click_menu_item(window.gtk_window(), "格式"), "主菜单里没有「格式」");
            step(session, 400, move |session| {
                let bold = look(window.gtk_window(), "加粗");
                println!("[probe] 空窗口的格式菜单:加粗 {bold:?}");
                expect!(session, bold.is_some_and(|look| !look.sensitive), "空窗口里「加粗」应置灰:{bold:?}");
                // 空窗口里没有编辑器,谈不上把焦点交还它:收起菜单就结束。
                if let Some(button) = menu_button(session, &window) {
                    if let Some(popover) = button.popover() {
                        popover.popdown();
                    }
                }
                println!("[probe] 主菜单的置灰与勾选都随现状变化");
                session.finish(Ok(()));
            });
        });
    });
}

