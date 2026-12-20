// 场景 menu:真实窗口里的右键菜单闭环。
//   在页面的第一段上合成一次 contextmenu → 窗口在 WebView 下弹出菜单,内核进入右键会话;
//   点「段落 › 重复该段」(子菜单里的条目)→ 第一段多出一份,整个菜单收起,窗口向内核发了
//   endContextMenu(右键时打上的「保留选区」标记被清除),键盘焦点回到 WebView;
//   再开一次直接收起(点到别处走的是同一条 closed 路径);
//   连开两次只留一个菜单,旧菜单的关闭不会提前结束内核的右键会话。
//   然后转到标题栏的主菜单(汉堡菜单),它同样会抢编辑器的键盘焦点:
//   「格式 › 加粗」落在刚才的选区上,收起后键盘焦点回到编辑器;
//   「插入 › 插入脚注…」弹出对话框,取消后选区仍在,焦点也回到编辑器。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::AppSettings;
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    click_menu_item, find_all_of_type, find_button, find_editor, find_menu_item, focused_name, js,
    popovers_under, select, step, wait_closed, wait_focus_on, with_dialog,
};
use super::Session;

/// 两段正文;第一段用来右键,重复后应出现两次。
const MARKDOWN: &str = "第一段正文。\n\n第二段正文。\n";

/// 内核在右键时给编辑器根节点打上 data-markleaf-preserve-selection,收到 endContextMenu
/// 才清除:这个标记就是「右键会话还在不在」的指示灯。
const STATE: &str = r#"(() => {
  const editor = document.querySelector('.ProseMirror');
  if (!editor) return { loaded: false };
  return {
    loaded: true,
    paragraphs: [...editor.querySelectorAll('p')].map((paragraph) => paragraph.textContent),
    selection: editor.editor ? editor.editor.state.selection.toJSON() : null,
    strong: [...editor.querySelectorAll('strong')].map((bold) => bold.textContent),
    session: editor.hasAttribute('data-markleaf-preserve-selection'),
  };
})()"#;

/// 在第一段上合成 `times` 次 contextmenu;稍等后把 WebView 下的菜单交给 `next`。
fn request_context_menu(
    session: &Rc<Session>,
    webview: Rc<webkit::WebView>,
    times: usize,
    next: impl FnOnce(&Rc<Session>, Vec<gtk::Popover>) + 'static,
) {
    js(
        session,
        webview.clone(),
        &format!(
            r#"(() => {{
  const paragraph = document.querySelector('.ProseMirror p');
  if (!paragraph) return {{ opened: false }};
  const rect = paragraph.getBoundingClientRect();
  for (let i = 0; i < {times}; i += 1) {{
    paragraph.dispatchEvent(new MouseEvent('contextmenu', {{
      bubbles: true, cancelable: true, button: 2,
      clientX: rect.left + 20, clientY: rect.top + rect.height / 2,
    }}));
  }}
  return {{ opened: true }};
}})()"#
        ),
        move |session, value| {
            expect!(session, value["opened"] == true, "页面上找不到第一段:{value}");
            step(session, 400, move |session| next(session, popovers_under(webview.as_ref())));
        },
    );
}

/// 第一步:点子菜单里的条目。
fn pick_nested_item(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    request_context_menu(
        session,
        webview.clone(),
        1,
        move |session, popovers| {
            expect!(session, popovers.len() == 1 && popovers[0].is_mapped(), "右键后 WebView 下应有 1 个菜单,实际 {} 个", popovers.len());
            js(
                session,
                webview.clone(),
                STATE,
                move |session, state| {
                    expect!(session, state["session"] == true, "菜单打开期间内核应在右键会话里:{state}");
                    let submenu = find_menu_item(webview.as_ref(), "段落");
                    expect!(session, submenu.is_some(), "普通段落的右键菜单里没有「段落」子菜单");
                    submenu.expect("上面已断言").emit_by_name::<()>("clicked", &[]);
                    step(
                        session,
                        300,
                        move |session| {
                            let item = find_menu_item(webview.as_ref(), "重复该段");
                            expect!(session, item.is_some(), "「段落」子菜单里没有「重复该段」");
                            // 启用态取自内核的 actions 表:普通段落里的「重复该段」应当可用。
                            expect!(session, item.as_ref().is_some_and(|button| button.is_sensitive()), "「重复该段」不该是灰的");
                            item.expect("上面已断言").emit_by_name::<()>("clicked", &[]);

                            // 点的瞬间:整个菜单(连子菜单)已隐藏。
                            expect!(
                                session,
                                popovers_under(webview.as_ref()).iter().all(|popover| !popover.is_visible()),
                                "点了子菜单条目后整个菜单应收起"
                            );
                            wait_focus_on(session, window.clone(), webview.clone(), "点了菜单条目之后", 20, move |session| {
                                step(
                                    session,
                                    300,
                                    move |session| {
                                        expect!(session, popovers_under(webview.as_ref()).is_empty(), "关闭通知到达时菜单应已从 WebView 下摘掉");
                                        js(
                                            session,
                                            webview.clone(),
                                            STATE,
                                            move |session, state| {
                                                let copies = state["paragraphs"].as_array().map(|paragraphs| {
                                                    paragraphs.iter().filter(|paragraph| paragraph.as_str() == Some("第一段正文。")).count()
                                                }).unwrap_or(0);
                                                expect!(session, copies == 2, "点「重复该段」后第一段应出现两次,实际 {copies} 次:{state}");
                                                expect!(session, state["session"] == false, "菜单关闭后窗口应发 endContextMenu 结束右键会话:{state}");
                                                dismiss_from_outside(session, window, webview);
                                            },
                                        );
                                    },
                                );
                            });
                        },
                    );
                },
            );
        },
    );
}

