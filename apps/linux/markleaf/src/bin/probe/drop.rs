// 场景 drop:把文件从另一个窗口拖到编辑器上(相当于从文件管理器拖入)。
//   图片与文档一起拖入:图片按「文件图片」设置拷进文档目录的 assets/ 并插入,文档在新标签打开;
//   只拖文档:新标签打开并切换过去;
//   不认识的文件:什么都不发生,页面也不跳转(不拦的话 WebKit 会去打开那个文件)。
// 拖动是 XTest 合成的指针事件(按下、移动、松开),走 GTK 自己的拖放协议,与文件管理器
// 拖出来的一样是文件列表。只在 X11 后端上可用(Xvfb 就有)。
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::gdk;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{find_active_editor, find_editor, js, open_alert, select, step};
use super::x11::{root_center, Pointer};
use super::{Scratch, Session};

include!("images_data.rs");

const MARKDOWN: &str = "第一段正文。\n\n第二段正文。\n\n第三段正文。\n";
const DROPPED: &str = "拖进来的文档。\n";
const THIRD: &str = "第三份文档。\n";

/// 一个编辑器里的图片,以及每张图片落在哪个块里。
const STATE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor) return { loaded: false };
  const images = [...editor.querySelectorAll('img[data-markleaf-path]')];
  return {
    loaded: true,
    text: editor.textContent,
    images: images.map((image) => image.getAttribute('data-markleaf-path')),
    sizes: images.map((image) => image.complete ? [image.naturalWidth, image.naturalHeight] : null),
    // 顶层块各自的文字,以及图片按文档顺序所在的块(第几个顶层块、那个块的文字)。
    top: [...editor.children].map((block) => block.textContent),
    blocks: images.map((image) => {
      const block = image.closest('.ProseMirror > *');
      return block ? { index: [...editor.children].indexOf(block), text: block.textContent } : null;
    }),
  };
})()"#;

// 与别的求值一样返回对象:结果是 undefined(比如函数)时 WebKit 转不成 JSON。
const TEXT: &str = r#"(() => ({ text: document.querySelector('.ProseMirror')?.textContent ?? '' }))()"#;

/// 这次场景里各步共用的上下文。`scratch` 放在这里:临时目录要活到场景结束。
struct Context {
    _scratch: Scratch,
    window: Rc<AppWindow>,
    /// 第一个标签的编辑器:图片插在它这里,新标签打开之后它也还在。
    webview: Rc<webkit::WebView>,
    document: PathBuf,
    one: PathBuf,
    four: PathBuf,
    /// 拖进来的文档:在新标签打开。
    other: PathBuf,
    third: PathBuf,
    /// 不认识的扩展名:拖进来什么都不发生。
    archive: PathBuf,
}

/// 拖动的来源:一个独立顶层窗口里的标签。每次拖动提供的文件由场景指定。
struct Source {
    _window: gtk::Window,
    label: gtk::Label,
    files: Rc<RefCell<Vec<PathBuf>>>,
}

impl Source {
    fn new() -> Rc<Self> {
        let window = gtk::Window::new();
        window.set_default_size(240, 90);
        let label = gtk::Label::new(Some("drag source"));
        window.set_child(Some(&label));
        let files = Rc::new(RefCell::new(Vec::new()));
        let drag = gtk::DragSource::new();
        drag.set_actions(gdk::DragAction::COPY);
        let provided = files.clone();
        drag.connect_prepare(move |_, _, _| {
            let files = provided.borrow().iter().map(gio::File::for_path).collect::<Vec<_>>();
            let list = gdk::FileList::from_array(&files);
            Some(gdk::ContentProvider::for_value(&list.to_value()))
        });
        label.add_controller(drag);
        window.present();
        Rc::new(Self { _window: window, label, files })
    }
}

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("建目录");
    }
    std::fs::write(path, bytes).expect("写文件");
}

/// 读一次某个编辑器里的图片交给 `next`。
fn read_state(session: &Rc<Session>, webview: Rc<webkit::WebView>, next: impl FnOnce(&Rc<Session>, serde_json::Value) + 'static) {
    js(session, webview, STATE, next);
}

