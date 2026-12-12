// 场景 encoding:状态栏编码菜单的三选一(对齐 macOS requestDocumentEncodingChange)。
//   有文件的文档换编码 → 「更改文档编码」:按此编码重新打开 / 转换并保存为此编码 / 取消。
//   1. 取消:什么都不变;
//   2. 按此编码重新打开:丢掉当前的读法,按新编码重读,文档干净,状态栏「已重新加载」;
//   3. 转换并保存为此编码:文件按新编码重写,文档干净;
//   4. 转换时当前内容写不进目标编码:不写,说明原因,编码退回,文件原样;
//   5. 重新打开可能乱码:先问一次,「继续重新加载」才读;
//   6. 只读文档不许换编码。
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    find_active_editor, find_editor, js, pick_status_choice, status_of, step, wait_message_dialogs_closed, with_message_dialog,
};
use super::{Scratch, Session};

/// 一份中文正文,好看出编码变了没有。
const ORIGINAL: &str = "第一段正文。\n\n第二段正文。\n";
/// 另一份文档:含一个目标编码写不进去的 emoji。
const WITH_EMOJI: &str = "带表情 😀 的正文。\n";

const STATE: &str = r#"(() => {
  const visual = document.querySelector('.ProseMirror');
  const source = document.querySelector('.cm-content');
  const shown = source && !source.closest('[hidden]') ? source : visual;
  return {
    loaded: !!visual,
    text: shown ? shown.textContent : '',
    bold: [...document.querySelectorAll('strong, b')].map((node) => node.textContent),
    italic: [...document.querySelectorAll('em, i')].map((node) => node.textContent),
  };
})()"#;

struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    document: PathBuf,
    /// 第二个文档:含一个目标编码写不进去的 emoji。
    other: PathBuf,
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

/// 活动标签的标题。
fn tab_title(context: &Context) -> String {
    super::widgets::tab_title(&context.window)
}

/// 点对话框上文字为 `label` 的按钮;没有这个按钮即场景失败。
fn press(session: &Rc<Session>, dialog: &adw::MessageDialog, label: &str) {
    super::widgets::press_dialog_button(session, dialog, label);
}

/// 状态栏的编码菜单按钮:弹出菜单里列着各个编码名的那个。
/// 不按它当前显示的文字找——那个文字就是被测对象。
fn encoding_button(context: &Context) -> Option<gtk::MenuButton> {
    super::widgets::find_all_of_type(context.window.gtk_window(), gtk::MenuButton::static_type())
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::MenuButton>().ok())
        .find(|button| {
            super::widgets::find_of_type(button.upcast_ref::<gtk::Widget>(), gtk::Popover::static_type())
                .is_some_and(|popover| super::widgets::find_label(&popover, "GB18030").is_some())
        })
}

/// 状态栏编码按钮此刻显示的编码名(UTF-8、GBK…)。
fn encoding_label(context: &Context) -> String {
    encoding_button(context)
        .and_then(|button| button.label())
        .map(|label| label.to_string())
        .unwrap_or_default()
}


/// 在状态栏编码菜单里选 `encoding`:点开此刻显示着某个编码名的按钮,点其中那一项。
/// 当前已经是这个编码时产品不回调,返回 false。
fn choose_encoding(context: &Context, encoding: &str) -> bool {
    encoding_button(context).is_some_and(|button| pick_status_choice(&button, encoding))
}


/// 触发一条菜单命令(与汉堡菜单同一条路)。
fn activate(window: &AppWindow, command: &str) {
    super::widgets::activate_command(window, command);
}

/// 等状态栏以 `status` 开头再继续(「已保存」后面跟着完整路径,只比开头)。
fn wait_status(
    session: &Rc<Session>,
    context: Rc<Context>,
    status: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    let after = context.clone();
    super::widgets::wait_status(session, context.window.clone(), status, attempts, move |session| next(session, after));
}



/// 在编码菜单里选 `encoding`,等「更改文档编码」弹出来,把对话框交出去。
fn ask_encoding(
    session: &Rc<Session>,
    context: Rc<Context>,
    encoding: &'static str,
    next: impl FnOnce(&Rc<Session>, adw::MessageDialog) + 'static,
) {
    expect!(session, choose_encoding(&context, encoding), "编码菜单里点不到 {encoding}");
    with_message_dialog(session, "更改文档编码", status_of(context.window.clone()), 40, next);
}

