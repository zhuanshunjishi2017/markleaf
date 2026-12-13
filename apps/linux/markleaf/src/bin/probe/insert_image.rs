// 场景 insert_image:图片命令在真实窗口里的闭环。文件选择框是真的开起来,再由探针选文件、
// 确认或取消(探针启动时关掉了桌面 portal,gtk::FileDialog 回落成进程内的 GtkFileChooserDialog)。
//   插入本地图片(文档已保存):拷进文档目录 assets/,引用是相对路径 ./assets/…,图片能加载;
//             同名文件再插一次不覆盖,编号成 -2;关闭后焦点回到编辑器;
//   更换图片:发的是 changeImage——图片数量不变,选中的那张地址换成新图;
//   改名成 .png 的文本:状态栏「不支持此图片格式」,文档与 assets 都不变;
//   取消文件选择框:文档不变,焦点回到编辑器;
//   插入来自互联网的图片:「插入」只在 http/https 地址下可用,确认后只写引用,已有的图不受影响;
//   将图片另存为:保存框带着识别出的扩展名,写出的文件与原图逐字节一致;
//   文档未保存时插入:不拷,引用原位置,状态栏说明「文档未保存…」。
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    click_file_chooser_response, find_active_editor, find_button, find_editor, find_of_type, focus_editor, focus_is,
    focused_name, js, select, step, wait_closed, wait_file_chooser_closed, with_dialog, with_file_chooser,
};
use super::{Scratch, Session};

include!("images_data.rs");

/// 编辑器里与图片相关的全部可见结果。
const STATE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor) return { loaded: false };
  const images = [...editor.querySelectorAll('img[data-markleaf-path]')];
  return {
    loaded: true,
    // 引用写进 Markdown 的样子(内核记在 data-markleaf-path 上)。
    images: images.map((image) => image.getAttribute('data-markleaf-path')),
    // 图片是否真的加载到了(相对引用按文档目录解析,经 markleaf-asset:// 取回)。
    sizes: images.map((image) => image.complete ? [image.naturalWidth, image.naturalHeight] : null),
    // 选区所在的节点类型:更换图片前后选中的都是那张图。
    selection: editor.editor ? editor.editor.state.selection.toJSON() : null,
    active: document.activeElement === editor,
  };
})()"#;

/// 触发窗口的一条命令(与工具栏、菜单同一条路:win.command 动作)。
fn activate(window: &AppWindow, command: &str) {
    let action = window.gtk_window().lookup_action("command").expect("窗口没有 command 动作");
    action.activate(Some(&command.to_variant()));
}

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("建目录");
    }
    std::fs::write(path, bytes).expect("写文件");
}

/// 轮询编辑器状态直到 `ready` 成立(每 150ms 一次,最多 `attempts` 次)再继续。
fn wait_state(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    what: &'static str,
    ready: impl Fn(&serde_json::Value) -> bool + 'static,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("编辑器没有在限定时间内出现:{what}"));
        return;
    }
    js(
        session,
        webview.clone(),
        STATE,
        move |session, state| {
            if !ready(&state) {
                expect!(session, attempts > 1, "编辑器里没有出现应有的结果({what}):{state}");
                step(session, 150, move |session| wait_state(session, webview, what, ready, attempts - 1, next));
                return;
            }
            next(session);
        },
    );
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
        session.fail(format!("状态栏没有出现「{status}」"));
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

/// 在打开的文件选择框里选中 `file`、点「打开」,等它关掉再继续。
/// 选中要等:选择框先切到文件所在目录、载入之后才更新选中项,紧接着点「打开」会拿不到文件。
fn choose_file(
    session: &Rc<Session>,
    dialog: &gtk::FileChooserDialog,
    file: &Path,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    dialog.set_file(&gio::File::for_path(file)).expect("在文件选择框里选中文件");
    // glib 对象的克隆是引用共享:稍后点按钮时要拿的仍是同一个对话框。
    let dialog = dialog.clone();
    step(session, 500, move |session| {
        click_file_chooser_response(session, &dialog, gtk::ResponseType::Accept);
        wait_file_chooser_closed(session, 20, next);
    });
}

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
    /// 另存为的落点目录。
    out: PathBuf,
}

impl Context {
    fn document_dir(&self) -> PathBuf {
        self.document.parent().expect("文档有目录").to_path_buf()
    }

    fn assert_focus_on_editor(self: &Rc<Self>, session: &Rc<Session>, when: &'static str) -> bool {
        let focused = focus_is(self.window.gtk_window(), self.webview.as_ref());
        if !focused {
            session.fail(format!("{when}后键盘焦点应回到编辑器,实际在 {}", focused_name(self.window.gtk_window())));
        }
        focused
    }
}