/// 第二步:菜单开着时直接收起。
fn dismiss_from_outside(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    request_context_menu(
        session,
        webview.clone(),
        1,
        move |session, popovers| {
            expect!(session, popovers.len() == 1 && popovers[0].is_mapped(), "再右键一次应有 1 个菜单,实际 {} 个", popovers.len());
            popovers[0].popdown();
            expect!(session, !popovers[0].is_visible(), "popdown 应立刻隐藏菜单");
            wait_focus_on(session, window.clone(), webview.clone(), "菜单收起后", 20, move |session| {
                step(
                    session,
                    300,
                    move |session| {
                        expect!(session, popovers_under(webview.as_ref()).is_empty(), "收起的菜单应从 WebView 下摘掉");
                        js(
                            session,
                            webview.clone(),
                            STATE,
                            move |session, state| {
                                expect!(session, state["session"] == false, "菜单关闭后右键会话应结束:{state}");
                                replace_with_new_menu(session, window, webview);
                            },
                        );
                    },
                );
            });
        },
    );
}

/// 第三步:连着两次右键请求,新菜单顶掉旧菜单。
fn replace_with_new_menu(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    request_context_menu(
        session,
        webview.clone(),
        2,
        move |session, popovers| {
            expect!(session, popovers.len() == 1 && popovers[0].is_mapped(), "连开两次后应只剩 1 个菜单,实际 {} 个", popovers.len());
            // 旧菜单的关闭通知这时已经送到窗口:它不应结束内核的会话,因为新菜单还开着。
            js(
                session,
                webview.clone(),
                STATE,
                move |session, state| {
                    expect!(session, state["session"] == true, "新菜单还开着,右键会话不应被旧菜单的关闭提前结束:{state}");
                    popovers[0].popdown();
                    step(
                        session,
                        300,
                        move |session| {
                            expect!(session, popovers_under(webview.as_ref()).is_empty(), "最后一个菜单关闭后 WebView 下不应留浮层");
                            wait_focus_on(session, window.clone(), webview.clone(), "最后一个菜单关闭后", 20, move |session| {
                                js(
                                    session,
                                    webview.clone(),
                                    STATE,
                                    move |session, state| {
                                        expect!(session, state["session"] == false, "最后一个菜单关闭后右键会话应结束:{state}");
                                        println!("[probe] 右键菜单闭环通过:子菜单条目生效,三次关闭都结束了内核的右键会话,焦点都回到了编辑器");
                                        main_menu_command_uses_selection(session, window, webview);
                                    },
                                );
                            });
                        },
                    );
                },
            );
        },
    );
}

/// 找到标题栏的主菜单按钮(汉堡菜单)并打开,稍等后交给 `next`。
fn open_main_menu(session: &Rc<Session>, window: Rc<AppWindow>, next: impl FnOnce(&Rc<Session>) + 'static) {
    let menu_button = find_all_of_type(window.gtk_window(), gtk::MenuButton::static_type())
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::MenuButton>().ok())
        .find(|button| button.icon_name().as_deref() == Some("open-menu-symbolic"));
    let Some(menu_button) = menu_button else {
        session.fail("标题栏里找不到主菜单按钮");
        return;
    };
    menu_button.set_active(true);
    step(session, 400, next);
}