/// 选中编辑器里第一处包含 `needle` 的文字 `[start, end)`,等编辑器稳定下来再继续。
fn select_text(
    session: &Rc<Session>,
    context: Rc<Context>,
    webview: Rc<webkit::WebView>,
    needle: &'static str,
    start: u32,
    end: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    super::widgets::select(session, webview, needle, start, end, move |session| next(session, context));
}

/// 等窗口里正好有 `count` 个标签(每 150ms 看一次)。
fn wait_tab_count(
    session: &Rc<Session>,
    context: Rc<Context>,
    what: &'static str,
    count: usize,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("{what}:标签数没有变成 {count},现在是 {}", context.window.tab_paths().join(", ")));
        return;
    }
    step(session, 150, move |session| {
        if context.window.tab_paths().len() == count {
            next(session, context);
        } else {
            wait_tab_count(session, context, what, count, attempts - 1, next);
        }
    });
}

/// 等编辑器载入 `text`。
fn wait_loaded(
    session: &Rc<Session>,
    context: Rc<Context>,
    text: &'static str,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    wait_state(session, context, "文档载入", move |state| state["text"].as_str() == Some(text), 80, next);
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
    let scratch = Scratch::new("encoding");
    let document = scratch.path().join("notes").join("doc.md");
    write(&document, ORIGINAL.as_bytes());
    // 第二个文档(含 emoji)留给「写不进目标编码」与「可能乱码」两步。
    let other = scratch.path().join("notes").join("other.md");
    write(&other, WITH_EMOJI.as_bytes());

    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.encoding")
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
            other,
        });
        wait_loaded(session, context.clone(), "第一段正文。第二段正文。", |session, context| {
            expect!(session, encoding_label(&context) == "UTF-8", "刚打开的文档状态栏应显示 UTF-8:{}", encoding_label(&context));
            step_cancel(session, context);
        });
    });
}

/// 1. 取消:文件、编码、内容都不变。
fn step_cancel(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 编码场景:取消");
    let before = std::fs::read(&context.document).expect("读文件");
    ask_encoding(session, context.clone(), "GBK", move |session, dialog| {
        press(session, &dialog, "取消");
        wait_message_dialogs_closed(session, 20, move |session| {
            step(session, 500, move |session| {
                expect!(session, super::widgets::no_message_dialog_open(), "取消之后不该再弹别的框");
                expect!(session, std::fs::read(&context.document).is_ok_and(|bytes| bytes == before), "取消之后文件不该变");
                expect!(session, encoding_label(&context) == "UTF-8", "取消之后编码应还是 UTF-8:{}", encoding_label(&context));
                step_convert(session, context);
            });
        });
    });
}

/// 2. 转换并保存为此编码:文件按 UTF-16LE 重写,文档干净,状态栏编码跟着变。
fn step_convert(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 编码场景:转换并保存为此编码");
    // 加粗「第一段」:转换的东西里带上自己的修改。
    let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    select_text(session, context.clone(), webview, "第一段正文", 0, 4, |session, context| {
        activate(&context.window, "toggleBold");
        wait_state(session, context.clone(), "加粗生效", |state| state["bold"] == serde_json::json!(["第一段正"]), 40, move |session, context| {
            expect!(session, tab_title(&context).contains("•"), "加粗之后文档应是未保存的:{}", tab_title(&context));
            ask_encoding(session, context.clone(), "UTF-16LE", move |session, dialog| {
                // 文档有未保存的修改:正文该带上「直接读取会丢弃当前未保存的修改」那句警示。
                expect!(session, dialog.body().contains("直接读取会丢弃当前未保存的修改"), "有未保存修改时正文应警示:{}", dialog.body());
                press(session, &dialog, "转换并保存为此编码");
                wait_message_dialogs_closed(session, 20, move |session| {
                    wait_status(session, context.clone(), "已保存", 40, move |session, context| {
                        let on_disk = std::fs::read(&context.document).expect("读回文件");
                        // 事实一:这串字节不再是合法 UTF-8(中文字符的高字节后面跟着 0x00)。
                        assert_ne!(on_disk, ORIGINAL.as_bytes(), "文件应已被重写");
                        expect!(session, std::str::from_utf8(&on_disk).is_err(), "转换之后文件不该还是 UTF-8:{on_disk:02x?}");
                        // 事实二:按 UTF-16LE 读回来,是带加粗标记的原文。
                        let (decoded, _, had_errors) = encoding_rs::UTF_16LE.decode(&on_disk);
                        expect!(session, !had_errors, "文件应能按 UTF-16LE 读回:{on_disk:02x?}");
                        expect!(session, decoded.contains("**第一段正**文。") && decoded.ends_with("第二段正文。"), "按 UTF-16LE 读回应是带加粗标记的原文:{decoded:?}");
                        let title = tab_title(&context);
                        expect!(session, !title.contains("•"), "转换并保存之后文档应是干净的:{title}");
                        expect!(session, encoding_label(&context) == "UTF-16LE", "转换之后编码应是 UTF-16LE:{}", encoding_label(&context));
                        step_reopen_saved_utf16(session, context);
                    });
                });
            });
        });
    });
}

