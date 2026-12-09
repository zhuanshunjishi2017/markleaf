// 场景 mermaid_save:「将图表另存为图片」在真实窗口里的闭环(对齐两端 saveMermaidAs)。
//   PNG:格式框 → 保存框(diagram.png)→ 内核出图 → 写出的文件是 PNG,尺寸合理;
//   SVG:同上,写出的文件根元素是 <svg>,带命名空间与图表里的节点;
//   扩展名与所选格式不符:不写文件,窗口弹出说明;
//   格式框里取消:不开保存框,不写文件。
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    activate_command, click_file_chooser_response, find_active_editor, find_button, focus_editor, js,
    message_dialog_headings, open_file_chooser, open_message_dialog, step, wait_alert, wait_file_chooser_closed,
    wait_status, with_file_chooser,
};
use super::{Scratch, Session};

/// 一张最小图表。围栏代码块载入时就是图表节点。
const MARKDOWN: &str = "# 图表\n\n```mermaid\ngraph TD\nA-->B\n```\n\n图表后面的一段正文。\n";

/// 格式框与保存框共用的标题。
const HEADING: &str = "将图表另存为图片";

/// 图表此刻的状态:在不在文档里、渲染出来没有、选中了没有。
const STATE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor || !editor.editor) return { loaded: false };
  const doc = editor.editor.state.doc;
  let pos = -1;
  for (let offset = 0, index = 0; index < doc.childCount; index++) {
    const node = doc.child(index);
    if (node.type.name === 'mermaid') { pos = offset; break; }
    offset += node.nodeSize;
  }
  const selection = editor.editor.state.selection;
  const dom = pos >= 0 ? editor.editor.view.nodeDOM(pos) : null;
  return {
    loaded: true,
    inDocument: pos >= 0,
    rendered: !!(dom && dom.querySelector && dom.querySelector('.markleaf-mermaid-view svg')),
    failed: !!(dom && dom.querySelector && dom.querySelector('.markleaf-mermaid-message')),
    selected: !!selection.node && selection.node.type.name === 'mermaid',
  };
})()"#;

struct Context {
    /// 临时目录(落点在里面);场景结束才清。
    _scratch: Rc<Scratch>,
    window: Rc<AppWindow>,
    webview: Rc<webkit::WebView>,
    /// 另存为的落点目录。
    out: PathBuf,
}

/// 落点目录里的文件名(排好序)。
fn written(context: &Context) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(&context.out)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// 等图表满足 `ready`(每 150ms 看一次,最多 `attempts` 次)再继续。
fn wait_state(
    session: &Rc<Session>,
    context: Rc<Context>,
    what: &'static str,
    ready: impl Fn(&serde_json::Value) -> bool + 'static,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if attempts == 0 {
        js(session, context.webview.clone(), STATE, move |session, state| {
            session.fail(format!("图表没有在限定时间内达到:{what};最后读到的状态:{state}"));
        });
        return;
    }
    js(session, context.webview.clone(), STATE, move |session, state| {
        if ready(&state) {
            next(session);
        } else {
            step(session, 150, move |session| wait_state(session, context, what, ready, attempts - 1, next));
        }
    });
}

/// 选中图表(节点选区)。位置在页面里按文档结构找,不写死。内核靠「页面选区变了」跟随:
/// 上一次也选中了同一张图表时,重选会被当成没有变化(见 widgets::place 的说明),
/// 所以先把选区挪到文档末尾的正文,再选图表。
/// 选中后等内核把它报成「选中且已渲染」:另存为的前提从那里读。
fn select_diagram(session: &Rc<Session>, context: Rc<Context>, next: impl FnOnce(&Rc<Session>) + 'static) {
    focus_editor(session, context.webview.clone(), move |session| {
        js(
            session,
            context.webview.clone(),
            r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor || !editor.editor) return { placed: false, reason: 'no editor' };
  const doc = editor.editor.state.doc;
  let found = -1;
  for (let offset = 0, index = 0; index < doc.childCount; index++) {
    const node = doc.child(index);
    if (node.type.name === 'mermaid') { found = offset; break; }
    offset += node.nodeSize;
  }
  if (found < 0) return { placed: false, reason: 'diagram not in document' };
  // 先挪到文档末尾的正文,再选图表:两次选区确实不同,内核才会上报。
  editor.editor.commands.focus(doc.content.size - 2);
  editor.editor.commands.setNodeSelection(found);
  const selection = editor.editor.state.selection;
  return { placed: !!selection.node && selection.node.type.name === 'mermaid', pos: found };
})()"#,
            move |session, value| {
                expect!(session, value["placed"] == true, "没能在编辑器里选中图表:{value}");
                wait_state(session, context, "图表被选中且已渲染", |state| state["selected"] == true && state["rendered"] == true, 60, next);
            },
        );
    });
}

