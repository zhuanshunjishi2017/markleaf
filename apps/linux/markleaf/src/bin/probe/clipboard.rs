// 场景 clipboard:复制与粘贴在真实窗口里的闭环。系统剪贴板是真的:写进去,再读回来比对
// (探针只跑 Xvfb 的 X11 后端,那里本进程写的剪贴板读得回来)。
//   拷贝 / 拷贝为纯文本 / Markdown / HTML:内核导出选区,宿主按模式写剪贴板;
//   没有选区:状态栏「当前没有可复制的文本」,剪贴板不变;
//   复制链接地址;剪切:复制之后选区被删除;
//   粘贴文字、带格式的 Markdown、「粘贴为纯文本」、富文本、代码块里的字面插入、
//   源码模式下的字面插入、空剪贴板;
//   粘贴从文件管理器复制的图片文件、粘贴位图、键盘粘贴图片(内核的 pasteImage)、
//   设置指定了图片默认目录时的位图。
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    clipboard_mime_types, find_editor, js, read_clipboard, read_clipboard_html, select, set_clipboard_content, set_clipboard_text, step,
};
use super::{Scratch, Session};

include!("images_data.rs");

const MARKDOWN: &str =
    "第一段 **加粗** 正文,后面是[链接文字](https://example.com/a)。\n\n```js\nconsole.log(1);\n```\n\n第二段正文。\n";

/// 内核导出的加粗选区的 HTML 与 Markdown。
const BOLD_HTML: &str = "<strong>加粗</strong>";
const BOLD_MARKDOWN: &str = "**加粗**";

/// 编辑器里与复制粘贴相关的全部可见结果。
const STATE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor) return { loaded: false };
  const images = [...editor.querySelectorAll('img[data-markleaf-path]')];
  return {
    loaded: true,
    text: editor.textContent,
    bold: [...editor.querySelectorAll('strong, b')].map((node) => node.textContent),
    tables: editor.querySelectorAll('table').length,
    code: [...editor.querySelectorAll('pre code')].map((node) => node.textContent),
    images: images.map((image) => image.getAttribute('data-markleaf-path')),
    sizes: images.map((image) => image.complete ? [image.naturalWidth, image.naturalHeight] : null),
    // 源码模式的编辑器(CodeMirror);不在源码模式时为 null。
    source: (() => { const source = document.querySelector('.cm-content'); return source ? source.textContent : null; })(),
  };
})()"#;

/// 这次场景里各步共用的上下文。`scratch` 放在这里:临时目录要活到场景结束。
struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    webview: Rc<webkit::WebView>,
    /// 已保存文档的路径。
    document: PathBuf,
    /// 选图用的源文件:尺寸互不相同,靠「加载后的宽高」认出是哪一张。
    one: PathBuf,
    four: PathBuf,
    /// 复制的文件里那个不是图片的:粘贴时被忽略。
    other: PathBuf,
    /// 图片默认目录(与窗口共用同一份设置)。
    settings: Rc<RefCell<AppSettings>>,
    pictures: PathBuf,
}

impl Context {
    fn document_dir(&self) -> PathBuf {
        self.document.parent().expect("文档有目录").to_path_buf()
    }
}

/// 生成一张纯色的位图(粘贴位图用)。
fn bitmap(width: i32, height: i32) -> gtk::gdk::Texture {
    let stride = width as usize * 4;
    let bytes = vec![255u8; stride * height as usize];
    gtk::gdk::MemoryTexture::new(width, height, gtk::gdk::MemoryFormat::R8g8b8a8, &gtk::glib::Bytes::from_owned(bytes), stride).into()
}

/// 把一组文件放进剪贴板(文件管理器里「复制」之后剪贴板里的样子)。
fn set_file_list(paths: &[&Path]) {
    let files: Vec<gio::File> = paths.iter().map(gio::File::for_path).collect();
    let list = gtk::gdk::FileList::from_array(&files);
    set_clipboard_content(Some(&gtk::gdk::ContentProvider::for_value(&list.to_value())));
}