/// 读一次编辑器状态交给 `next`。`context` 按值传入:回调里还要接着用它的克隆
/// (做成借用 `self` 的方法时,回调按值拿走 `context` 会和这次借用冲突)。
fn read_state(session: &Rc<Session>, context: Rc<Context>, next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static) {
    js(session, context.webview.clone(), STATE, next);
}

/// 引用为 `src` 的图片加载后的尺寸;文档里没有这张图时返回 None。
///
/// 按引用找,不按「第 n 张」:图片在页面上的先后与插入先后不是一回事(后插的可能排在前面),
/// 断言写成下标会认错图。
fn size_of<'a>(state: &'a serde_json::Value, src: &str) -> Option<&'a serde_json::Value> {
    let images = state["images"].as_array()?;
    images
        .iter()
        .position(|image| image.as_str() == Some(src))
        .and_then(|index| state["sizes"].get(index))
        .filter(|size| !size.is_null())
}

/// 文档里图片的数量。
fn image_count(state: &serde_json::Value) -> usize {
    state["images"].as_array().map_or(0, Vec::len)
}

/// 把文档里第 `n` 张图片(`src` 等于 `src`)选成内核的节点选区(更换图片、另存为的前提),
/// 等内核把命令状态报给窗口之后再继续。
///
/// 按引用找,不按「页面上第 n 个 `<img>`」:相邻图片的节点视图可能共用一个外层 DOM,
/// 按 DOM 找会认错。图片是文档的顶层块,逐个顶层子节点数过去就是它的位置。
fn select_image(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    src: &'static str,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    focus_editor(session, webview.clone(), move |session| {
        let script = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor) return { placed: false, reason: 'no editor' };
  const doc = editor.editor.state.doc;
  let found = -1;
  doc.forEach((node, offset) => {
    if (found >= 0) return;
    if (node.type.name === 'image' && node.attrs.src === __SRC__) found = offset;
  });
  if (found < 0) return { placed: false, reason: 'image not in document' };
  editor.editor.commands.setNodeSelection(found);
  const selection = editor.editor.state.selection;
  // 节点选区上有 `node`:看它是不是那张图片。(不看 `selection.type`:它不是给这个用的。)
  const placed = !!selection.node && selection.node.type.name === 'image' && selection.node.attrs.src === __SRC__;
  return { placed, pos: found, src: selection.node ? selection.node.attrs.src : null };
})()"#
        .replace("__SRC__", &serde_json::to_string(src).expect("字符串总能序列化成 JSON"));
        js(
            session,
            webview,
            &script,
            move |session, value| {
                expect!(session, value["placed"] == true, "没能在编辑器里选中图片 {src}:{value}");
                // 内核随后把新的命令状态报给窗口(更换图片、另存为从那里读当前地址)。
                step(session, 350, next);
            },
        );
    });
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
    let scratch = Scratch::new("insert-image");
    let document = scratch.path().join("notes").join("doc.md");
    // 源图片放在文档目录之外:拷进 assets 才会得到相对引用。
    let one = scratch.path().join("pictures").join("one.png");
    let four = scratch.path().join("pictures").join("four.png");
    write(&one, PNG_1X1);
    write(&four, PNG_4X2);
    // 文档本身是真实文件:相对引用按它的目录解析,拷进 assets 也要有目录可拷。
    write(&document, "第一段正文。\n\n第二段正文。\n".as_bytes());

    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.insertimage")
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
    // 走正常的打开流程:文档有路径,登记了图片目录。读取在后台线程,标签稍后才建出来。
    window.open_document_in_tab(&document);
    window.present();
    windows.borrow_mut().push(window.clone());
    std::mem::forget(windows);

    // 另存为的落点目录要先建出来:选择框对不存在的目录会置之不理,停在当前目录。
    let out = scratch.path().join("out");
    std::fs::create_dir_all(&out).expect("建落点目录");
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
            out,
        });
        wait_state(
            session,
            webview,
            "载入的文档(两段正文,没有图片)",
            |state| state["loaded"] == true && state["images"] == serde_json::json!([]),
            60,
            move |session| insert_saved(session, context),
        );
    });
}

