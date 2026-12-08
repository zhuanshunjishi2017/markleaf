// 场景 external_change:正在打开的文档被别的程序改动(对齐 macOS handleExternalChange)。
//   监视的是文档所在的目录,有动静后重读文件、与基线比对:
//   1. 自己保存:基线随之更新,不该有任何提示;
//   2. 文档干净时被外部修改:问「重新加载 / 忽略」;重新加载 → 编辑器换成磁盘上的版本;
//   3. 选「忽略」:内容不动,同一个变化不再追问;
//   4. 文档有未保存的修改时被外部修改:问的时候说明重新加载会丢修改;忽略 → 修改还在;
//   5. 文件被外部删除(文档干净):状态栏说明,不弹框;
//   6. 文件被外部删除(文档有未保存的修改):状态栏说明内容未保存,修改还在。
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    activate_command, find_active_editor, find_editor, js, no_message_dialog_open, select, status_of, step, tab_title, wait_message_dialogs_closed,
    wait_status, with_message_dialog,
};
use super::{Scratch, Session};

const ORIGINAL: &str = "第一段正文。\n\n第二段正文。\n";
/// 别的程序写进文件的版本。
const EXTERNAL: &str = "别的程序改过的内容。\n";

const STATE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor) return { loaded: false };
  return {
    loaded: true,
    text: editor.textContent,
    bold: [...editor.querySelectorAll('strong, b')].map((node) => node.textContent),
  };
})()"#;

struct Context {
    /// 整个场景共用一个临时目录:用 Rc 共着,免得换 Context 时目录被提前清掉。
    scratch: Rc<Scratch>,
    window: Rc<AppWindow>,
    document: PathBuf,
    /// 最后一步用的第二个文档(那时第一个已经被删了)。
    second: PathBuf,
}

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("建目录");
    }
    std::fs::write(path, bytes).expect("写文件");
}

fn read_state(session: &Rc<Session>, context: Rc<Context>, next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static) {
    let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    js(session, webview, STATE, next);
}

/// 等编辑器里的事实满足 `ready`(每 150ms 看一次),再继续。
fn wait_state(
    session: &Rc<Session>,
    context: Rc<Context>,
    what: &'static str,
    ready: impl Fn(&serde_json::Value) -> bool + 'static,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        read_state(session, context, move |session, state| session.fail(format!("编辑器里没有出现:{what};现在 {state}")));
        return;
    }
    let next_context = context.clone();
    read_state(session, context, move |session, state| {
        if ready(&state) {
            next(session, next_context);
        } else {
            step(session, 150, move |session| wait_state(session, next_context, what, ready, attempts - 1, next));
        }
    });
}

/// 加粗编辑器里第一处包含 `needle` 的文字 `[start, end)`,等它生效。
fn bold(session: &Rc<Session>, context: Rc<Context>, needle: &'static str, start: u32, end: u32, expected: &'static str, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    select(session, webview, needle, start, end, move |session| {
        activate_command(&context.window, "toggleBold");
        let expected = expected.to_string();
        wait_state(session, context, "加粗生效", move |state| state["bold"] == serde_json::json!([expected.as_str()]), 40, next);
    });
}

/// 监视是 500ms 轮询一次的:等一阵子,确认这期间没有弹出任何对话框。
fn expect_no_dialog(session: &Rc<Session>, context: Rc<Context>, why: &'static str, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    step(session, 1800, move |session| {
        expect!(session, no_message_dialog_open(), "{why}:不该弹对话框");
        next(session, context);
    });
}

/// 等状态栏正好是 `status`(每 150ms 看一次)再继续。
fn wait_exact_status(
    session: &Rc<Session>,
    context: Rc<Context>,
    status: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("状态栏没有变成「{status}」,现在是 {:?}", context.window.status_text()));
        return;
    }
    step(session, 150, move |session| {
        if context.window.status_text() == status {
            next(session, context);
        } else {
            wait_exact_status(session, context, status, attempts - 1, next);
        }
    });
}

/// 等状态栏以 `status` 开头再继续(「已保存」后面跟着完整路径)。
fn wait_status_prefix(
    session: &Rc<Session>,
    context: Rc<Context>,
    status: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    let after = context.clone();
    wait_status(session, context.window.clone(), status, attempts, move |session| next(session, after));
}