/// 2b. 自己写出的 UTF-16(不带 BOM)关掉再打开,要能认出来。认不出来的话会被当成
///     windows-1252,自己存的文件下次打开就是乱码。
fn step_reopen_saved_utf16(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 编码场景:重新打开自己写出的 UTF-16");
    let on_disk = std::fs::read(&context.document).expect("读回文件");
    expect!(session, !on_disk.starts_with(&[0xFF, 0xFE]), "写出的 UTF-16LE 不带 BOM");
    close_active_tab(session, context.clone(), 20, |session, context| {
        context.window.open_document_in_tab(&context.document);
        wait_tab_count(session, context.clone(), "重新打开的 UTF-16 文档", 1, 60, |session, context| {
            // 判据是事实:文字读对了(带加粗标记的原文的可见文字),编码显示 UTF-16LE。
            wait_loaded(session, context.clone(), "第一段正文。第二段正文。", |session, context| {
                expect!(session, encoding_label(&context) == "UTF-16LE", "无 BOM 的 UTF-16LE 文件重新打开应认成 UTF-16LE:{}", encoding_label(&context));
                read_state(session, context.clone(), move |session, state| {
                    expect!(session, state["bold"] == serde_json::json!(["第一段正"]), "加粗应还在:{state}");
                    expect!(session, !tab_title(&context).contains("•"), "重新打开的文档应是干净的:{}", tab_title(&context));
                    step_garble(session, context);
                });
            });
        });
    });
}

/// 3. 重新打开可能乱码:先问一次。文件此刻是 UTF-16LE,按 UTF-8 读解不出来。
///    风险框里「取消」什么都不变;「继续重新加载」才真的按 UTF-8 读。
fn step_garble(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 编码场景:编码可能导致乱码");
    let before = std::fs::read(&context.document).expect("读文件");
    ask_encoding(session, context.clone(), "UTF-8", move |session, dialog| {
        press(session, &dialog, "按此编码重新打开");
        with_message_dialog(session, "编码可能导致乱码", status_of(context.window.clone()), 40, move |session, dialog| {
            expect!(session, dialog.body().contains("UTF-8"), "风险框应点明是哪个编码:{}", dialog.body());
            press(session, &dialog, "取消");
            wait_message_dialogs_closed(session, 20, move |session| {
                step(session, 500, move |session| {
                    expect!(session, super::widgets::no_message_dialog_open(), "风险框里取消之后不该再有别的框");
                    expect!(session, encoding_label(&context) == "UTF-16LE", "风险框里取消之后编码不该变:{}", encoding_label(&context));
                    expect!(session, std::fs::read(&context.document).is_ok_and(|bytes| bytes == before), "取消之后文件不该变");
                    read_state(session, context.clone(), move |session, state| {
                        expect!(session, state["bold"] == serde_json::json!(["第一段正"]), "取消之后编辑器里的内容不该变:{state}");
                        garble_continue(session, context);
                    });
                });
            });
        });
    });
}