/// 1. 文档已保存时插入本地图片:拷进 assets/,引用是相对路径,图片能加载。
fn insert_saved(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 图片场景:文档已保存,插入本地图片");
    activate(&context.window, "insertImage");
    with_file_chooser(session, 40, move |session, dialog| {
        let file = context.one.clone();
        choose_file(session, &dialog, &file, move |session| {
            wait_status(session, context.window.clone(), "图片已插入文档", 30, move |session| {
                read_state(session, context.clone(), move |session, state| {
                    expect!(session, image_count(&state) == 1, "文档里应有一张图片:{state}");
                    expect!(session, state["images"][0] == "./assets/one.png", "引用应是相对路径 ./assets/one.png:{state}");
                    // 图片真的加载到了:尺寸是 one.png 的 1×1。
                    expect!(session, size_of(&state, "./assets/one.png") == Some(&serde_json::json!([1, 1])), "拷进 assets 的图片应能加载(1×1):{}", state["sizes"]);
                    let copied = context.document_dir().join("assets").join("one.png");
                    expect!(session, std::fs::read(&copied).ok().as_deref() == Some(PNG_1X1), "图片应被拷到 {}", copied.display());
                    // 交还焦点等界面安定之后才发生(关闭通知后约 80ms),这里再等一会儿。
                    step(session, 400, move |session| {
                        if context.assert_focus_on_editor(session, "文件选择框关闭") {
                            same_name_again(session, context);
                        }
                    });
                });
            });
        });
    });
}

/// 2. 同名文件再插一次:不覆盖,编号成 -2。
fn same_name_again(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 图片场景:同名文件再插一次");
    activate(&context.window, "insertImage");
    with_file_chooser(session, 40, move |session, dialog| {
        let file = context.one.clone();
        choose_file(session, &dialog, &file, move |session| {
            wait_state(
                session,
                context.webview.clone(),
                "第二张图片(编号成 -2)",
                |state| state["images"].as_array().is_some_and(|images| images.len() == 2),
                30,
                move |session| {
                    read_state(session, context.clone(), move |session, state| {
                        expect!(session, size_of(&state, "./assets/one-2.png").is_some(), "同名文件应编号成 ./assets/one-2.png:{state}");
                        let assets = context.document_dir().join("assets");
                        expect!(session, std::fs::read(assets.join("one-2.png")).ok().as_deref() == Some(PNG_1X1), "编号的落点应有一份拷贝");
                        // 第一份没有被覆盖。
                        expect!(session, std::fs::read(assets.join("one.png")).ok().as_deref() == Some(PNG_1X1), "第一份拷贝应原样保留");
                        change_image(session, context);
                    });
                },
            );
        });
    });
}

/// 3. 更换图片:发的是 changeImage,图片数量不变,选中的那张地址换成新图。
fn change_image(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 图片场景:更换图片");
    select_image(session, context.webview.clone(), "./assets/one.png", move |session| {
        activate(&context.window, "changeImage");
        with_file_chooser(session, 40, move |session, dialog| {
            expect!(session, !dialog.selects_multiple(), "更换图片应只允许单选");
            let file = context.four.clone();
            choose_file(session, &dialog, &file, move |session| {
                wait_status(session, context.window.clone(), "图片已更换", 30, move |session| {
                    read_state(session, context.clone(), move |session, state| {
                        // 之前 Linux 把「更换」错接成插入新图:图片会多出一张。
                        expect!(session, image_count(&state) == 2, "更换图片不该多出图片:{state}");
                        // 选中的那张换成了新图,另一张原样保留。
                        expect!(session, size_of(&state, "./assets/one.png").is_none(), "被更换的图片不该还留着旧地址:{state}");
                        expect!(session, size_of(&state, "./assets/four.png") == Some(&serde_json::json!([4, 2])), "换上的图片应是 four.png(4×2):{state}");
                        expect!(session, size_of(&state, "./assets/one-2.png") == Some(&serde_json::json!([1, 1])), "没被选中的图片不该受影响:{state}");
                        expect!(session, state["selection"]["type"] == "node", "更换后选区应仍在图片上:{}", state["selection"]);
                        unsupported_format(session, context);
                    });
                });
            });
        });
    });
}

/// 4. 改名成 .png 的文本:拒掉,状态栏报「不支持此图片格式」。
fn unsupported_format(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 图片场景:改名成 .png 的文本");
    let fake = context.document_dir().join("..").join("pictures").join("fake.png");
    write(&fake, b"not an image");
    activate(&context.window, "insertImage");
    with_file_chooser(session, 40, move |session, dialog| {
        choose_file(session, &dialog, &fake, move |session| {
            wait_status(session, context.window.clone(), "不支持此图片格式", 30, move |session| {
                read_state(session, context.clone(), move |session, state| {
                    expect!(session, image_count(&state) == 2, "假图片不该进文档:{state}");
                    expect!(session, !context.document_dir().join("assets").join("fake.png").exists(), "假图片不该被拷进 assets");
                    cancel_chooser(session, context);
                });
            });
        });
    });
}