/// 等活动标签的编辑器里的文字以 `beginning` 开头再继续。
fn wait_text(
    session: &Rc<Session>,
    context: Rc<Context>,
    beginning: &'static str,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static,
) {
    if attempts == 0 {
        session.fail(format!("活动标签的编辑器里没有在限定时间内出现以「{beginning}」开头的文档"));
        return;
    }
    let next_context = context.clone();
    let Some(webview) = find_active_editor(context.window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    js(session, webview, TEXT, move |session, text| {
        if text["text"].as_str().is_some_and(|text| text.starts_with(beginning)) {
            next(session, next_context);
            return;
        }
        step(session, 150, move |session| wait_text(session, next_context, beginning, attempts - 1, next));
    });
}

/// 等窗口有 `tabs` 个标签、最后那个成为活动标签再继续。
fn wait_tabs(session: &Rc<Session>, context: Rc<Context>, tabs: usize, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<Context>) + 'static) {
    if attempts == 0 {
        session.fail(format!("拖入之后窗口里没有出现 {tabs} 个标签,现在是 {}", context.window.tab_paths().join(", ")));
        return;
    }
    let next_context = context.clone();
    step(session, 150, move |session| {
        if context.window.tab_paths().len() == tabs && context.window.active_tab_index() == tabs - 1 {
            next(session, next_context);
            return;
        }
        wait_tabs(session, context, tabs, attempts - 1, next);
    });
}

/// 等第一个标签里有 `count` 张图片且都加载出来,把编辑器状态交给 `next`。
fn wait_images(
    session: &Rc<Session>,
    context: Rc<Context>,
    count: usize,
    attempts: u32,
    next: impl FnOnce(&Rc<Session>, Rc<Context>, serde_json::Value) + 'static,
) {
    if attempts == 0 {
        read_state(session, context.webview.clone(), move |session, state| {
            session.fail(format!("第一个标签里没有出现 {count} 张加载出来的图片:{state}"));
        });
        return;
    }
    let next_context = context.clone();
    read_state(session, context.webview.clone(), move |session, state| {
        let loaded = state["images"].as_array().is_some_and(|images| images.len() == count)
            && state["sizes"].as_array().is_some_and(|sizes| sizes.iter().all(|size| !size.is_null()));
        if !loaded {
            step(session, 150, move |session| wait_images(session, next_context, count, attempts - 1, next));
            return;
        }
        next(session, next_context, state);
    });
}

/// 某张引用的图片加载后的尺寸。
fn size_of<'a>(state: &'a serde_json::Value, reference: &str) -> Option<&'a serde_json::Value> {
    let index = state["images"].as_array()?.iter().position(|image| image.as_str() == Some(reference))?;
    state["sizes"].get(index)
}

/// 几个路径在窗口标签栏里的写法。
fn shown(paths: &[&Path]) -> Vec<String> {
    paths.iter().map(|path| path.display().to_string()).collect()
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
    let scratch = Scratch::new("drop");
    let document = scratch.path().join("notes").join("doc.md");
    write(&document, MARKDOWN.as_bytes());
    let one = scratch.path().join("files").join("one.png");
    let four = scratch.path().join("files").join("four.png");
    let other = scratch.path().join("files").join("other.md");
    let third = scratch.path().join("files").join("third.md");
    let archive = scratch.path().join("files").join("archive.zip");
    write(&one, PNG_1X1);
    write(&four, PNG_4X2);
    write(&other, DROPPED.as_bytes());
    write(&third, THIRD.as_bytes());
    write(&archive, b"PK\x03\x04 not a real archive");

    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.drop")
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
    // 走正常的打开流程:文档有路径,拖进来的图片才有 assets 目录可放。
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
            third,
            archive,
        });
        // 拖动要合成指针事件:不是 X11 后端就没办法测。
        let Some(display) = gdk::Display::default() else {
            session.fail("没有显示");
            return;
        };
        let Some(pointer) = Pointer::open(&display).map(Rc::new) else {
            session.fail("这个显示上没有 XTest(探针的拖放只在 Xvfb 的 X11 后端上可用)");
            return;
        };
        let source = Source::new();
        wait_text(session, context.clone(), "第一段正文", 60, move |session, context| {
            drop_images_and_document(session, context, pointer, source);
        });
    });
}

