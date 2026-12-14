// 场景 save_conflict:保存时磁盘上的文件已被别的程序改过(真实的冲突,不是造出来的状态)。
//   外部改写文件后保存 → 冲突对话框;四个按钮各走一遍:
//   取消:磁盘还是外部版本,自己的内容留在编辑器里,文档仍是未保存;
//   重新加载:编辑器换成磁盘上的版本,文档干净;
//   强制覆盖:磁盘变成自己的内容;
//   另存为:两个版本各在一处。
//   另存为到一个已存在的文件:保存对话框问过要不要替换,不再报冲突;
//   另存为改了扩展名(.md → .txt):文档类型跟着变,内核切到纯文本(源码模式)。
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    click_dialog_response, click_file_chooser_response, find_active_editor, find_editor, js, open_message_dialog, select, status_of, step,
    wait_file_chooser_closed, with_file_chooser, with_message_dialog, with_replace_confirmation,
};
use super::{Scratch, Session};

const ORIGINAL: &str = "第一段正文。\n\n第二段正文。\n";
/// 别的程序写进文件的版本。
const EXTERNAL: &str = "别的程序改过的内容。\n";

const STATE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor) return { loaded: false };
  const selection = window.getSelection();
  return {
    loaded: true,
    text: editor.textContent,
    bold: [...editor.querySelectorAll('strong, b')].map((node) => node.textContent),
    italic: [...editor.querySelectorAll('em, i')].map((node) => node.textContent),
    // 此刻的选区与编辑器状态(失败时好分清「选区没落上」和「命令没生效」)。
    selected: selection ? selection.toString() : '',
    editable: editor.isContentEditable,
    focused: document.activeElement === editor,
  };
})()"#;

struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    document: PathBuf,
    /// 另存为的落点目录与文件名。
    out: PathBuf,
    /// 另存为时要替换的、已经存在的文件。
    existing: PathBuf,
}

/// 一个编辑器此刻的样子:可视化还是源码,里面是什么文字。
const VIEW: &str = r#"(() => {
  const visual = document.querySelector('.ProseMirror');
  const source = document.querySelector('.cm-content');
  return {
    // 内核把不用的那个编辑器藏起来。
    visual: visual ? !visual.closest('[hidden]') && visual.isContentEditable : false,
    source: source ? !source.closest('[hidden]') : false,
    text: (source && !source.closest('[hidden]') ? source : visual)?.textContent ?? '',
  };
})()"#;

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("建目录");
    }
    std::fs::write(path, bytes).expect("写文件");
}

/// 触发一条菜单命令。
fn activate(window: &AppWindow, command: &str) {
    super::widgets::activate_command(window, command);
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

/// 活动标签的标题。
fn tab_title(context: &Context) -> String {
    super::widgets::tab_title(&context.window)
}

/// 点对话框上文字为 `label` 的按钮;没有这个按钮即场景失败。
fn press(session: &Rc<Session>, dialog: &adw::MessageDialog, label: &str) {
    super::widgets::press_dialog_button(session, dialog, label);
}


/// 等状态栏以 `status` 开头再继续(「已保存」后面跟着完整路径,只比开头)。
fn wait_status(session: &Rc<Session>, context: Rc<Context>, status: &'static str, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    let after = context.clone();
    super::widgets::wait_status(session, context.window.clone(), status, attempts, move |session| next(session, after))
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
    let scratch = Scratch::new("saveconflict");
    let document = scratch.path().join("notes").join("doc.md");
    write(&document, ORIGINAL.as_bytes());
    let out = scratch.path().join("out");
    std::fs::create_dir_all(&out).expect("建落点目录");
    let existing = out.join("already-there.md");
    write(&existing, b"this file was here before\n");

    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.saveconflict")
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
        let context = Rc::new(Context {
            _scratch: scratch,
            window: window.clone(),
            document,
            out,
            existing,
        });
        wait_state(session, context.clone(), "文档载入", |state| state["text"].as_str() == Some("第一段正文。第二段正文。"), 60, |session, context| {
            conflict_cancel(session, context);
        });
    });
}