/// 5. 取消文件选择框:文档不变,焦点回到编辑器。
fn cancel_chooser(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 图片场景:取消文件选择框");
    activate(&context.window, "insertImage");
    with_file_chooser(session, 40, move |session, dialog| {
        click_file_chooser_response(session, &dialog, gtk::ResponseType::Cancel);
        wait_file_chooser_closed(session, 20, move |session| {
            // 等焦点交还安定下来。
            step(session, 400, move |session| {
                read_state(session, context.clone(), move |session, state| {
                    expect!(session, image_count(&state) == 2, "取消后文档里不该多出图片:{state}");
                    if context.assert_focus_on_editor(session, "取消文件选择框") {
                        image_url(session, context);
                    }
                });
            });
        });
    });
}

/// 6. 插入来自互联网的图片:「插入」只在合法地址下可用,确认后只写引用。
fn image_url(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 图片场景:插入来自互联网的图片");
    // 先把光标放回正文。上一步之后选中的仍是一张图片,而选中图片时插入会替换掉那张图
    // (与选中一段文字再插入会替换那段文字同理);这一步要验的是「新增」,得从文本光标开始。
    select(session, context.webview.clone(), "第二段正文", 2, 2, move |session| {
        activate(&context.window, "insertImageFromUrl");
        with_dialog(session, context.window.clone(), move |session, dialog| {
            expect!(session, dialog.heading().as_deref() == Some("插入来自互联网的图片"), "对话框标题应是「插入来自互联网的图片」:{:?}", dialog.heading());
            let Some(field) = find_of_type(&dialog, adw::EntryRow::static_type()).and_then(|widget| widget.downcast::<adw::EntryRow>().ok()) else {
                session.fail("对话框里没有输入框");
                return;
            };
            let Some(insert) = find_button(&dialog, "插入") else {
                session.fail("对话框里没有「插入」按钮");
                return;
            };
            expect!(session, field.text().is_empty(), "地址框应是空的:{}", field.text());
            expect!(session, !insert.is_sensitive(), "地址空着时「插入」不该可用");
            field.set_text("ftp://example.com/a.png");
            expect!(session, !insert.is_sensitive(), "非 http/https 地址时「插入」不该可用");
            field.set_text("https://example.com/a.png");
            expect!(session, insert.is_sensitive(), "合法地址后「插入」应可用");
            insert.emit_clicked();
            wait_closed(session, context.window.clone(), context.webview.clone(), 15, move |session| {
                wait_state(
                    session,
                    context.webview.clone(),
                    "第三张图片(网络图片)",
                    |state| image_count(state) == 3,
                    30,
                    move |session| {
                        read_state(session, context.clone(), move |session, state| {
                            // 只写引用,不下载:地址原样进文档。
                            let online = state["images"].as_array().is_some_and(|images| images.iter().any(|image| image == "https://example.com/a.png"));
                            expect!(session, online, "网络图片只写引用:{state}");
                            // 原来的两张原样保留。
                            expect!(session, size_of(&state, "./assets/four.png") == Some(&serde_json::json!([4, 2])), "插入网络图片不该动已有的图片:{state}");
                            expect!(session, size_of(&state, "./assets/one-2.png") == Some(&serde_json::json!([1, 1])), "插入网络图片不该动已有的图片:{state}");
                            expect!(session, !context.document_dir().join("assets").join("a.png").exists(), "网络图片不该被下载进 assets");
                            save_as(session, context);
                        });
                    },
                );
            });
        });
    });
}

