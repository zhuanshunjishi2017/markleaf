// 场景 state(诊断用):打印内核实际发出的 commandStateChanged / editorStatusChanged 载荷。
// 它不断言,只取事实——输出用来做 CommandState 的夹具,并核对调研得到的键名。
// 只用已验证的接口:loadDocument 与 selectAll 命令,不操纵内核内部状态。
use std::rc::Rc;

use gtk::prelude::*;
use markleaf::bridge::messages::{EditorMessage, EditorMessageType, HostMessage};
use markleaf::editor::webview::{build_context, EditorWebView};

use super::Session;

const DOCUMENT_ID: &str = "probe-state";

/// 一份覆盖各类节点的文档。
const MARKDOWN: &str = r#"普通段落,带一个[链接](https://example.com)和**粗体**。

![图片说明](/tmp/probe-image.png)

| 列 A | 列 B |
| --- | --- |
| 1 | 2 |

```rust
fn main() {}
```

$$
E = mc^2 \tag{1}
$$

正文里有一个脚注[^1]。

[^1]: 脚注正文。

```mermaid
graph TD; A-->B
```
"#;

pub fn run(session: &Rc<Session>) {
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let context = build_context(&root);
    let window = gtk::Window::builder().default_width(900).default_height(700).build();
    let webview = Rc::new(EditorWebView::new(&context));
    window.set_child(Some(webview.widget()));
    window.present();

    // 0 = 载入前;1 = 载入后(光标在文档开头);2 = 全选后。
    let stage = Rc::new(std::cell::Cell::new(0u32));
    let printed_status = Rc::new(std::cell::Cell::new(false));
    webview.connect_message({
        let session = session.clone();
        let webview = webview.clone();
        let stage = stage.clone();
        let printed_status = printed_status.clone();
        move |message: EditorMessage| match message.message_type {
            EditorMessageType::Ready => {
                webview.post_to_editor(&HostMessage::load_document(
                    DOCUMENT_ID,
                    serde_json::json!({
                        "markdown": MARKDOWN,
                        "documentType": "markdown",
                        "readOnly": false,
                        "initialDirty": false,
                        "scrollTop": 0,
                        "restoreViewState": false,
                    }),
                ));
            }
            EditorMessageType::DocumentLoaded => {
                if stage.get() != 0 {
                    return;
                }
                stage.set(1);
            }
            EditorMessageType::CommandStateChanged => {
                if stage.get() == 0 {
                    return;
                }
                let (label, next) = match stage.get() {
                    1 => ("光标在文档开头", 2),
                    _ => ("全选后", 3),
                };
                println!("[probe] ---- commandStateChanged:{label} ----");
                println!("{}", serde_json::to_string_pretty(&message.payload).unwrap_or_default());
                stage.set(next);
                if next == 2 {
                    webview.post_to_editor(&HostMessage::command(DOCUMENT_ID, message.revision, serde_json::json!({ "command": "selectAll" })));
                } else {
                    // 等全选后的 editorStatusChanged 也到了再结束。
                    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(500), {
                        let session = session.clone();
                        move || session.finish(Ok(()))
                    });
                }
            }
            EditorMessageType::EditorStatusChanged => {
                if stage.get() == 0 || printed_status.replace(true) {
                    return;
                }
                println!("[probe] ---- editorStatusChanged(首个) ----");
                println!("{}", serde_json::to_string_pretty(&message.payload).unwrap_or_default());
            }
            _ => {}
        }
    });
    webview.load_editor_page();
}