/// 制造一次真实的冲突:编辑 → 别的程序改写文件 → 保存,然后等冲突对话框。
fn make_conflict(session: &Rc<Session>, context: Rc<Context>, next: impl FnOnce(&Rc<Session>, adw::MessageDialog) + 'static) {
    let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    // 选中「第一段」加粗:文档有了自己的修改。
    select(session, webview, "第一段正文", 0, 4, move |session| {
        activate(&context.window, "toggleBold");
        wait_state(session, context.clone(), "加粗生效", |state| state["bold"] == serde_json::json!(["第一段正"]), 40, move |session, context| {
            // 别的程序把文件改了。
            write(&context.document, EXTERNAL.as_bytes());
            activate(&context.window, "save");
            with_message_dialog(session, "检测到外部修改", status_of(context.window.clone()), 40, next);
        });
    });
}

/// 1. 取消:磁盘还是外部版本,自己的内容留在编辑器里,文档仍是未保存。
fn conflict_cancel(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 保存冲突场景:取消");
    make_conflict(session, context.clone(), move |session, dialog| {
        let button = super::widgets::find_button(&dialog, "比较版本").expect("比较版本");
        button.emit_clicked();
        step(session, 400, move |session| {
            let win = gtk::Window::list_toplevels().into_iter()
                .filter_map(|w| w.downcast::<gtk::Window>().ok())
                .find(|w| w.title().is_some_and(|s| s.contains("磁盘版本"))).expect("comparison");
            let scroll = win.child().unwrap().downcast::<gtk::ScrolledWindow>().unwrap();
            let view = scroll.child().unwrap().downcast::<gtk::TextView>().unwrap();
            let buffer = view.buffer();
            let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
            expect!(session, !view.is_editable() && text.contains("-别的程序") && text.contains("+**第一段正**"), "compare: {text}");
            win.close();
            cancel_after_compare(session, context, dialog);
        });
    });
}

fn cancel_after_compare(session: &Rc<Session>, context: Rc<Context>, dialog: adw::MessageDialog) {
        press(session, &dialog, "取消");
        // 等冲突对话框自己关掉。不能等「没有任何对话框」:「文件已在外部修改」弹不弹,
        // 取决于那次外部写入的文件系统事件什么时候到——
        //   早到:保存之前就弹了,被冲突对话框取代,取消之后没有新框;
        //   晚到:冲突对话框开着的时候到达,那一次检查被跳过,取消之后的下一次轮询才弹。
        // 两种时序都是正常行为。弹出来的那个框不在这里回答:下一步的保存会取代它
        //(「提示正开着时用户按了保存」那条路),基线保持不变,后面的步骤才有冲突可测。
        wait_conflict_dialog_closed(session, 20, move |session| {
            step(session, 400, move |session| {
                expect!(session, context.window.status_text() == "已取消保存，外部版本未被覆盖", "状态栏应说明保存已取消:{}", context.window.status_text());
                expect!(session, std::fs::read_to_string(&context.document).ok().as_deref() == Some(EXTERNAL), "取消之后磁盘上应还是外部版本");
                expect!(session, tab_title(&context).contains("•"), "取消之后文档仍是未保存:{}", tab_title(&context));
                read_state(session, context.clone(), move |session, state| {
                    expect!(session, state["bold"] == serde_json::json!(["第一段正"]), "取消之后自己的修改应还在编辑器里:{state}");
                    conflict_reload(session, context);
                });
            });
        });
}

/// 等「检测到外部修改」的对话框关掉(别的对话框开不开不管)。
fn wait_conflict_dialog_closed(session: &Rc<Session>, attempts: u32, next: impl FnOnce(&Rc<Session>) + 'static) {
    if attempts == 0 {
        session.fail("冲突对话框没有在限定时间内关闭");
        return;
    }
    step(session, 150, move |session| {
        if open_message_dialog("检测到外部修改").is_none() {
            next(session);
        } else {
            wait_conflict_dialog_closed(session, attempts - 1, next);
        }
    });
}