/// 3b. 风险框里「继续重新加载」:按 UTF-8 读,读出来带着解不出的替换字符,文档干净。
fn garble_continue(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 编码场景:继续重新加载");
    ask_encoding(session, context.clone(), "UTF-8", move |session, dialog| {
        press(session, &dialog, "按此编码重新打开");
        with_message_dialog(session, "编码可能导致乱码", status_of(context.window.clone()), 40, move |session, dialog| {
            press(session, &dialog, "继续重新加载");
            // 真按 UTF-8 读 UTF-16LE 的字节:正文里有替换字符,原来的加粗没了。
            wait_state(session, context.clone(), "按 UTF-8 重读", |state| {
                state["bold"].as_array().is_some_and(Vec::is_empty) && state["text"].as_str().is_some_and(|text| text.contains('\u{FFFD}'))
            }, 60, move |session, context| {
                expect!(session, encoding_label(&context) == "UTF-8", "继续重新加载之后编码应是 UTF-8:{}", encoding_label(&context));
                let title = tab_title(&context);
                expect!(session, !title.contains("•"), "重新加载之后文档应是干净的:{title}");
                wait_status(session, context.clone(), "已重新加载", 20, move |session, context| {
                    step_reopen(session, context);
                });
            });
        });
    });
}

/// 关掉活动标签,等它从标签表里消失。
fn close_active_tab(
    session: &Rc<Session>,
    context: Rc<Context>,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    activate(&context.window, "closeCurrentTab");
    if attempts == 0 {
        session.fail(format!("标签没有关掉:{}", context.window.tab_paths().join(", ")));
        return;
    }
    step(session, 150, move |session| {
        if context.window.tab_paths().is_empty() {
            next(session, context);
        } else {
            close_active_tab(session, context, attempts - 1, next);
        }
    });
}

/// 4. 按此编码重新打开(没有乱码风险):按新编码重读磁盘,没保存的修改丢掉,文档干净。
///    文件换成 GBK 字节的原文(打开时探测为 GBK),再按 GB18030 重读:GBK 是它的子集,
///    读出来还是原文。UTF-8 的中文按 GBK 读是会解出替换字符的,那属于第 3 步的风险框。
fn step_reopen(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 编码场景:按此编码重新打开");
    expect!(session, context.window.tab_paths().len() == 1, "此时应只有一个标签:{}", context.window.tab_paths().join(", "));
    close_active_tab(session, context.clone(), 20, |session, context| {
        let gbk = markleaf::documents::controller::EncodingDecision::from_menu_choice("GBK").expect("GBK");
        write(&context.document, &gbk.encode(ORIGINAL));
        // 打开是异步的:文件在后台线程读,回到主循环才建标签页。等标签页出现再找编辑器。
        context.window.open_document_in_tab(&context.document);
        wait_tab_count(session, context.clone(), "重新打开的文档", 1, 60, |session, context| {
            wait_loaded(session, context.clone(), "第一段正文。第二段正文。", |session, context| {
                expect!(session, encoding_label(&context) == "GBK", "GBK 文件打开后编码应显示 GBK:{}", encoding_label(&context));
                let before = std::fs::read(&context.document).expect("读文件");
                let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
                    session.fail("窗口里找不到活动标签的编辑器");
                    return;
                };
                // 倾斜「第二」:重读之后它应当消失。
                select_text(session, context.clone(), webview, "第二段正文", 0, 2, |session, context| {
                    activate(&context.window, "toggleItalic");
                    wait_state(session, context.clone(), "倾斜生效", |state| state["italic"] == serde_json::json!(["第二"]), 40, move |session, context| {
                        expect!(session, tab_title(&context).contains("•"), "倾斜之后文档应是未保存的:{}", tab_title(&context));
                        // 普通保存也必须保护原编码，不能把新输入的字符替换成 HTML 实体。
                        let editor = Rc::new(find_active_editor(context.window.gtk_window()).expect("active editor"));
                        js(session, editor, r#"JSON.stringify(document.execCommand("insertText", false, "😀"))"#, move |session, _| {
                            wait_state(session, context.clone(), "输入表情", |state| state["text"].as_str().is_some_and(|s| s.contains('😀')), 40, move |session, context| {
                                activate(&context.window, "save");
                                wait_status(session, context.clone(), "当前内容无法无损转换为 GBK。", 40, move |session, context| {
                                    expect!(session, tab_title(&context).contains("•"), "保存失败不应清除未保存标记");
                                    expect!(session, std::fs::read(&context.document).unwrap() == before, "保存失败不应修改文件");
                                    reopen_gb18030(session, context, before);
                                });
                            });
                        });
                    });
                });
            });
        });
    });
}