/// 引用形如 `./assets/clipboard-日期-时间.png` 的图片(粘贴位图插进来的)的引用。
fn clipboard_images(state: &serde_json::Value) -> Vec<&str> {
    fn is_clipboard_image(reference: &str) -> bool {
        let name = reference.rsplit('/').next().unwrap_or_default();
        let Some(stamp) = name.strip_prefix("clipboard-").and_then(|name| name.strip_suffix(".png")) else {
            return false;
        };
        // 同一秒内再粘一张时文件名带编号后缀(-2、-3…)。
        let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        let parts = stamp.split('-').collect::<Vec<_>>();
        let date_time = |date: &str, time: &str| date.len() == 8 && time.len() == 6 && digits(date) && digits(time);
        matches!(&parts[..], [date, time] if date_time(date, time)) || matches!(&parts[..], [date, time, serial] if date_time(date, time) && digits(serial))
    }
    state["images"]
        .as_array()
        .map(|images| images.iter().filter_map(|image| image.as_str()).filter(|reference| is_clipboard_image(reference)).collect())
        .unwrap_or_default()
}

/// 某张引用的图片加载后的尺寸。
fn size_of<'a>(state: &'a serde_json::Value, reference: &str) -> Option<&'a serde_json::Value> {
    let index = state["images"].as_array()?.iter().position(|image| image.as_str() == Some(reference))?;
    state["sizes"].get(index).filter(|size| !size.is_null())
}

/// 轮询编辑器状态直到 `ready` 成立(每 150ms 一次,最多 `attempts` 次)再继续。
fn wait_state(
    session: &Rc<Session>,
    context: Rc<Context>,
    what: &'static str,
    ready: impl Fn(&serde_json::Value) -> bool + 'static,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("编辑器没有在限定时间内出现:{what}"));
        return;
    }
    let next_context = context.clone();
    read_state(session, context, move |session, state| {
        if !ready(&state) {
            expect!(session, attempts > 1, "编辑器里没有出现应有的结果({what}):{state}");
            step(session, 150, move |session| wait_state(session, next_context, what, ready, attempts - 1, next));
            return;
        }
        next(session, next_context);
    });
}

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("建目录");
    }
    std::fs::write(path, bytes).expect("写文件");
}

/// 触发窗口的一条命令(与工具栏、菜单同一条路:win.command 动作)。
fn activate(window: &AppWindow, command: &str) {
    let action = window.gtk_window().lookup_action("command").expect("窗口没有 command 动作");
    action.activate(Some(&command.to_variant()));
}

/// 触发一条命令,等状态栏出现 `status` 再继续。
fn command(session: &Rc<Session>, context: Rc<Context>, id: &'static str, status: &'static str, next: impl FnOnce(&Rc<Session>) + 'static) {
    activate(&context.window, id);
    wait_status(session, context.window.clone(), status, 30, next);
}

/// 等状态栏出现 `status`(每 150ms 看一次)再继续。
fn wait_status(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    status: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("状态栏没有出现「{status}」,现在是「{}」", window.status_text()));
        return;
    }
    step(session, 150, move |session| {
        if window.status_text() == status {
            next(session);
        } else {
            wait_status(session, window, status, attempts - 1, next);
        }
    });
}

/// 读一次编辑器状态交给 `next`。`context` 按值传入:回调里还要接着用它的克隆。
fn read_state(session: &Rc<Session>, context: Rc<Context>, next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static) {
    js(session, context.webview.clone(), STATE, next);
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    // 界面语言定死,状态栏文案才有确定的名字。
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let scratch = Scratch::new("clipboard");
    let document = scratch.path().join("notes").join("doc.md");
    write(&document, MARKDOWN.as_bytes());
    let one = scratch.path().join("pictures").join("one.png");
    let four = scratch.path().join("pictures").join("four.png");
    let other = scratch.path().join("pictures").join("notes.md");
    write(&one, PNG_1X1);
    write(&four, PNG_4X2);
    write(&other, b"# not an image\n");
    // 位图的默认目录:在文档目录之外,引用得写成绝对路径。
    let pictures = scratch.path().join("pictures-dump");

    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.clipboard")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    let settings = Rc::new(RefCell::new(AppSettings::default()));
    settings.borrow_mut().display_language = "zh-Hans".to_string();
    let windows = Rc::new(RefCell::new(Vec::new()));
    let window = AppWindow::new(&app, &context, settings.clone(), windows.clone());
    // 走正常的打开流程:文档有路径,稍后粘贴位图时才有 assets 目录可放。
    window.open_document_in_tab(&document);
    window.present();
    windows.borrow_mut().push(window.clone());
    std::mem::forget(windows);

    step(session, 1500, move |session| {
        let Some(webview) = find_editor(window.gtk_window()).map(Rc::new) else {
            session.fail("窗口里找不到编辑器 WebView");
            return;
        };
        let context = Rc::new(Context {
            _scratch: scratch,
            window: window.clone(),
            webview: webview.clone(),
            document,
            one,
            four,
            other,
            settings,
            pictures,
        });
        wait_loaded(session, context.clone(), 60, copy_formatted);
    });
}