/// 2. 重新加载:编辑器换成磁盘上的版本,文档干净。
fn conflict_reload(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 保存冲突场景:重新加载");
    // 上一轮取消之后磁盘已是外部版本、编辑器里是自己的内容:直接保存就会再冲突。
    // 如果「文件已在外部修改」此刻正开着(事件晚到,见上一步),保存会取代它。
    activate(&context.window, "save");
    with_message_dialog(session, "检测到外部修改", status_of(context.window.clone()), 40, move |session, dialog| {
        press(session, &dialog, "重新加载");
        // 判据是事实:编辑器里出现磁盘上的版本。载入完成后状态栏报「已重新加载外部更改」。
        wait_state(session, context.clone(), "重新加载后编辑器里是磁盘上的版本", |state| state["text"].as_str() == Some("别的程序改过的内容。"), 60, move |session, context| {
            let title = tab_title(&context);
            expect!(session, !title.contains("•"), "重新加载之后文档应是干净的:{title}");
            wait_status(session, context.clone(), "已重新加载外部更改", 20, move |session, context| {
                // 编辑器里的内容现在能直接保存:磁盘与基线一致。
                activate(&context.window, "save");
                step(session, 600, move |session| {
                    read_state(session, context.clone(), move |session, state| {
                        // 没有冲突对话框、内容没变。
                        expect!(session, state["text"].as_str() == Some("别的程序改过的内容。"), "干净文档保存后内容不变:{state}");
                        conflict_overwrite(session, context);
                    });
                });
            });
        });
    });
}

/// 3. 强制覆盖:磁盘变成自己的内容,文档干净。
fn conflict_overwrite(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 保存冲突场景:强制覆盖");
    // 现在编辑器里是「别的程序改过的内容。」,磁盘上也是它。先做一次自己的修改,
    // 再让别的程序改写文件(这回换个内容),保存就是冲突。
    let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    select(session, webview, "别的程序改过的内容", 0, 4, move |session| {
        activate(&context.window, "toggleBold");
        wait_state(session, context.clone(), "加粗生效", |state| state["bold"] == serde_json::json!(["别的程序"]), 40, move |session, context| {
            const SECOND_EXTERNAL: &str = "第二次外部修改。\n";
            write(&context.document, SECOND_EXTERNAL.as_bytes());
            activate(&context.window, "save");
            with_message_dialog(session, "检测到外部修改", status_of(context.window.clone()), 40, move |session, dialog| {
                press(session, &dialog, "强制覆盖");
                wait_status(session, context.clone(), "已保存", 40, move |session, context| {
                    // 磁盘上是自己的内容:带加粗标记的那一份。
                    let on_disk = std::fs::read_to_string(&context.document).expect("读回文档");
                    expect!(session, on_disk.contains("**别的程序**改过的内容。"), "强制覆盖之后磁盘应是自己的内容:{on_disk:?}");
                    let title = tab_title(&context);
                    expect!(session, !title.contains("•"), "覆盖之后文档应是干净的:{title}");
                    expect!(session, !on_disk.contains(SECOND_EXTERNAL), "外部版本被覆盖掉了");
                    conflict_save_as(session, context);
                });
            });
        });
    });
}

