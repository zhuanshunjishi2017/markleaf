// 场景 images:文档图片经 markleaf-asset:// 真实加载。
// 走完整链路:内核把 Markdown 路径编成 markleaf-asset://local/image?path=… →
// 宿主按发起请求的 WebView 查到文档目录 → 解析 → 读文件 → 回 200/404 → 内核解码。
// 断言的是 <img> 解码后的宽高:读到哪个文件,尺寸就是哪个文件的。
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::prelude::*;
use markleaf::bridge::messages::{EditorMessageType, HostMessage};
use markleaf::editor::scheme::image_roots;
use markleaf::editor::webview::{build_context, EditorWebView};

use super::{eval_js, Scratch, Session};

include!("images_data.rs");

const DOCUMENT_ID: &str = "probe-images";

/// 文档里的图片:alt 是页面上认图用的键。路径带步骤号 `{n}`,让各步的相对路径
/// 也互不相同——相对路径的 URL 只由 Markdown 原文决定,换目录不影响它。
const IMAGES: [(&str, &str); 6] = [
    ("rel", "a{n}.png"),
    ("dot", "./img/b{n}.png"),
    ("gif", "c{n}.gif"),
    ("missing", "nope{n}.png"),
    ("text", "d{n}.txt"),
    ("abs", "{abs}"),
];

/// 页面上各图的尺寸 `alt → [宽, 高]`。
type Sizes = BTreeMap<String, [u32; 2]>;

/// 登记动作:`Some(目录)` = set,`None` = remove(等同未命名文档)。
type Root = Option<PathBuf>;

/// 一步:自己的文档目录、登记动作、期望。
///
/// 每一步用独立的目录,文档里的绝对路径也指向本步的目录:这样各步产生的图片 URL
/// 互不相同,WebKit 的内存缓存不会把上一步加载过的图直接拿给下一步——每一步都真的
/// 发请求到宿主。`hits` 是期望加载成功的图,没列出的都期望失败(0×0)。
#[derive(Clone)]
struct Step {
    /// 本步的文档目录;`a.png` 的尺寸由 `a_size` 给出,其余文件各步相同。
    dir: PathBuf,
    a_size: (u32, u32),
    root: Root,
    hits: &'static [(&'static str, u32, u32)],
}

fn steps(scratch: &Path) -> Vec<Step> {
    let dir = |name: &str| scratch.join(name);
    vec![
        // 登记文档目录:相对路径命中,缺失与白名单外的失败,绝对路径命中。
        Step {
            dir: dir("step1"),
            a_size: (1, 1),
            root: Some(dir("step1")),
            hits: &[("rel", 1, 1), ("dot", 2, 3), ("gif", 1, 1), ("abs", 1, 1)],
        },
        // 撤掉登记(等同未命名文档):相对路径无从解析,全部失败;绝对路径照常。
        Step { dir: dir("step2"), a_size: (1, 1), root: None, hits: &[("abs", 1, 1)] },
        // 登记的目录里 a.png 尺寸不同:同名文件按登记的目录解析(另存为/重命名之后的表现)。
        Step {
            dir: dir("step3"),
            a_size: (4, 2),
            root: Some(dir("step3")),
            hits: &[("rel", 4, 2), ("dot", 2, 3), ("gif", 1, 1), ("abs", 4, 2)],
        },
    ]
}

/// 在 `dir` 里铺出第 `n` 步的文件:a 图的尺寸由 `a` 给出。
fn populate(dir: &Path, n: usize, a: (u32, u32)) {
    let a_bytes = match a {
        (1, 1) => PNG_1X1,
        (4, 2) => PNG_4X2,
        _ => unreachable!("只有这两种 a 图"),
    };
    write(&dir.join(format!("a{n}.png")), a_bytes);
    write(&dir.join("img").join(format!("b{n}.png")), PNG_2X3);
    write(&dir.join(format!("c{n}.gif")), GIF_1X1);
    // d.txt 是合法图片内容,但扩展名不在白名单内。
    write(&dir.join(format!("d{n}.txt")), PNG_4X2);
}

/// 页面里所有图片的 `alt → [宽, 高]`;还有图片没加载完时返回 null。
const COLLECT: &str = r#"
  (() => {
    const images = Array.from(document.querySelectorAll('img[data-markleaf-path]'));
    if (images.length === 0 || images.some((image) => !image.complete)) return null;
    return Object.fromEntries(images.map((image) => [image.alt, [image.naturalWidth, image.naturalHeight]]));
  })()
"#;

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("建目录");
    }
    std::fs::write(path, bytes).expect("写文件");
}

/// 第 `n` 步的 Markdown;`{n}` 换成步骤号,`{abs}` 换成该步文档目录里 a 图的绝对路径。
fn markdown(dir: &Path, n: usize) -> String {
    let abs = dir.join(format!("a{n}.png")).to_string_lossy().into_owned();
    let fill = |path: &str| path.replace("{n}", &n.to_string()).replace("{abs}", &abs);
    IMAGES.iter().map(|(alt, path)| format!("![{alt}]({})\n\n", fill(path))).collect()
}

fn expected(hits: &[(&str, u32, u32)]) -> Sizes {
    IMAGES
        .iter()
        .map(|(alt, _)| {
            let size = hits.iter().find(|(name, ..)| name == alt).map(|(_, width, height)| [*width, *height]).unwrap_or([0, 0]);
            (alt.to_string(), size)
        })
        .collect()
}

