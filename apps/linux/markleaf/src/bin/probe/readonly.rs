// 场景 readonly:只读模式在真实窗口里的闭环。断言的是页面里的事实(编辑器能不能编辑、
// 文字有没有被改),不是宿主自己的标志——标志对了而内核没收到的错,这里才照得出来。
//   普通打开:可编辑,标题没有「只读」;
//   菜单切到只读:编辑器不可编辑、标题带「只读」;编辑命令被拦,拷贝照常;
//   解除只读后又能编辑;
//   有未保存的修改时切只读:先问「保存 / 不保存 / 取消」——取消什么都没变,「不保存」转只读;
//   「以只读方式打开」一个已在标签里、还能编辑的文档(真实的文件选择框):先确认再转;
//   文件系统只读的文件:打开就是只读且锁定,菜单解不开;另存为别的文件后恢复可编辑。
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    click_file_chooser_response, find_active_editor, find_editor, js, read_clipboard, select, select_without_focus, step, wait_file_chooser_closed,
    with_file_chooser,
};
use super::{Scratch, Session};

const MARKDOWN: &str = "第一段正文,后面是**加粗**。\n\n第二段正文。\n";
const LOCKED: &str = "权限只读的文档。\n";

/// 编辑器里与只读有关的事实。
const STATE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor) return { loaded: false };
  return {
    loaded: true,
    // 只读时 ProseMirror 把 contenteditable 置为 false。
    editable: editor.isContentEditable,
    text: editor.textContent,
    bold: [...editor.querySelectorAll('strong, b')].map((node) => node.textContent),
  };
})()"#;

struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    document: PathBuf,
    /// 文件系统只读的那份文档。
    locked: PathBuf,
    /// 权限只读的文档另存为的落点目录(可写)与落点文件名。
    rescued_dir: PathBuf,
    rescued_name: &'static str,
}

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("建目录");
    }
    std::fs::write(path, bytes).expect("写文件");
}

/// 把文件的写位设上或去掉(只动写位,别的不碰)。
fn set_writable(path: &Path, writable: bool) {
    use std::os::unix::fs::PermissionsExt;
    let permissions = std::fs::metadata(path).expect("读权限").permissions();
    let mode = permissions.mode();
    let mode = if writable { mode | 0o200 } else { mode & !0o222 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("改权限");
}

/// 触发一条菜单命令(与汉堡菜单同一条路)。
fn activate(window: &AppWindow, command: &str) {
    let action = window.gtk_window().lookup_action("command").expect("窗口没有 command 动作");
    action.activate(Some(&command.to_variant()));
}

/// 活动标签的编辑器;场景里会开新标签,每次都按当时的活动标签找。
fn active_webview(session: &Rc<Session>, window: &AppWindow) -> Option<Rc<webkit::WebView>> {
    let found = find_active_editor(window.gtk_window()).map(Rc::new);
    if found.is_none() {
        session.fail("窗口里找不到活动标签的编辑器");
    }
    found
}

/// 读一次活动标签编辑器里的事实交给 `next`。
fn read_state(session: &Rc<Session>, window: Rc<AppWindow>, next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static) {
    let Some(webview) = active_webview(session, &window) else { return };
    js(session, webview, STATE, next);
}

/// 等活动标签编辑器里的事实满足 `ready`(每 150ms 看一次),再继续。
fn wait_state(
    session: &Rc<Session>,
    context: Rc<Context>,
    what: &'static str,
    ready: impl Fn(&serde_json::Value) -> bool + 'static,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        read_state(session, context.window.clone(), move |session, state| session.fail(format!("编辑器里没有出现:{what};现在 {state}")));
        return;
    }
    let next_context = context.clone();
    read_state(session, context.window.clone(), move |session, state| {
        if ready(&state) {
            next(session, next_context);
        } else {
            step(session, 150, move |session| wait_state(session, next_context, what, ready, attempts - 1, next));
        }
    });
}