/// 1. 图片与文档一起拖到编辑器上:图片拷进 assets 并插入,文档在新标签打开。
fn drop_images_and_document(session: &Rc<Session>, context: Rc<Context>, pointer: Rc<Pointer>, source: Rc<Source>) {
    println!("[probe] 拖放场景:图片与文档一起拖入");
    // 光标放到第三段开头:看图片是不是插在光标处。
    select(session, context.webview.clone(), "第三段", 0, 0, move |session| {
        let target = context.webview.as_ref().clone().upcast::<gtk::Widget>();
        let paths = vec![context.one.clone(), context.four.clone(), context.other.clone()];
        // 拖完之后还要接着用来源和指针:回调拿的是它们各自的克隆。
        let (source_after, pointer_after) = (source.clone(), pointer.clone());
        drag(session, &source, &pointer, &target, &paths, move |session| {
            wait_tabs(session, context.clone(), 2, 60, move |session, context| {
                wait_text(session, context.clone(), "拖进来的文档", 60, move |session, context| {
                    // 隐藏的 WebView 可能推迟图片加载。确认切到了新文档后，
                    // 像用户一样切回原标签，再核对解码尺寸和插入位置。
                    expect!(session, context.window.active_tab_index() == 1, "应切换到拖入的文档");
                    context.window.select_tab(0);
                    wait_images(session, context.clone(), 2, 60, move |session, context, state| {
                        println!("[probe] 第一个标签:{state}");
                        // 文档里的先后就是拖入的先后。
                        expect!(session, state["images"] == serde_json::json!(["./assets/one.png", "./assets/four.png"]), "两张图片应按拖入的先后、拷进文档目录的 assets 再插入:{state}");
                        // 插在光标处:拖动开始时键盘焦点被来源窗口拿走了,插入位置不能跟着丢。
                        let top = state["top"].as_array().expect("顶层块").iter().filter_map(|text| text.as_str()).collect::<Vec<_>>();
                        let third = top.iter().position(|text| *text == "第三段正文。").expect("第三段还在");
                        let positions = state["blocks"].as_array().expect("图片所在的块").iter().map(|block| block["index"].as_u64().expect("块序号") as usize).collect::<Vec<_>>();
                        expect!(session, positions == [third - 2, third - 1], "图片应插在光标处(第三段之前):{state}");
                        expect!(session, size_of(&state, "./assets/one.png") == Some(&serde_json::json!([1, 1])), "one.png 应按原样加载(1×1):{state}");
                        expect!(session, size_of(&state, "./assets/four.png") == Some(&serde_json::json!([4, 2])), "four.png 应按原样加载(4×2):{state}");
                        let assets = context.document.parent().expect("文档有目录").join("assets");
                        expect!(session, std::fs::read(assets.join("one.png")).ok().as_deref() == Some(PNG_1X1), "assets/one.png 应与源文件一致");
                        expect!(session, std::fs::read(assets.join("four.png")).ok().as_deref() == Some(PNG_4X2), "assets/four.png 应与源文件一致");
                        expect!(session, context.window.tab_paths() == shown(&[&context.document, &context.other]), "文档应在新标签打开:{}", context.window.tab_paths().join(", "));
                        context.window.select_tab(1);
                        wait_text(session, context, "拖进来的文档", 60, move |session, context| {
                            drop_document(session, context, pointer_after, source_after);
                        });
                    });
                });
            });
        });
    });
}

/// 2. 只拖文档:新标签打开并切换过去。
fn drop_document(session: &Rc<Session>, context: Rc<Context>, pointer: Rc<Pointer>, source: Rc<Source>) {
    println!("[probe] 拖放场景:只拖文档");
    let Some(target) = find_active_editor(context.window.gtk_window()) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    let paths = vec![context.third.clone()];
    let (source_after, pointer_after) = (source.clone(), pointer.clone());
    drag(session, &source, &pointer, target.upcast_ref::<gtk::Widget>(), &paths, move |session| {
        wait_tabs(session, context.clone(), 3, 60, move |session, context| {
            wait_text(session, context.clone(), "第三份文档", 60, move |session, context| {
                expect!(
                    session,
                    context.window.tab_paths() == shown(&[&context.document, &context.other, &context.third]),
                    "三个标签依次是原来的文档和两次拖入的文档:{}",
                    context.window.tab_paths().join(", ")
                );
                drop_unsupported(session, context, pointer_after, source_after);
            });
        });
    });
}