/// 4. 另存为:自己的内容写进新文件,原文件保留外部版本。
fn conflict_save_as(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 保存冲突场景:另存为");
    const THIRD_EXTERNAL: &str = "第三次外部修改。\n";
    // 文档是干净的(刚覆盖过):先改一下。上一步的冲突对话框刚关掉,窗口销毁要晚一点,
    // 留出时间让焦点回到编辑器。
    let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    step(session, 600, move |session| {
    select(session, webview, "过的内容", 0, 2, move |session| {
        activate(&context.window, "toggleItalic");
        // 倾斜不改变文字:看的是斜体本身。
        wait_state(session, context.clone(), "倾斜生效", |state| state["italic"] == serde_json::json!(["过的"]), 40, move |session, context| {
            expect!(session, tab_title(&context).contains("•"), "倾斜之后文档应是未保存的:{}", tab_title(&context));
            write(&context.document, THIRD_EXTERNAL.as_bytes());
            activate(&context.window, "save");
            with_message_dialog(session, "检测到外部修改", status_of(context.window.clone()), 40, move |session, dialog| {
                press(session, &dialog, "另存为…");
                // 「另存为…」弹出保存框:切到落点目录、起个名字。
                with_file_chooser(session, 40, move |session, dialog| {
                    dialog.set_current_folder(Some(&gio::File::for_path(&context.out))).expect("切到落点目录");
                    dialog.set_current_name("kept.md");
                    let dialog = dialog.clone();
                    step(session, 500, move |session| {
                        click_file_chooser_response(session, &dialog, gtk::ResponseType::Accept);
                        wait_file_chooser_closed(session, 20, move |session| {
                            wait_status(session, context.clone(), "已保存", 60, move |session, context| {
                                // 两个版本各在一处。
                                let kept = std::fs::read_to_string(context.out.join("kept.md")).expect("读另存为的文件");
                                // 自己的内容:带着之前加的粗体与这次的斜体。
                                expect!(session, kept.contains("*过的*") && kept.contains("**别的程序**"), "另存为的文件应是自己的内容:{kept:?}");
                                expect!(session, std::fs::read_to_string(&context.document).ok().as_deref() == Some(THIRD_EXTERNAL), "原文件保留外部版本");
                                let title = tab_title(&context);
                                expect!(session, title.starts_with("kept.md"), "另存为之后标签是新文件名:{title}");
                                save_as_over_existing(session, context);
                            });
                        });
                    });
                });
            });
        });
    });
    });
}

/// 5. 另存为到一个已经存在的文件:保存对话框问过要不要替换,不再报冲突。
///    (另存为到别的路径不做冲突检测,与 Windows 一致。)
fn save_as_over_existing(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 保存冲突场景:另存为到已存在的文件");
    // 现在文档是 out/kept.md、干净的。先改一下,让另存为有东西可写。
    // 「过的」已经带着斜体,文本节点断开了:选「改」后面那段没被格式过的文字。
    let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    select(session, webview, "内容。", 0, 2, move |session| {
        activate(&context.window, "toggleBold");
        wait_state(session, context.clone(), "加粗生效(文档变脏)", |state| state["bold"].as_array().is_some_and(|bold| bold.len() == 2), 40, move |session, context| {
            expect!(session, tab_title(&context).contains("•"), "加粗之后文档应是未保存的:{}", tab_title(&context));
            activate(&context.window, "saveAs");
            with_file_chooser(session, 40, move |session, dialog| {
                dialog.set_current_folder(Some(&gio::File::for_path(&context.out))).expect("切到落点目录");
                dialog.set_current_name("already-there.md");
                let dialog = dialog.clone();
                step(session, 500, move |session| {
                    click_file_chooser_response(session, &dialog, gtk::ResponseType::Accept);
                    // 落点已存在:GTK 先问「是否替换」(一个 GtkMessageDialog)。用户点「替换」
                    // 是保存对话框问过了的,宿主不再报冲突。
                    with_replace_confirmation(session, 40, move |session, confirmation| {
                        // GTK 的替换确认用自定义响应号:「取消」是 0,「替换」是 1(不是标准的 Accept)。
                        click_dialog_response(session, &confirmation, gtk::ResponseType::Other(1), || {
                            "「是否替换」确认".to_string()
                        });
                        wait_file_chooser_closed(session, 20, move |session| {
                            wait_status(session, context.clone(), "已保存", 60, move |session, context| {
                                let on_disk = std::fs::read_to_string(&context.existing).expect("读落点");
                                expect!(session, on_disk.contains("**内容**"), "另存为应覆盖已存在的文件,写进自己的内容:{on_disk:?}");
                                let title = tab_title(&context);
                                expect!(session, title.starts_with("already-there.md"), "另存为之后标签是落点的文件名:{title}");
                                expect!(session, !title.contains("•"), "另存为之后文档应是干净的:{title}");
                                // 没有冲突对话框:另存为到别的路径不做冲突检测。
                                expect!(session, open_message_dialog("检测到外部修改").is_none(), "另存为到已存在的文件不该报冲突");
                                let settings = markleaf::data::settings::load_settings(&markleaf::app::settings_path());
                                expect!(session, settings.recent_files.first().is_some_and(|item| std::path::Path::new(&item.path) == context.existing),
                                    "另存为成功后应将目标写入最近文件");
                                save_as_changes_type(session, context);
                            });
                        });
                    });
                });
            });
        });
    });
}