/// 活动标签的标题。
fn tab_title(context: &Context) -> String {
    super::widgets::find_of_type(context.window.gtk_window(), adw::TabView::static_type())
        .and_then(|widget| widget.downcast::<adw::TabView>().ok())
        .and_then(|view| view.selected_page())
        .map(|page| page.title().to_string())
        .unwrap_or_default()
}

fn editable(state: &serde_json::Value) -> bool {
    state["editable"] == true
}

/// 在打开的文件选择框里选中 `file`、点「打开」,等它关掉再继续。
fn choose_file(session: &Rc<Session>, dialog: &gtk::FileChooserDialog, file: &Path, next: impl FnOnce(&Rc<Session>) + 'static) {
    dialog.set_file(&gio::File::for_path(file)).expect("在文件选择框里选中文件");
    // 选中要等:选择框切目录、载入之后才更新选中项,紧接着点「打开」拿不到文件。
    let dialog = dialog.clone();
    step(session, 500, move |session| {
        click_file_chooser_response(session, &dialog, gtk::ResponseType::Accept);
        wait_file_chooser_closed(session, 20, next);
    });
}

/// 等标题为 `heading` 的 `adw::MessageDialog` 弹出(每 150ms 看一次,最多 `attempts` 次),
/// 把对话框交出去。宿主的「保存 / 不保存 / 取消」与只读确认用的是这种对话框。
///
/// libadwaita 把 MessageDialog 作为独立的顶层呈现:它不在主窗口的控件树里,
/// 要从 GTK 的顶层列表里找(与文件选择框同一个找法)。
fn with_message_dialog(
    session: &Rc<Session>,
    heading: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, adw::MessageDialog) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("对话框「{heading}」没有弹出({})", describe_message_dialogs()));
        return;
    }
    step(session, 150, move |session| match open_message_dialog(heading) {
        Some(dialog) => next(session, dialog),
        None => with_message_dialog(session, heading, attempts - 1, next),
    });
}

/// 此刻开着的、标题为 `heading` 的 MessageDialog。
fn open_message_dialog(heading: &str) -> Option<adw::MessageDialog> {
    gtk::Window::list_toplevels().into_iter().find_map(|widget| {
        widget
            .downcast::<adw::MessageDialog>()
            .ok()
            .filter(|dialog| dialog.is_mapped() && dialog.heading().as_deref() == Some(heading))
    })
}

/// 开着的 MessageDialog 们(断言失败时一并报出,分清「没弹出」和「标题不一样」)。
fn describe_message_dialogs() -> String {
    let headings: Vec<String> = gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|widget| widget.downcast::<adw::MessageDialog>().ok())
        .filter(|dialog| dialog.is_mapped())
        .map(|dialog| format!("{:?}", dialog.heading()))
        .collect();
    if headings.is_empty() {
        "没有开着的 MessageDialog".to_string()
    } else {
        format!("开着的:{headings:?}")
    }
}

/// 点对话框上文字为 `label` 的按钮;没有这个按钮即场景失败。
fn press(session: &Rc<Session>, dialog: &adw::MessageDialog, label: &str) {
    let Some(button) = super::widgets::find_button(dialog.upcast_ref::<gtk::Widget>(), label) else {
        session.fail(format!("对话框里没有「{label}」按钮"));
        return;
    };
    button.emit_clicked();
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    // 界面语言定死,标题里的「只读」和状态栏文案才有确定的名字。
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let scratch = Scratch::new("readonly");
    let document = scratch.path().join("notes").join("doc.md");
    write(&document, MARKDOWN.as_bytes());
    let locked = scratch.path().join("notes").join("locked.md");
    write(&locked, LOCKED.as_bytes());
    // 文件系统只读:去掉全部写位。目录保持可写,场景结束时临时目录才删得掉。
    set_writable(&locked, false);

    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.readonly")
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
        if find_editor(window.gtk_window()).is_none() {
            session.fail("窗口里找不到编辑器 WebView");
            return;
        }
        // 另存为的落点目录:要先建出来,选择框对不存在的目录会置之不理。
        // 里面的文件不预先建——落点已存在时选择框会先问「是否替换」,场景里不处理那一问。
        let scratch_rescued = scratch.path().join("rescued");
        std::fs::create_dir_all(&scratch_rescued).expect("建落点目录");
        let context = Rc::new(Context {
            _scratch: scratch,
            window: window.clone(),
            document,
            locked,
            rescued_dir: scratch_rescued,
            rescued_name: "rescued.md",
        });
        // 1. 普通打开:可编辑,标题没有「只读」。
        wait_state(session, context.clone(), "文档载入且可编辑", |state| state["loaded"] == true && editable(state), 60, |session, context| {
            expect!(session, !tab_title(&context).contains("只读"), "普通打开的文档标题不该带「只读」:{}", tab_title(&context));
            enter_read_only(session, context);
        });
    });
}