/// 发出「将图表另存为图片」,等格式框弹出,点 `format` 按钮上的字(「PNG (2×)」或「SVG」)。
fn ask_format_then_pick(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    format: &'static str,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    activate_command(&window, "saveMermaidAs");
    wait_dialog_then(session, HEADING, 40, move |session, dialog| {
        // 两个格式按钮都在,取消也在。
        for label in ["PNG (2×)", "SVG", "取消"] {
            expect!(session, find_button(dialog.upcast_ref::<gtk::Widget>(), label).is_some(), "格式框里没有「{label}」按钮");
        }
        press(session, &dialog, format);
        next(session);
    });
}

/// 等标题为 `heading` 的 MessageDialog 弹出再继续;没弹出即场景失败。
fn wait_dialog_then(
    session: &Rc<Session>,
    heading: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, adw::MessageDialog) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("对话框「{heading}」没有弹出;开着的对话框:{:?}", message_dialog_headings()));
        return;
    }
    step(session, 150, move |session| match open_message_dialog(heading) {
        Some(dialog) => next(session, dialog),
        None => wait_dialog_then(session, heading, attempts - 1, next),
    });
}

/// 点 MessageDialog 上文字为 `label` 的按钮;没有这个按钮即场景失败。
fn press(session: &Rc<Session>, dialog: &adw::MessageDialog, label: &str) {
    let Some(button) = find_button(dialog.upcast_ref::<gtk::Widget>(), label) else {
        session.fail(format!("对话框里没有「{label}」按钮"));
        return;
    };
    button.emit_clicked();
}

/// 把保存框指到落点目录、填上 `name`,点「保存」;等它关掉再继续。
fn save_as(
    session: &Rc<Session>,
    context: Rc<Context>,
    name: &'static str,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    with_file_chooser(session, 40, move |session, dialog| {
        dialog.set_current_folder(Some(&gio::File::for_path(&context.out))).expect("切到落点目录");
        dialog.set_current_name(name);
        // 切目录、改名都要等选择框更新一轮才生效。
        step(session, 500, move |session| {
            click_file_chooser_response(session, &dialog, gtk::ResponseType::Accept);
            wait_file_chooser_closed(session, 20, next);
        });
    });
}

/// PNG 的尺寸:IHDR 固定在字节 16–23(宽、高各 4 字节大端)。不是 PNG 返回 None。
fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || &bytes[12..16] != b"IHDR" {
        return None;
    }
    Some((u32::from_be_bytes(bytes[16..20].try_into().ok()?), u32::from_be_bytes(bytes[20..24].try_into().ok()?)))
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    // 界面语言定死,对话框与状态栏文案才有确定的名字。
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let web_context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.mermaid-save")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    let settings = Rc::new(RefCell::new(AppSettings::default()));
    settings.borrow_mut().display_language = "zh-Hans".to_string();
    let windows = Rc::new(RefCell::new(Vec::new()));
    let window = AppWindow::new(&app, &web_context, settings, windows.clone());
    // 未命名文档 + 给定正文:不碰磁盘,直接得到一个载入好的标签。
    window.open_document_recovered(None, MARKDOWN.to_string());
    window.present();
    windows.borrow_mut().push(window.clone());
    std::mem::forget(windows);

    let scratch = Rc::new(Scratch::new("mermaid-save"));
    let out = scratch.path().join("out");
    std::fs::create_dir_all(&out).expect("建落点目录");
    let Some(webview) = find_active_editor(window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到编辑器 WebView");
        return;
    };
    let context = Rc::new(Context { _scratch: scratch, window, webview, out });
    // 图表载入后要渲染一阵(Mermaid 运行时是异步加载的)。
    wait_state(session, context.clone(), "图表载入并渲染", |state| state["inDocument"] == true && state["rendered"] == true, 300, move |session| {
        js(session, context.webview.clone(), STATE, move |session, state| {
            expect!(session, state["failed"] != true, "图表渲染失败:{state}");
            save_png(session, context);
        });
    });
}