/// 等编辑器载入文档(加粗、链接、第二段都在)再继续。
fn wait_loaded(session: &Rc<Session>, context: Rc<Context>, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    if attempts == 0 {
        session.fail("编辑器没有在限定时间内载入文档");
        return;
    }
    let next_context = context.clone();
    read_state(session, context.clone(), move |session, state| {
        let ready = state["loaded"] == true
            && state["bold"] == serde_json::json!(["加粗"])
            && state["text"].as_str().is_some_and(|text| text.contains("链接文字") && text.contains("第二段正文。"));
        if !ready {
            expect!(session, attempts > 1, "编辑器里没有载入应有的内容:{state}");
            step(session, 150, move |session| wait_loaded(session, context, attempts - 1, next));
            return;
        }
        next(session, next_context);
    });
}

/// 1. 「拷贝」:纯文本与 HTML 一起写进剪贴板。
fn copy_formatted(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:拷贝");
    set_clipboard_text("stale-sentinel");
    select(session, context.webview.clone(), "加粗", 0, 2, move |session| {
        command(session, context.clone(), "copy", "已复制格式化内容", move |session| {
            read_clipboard(session, 10, move |session, text| {
                expect!(session, text == "加粗", "「拷贝」的纯文本应是选中的文字:{text:?}");
                expect!(session, clipboard_mime_types().iter().any(|mime| mime == "text/html"), "「拷贝」应在剪贴板里同时提供 HTML:{:?}", clipboard_mime_types());
                read_clipboard_html(session, 10, move |session, html| {
                    expect!(session, html.as_deref() == Some(BOLD_HTML), "「拷贝」的 HTML 应是选区序列化的结果:{html:?}");
                    copy_plain(session, context);
                });
            });
        });
    });
}

/// 2. 「拷贝为纯文本」:只有纯文本,不带 HTML。
fn copy_plain(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:拷贝为纯文本");
    command(session, context.clone(), "copyPlain", "已复制", move |session| {
        read_clipboard(session, 10, move |session, text| {
            expect!(session, text == "加粗", "「拷贝为纯文本」应是选中的文字:{text:?}");
            expect!(session, !clipboard_mime_types().iter().any(|mime| mime == "text/html"), "「拷贝为纯文本」不该带 HTML:{:?}", clipboard_mime_types());
            copy_markdown(session, context);
        });
    });
}

/// 3. 「拷贝为 Markdown」:选区序列化成 Markdown。
fn copy_markdown(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:拷贝为 Markdown");
    command(session, context.clone(), "copyMarkdown", "已复制", move |session| {
        read_clipboard(session, 10, move |session, text| {
            expect!(session, text == BOLD_MARKDOWN, "「拷贝为 Markdown」应是选区的 Markdown:{text:?}");
            copy_html(session, context);
        });
    });
}

/// 4. 「拷贝为 HTML」:HTML 源码作为纯文本。
fn copy_html(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:拷贝为 HTML");
    command(session, context.clone(), "copyHtml", "已复制 HTML", move |session| {
        read_clipboard(session, 10, move |session, text| {
            expect!(session, text == BOLD_HTML, "「拷贝为 HTML」应是选区的 HTML 源码:{text:?}");
            copy_empty(session, context);
        });
    });
}