/// 第四步:标题栏的主菜单(汉堡菜单)里的命令要落在刚才的选区上,收起后键盘焦点回到编辑器。
/// 菜单浮层会抢走编辑器的键盘焦点,而 WebKitGTK 失焦时会清掉选区:与对话框同一件事。
fn main_menu_command_uses_selection(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 右键菜单场景:主菜单 › 格式 › 加粗");
    select(session, webview.clone(), "第二段正文", 0, 5, move |session| {
        open_main_menu(
            session,
            window.clone(),
            move |session| {
                expect!(session, click_menu_item(window.gtk_window(), "格式"), "主菜单没有打开,或里面没有「格式」子菜单");
                step(session, 400, move |session| {
                    let item = find_menu_item(window.gtk_window(), "加粗");
                    expect!(session, item.as_ref().is_some_and(|widget| widget.is_mapped()), "「格式」子菜单没有展开,或里面没有「加粗」");
                    let focus_while_open = focused_name(window.gtk_window());
                    item.expect("上面已断言").emit_by_name::<()>("clicked", &[]);
                    step(session, 300, move |session| {
                        js(session, webview.clone(), STATE, move |session, state| {
                            expect!(session, state["strong"] == serde_json::json!(["第二段正文"]), "主菜单的「加粗」没有落在刚才的选区上:{state}");
                            // 菜单收起后键盘焦点回到编辑器:用户接着打字才有着落。
                            wait_focus_on(session, window.clone(), webview.clone(), "主菜单收起后", 20, move |session| {
                                println!("[probe] 主菜单开着时键盘焦点在:{focus_while_open};菜单里的「加粗」落在刚才的选区上,收起后焦点回到编辑器");
                                dialog_from_main_menu(session, window, webview);
                            });
                        });
                    });
                });
            },
        );
    });
}

/// 第五步:从主菜单打开的对话框(插入 › 插入脚注…):取消后选区仍在,键盘焦点回到编辑器。
fn dialog_from_main_menu(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 右键菜单场景:主菜单 › 插入 › 插入脚注…,取消");
    select(session, webview.clone(), "第二段正文", 0, 5, move |session| {
        js(session, webview.clone(), STATE, move |session, before| {
            let selection_before = before["selection"].clone();
            open_main_menu(
                session,
                window.clone(),
                move |session| {
                    expect!(session, click_menu_item(window.gtk_window(), "插入"), "主菜单没有打开,或里面没有「插入」子菜单");
                    step(session, 400, move |session| {
                        expect!(session, click_menu_item(window.gtk_window(), "插入脚注…"), "「插入」子菜单没有展开,或里面没有「插入脚注…」");
                        with_dialog(
                            session,
                            window.clone(),
                            move |session, dialog| {
                                expect!(session, dialog.heading().as_deref() == Some("插入脚注"), "从主菜单应弹出「插入脚注」对话框:{:?}", dialog.heading());
                                find_button(&dialog, "取消").expect("对话框有「取消」").emit_clicked();
                                wait_closed(session, window.clone(), webview.clone(), 15, move |session| {
                                    js(session, webview.clone(), STATE, move |session, state| {
                                        expect!(session, state["selection"] == selection_before, "从主菜单打开的对话框取消后选区应恢复:之前 {selection_before},之后 {state}");
                                        println!("[probe] 从主菜单打开的对话框取消后选区仍在,焦点回到编辑器");
                                        image_url_from_context_menu(session, window, webview);
                                    });
                                });
                            },
                        );
                    });
                },
            );
        });
    });
}

fn image_url_from_context_menu(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    println!("[probe] 右键菜单 › 插入图片 › 插入来自互联网的图片…");
    request_context_menu(session, webview.clone(), 1, move |session, _| {
        expect!(session, click_menu_item(webview.as_ref(), "插入图片"), "缺少插入图片子菜单");
        step(session, 150, move |session| {
            for label in ["插入本地图片…", "插入来自互联网的图片…"] {
                let item = find_menu_item(webview.as_ref(), label);
                expect!(session, item.is_some_and(|w| w.is_mapped() && w.is_sensitive()), "{label} 应可见且可用");
            }
            click_menu_item(webview.as_ref(), "插入来自互联网的图片…");
            with_dialog(session, window.clone(), move |session, dialog| {
                expect!(session, dialog.heading().as_deref() == Some("插入来自互联网的图片"), "应弹出图片地址输入框");
                find_button(&dialog, "取消").expect("对话框有「取消」").emit_clicked();
                wait_closed(session, window, webview, 15, |session| session.finish(Ok(())));
            });
        });
    });
}