/// 2. 菜单切到只读:编辑器不可编辑,标题带「只读」。
fn enter_read_only(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 只读场景:菜单切到只读");
    activate(&context.window, "toggleReadOnlyMode");
    wait_state(session, context.clone(), "切到只读", |state| state["editable"] == false, 40, |session, context| {
        expect!(session, context.window.status_text() == "已开启只读模式", "状态栏应报只读已开启:{}", context.window.status_text());
        expect!(session, tab_title(&context).ends_with("只读"), "只读的标签标题应以「只读」结尾:{}", tab_title(&context));
        blocked_commands(session, context);
    });
}

/// 3. 只读时编辑命令到不了内核:加粗不改文档;拷贝仍然可用。
fn blocked_commands(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 只读场景:只读时编辑命令被拦");
    let Some(webview) = active_webview(session, &context.window) else { return };
    // 选中「第一段」,加粗。只读的编辑器不接受键盘焦点,选区用页面脚本摆。
    select_without_focus(session, webview, "第一段正文", 0, 3, move |session| {
        activate(&context.window, "toggleBold");
        step(session, 500, move |session| {
            read_state(session, context.window.clone(), move |session, state| {
                // 「第一段」原本不在加粗里;只读下加粗被拦,它不该变粗。
                expect!(session, state["bold"] == serde_json::json!(["加粗"]), "只读时「加粗」不该生效:{state}");
                // 拷贝不受只读影响:选区还在,导出的是选中的文字。
                activate(&context.window, "copy");
                read_clipboard(session, 10, move |session, text| {
                    expect!(session, text == "第一段", "只读时拷贝应照常工作,剪贴板里是「第一段」:{text:?}");
                    leave_read_only(session, context);
                });
            });
        });
    });
}

/// 4. 再按一次:解除只读,又能编辑。
fn leave_read_only(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 只读场景:解除只读");
    activate(&context.window, "toggleReadOnlyMode");
    wait_state(session, context.clone(), "解除只读", |state| state["editable"] == true, 40, |session, context| {
        expect!(session, context.window.status_text() == "已关闭只读模式", "状态栏应报只读已关闭:{}", context.window.status_text());
        expect!(session, !tab_title(&context).contains("只读"), "解除只读后标题不该再带「只读」:{}", tab_title(&context));
        dirty_toggle(session, context);
    });
}