/// 5. 没有选区:状态栏说明没有可复制的文本,剪贴板保持原样。
fn copy_empty(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:没有选区");
    select(session, context.webview.clone(), "加粗", 1, 1, move |session| {
        command(session, context.clone(), "copy", "当前没有可复制的文本", move |session| {
            read_clipboard(session, 10, move |session, text| {
                expect!(session, text == BOLD_HTML, "没有选区时剪贴板不该被改动:{text:?}");
                copy_link(session, context);
            });
        });
    });
}

/// 6. 复制链接地址:光标在链接上时,地址写进剪贴板。
fn copy_link(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:复制链接地址");
    set_clipboard_text("stale-sentinel");
    select(session, context.webview.clone(), "链接文字", 1, 1, move |session| {
        // 内核把光标所在的链接报给窗口(命令状态)需要一点时间。
        step(session, 500, move |session| {
            activate(&context.window, "copyLinkAddress");
            step(session, 300, move |session| {
                read_clipboard(session, 10, move |session, text| {
                    expect!(session, text == "https://example.com/a", "复制链接地址应写入链接的地址:{text:?}");
                    cut(session, context);
                });
            });
        });
    });
}

/// 7. 剪切:先复制,再删掉选区。
fn cut(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:剪切");
    select(session, context.webview.clone(), "第二段正文", 0, 4, move |session| {
        command(session, context.clone(), "cut", "已复制格式化内容", move |session| {
            read_clipboard(session, 10, move |session, text| {
                expect!(session, text == "第二段正", "剪切应把选中的文字写进剪贴板:{text:?}");
                read_state(session, context.clone(), move |session, state| {
                    expect!(session, !state["text"].as_str().unwrap_or_default().contains("第二段正文"), "剪切后选区应被删除:{state}");
                    expect!(session, state["text"].as_str().is_some_and(|text| text.ends_with("文。")), "选区之外的文字应保留:{state}");
                    paste_text(session, context);
                });
            });
        });
    });
}

/// 文档里的文字(状态里的 `text`),断言消息用不上时直接取出来比较。
fn text_of(state: &serde_json::Value) -> String {
    state["text"].as_str().unwrap_or_default().to_string()
}

/// 8. 「粘贴」:剪贴板里的文字按 Markdown 解析后插在光标处。
fn paste_text(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:粘贴文字");
    set_clipboard_text("stale-sentinel");
    // 光标放在「文」与「。」之间(上一段剪切后文档以「文。」结尾)。
    select(session, context.webview.clone(), "文。", 1, 1, move |session| {
        set_clipboard_text("粘贴的文字");
        command(session, context.clone(), "paste", "已粘贴 Markdown", move |session| {
            read_state(session, context.clone(), move |session, state| {
                expect!(session, text_of(&state).ends_with("文粘贴的文字。"), "粘贴的文字应插在光标处:{state}");
                paste_markup(session, context);
            });
        });
    });
}

/// 9. 带格式的 Markdown:解析之后带着格式。
fn paste_markup(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:粘贴带格式的 Markdown");
    set_clipboard_text("**粗体**");
    command(session, context.clone(), "paste", "已粘贴 Markdown", move |session| {
        read_state(session, context.clone(), move |session, state| {
            expect!(session, state["bold"].as_array().is_some_and(|bold| bold.iter().any(|text| text == "粗体")), "粘贴的 Markdown 应带着格式:{state}");
            expect!(session, !text_of(&state).contains("**"), "Markdown 标记不该留在正文里:{state}");
            paste_plain(session, context);
        });
    });
}

/// 10. 「粘贴为纯文本」:只读纯文本,可视模式下仍按 Markdown 解析(与两端一致)。
fn paste_plain(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:粘贴为纯文本");
    set_clipboard_text("**再粗一次**");
    command(session, context.clone(), "pastePlainText", "已粘贴 Markdown", move |session| {
        read_state(session, context.clone(), move |session, state| {
            expect!(session, state["bold"].as_array().is_some_and(|bold| bold.iter().any(|text| text == "再粗一次")), "可视模式下「粘贴为纯文本」仍按 Markdown 解析:{state}");
            paste_html(session, context);
        });
    });
}