/// 等编辑器把文档画出来(每次间隔 250ms,最多 `attempts` 次)。
fn wait_loaded(session: &Rc<Session>, webview: Rc<webkit::WebView>, attempts: u32, next: impl FnOnce(&Rc<Session>) + 'static) {
    if attempts == 0 {
        session.fail("编辑器没有在限定时间内载入文档");
        return;
    }
    js(
        session,
        webview.clone(),
        STATE,
        move |session, state| {
            if state["paragraphs"].as_array().is_some_and(|paragraphs| paragraphs.len() == 2) {
                step(session, 300, next);
            } else {
                step(
                    session,
                    250,
                    move |session| wait_loaded(session, webview, attempts - 1, next),
                );
            }
        },
    );
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    // 界面语言定死,菜单文案才有确定的名字。
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.menu")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    // 走一遍注册(发出 startup):GTK 只允许在 startup 之后往应用里加窗口。
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    let settings = Rc::new(RefCell::new(AppSettings::default()));
    settings.borrow_mut().display_language = "zh-Hans".to_string();
    let windows = Rc::new(RefCell::new(Vec::new()));
    let window = AppWindow::new(&app, &context, settings, windows.clone());
    // 未命名文档 + 给定正文:不碰磁盘,直接得到一个载入好的标签。
    window.open_document_recovered(None, MARKDOWN.to_string());
    window.present();
    // 窗口表按普通启动的流程持有窗口;探针进程退出即释放。
    windows.borrow_mut().push(window.clone());
    std::mem::forget(windows);

    let Some(webview) = find_editor(window.gtk_window()).map(Rc::new) else {
        session.fail("窗口里找不到编辑器 WebView");
        return;
    };
    wait_loaded(
        session,
        webview.clone(),
        40,
        move |session| header_buttons(session, window, webview, 0),
    );
}

fn header_buttons(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>, index: usize) {
    use super::widgets::{click_file_chooser_response, wait_file_chooser_closed, with_file_chooser};
    if index == 4 {
        select(session, webview.clone(), "第一段正文", 0, 5, move |session| {
            pointer_menu(session, window, webview, 0)
        });
        return;
    }
    let action_name = ["win.open", "win.save", "win.sourceMode", "win.sourceMode"][index];
    let button = super::widgets::find_all_matching(window.gtk_window(), &|w| {
        w.is_mapped() && w.downcast_ref::<gtk::Button>().is_some_and(|b| b.action_name().as_deref() == Some(action_name))
    }).into_iter().next().unwrap().downcast::<gtk::Button>().unwrap();
    expect!(session, button.is_sensitive(), "标题栏按钮不可用:{action_name}");
    button.emit_clicked();
    if index < 2 {
        with_file_chooser(session, 25, move |session, dialog| {
            let action = if index == 0 { gtk::FileChooserAction::Open } else { gtk::FileChooserAction::Save };
            expect!(session, dialog.action() == action, "文件选择框类型不符");
            click_file_chooser_response(session, &dialog, gtk::ResponseType::Cancel);
            wait_file_chooser_closed(session, 20, move |session| header_buttons(session, window, webview, index + 1));
        });
    } else {
        step(session, 700, move |session| {
            js(session, webview.clone(), "!document.querySelector('#source-editor').hidden", move |session, value| {
                let source = index == 2;
                let target = if source { "可视化" } else { "源码模式" };
                let eye = button.child().and_then(|c| c.downcast::<gtk::Image>().ok())
                    .is_some_and(|image| image.icon_name().as_deref() == Some("view-reveal-symbolic"));
                expect!(session, value == source && eye == source && button.tooltip_text().as_deref() == Some(target), "源码模式与按钮不一致");
                header_buttons(session, window, webview, index + 1);
            });
        });
    }
}

// 经 WebKit 的实际鼠标路径检查正文、空白处以及关闭后再次右键。
fn pointer_menu(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>, index: usize) {
    use super::x11::{Pointer, root_point};
    let points = [(120., 70.), (12., 12.), (180., 280.), (120., 70.)];
    let Some(pointer) = Pointer::open(&webview.display()) else {
        pick_nested_item(session, window, webview);
        return;
    };
    let (x, y) = points[index];
    let (sx, sy) = root_point(&pointer, webview.upcast_ref(), x, y).unwrap();
    pointer.move_to(sx, sy);
    pointer.secondary_button(true);
    pointer.secondary_button(false);
    step(session, 450, move |session| {
        let menus = popovers_under(webview.as_ref());
        expect!(session, menus.len() == 1 && menus[0].is_mapped(), "右键 ({x},{y}) 后应显示一个菜单,实际 {}", menus.len());
        expect!(session, find_menu_item(&menus[0], "段落").is_some(), "未显示编辑器菜单");
        if index % 2 == 1 {
            pointer.tap_key(0xff1b); // Escape
        } else {
            pointer.move_to(sx - 5, sy - 5);
            pointer.main_button(true);
            pointer.main_button(false);
        }
        step(session, 300, move |session| {
            expect!(session, popovers_under(webview.as_ref()).is_empty(), "菜单未关闭");
            if index + 1 < points.len() {
                pointer_menu(session, window, webview, index + 1);
            } else {
                pointer.tap_key(u64::from(b'x'));
                step(session, 250, move |session| {
                    js(session, webview.clone(), STATE, move |session, state| {
                        expect!(session, state["paragraphs"].to_string().contains('x'), "Esc 后无法输入:{state}");
                        pointer.tap_key(0xff08); // BackSpace
                        step(session, 250, move |session| pick_nested_item(session, window, webview));
                    });
                });
            }
        });
    });
}