/// 逐张核对;返回所有不符之处的说明(空 = 通过)。
fn problems(expect: &Sizes, actual: &Sizes) -> Vec<String> {
    let describe = |size: [u32; 2]| format!("{}x{}", size[0], size[1]);
    let mut problems = Vec::new();
    for (alt, size) in expect {
        let path = IMAGES.iter().find(|(name, _)| name == alt).map_or("?", |(_, path)| *path);
        match actual.get(alt) {
            Some(found) if found == size => {}
            Some(found) => problems.push(format!("{path}:期望 {},实际 {}", describe(*size), describe(*found))),
            None => problems.push(format!("{path}:页面里没有这张图")),
        }
    }
    problems.extend(actual.keys().filter(|alt| !expect.contains_key(*alt)).map(|alt| format!("页面里多出一张图 {alt:?}")));
    problems
}

/// 一次场景运行的可变状态:`next` 是正在进行的步骤序号,`loaded` 标记本步的
/// documentLoaded 是否已经到了(载入完成前页面里还是上一步的 <img>,不能提前查)。
struct RunState {
    steps: Vec<Step>,
    next: usize,
    loaded: bool,
}

/// scratch 的生命周期要盖过整个场景(回调里还要读里面的文件)。
struct Run {
    state: std::cell::RefCell<RunState>,
    _scratch: Scratch,
}

pub fn run(session: &Rc<Session>) {
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html,先跑 script/prepare_resources.sh", root.display()));
        return;
    }

    let scratch = Scratch::new("images");
    let steps = steps(scratch.path());
    for (index, step) in steps.iter().enumerate() {
        // 步骤号从 1 起(写进文件名)。
        populate(&step.dir, index + 1, step.a_size);
    }

    let context = build_context(&root);
    let window = gtk::Window::builder().default_width(800).default_height(600).build();
    let webview = Rc::new(EditorWebView::new(&context));
    window.set_child(Some(webview.widget()));
    window.present();

    let run = Rc::new(Run {
        state: std::cell::RefCell::new(RunState {
            steps,
            next: 0,
            loaded: false,
        }),
        _scratch: scratch,
    });

    // 与 smoke 同一个模式:一个消息处理器 + 按消息类型推进。
    webview.connect_message({
        let session = session.clone();
        let webview = webview.clone();
        move |message| match message.message_type {
            EditorMessageType::Ready => start_step(&session, &webview, &run),
            EditorMessageType::DocumentLoaded => {
                // 只认本步发出之后到达的那一个 documentLoaded。
                let awaited = std::mem::take(&mut run.state.borrow_mut().loaded);
                if message.document_id == DOCUMENT_ID && awaited {
                    wait_for_images(&session, &webview, &run, 0);
                }
            }
            _ => {}
        }
    });
    webview.load_editor_page();
}

fn current_step(run: &Rc<Run>) -> Step {
    let state = run.state.borrow();
    state.steps.get(state.next).cloned().expect("步骤序号在范围内")
}

/// 做掉当前步的登记动作并载入文档;全部步骤做完时报告通过。
fn start_step(session: &Session, webview: &EditorWebView, run: &Rc<Run>) {
    let (index, total) = {
        let state = run.state.borrow();
        (state.next, state.steps.len())
    };
    let Some(step) = run.state.borrow().steps.get(index).cloned() else {
        session.finish(Ok(()));
        return;
    };
    println!("[probe] 第 {}/{} 步:{}", index + 1, total, describe_root(&step.root));
    match &step.root {
        Some(dir) => image_roots().set(webview.widget(), Some(dir.clone())),
        None => image_roots().remove(webview.widget()),
    }
    run.state.borrow_mut().loaded = true;
    webview.post_to_editor(&HostMessage::load_document(
        DOCUMENT_ID,
        serde_json::json!({
            "markdown": markdown(&step.dir, index + 1),
            "documentType": "markdown",
            "readOnly": false,
            "initialDirty": false,
            "scrollTop": 0,
            "restoreViewState": false,
        }),
    ));
}

fn describe_root(root: &Root) -> String {
    match root {
        Some(dir) => format!("登记目录 {}", dir.file_name().map(|name| name.to_string_lossy()).unwrap_or_default()),
        None => "撤掉登记(等同未命名文档)".to_string(),
    }
}

/// 轮询页面直到所有图片加载结束,再核对尺寸。每 100ms 查一次,最多 15 秒。
fn wait_for_images(session: &Rc<Session>, webview: &Rc<EditorWebView>, run: &Rc<Run>, attempt: u32) {
    let expect = expected(current_step(run).hits);
    eval_js(webview.widget(), COLLECT, {
        let session = session.clone();
        let webview = webview.clone();
        let run = run.clone();
        move |result| match result {
            // null = 还有图片没加载完。
            Ok(json) if json == "null" => {
                if attempt >= 150 {
                    session.fail("图片在 15 秒内没有全部加载完");
                    return;
                }
                gtk::glib::timeout_add_local_once(
                    std::time::Duration::from_millis(100),
                    move || wait_for_images(&session, &webview, &run, attempt + 1),
                );
            }
            Ok(json) => match serde_json::from_str::<Sizes>(&json) {
                Ok(actual) => {
                    let problems = problems(&expect, &actual);
                    if !problems.is_empty() {
                        session.fail(problems.join("\n"));
                        return;
                    }
                    println!("[probe] 第 {} 步图片尺寸核对通过", run.state.borrow().next + 1);
                    run.state.borrow_mut().next += 1;
                    start_step(&session, &webview, &run);
                }
                Err(error) => session.fail(format!("页面返回的尺寸无法解析({json}):{error}")),
            },
            Err(error) => session.fail(format!("读取页面图片状态失败:{error}")),
        }
    });
}