fn reopen_gb18030(session: &Rc<Session>, context: Rc<Context>, before: Vec<u8>) {
    ask_encoding(session, context.clone(), "GB18030", move |session, dialog| {
        press(session, &dialog, "按此编码重新打开");
        // 不该弹风险框:直接重读。判据是事实——倾斜没了(读的是磁盘内容)、文字还是原文、标题干净。
        wait_state(session, context.clone(), "按 GB18030 重读", |state| state["italic"].as_array().is_some_and(Vec::is_empty), 60, move |session, context| {
            expect!(session, super::widgets::no_message_dialog_open(), "GBK 的字节按 GB18030 读不该报乱码风险");
            expect!(session, !tab_title(&context).contains("•"), "按新编码重读之后文档应是干净的:{}", tab_title(&context));
            expect!(session, encoding_label(&context) == "GB18030", "重读之后编码应是 GB18030:{}", encoding_label(&context));
            expect!(session, std::fs::read(&context.document).is_ok_and(|bytes| bytes == before), "重新打开只读不写,文件不该变");
            wait_status(session, context.clone(), "已重新加载", 20, move |session, context| {
                step_unrepresentable(session, context);
            });
        });
    });
}

/// 5. 转换时当前内容写不进目标编码:不写,说明原因,编码退回,文件原样,文档仍干净。
fn step_unrepresentable(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 编码场景:当前内容无法无损转换");
    // 另开一份含 emoji 的文档:GBK 之外的 ASCII 写不进 emoji。
    context.window.open_document_in_tab(&context.other);
    wait_tab_count(session, context.clone(), "含 emoji 的文档", 2, 60, |session, context| {
    wait_loaded(session, context.clone(), "带表情 😀 的正文。", |session, context| {
        let before = std::fs::read(&context.other).expect("读文件");
        ask_encoding(session, context.clone(), "US-ASCII", move |session, dialog| {
            press(session, &dialog, "转换并保存为此编码");
            wait_message_dialogs_closed(session, 20, move |session| {
                wait_status(session, context.clone(), "当前内容无法无损转换为 US-ASCII。", 20, move |session, context| {
                    expect!(session, std::fs::read(&context.other).is_ok_and(|bytes| bytes == before), "写不进去就不该动文件");
                    expect!(session, encoding_label(&context) == "UTF-8", "写不进去时编码应退回 UTF-8:{}", encoding_label(&context));
                    // 文档打开后没改过:转换失败不该把它标成未保存。
                    expect!(session, !tab_title(&context).contains("•"), "转换失败不该把干净的文档标脏:{}", tab_title(&context));
                    // 状态栏那句话不该被之后的「已加载」之类盖掉。
                    step(session, 600, move |session| {
                        expect!(session, context.window.status_text() == "当前内容无法无损转换为 US-ASCII。", "说明应留在状态栏:{:?}", context.window.status_text());
                        step_read_only(session, context);
                    });
                });
            });
        });
    });
    });
}

/// 6. 只读文档不许换编码:选了没有反应,不弹框,编码不变。
fn step_read_only(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 编码场景:只读文档不能换编码");
    // 文档是干净的:进只读不会问要不要保存。
    activate(&context.window, "toggleReadOnlyMode");
    step(session, 600, move |session| {
        expect!(session, tab_title(&context).ends_with("只读"), "进入只读后标题应以「只读」结尾:{}", tab_title(&context));
        expect!(session, choose_encoding(&context, "GBK"), "编码菜单里点不到 GBK");
        step(session, 800, move |session| {
            expect!(session, super::widgets::no_message_dialog_open(), "只读文档换编码不该弹「更改文档编码」");
            expect!(session, encoding_label(&context) == "UTF-8", "只读文档的编码不该变:{}", encoding_label(&context));
            println!("[probe] 编码场景:全部通过");
            session.finish(Ok(()));
        });
    });
}