/// 7. 将图片另存为:保存框带着识别出的扩展名,写出的文件与原图一致。
fn save_as(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 图片场景:将图片另存为");
    select_image(session, context.webview.clone(), "./assets/four.png", move |session| {
        activate(&context.window, "saveImageAs");
        with_file_chooser(session, 40, move |session, dialog| {
            // 初始文件名取自图片地址,扩展名按识别出的格式。
            expect!(session, dialog.current_name().as_deref() == Some("four.png"), "保存框的初始文件名应是 four.png:{:?}", dialog.current_name());
            // 类型过滤只留识别出的格式。
            let filters = dialog.filters();
            expect!(session, filters.n_items() == 1, "保存框应只提供一种文件类型:{}", filters.n_items());
            // 取个别的名字写进落点目录。
            dialog.set_current_folder(Some(&gio::File::for_path(&context.out))).expect("切到落点目录");
            dialog.set_current_name("saved.png");
            // 切目录、改名都要等选择框更新一轮才生效。
            step(session, 500, move |session| {
                click_file_chooser_response(session, &dialog, gtk::ResponseType::Accept);
                wait_file_chooser_closed(session, 20, move |session| {
                    wait_status(session, context.window.clone(), "图片已另存为", 30, move |session| {
                        let saved = context.out.join("saved.png");
                        // 写出的是原始字节:与选入的 four.png 逐字节一致。
                        expect!(session, std::fs::read(&saved).ok().as_deref() == Some(PNG_4X2), "另存为的文件应与原图一致:{}", saved.display());
                        insert_multiple(session, context);
                    });
                });
            });
        });
    });
}

/// 在空目录中准备两张图片，通过同一个 GTK 选择框插入。
fn insert_multiple(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 图片场景:多选插入");
    let directory = context.out.join("batch");
    write(&directory.join("a.png"), PNG_1X1);
    write(&directory.join("b.png"), PNG_4X2);
    activate(&context.window, "insertImage");
    with_file_chooser(session, 40, move |session, dialog| {
        expect!(session, dialog.selects_multiple(), "插入图片应允许多选");
        dialog.set_current_folder(Some(&gio::File::for_path(directory))).expect("切到图片目录");
        step(session, 600, move |session| {
            let Some(model) = find_of_type(&dialog, gtk::ColumnView::static_type())
                .and_then(|widget| widget.downcast::<gtk::ColumnView>().ok()).and_then(|view| view.model()) else {
                session.fail("没有找到文件列表");
                return;
            };
            model.select_all();
            expect!(session, dialog.files().n_items() == 2, "应选中两张图片");
            click_file_chooser_response(session, &dialog, gtk::ResponseType::Accept);
            wait_file_chooser_closed(session, 20, move |session| {
                wait_status(session, context.window.clone(), "已插入 2 张图片", 30, move |session| {
                    wait_state(session, context.webview.clone(), "两张图片均已加载", |state| {
                        size_of(state, "./assets/a.png") == Some(&serde_json::json!([1, 1]))
                            && size_of(state, "./assets/b.png") == Some(&serde_json::json!([4, 2]))
                    }, 30, move |session| unsaved_document(session, context));
                });
            });
        });
    });
}

/// 8. 文档未保存时插入:不拷,引用原位置,状态栏说明原因。
fn unsaved_document(session: &Rc<Session>, context: Rc<Context>) {
    println!("[probe] 图片场景:文档未保存时插入");
    // 新开一个未命名标签(与菜单的「新建」同一条路:恢复入口不带路径即建空白标签)。
    // 标签是同步建出来的,WebView 随标签挂进控件树;页面就绪要等内核报状态。
    context.window.open_document_recovered(None, String::new());
    step(session, 600, move |session| {
        // 窗口里现在有两个编辑器:要的是选中标签(新标签)里的那一个。
        let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
            session.fail("新标签里找不到编辑器 WebView");
            return;
        };
        // 等新标签的编辑器就绪。
        wait_state(
            session,
            webview.clone(),
            "新标签的空文档",
            |state| state["loaded"] == true && state["images"] == serde_json::json!([]),
            40,
            move |session| {
                activate(&context.window, "insertImage");
                with_file_chooser(session, 40, move |session, dialog| {
                    let file = context.one.clone();
                    choose_file(session, &dialog, &file, move |session| {
                        wait_status(
                            session,
                            context.window.clone(),
                            "文档未保存，无法复制到 .assets 目录，图片将引用原位置",
                            30,
                            move |session| {
                                js(
                                    session,
                                    webview.clone(),
                                    STATE,
                                    move |session, state| {
                                        // 引用原位置的绝对路径。
                                        let expected = context.one.to_string_lossy().into_owned();
                                        expect!(session, state["images"].as_array().is_some_and(|images| images.iter().any(|image| image.as_str() == Some(expected.as_str()))), "未保存的文档应引用原位置 {expected}:{state}");
                                        expect!(session, size_of(&state, &expected) == Some(&serde_json::json!([1, 1])), "引用原位置的图片应能加载(1×1):{}", state["sizes"]);
                                        println!("[probe] 图片场景:全部通过");
                                        session.finish(Ok(()));
                                    },
                                );
                            },
                        );
                    });
                });
            },
        );
    });
}