/// 11. 剪贴板里有表格这类富文本:文本与 HTML 一起交给内核,内核按 HTML 粘贴。
fn paste_html(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:粘贴富文本");
    set_clipboard_text("stale-sentinel");
    let text = gtk::gdk::ContentProvider::for_value(&"一二".to_value());
    let html = gtk::gdk::ContentProvider::for_bytes("text/html", &gtk::glib::Bytes::from("<table><tbody><tr><td>一二</td></tr></tbody></table>".as_bytes()));
    set_clipboard_content(Some(&gtk::gdk::ContentProvider::new_union(&[text, html])));
    step(session, 300, move |session| {
        command(session, context.clone(), "paste", "已粘贴格式化内容", move |session| {
            read_state(session, context.clone(), move |session, state| {
                expect!(session, state["tables"] == 1, "富文本粘贴应插入表格:{state}");
                paste_literal_in_code(session, context);
            });
        });
    });
}

/// 12. 光标在代码块里:Markdown 不解析,按字面插入;内核报的是「退回纯文本」,状态栏照报。
fn paste_literal_in_code(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:代码块里的字面插入");
    select(session, context.webview.clone(), "console.log(1);", 0, 0, move |session| {
        set_clipboard_text("**字面**");
        command(session, context.clone(), "paste", "Markdown 格式不兼容，已作为纯文本粘贴", move |session| {
            read_state(session, context.clone(), move |session, state| {
                expect!(
                    session,
                    // code 元素的文字以语言按钮上的「js」开头。
                    state["code"].as_array().is_some_and(|code| code.iter().any(|line| line.as_str().is_some_and(|line| line.ends_with("**字面**console.log(1);")))),
                    "代码块里应按字面插入:{state}"
                );
                paste_in_source_mode(session, context);
            });
        });
    });
}

/// 13. 源码模式:按字面插入纯文本,状态栏报「已粘贴纯文本」。
fn paste_in_source_mode(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:源码模式下粘贴");
    let switched = context.clone();
    activate(&context.window, "sourceMode");
    wait_source(session, context.clone(), 40, move |session| {
        // 光标放到源码的开头(CodeMirror 的视图挂在内容节点上)。
        js(
            session,
            switched.webview.clone(),
            r#"(() => {
  const content = document.querySelector('.cm-content');
  const view = content && content.cmView ? content.cmView.view : null;
  if (!view) return { placed: false };
  view.dispatch({ selection: { anchor: 0 } });
  view.focus();
  return { placed: true };
})()"#,
            move |session, value| {
                expect!(session, value["placed"] == true, "没能把光标放进源码编辑器:{value}");
                set_clipboard_text("**字面**");
                activate(&switched.window, "paste");
                wait_status(session, switched.window.clone(), "已粘贴纯文本", 30, move |session| {
                    read_state(session, switched.clone(), move |session, state| {
                        expect!(session, state["source"].as_str().is_some_and(|text| text.starts_with("**字面**")), "源码模式应按字面插入:{state}");
                        // 退回可视模式再继续。
                        activate(&switched.window, "sourceMode");
                        wait_source_closed(session, switched.clone(), 60, paste_empty);
                    });
                });
            },
        );
    });
}

/// 等源码编辑器出现再继续。
fn wait_source(session: &Rc<Session>, context: Rc<Context>, attempts: u32, next: impl FnOnce(&Rc<Session>) + 'static) {
    if attempts == 0 {
        session.fail("源码编辑器没有出现");
        return;
    }
    let next_context = context.clone();
    read_state(session, context, move |session, state| {
        if state["source"].is_string() {
            step(session, 500, next);
            return;
        }
        expect!(session, attempts > 1, "源码编辑器没有出现:{state}");
        step(session, 150, move |session| wait_source(session, next_context, attempts - 1, next));
    });
}

/// 等源码编辑器收起(回到可视模式)再继续。
fn wait_source_closed(session: &Rc<Session>, context: Rc<Context>, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    if attempts == 0 {
        session.fail("源码编辑器没有收起");
        return;
    }
    let next_context = context.clone();
    read_state(session, context, move |session, state| {
        if state["source"].is_null() && state["loaded"] == true {
            step(session, 800, move |session| next(session, next_context));
            return;
        }
        expect!(session, attempts > 1, "源码编辑器没有收起:{state}");
        step(session, 150, move |session| wait_source_closed(session, next_context, attempts - 1, next));
    });
}