/// 3. 不认识的文件:没有新标签、图片不变、不弹提示,页面也不跳转。
fn drop_unsupported(session: &Rc<Session>, context: Rc<Context>, pointer: Rc<Pointer>, source: Rc<Source>) {
    println!("[probe] 拖放场景:不认识的文件");
    let Some(target) = find_active_editor(context.window.gtk_window()) else {
        session.fail("窗口里找不到活动标签的编辑器");
        return;
    };
    let status_before = context.window.status_text();
    let paths = vec![context.archive.clone()];
    drag(session, &source, &pointer, target.upcast_ref::<gtk::Widget>(), &paths, move |session| {
        // 没有可等的信号:留出处理的时间,再看什么都没变。
        step(session, 1500, move |session| {
            expect!(session, context.window.tab_paths().len() == 3, "不认识的文件不该开新标签:{}", context.window.tab_paths().join(", "));
            expect!(session, open_alert(&context.window).is_none(), "不认识的文件不该弹提示");
            expect!(session, context.window.status_text() == status_before, "不认识的文件不该在状态栏留下话:之前 {status_before:?},现在 {:?}", context.window.status_text());
            read_state(session, context.webview.clone(), move |session, state| {
                expect!(session, state["images"].as_array().is_some_and(|images| images.len() == 2), "不认识的文件不该动文档里的图片:{state}");
                // 页面还停在编辑器上:没有被 WebKit 带去打开那个文件。
                wait_text(session, context, "第三份文档", 1, |session, _context| {
                    println!("[probe] 拖放场景:全部通过");
                    session.finish(Ok(()));
                });
            });
        });
    });
}

/// 从来源窗口的标签拖到 `target` 的中心:移过去、按下、滑过去、停稳、松开,松开之后继续。
fn drag(
    session: &Rc<Session>,
    source: &Source,
    pointer: &Rc<Pointer>,
    target: &gtk::Widget,
    paths: &[PathBuf],
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    let pointer = pointer.clone();
    *source.files.borrow_mut() = paths.to_vec();
    // 来源窗口要在最前:合成的按下落在它的标签上。让编辑器拿焦点会把主窗口提上来
    // (见 widgets::focus_editor),所以每次拖动之前都重新呈现一次来源窗口。
    // Xvfb 上没有窗口管理器,谁在上面全看呈现的先后。
    source._window.present();
    let (from_x, from_y) = root_center(&pointer, source.label.upcast_ref()).expect("来源标签的屏幕坐标");
    let (to_x, to_y) = root_center(&pointer, target).expect("落点的屏幕坐标");
    println!("[probe] 拖动:从 {from_x},{from_y} 到 {to_x},{to_y}");
    expect!(session, from_x.abs_diff(to_x) + from_y.abs_diff(to_y) > 100, "来源与落点离得太近,拖不起来");
    pointer.move_to(from_x, from_y);
    step(session, 200, move |session| {
        pointer.main_button(true);
        step(session, 200, move |session| {
            let release = pointer.clone();
            glide(session, &pointer, (from_x, from_y), (to_x, to_y), 10, 0, move |session| {
                // 停稳再松开:GTK 要先认下这个落点。
                step(session, 300, move |session| {
                    release.main_button(false);
                    next(session);
                });
            });
        });
    });
}

/// 按下着把指针从 `from` 滑到 `to`:共 `steps` 步,走完第 `done` 步;每步 80ms,滑完继续。
fn glide(
    session: &Rc<Session>,
    pointer: &Rc<Pointer>,
    from: (i32, i32),
    to: (i32, i32),
    steps: i32,
    done: i32,
    next: impl FnOnce(&Rc<Session>) + 'static,
) {
    if done >= steps {
        next(session);
        return;
    }
    let share = f64::from(done + 1) / f64::from(steps);
    let x = f64::from(from.0) + (f64::from(to.0) - f64::from(from.0)) * share;
    let y = f64::from(from.1) + (f64::from(to.1) - f64::from(from.1)) * share;
    pointer.move_to(x.round() as i32, y.round() as i32);
    let pointer = pointer.clone();
    step(session, 80, move |session| glide(session, &pointer, from, to, steps, done + 1, next));
}