/// 5. 有未保存的修改时切只读:先问「保存 / 不保存 / 取消」。先取消:什么都没变。
fn dirty_toggle(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 只读场景:有未保存的修改时切只读");
    let Some(webview) = active_webview(session, &context.window) else { return };
    // 选中「第二段」加粗,制造一处未保存的修改。
    select(session, webview, "第二段正文", 0, 3, move |session| {
        activate(&context.window, "toggleBold");
        wait_state(session, context.clone(), "加粗生效(文档有了未保存的修改)", |state| state["bold"].as_array().is_some_and(|bold| bold.len() == 2), 40, |session, context| {
            activate(&context.window, "toggleReadOnlyMode");
            with_message_dialog(session, "是否保存对“doc.md”的修改？", 30, move |session, dialog| {
                press(session, &dialog, "取消");
                // 对话框关掉之后再看:仍是可编辑的脏文档。
                wait_dialog_closed(session, context.clone(), 20, |session, context| {
                    read_state(session, context.window.clone(), move |session, state| {
                        expect!(session, editable(&state), "取消之后文档不该变成只读:{state}");
                        expect!(session, state["bold"].as_array().is_some_and(|bold| bold.len() == 2), "取消之后未保存的修改应还在:{state}");
                        dirty_toggle_discard(session, context);
                    });
                });
            });
        });
    });
}

/// 等「是否保存…」对话框关掉再继续(回应之后窗口的销毁要晚一点)。
fn wait_dialog_closed(session: &Rc<Session>, context: Rc<Context>, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    if attempts == 0 {
        session.fail(format!("对话框没有在限定时间内关闭({})", describe_message_dialogs()));
        return;
    }
    step(session, 150, move |session| {
        if open_message_dialog("是否保存对“doc.md”的修改？").is_some() {
            wait_dialog_closed(session, context, attempts - 1, next);
            return;
        }
        next(session, context);
    });
}

/// 5b. 再切一次,这回选「不保存」:转为只读,标题带「只读」且不再有未保存标记。
fn dirty_toggle_discard(session: &Rc<Session>, context: Rc<Context>) {
    activate(&context.window, "toggleReadOnlyMode");
    with_message_dialog(session, "是否保存对“doc.md”的修改？", 30, move |session, dialog| {
        press(session, &dialog, "不保存");
        wait_state(session, context.clone(), "选「不保存」后转只读", |state| state["editable"] == false, 40, |session, context| {
            let title = tab_title(&context);
            expect!(session, title.ends_with("只读"), "转只读后标题应以「只读」结尾:{title}");
            expect!(session, !title.contains("•"), "选了「不保存」之后不该再有未保存标记:{title}");
            open_existing_read_only(session, context);
        });
    });
}

/// 6. 以只读方式打开一个已在标签里、还能编辑的文档(真实的「打开」选择框):先确认,再转只读。
fn open_existing_read_only(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 只读场景:以只读方式打开已在标签里的文档");
    // 先解除只读:文档还能编辑,「以只读方式打开」才需要确认。
    activate(&context.window, "toggleReadOnlyMode");
    wait_state(session, context.clone(), "解除只读", |state| state["editable"] == true, 40, |session, context| {
        expect!(session, context.window.tab_paths().len() == 1, "以只读方式打开已有标签不该新开标签:{}", context.window.tab_paths().join(", "));
        activate(&context.window, "openReadOnly");
        with_file_chooser(session, 40, move |session, dialog| {
            // 选择框借走路径的同时,后面的回调还要带着整个上下文:先克隆一份。
            let document = context.document.clone();
            let after = context.clone();
            choose_file(session, &dialog, &document, move |session| {
                with_message_dialog(session, "将已打开的文档转为只读？", 30, move |session, dialog| {
                    press(session, &dialog, "转为只读");
                    wait_state(session, after.clone(), "确认后转只读", |state| state["editable"] == false, 40, |session, context| {
                        expect!(session, context.window.tab_paths().len() == 1, "确认之后仍应是原来那一个标签:{}", context.window.tab_paths().join(", "));
                        expect!(session, tab_title(&context).ends_with("只读"), "确认后标题应以「只读」结尾:{}", tab_title(&context));
                        open_locked(session, context);
                    });
                });
            });
        });
    });
}