/// 14. 空剪贴板:状态栏说明没有可粘贴的内容,文档不变。
fn paste_empty(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:空剪贴板");
    set_clipboard_content(None);
    let before = context.clone();
    read_state(session, context.clone(), move |session, state| {
        let text_before = text_of(&state);
        activate(&before.window, "paste");
        wait_status(session, before.window.clone(), "剪贴板中没有可粘贴的内容", 30, move |session| {
            read_state(session, before.clone(), move |session, state| {
                expect!(session, text_of(&state) == text_before, "空剪贴板不该改动文档:之前 {text_before:?},现在 {state}");
                paste_files(session, before.clone());
            });
        });
    });
}

/// 15. 粘贴从文件管理器复制的文件:其中的图片逐张插入并报张数,其余文件忽略。
fn paste_files(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:粘贴复制的图片文件");
    // 光标放到第一段的文字里:图片插在光标处。
    select(session, context.webview.clone(), "正文", 0, 0, move |session| {
        set_file_list(&[&context.one, &context.other, &context.four]);
        step(session, 300, move |session| {
            let context = context.clone();
            activate(&context.window, "paste");
            wait_status(session, context.window.clone(), "已插入 2 张图片", 80, move |session| {
                wait_state(
                    session,
                    context.clone(),
                    "两张图片都插进来并加载出来",
                    |state| state["images"].as_array().is_some_and(|images| images.len() == 2) && state["sizes"].as_array().is_some_and(|sizes| sizes.iter().all(|size| !size.is_null())),
                    40,
                    move |session, context| {
                        read_state(session, context.clone(), move |session, state| {
                            // 图片在页面上的先后与插入先后不是一回事,按引用逐张对。
                            expect!(session, size_of(&state, "./assets/one.png") == Some(&serde_json::json!([1, 1])), "one.png 应拷进 assets 并加载(1×1):{state}");
                            expect!(session, size_of(&state, "./assets/four.png") == Some(&serde_json::json!([4, 2])), "four.png 应拷进 assets 并加载(4×2):{state}");
                            let assets = context.document_dir().join("assets");
                            expect!(session, std::fs::read(assets.join("one.png")).ok().as_deref() == Some(PNG_1X1), "assets/one.png 应与源文件一致");
                            expect!(session, std::fs::read(assets.join("four.png")).ok().as_deref() == Some(PNG_4X2), "assets/four.png 应与源文件一致");
                            // 不是图片的文件没有被拷进 assets。
                            expect!(session, !assets.join("notes.md").exists(), "不是图片的文件不该拷进 assets");
                            paste_files_unsupported(session, context);
                        });
                    },
                );
            });
        });
    });
}

/// 16. 复制的文件里没有图片:状态栏说明,文档不变。
fn paste_files_unsupported(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:复制的文件里没有图片");
    let before = context.clone();
    read_state(session, context.clone(), move |session, state| {
        let images_before = state["images"].clone();
        set_file_list(&[&before.other]);
        step(session, 300, move |session| {
            activate(&before.window, "paste");
            wait_status(session, before.window.clone(), "未找到可插入的图片", 30, move |session| {
                read_state(session, before.clone(), move |session, state| {
                    expect!(session, state["images"] == images_before, "没有图片的文件不该改动文档:{state}");
                    paste_bitmap(session, before.clone());
                });
            });
        });
    });
}

/// 17. 粘贴位图:存成 PNG(文件名 clipboard-日期-时间)放进文档目录的 assets/,插入引用。
fn paste_bitmap(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:粘贴位图");
    set_clipboard_content(Some(&gtk::gdk::ContentProvider::for_value(&bitmap(4, 4).to_value())));
    step(session, 300, move |session| {
        activate(&context.window, "paste");
        wait_status(session, context.window.clone(), "图片已插入文档", 40, move |session| {
            wait_state(
                session,
                context.clone(),
                "剪贴板位图插进来并加载出来",
                |state| clipboard_images(state).len() == 1 && state["sizes"].as_array().is_some_and(|sizes| sizes.iter().all(|size| !size.is_null())),
                40,
                move |session, context| {
                    read_state(session, context.clone(), move |session, state| {
                        let reference = clipboard_images(&state)[0];
                        expect!(session, reference.starts_with("./assets/clipboard-"), "位图应存进文档目录的 assets:{state}");
                        expect!(session, size_of(&state, reference) == Some(&serde_json::json!([4, 4])), "粘贴的位图应按原尺寸加载:{state}");
                        let file = context.document_dir().join(reference.strip_prefix("./").expect("相对引用以 ./ 开头"));
                        let bytes = std::fs::read(&file).expect("读出存下来的 PNG");
                        expect!(session, bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "存下来的应是 PNG:{bytes:02x?}");
                        paste_image_message(session, context);
                    });
                },
            );
        });
    });
}