/// 1. PNG:格式框点「PNG (2×)」,保存框的初始文件名是 diagram.png,写出的文件是 PNG。
fn save_png(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 图表场景:另存为 PNG");
    select_diagram(session, context.clone(), move |session| {
        ask_format_then_pick(session, context.window.clone(), "PNG (2×)", move |session| {
            with_file_chooser(session, 40, move |session, dialog| {
                expect!(
                    session,
                    dialog.current_name().as_deref() == Some("diagram.png"),
                    "保存框的初始文件名应是 diagram.png:{:?}",
                    dialog.current_name()
                );
                let filters = dialog.filters();
                expect!(session, filters.n_items() == 1, "保存框应只提供一种文件类型:{}", filters.n_items());
                save_as(session, context.clone(), "chart.png", move |session| {
                    wait_status(session, context.window.clone(), "图片已另存为", 80, move |session| {
                        let saved = context.out.join("chart.png");
                        let Ok(bytes) = std::fs::read(&saved) else {
                            session.fail(format!("没有写出 PNG:{}", saved.display()));
                            return;
                        };
                        let Some((width, height)) = png_dimensions(&bytes) else {
                            session.fail(format!("写出的不是 PNG(头 24 字节:{:02x?})", &bytes[..bytes.len().min(24)]));
                            return;
                        };
                        // 2 倍尺寸出图;再小的图表也有几十像素。
                        expect!(session, width > 0 && height > 0 && width < 32768 && height < 32768, "PNG 的尺寸不合理:{width}×{height}");
                        println!("[probe] 图表场景:PNG {}×{},{} 字节", width, height, bytes.len());
                        save_svg(session, context);
                    });
                });
            });
        });
    });
}

/// 2. SVG:格式框点「SVG」,保存框的初始文件名是 diagram.svg,写出的文件是带命名空间的 SVG。
fn save_svg(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 图表场景:另存为 SVG");
    select_diagram(session, context.clone(), move |session| {
        ask_format_then_pick(session, context.window.clone(), "SVG", move |session| {
            with_file_chooser(session, 40, move |session, dialog| {
                expect!(
                    session,
                    dialog.current_name().as_deref() == Some("diagram.svg"),
                    "保存框的初始文件名应是 diagram.svg:{:?}",
                    dialog.current_name()
                );
                save_as(session, context.clone(), "chart.svg", move |session| {
                    wait_status(session, context.window.clone(), "图片已另存为", 80, move |session| {
                        let saved = context.out.join("chart.svg");
                        let Ok(text) = std::fs::read_to_string(&saved) else {
                            session.fail(format!("没有写出 SVG,或它不是 UTF-8 文本:{}", saved.display()));
                            return;
                        };
                        expect!(session, starts_with_svg(&text), "写出的不是 SVG:{:?}", head(&text, 120));
                        expect!(session, text.contains("http://www.w3.org/2000/svg"), "SVG 缺少命名空间:{:?}", head(&text, 200));
                        expect!(session, text.contains('A') && text.contains('B'), "SVG 里没有图表的节点文字:{:?}", head(&text, 600));
                        println!("[probe] 图表场景:SVG {} 字节", text.len());
                        extension_mismatch(session, context);
                    });
                });
            });
        });
    });
}

/// 3. 扩展名与所选格式不符:选 PNG 却存成 .svg——不写文件,窗口弹出说明。
fn extension_mismatch(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 图表场景:扩展名与格式不符");
    select_diagram(session, context.clone(), move |session| {
        ask_format_then_pick(session, context.window.clone(), "PNG (2×)", move |session| {
            save_as(session, context.clone(), "wrong.svg", move |session| {
                wait_alert(session, context.window.clone(), "文件扩展名与所选图片格式不一致，请重新导出", 40, move |session, dialog| {
                    if let Some(button) = find_button(dialog.upcast_ref::<gtk::Widget>(), "好") {
                        button.emit_clicked();
                    }
                    step(session, 400, move |session| {
                        expect!(session, !context.out.join("wrong.svg").exists(), "扩展名不符时不该写文件");
                        expect!(session, written(&context) == ["chart.png", "chart.svg"], "扩展名不符后落点目录的内容变了:{:?}", written(&context));
                        cancel_format(session, context);
                    });
                });
            });
        });
    });
}

/// 4. 格式框里取消:不开保存框,不写文件。
fn cancel_format(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 图表场景:取消");
    select_diagram(session, context.clone(), move |session| {
        activate_command(&context.window, "saveMermaidAs");
        wait_dialog_then(session, HEADING, 40, move |session, dialog| {
            press(session, &dialog, "取消");
            // 给保存框留出足以弹出来的时间,再确认它没有弹。
            step(session, 800, move |session| {
                expect!(session, open_file_chooser().is_none(), "取消后不该开保存框");
                expect!(session, written(&context) == ["chart.png", "chart.svg"], "取消后不该写文件:{:?}", written(&context));
                println!("[probe] 图表场景:结束");
                session.finish(Ok(()));
            });
        });
    });
}

/// 写出的 SVG 是不是以 <svg> 为根(跳过 XML 声明;与宿主校验回包是同一条规则)。
fn starts_with_svg(text: &str) -> bool {
    let rest = text.trim_start_matches('\u{feff}').trim_start();
    let after_xml = match rest.strip_prefix("<?xml") {
        Some(after) => match after.find("?>") {
            Some(end) => after[end + 2..].trim_start(),
            None => return false,
        },
        None => rest,
    };
    after_xml.starts_with("<svg")
}

fn head(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}