/// 7. 文件系统只读的文件:打开就是只读且锁定;菜单解不开,状态栏说明原因。
fn open_locked(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 只读场景:文件系统只读的文档");
    context.window.open_document_in_tab(&context.locked);
    // 读的是活动标签的编辑器:新标签载入后,里面是那份权限只读的文档。
    wait_state(session, context.clone(), "权限只读的文档打开即只读", |state| state["text"].as_str().is_some_and(|text| text.starts_with("权限只读的文档")) && !editable(state), 80, |session, context| {
        expect!(session, context.window.tab_paths().len() == 2, "权限只读的文档应在新标签打开:{}", context.window.tab_paths().join(", "));
        expect!(session, tab_title(&context).ends_with("只读"), "权限只读的标签标题应以「只读」结尾:{}", tab_title(&context));
        locked_toggle(session, context);
    });
}

/// 7b. 菜单解不开权限只读:状态栏说明,编辑器仍是只读。
fn locked_toggle(session: &Rc<Session>, context: Rc<Context>) {
    activate(&context.window, "toggleReadOnlyMode");
    step(session, 600, move |session| {
        expect!(session, context.window.status_text() == "文件系统权限为只读", "权限只读的文档用菜单解不开,状态栏应说明:{:?}", context.window.status_text());
        read_state(session, context.window.clone(), move |session, state| {
            expect!(session, !editable(&state), "权限只读的文档按菜单之后仍是只读:{state}");
            save_locked_as(session, context);
        });
    });
}

/// 8. 锁定的文档唯一的出路:另存为别的文件。新文件可写,文档恢复可编辑。
fn save_locked_as(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 只读场景:权限只读的文档另存为之后恢复可编辑");
    activate(&context.window, "saveAs");
    with_file_chooser(session, 40, move |session, dialog| {
        // 保存框:切到落点目录、改成要存的文件名。与「打开」框不同,这里不能选一个
        // 还不存在的文件(set_file 对它不生效),要给目录和名字。
        dialog.set_current_folder(Some(&gio::File::for_path(&context.rescued_dir))).expect("切到落点目录");
        dialog.set_current_name(context.rescued_name);
        // 切目录、改名都要等选择框更新一轮才生效。
        let dialog = dialog.clone();
        let after = context.clone();
        step(session, 500, move |session| {
            click_file_chooser_response(session, &dialog, gtk::ResponseType::Accept);
            wait_file_chooser_closed(session, 20, move |session| {
                // 保存是异步的(要等内核回快照):等状态栏报已保存。
                wait_status(session, after.clone(), 120, move |session, context| {
                    let saved = context.rescued_dir.join(context.rescued_name);
                    expect!(
                        session,
                        std::fs::read_to_string(&saved).is_ok_and(|text| text.starts_with("权限只读的文档")),
                        "另存为应把文档内容写进落点:{}(状态栏 {})",
                        saved.display(),
                        context.window.status_text()
                    );
                    expect!(session, tab_title(&context).ends_with(context.rescued_name), "另存为后标签应是新文件名:{}", tab_title(&context));
                    expect!(session, !tab_title(&context).contains("只读"), "另存为之后标题不该再带「只读」:{}", tab_title(&context));
                    // 编辑器恢复了可编辑:内容原样留着。
                    read_state(session, context.window.clone(), move |session, state| {
                        expect!(session, editable(&state), "另存为之后编辑器应恢复可编辑:{state}");
                        // 场景结束前恢复权限,临时目录才删得掉。
                        set_writable(&context.locked, true);
                        println!("[probe] 只读场景:全部通过");
                        session.finish(Ok(()));
                    });
                });
            });
        });
    });
}

/// 等状态栏出现 `status` 开头的文字(每 150ms 看一次),再继续。
/// 「已保存」后面跟着的是完整路径,只比开头。
fn wait_status(session: &Rc<Session>, context: Rc<Context>, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    if attempts == 0 {
        session.fail(format!("状态栏没有出现「已保存…」,现在是 {:?}", context.window.status_text()));
        return;
    }
    step(session, 150, move |session| {
        if context.window.status_text().starts_with("已保存") {
            next(session, context);
        } else {
            wait_status(session, context, attempts - 1, next);
        }
    });
}