/// 6. 另存为改了扩展名:文档类型跟着变。.md → .txt 后内核切到纯文本(源码模式),
///    内容原样留着;标题是新文件名。
fn save_as_changes_type(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 保存冲突场景:另存为改了扩展名");
    let before = context.clone();
    read_view(session, context.clone(), move |session, view| {
        // 此刻是 Markdown 文档:可视化编辑器。
        expect!(session, view["visual"] == true, "另存为之前应是可视化编辑器:{view}");
        activate(&before.window, "saveAs");
        with_file_chooser(session, 40, move |session, dialog| {
            dialog.set_current_folder(Some(&gio::File::for_path(&before.out))).expect("切到落点目录");
            dialog.set_current_name("plain.txt");
            let dialog = dialog.clone();
            step(session, 500, move |session| {
                click_file_chooser_response(session, &dialog, gtk::ResponseType::Accept);
                wait_file_chooser_closed(session, 20, move |session| {
                    wait_status(session, before.clone(), "已保存", 60, move |session, context| {
                        wait_view(session, context.clone(), "内核切到纯文本(源码模式)", |view| view["source"] == true, 60, move |session, context| {
                            let title = tab_title(&context);
                            expect!(session, title.starts_with("plain.txt"), "另存为之后标题是新文件名:{title}");
                            expect!(session, !title.contains("•"), "另存为之后文档应是干净的:{title}");
                            // 内容原样:和上一步写出的 already-there.md 逐字节相同,只是换了文件名。
                            // (可视化编辑器里显示的是渲染后的文字,不能拿它当期望值。)
                            let text = std::fs::read_to_string(context.out.join("plain.txt")).expect("读 .txt");
                            let markdown = std::fs::read_to_string(&context.existing).expect("读 .md");
                            expect!(session, text == markdown, "内容应原样写进 .txt 文件:{text:?} vs {markdown:?}");
                            // 编辑器里现在显示的也是这份内容(源码模式显示 Markdown 原文)。
                            read_view(session, context.clone(), move |session, view| {
                                expect!(session, view["text"].as_str() == Some(markdown.as_str()), "源码编辑器里应是 Markdown 原文:{view}");
                                let copy = context.out.join("重新打开.TXT");
                                write(&copy, markdown.as_bytes());
                                context.window.open_document_in_tab(&copy);
                                step(session, 800, move |session| {
                                    expect!(session, tab_title(&context).starts_with("重新打开.TXT"), "应已激活纯文本文件");
                                    wait_view(session, context, "打开 TXT 应保留 Markdown 原文", move |view| {
                                        view["source"] == true && view["text"].as_str() == Some(markdown.as_str())
                                    }, 25, |session, _| session.finish(Ok(())));
                                });
                            });
                        });
                    });
                });
            });
        });
    });
}

/// 读一次活动标签编辑器的样子交给 `next`。
fn read_view(session: &Rc<Session>, context: Rc<Context>, next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static) {
    let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    js(session, webview, VIEW, next);
}

/// 等编辑器的样子满足 `ready`(每 150ms 看一次),再继续。
fn wait_view(
    session: &Rc<Session>,
    context: Rc<Context>,
    what: &'static str,
    ready: impl Fn(&serde_json::Value) -> bool + 'static,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        read_view(session, context, move |session, view| session.fail(format!("编辑器没有变成:{what};现在 {view}")));
        return;
    }
    let next_context = context.clone();
    read_view(session, context, move |session, view| {
        if ready(&view) {
            next(session, next_context);
        } else {
            step(session, 150, move |session| wait_view(session, next_context, what, ready, attempts - 1, next));
        }
    });
}