/// 等标题为「文件已在外部修改」的对话框弹出,交给 `next`。
fn with_external_dialog(session: &Rc<Session>, context: Rc<Context>, next: impl FnOnce(&Rc<Session>, adw::MessageDialog) + 'static) {
    with_message_dialog(session, "文件已在外部修改", status_of(context.window.clone()), 40, next);
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    // 界面语言定死,对话框标题与状态栏文案才有确定的名字。
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let scratch = Scratch::new("external");
    let document = scratch.path().join("notes").join("doc.md");
    write(&document, ORIGINAL.as_bytes());

    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.externalchange")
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
        let second = document.with_file_name("second.md");
        let context = Rc::new(Context {
            scratch: Rc::new(scratch),
            window: window.clone(),
            document,
            second,
        });
        wait_state(session, context.clone(), "文档载入", |state| state["text"].as_str() == Some("第一段正文。第二段正文。"), 60, |session, context| {
            step_own_save(session, context);
        });
    });
}

/// 1. 自己保存:基线随之更新,不该有任何提示。
fn step_own_save(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 外部修改场景:自己保存不提示");
    bold(session, context.clone(), "第一段正文", 0, 4, "第一段正", |session, context| {
        activate_command(&context.window, "save");
        wait_status_prefix(session, context.clone(), "已保存", 40, |session, context| {
            expect_no_dialog(session, context, "自己保存之后", step_external_reload);
        });
    });
}

/// 2. 文档干净时被外部修改:问「重新加载 / 忽略」;重新加载 → 编辑器换成磁盘上的版本。
fn step_external_reload(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 外部修改场景:外部修改后重新加载");
    write(&context.document, EXTERNAL.as_bytes());
    with_external_dialog(session, context.clone(), move |session, dialog| {
        expect!(session, dialog.body().contains("doc.md"), "正文应点名是哪个文件:{}", dialog.body());
        expect!(session, !dialog.body().contains("丢失当前未保存的更改"), "文档是干净的,正文不该说会丢修改:{}", dialog.body());
        super::widgets::press_dialog_button(session, &dialog, "重新加载");
        wait_message_dialogs_closed(session, 20, move |session| {
            wait_state(session, context.clone(), "重新加载后是磁盘上的版本", |state| state["text"].as_str() == Some("别的程序改过的内容。"), 60, move |session, context| {
                expect!(session, !tab_title(&context.window).contains("•"), "重新加载之后文档应是干净的:{}", tab_title(&context.window));
                wait_exact_status(session, context.clone(), "已重新加载外部更改", 20, |session, context| {
                    step_ignore(session, context);
                });
            });
        });
    });
}

/// 3. 选「忽略」:内容不动,同一个变化不再追问。
fn step_ignore(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 外部修改场景:忽略");
    const SECOND: &str = "第二次外部修改。\n";
    write(&context.document, SECOND.as_bytes());
    with_external_dialog(session, context.clone(), move |session, dialog| {
        super::widgets::press_dialog_button(session, &dialog, "忽略");
        wait_message_dialogs_closed(session, 20, move |session| {
            step(session, 600, move |session| {
                // 内容没动:还是上一步载入的那一份。
                read_state(session, context.clone(), move |session, state| {
                    expect!(session, state["text"].as_str() == Some("别的程序改过的内容。"), "忽略之后编辑器里的内容不该变:{state}");
                    // 同目录里再有点动静(与这个文档无关的文件):不该再为同一个变化追问。
                    let noise = context.document.with_file_name("other.txt");
                    write(&noise, b"noise\n");
                    expect_no_dialog(session, context.clone(), "忽略之后", step_dirty_external);
                });
            });
        });
    });
}