/// 18. 键盘粘贴走 WebKit 的原生路径:内核在 paste 事件里发现图片时交给宿主(pasteImage),
///     宿主照样读剪贴板插入。宿主不接这条消息的话,粘贴截图没有任何反应。
fn paste_image_message(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:键盘粘贴图片");
    set_clipboard_content(Some(&gtk::gdk::ContentProvider::for_value(&bitmap(3, 2).to_value())));
    step(session, 300, move |session| {
        // 页面里造一个带图片的 paste 事件:内核只看事件里有没有图片项。
        js(
            session,
            context.webview.clone(),
            r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  const data = new DataTransfer();
  data.items.add(new File([new Uint8Array([137, 80, 78, 71])], 'image.png', { type: 'image/png' }));
  const event = new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true });
  const dispatched = editor.dispatchEvent(event);
  return { dispatched, prevented: event.defaultPrevented };
})()"#,
            move |session, value| {
                expect!(session, value["prevented"] == true, "内核应接下带图片的粘贴事件并交给宿主:{value}");
                wait_status(session, context.window.clone(), "图片已插入文档", 40, move |session| {
                    wait_state(
                        session,
                        context.clone(),
                        "第二张剪贴板图片插进来并加载出来",
                        |state| clipboard_images(state).len() == 2 && state["sizes"].as_array().is_some_and(|sizes| sizes.iter().all(|size| !size.is_null())),
                        40,
                        paste_default_directory,
                    );
                });
            },
        );
    });
}

/// 19. 设置指定了图片默认目录:位图不进 assets,存进默认目录,引用是绝对路径。
fn paste_default_directory(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 剪贴板场景:位图存进图片默认目录");
    {
        let mut settings = context.settings.borrow_mut();
        settings.clipboard_image_handling = "defaultDirectory".into();
        settings.image_default_directory = context.pictures.to_string_lossy().into_owned();
    }
    std::fs::create_dir_all(&context.pictures).expect("建默认目录");
    set_clipboard_content(Some(&gtk::gdk::ContentProvider::for_value(&bitmap(2, 3).to_value())));
    let assets_before = std::fs::read_dir(context.document_dir().join("assets")).map(|entries| entries.count()).unwrap_or(0);
    step(session, 300, move |session| {
        activate(&context.window, "paste");
        wait_status(session, context.window.clone(), "图片已插入文档", 40, move |session| {
            wait_state(
                session,
                context.clone(),
                "第三张剪贴板图片插进来并加载出来",
                |state| clipboard_images(state).len() == 3 && state["sizes"].as_array().is_some_and(|sizes| sizes.iter().all(|size| !size.is_null())),
                40,
                move |session, context| {
                    read_state(session, context.clone(), move |session, state| {
                        let prefix = context.pictures.to_string_lossy().into_owned();
                        let reference = clipboard_images(&state)
                            .into_iter()
                            .find(|reference| reference.starts_with(&prefix))
                            .unwrap_or_else(|| panic!("位图应存进设置的默认目录:{state}"));
                        expect!(session, size_of(&state, reference) == Some(&serde_json::json!([2, 3])), "按原尺寸加载:{state}");
                        expect!(session, Path::new(reference).is_file(), "默认目录里应有这个文件:{reference}");
                        let assets_after = std::fs::read_dir(context.document_dir().join("assets")).map(|entries| entries.count()).unwrap_or(0);
                        expect!(session, assets_after == assets_before, "设置了默认目录之后位图不该再进 assets:之前 {assets_before} 个,现在 {assets_after} 个");
                        println!("[probe] 剪贴板场景:全部通过");
                        session.finish(Ok(()));
                    });
                },
            );
        });
    });
}