/// 4. 文档有未保存的修改时被外部修改:问的时候说明重新加载会丢修改;忽略 → 修改还在。
fn step_dirty_external(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 外部修改场景:有未保存的修改时被外部修改");
    // 先让基线跟上磁盘(上一步忽略了 SECOND):保存一次,编辑器内容原样写回。
    activate_command(&context.window, "save");
    wait_status_prefix(session, context.clone(), "已保存", 40, |session, context| {
        bold(session, context.clone(), "别的程序改过的内容", 0, 4, "别的程序", |session, context| {
            expect!(session, tab_title(&context.window).contains("•"), "加粗之后文档应是未保存的:{}", tab_title(&context.window));
            const THIRD: &str = "第三次外部修改。\n";
            write(&context.document, THIRD.as_bytes());
            with_external_dialog(session, context.clone(), move |session, dialog| {
                expect!(session, dialog.body().contains("丢失当前未保存的更改"), "文档是脏的,正文应说明会丢修改:{}", dialog.body());
                super::widgets::press_dialog_button(session, &dialog, "忽略");
                wait_message_dialogs_closed(session, 20, move |session| {
                    step(session, 600, move |session| {
                        read_state(session, context.clone(), move |session, state| {
                            expect!(session, state["bold"] == serde_json::json!(["别的程序"]), "忽略之后自己的修改应还在:{state}");
                            expect!(session, tab_title(&context.window).contains("•"), "忽略之后文档仍是未保存的:{}", tab_title(&context.window));
                            // 磁盘上还是外部版本。
                            expect!(session, std::fs::read_to_string(&context.document).ok().as_deref() == Some(THIRD), "忽略不该动磁盘上的文件");
                            step_deleted_clean(session, context);
                        });
                    });
                });
            });
        });
    });
}

/// 5. 文件被外部删除(文档干净):状态栏说明,不弹框。
fn step_deleted_clean(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 外部修改场景:文件被外部删除");
    // 先把文档弄干净。上一步「忽略」把基线更新成了磁盘上的 THIRD,编辑器里是带加粗的内容:
    // 直接保存,基线与磁盘一致,不冲突,写回的就是编辑器里这一份。
    activate_command(&context.window, "save");
    wait_status_prefix(session, context.clone(), "已保存", 40, |session, context| {
        expect!(session, !tab_title(&context.window).contains("•"), "保存后文档应是干净的:{}", tab_title(&context.window));
        std::fs::remove_file(&context.document).expect("删除文件");
        wait_exact_status(session, context.clone(), "文件已被外部删除", 40, |session, context| {
            expect_no_dialog(session, context, "文件被删之后", step_deleted_dirty);
        });
    });
}

/// 6. 文件被外部删除(文档有未保存的修改):状态栏说明内容未保存,修改还在。
fn step_deleted_dirty(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 外部修改场景:文件被删除且文档未保存");
    // 第一个文件上一步已经删了。新开一个标签做这一步:打开是异步的,等它载入。
    write(&context.second, ORIGINAL.as_bytes());
    context.window.open_document_in_tab(&context.second);
    let document = context.second.clone();
    // 读的是活动标签的编辑器:新标签载入后,里面是 second.md 的内容。
    wait_state(session, context.clone(), "第二个文档载入", move |state| {
        // 第一个标签里是带加粗的「别的程序改过的内容」,所以能分得清活动标签换了没有。
        state["bold"].as_array().is_some_and(Vec::is_empty) && state["text"].as_str() == Some("第一段正文。第二段正文。")
    }, 80, move |session, context| {
        expect!(session, context.window.tab_paths().len() == 2, "第二个文档应在新标签打开:{}", context.window.tab_paths().join(", "));
        // 这一步盯的是第二个标签:换一个 Context,指向它的文档。临时目录与前几个步骤共用。
        let context = Rc::new(Context {
            scratch: context.scratch.clone(),
            window: context.window.clone(),
            document: document.clone(),
            second: document,
        });
        bold(session, context.clone(), "第一段正文", 0, 4, "第一段正", |session, context| {
            std::fs::remove_file(&context.document).expect("删除文件");
            wait_exact_status(session, context.clone(), "文件已被外部删除，当前内容未保存", 40, |session, context| {
                expect_no_dialog(session, context, "文件被删之后", |session, context| {
                    read_state(session, context.clone(), move |session, state| {
                        expect!(session, state["bold"] == serde_json::json!(["第一段正"]), "文件被删之后自己的修改应还在:{state}");
                        println!("[probe] 外部修改场景:全部通过");
                        session.finish(Ok(()));
                    });
                });
            });
        });
    });
}
