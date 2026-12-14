// 场景 tabs:标签页命令与它们的效果(对齐 macOS 的「视图 › 标签页管理」与 Windows 的 Alt+N)。
//   下一个 / 上一个标签到头绕回另一头;只有一个标签时不动;
//   切换到标签页 N(Alt+N):第 N 个标签存在才切,越界不动;
//   关闭其他标签:活动标签留着,其余的关掉;
//   关掉的标签进「已关闭标签」,重新打开能回来;关闭被取消的标签不进记录。
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use markleaf::data::settings::{AppSettings, ExternalFileOpenMode};
use markleaf::editor::webview::build_context;
use markleaf::ui::window::AppWindow;

use super::widgets::{
    activate_command, active_tab_index, find_active_editor, focus_editor, js, open_message_dialog, press_dialog_button, select, step, tab_count,
};
use super::{Scratch, Session};

/// 活动标签的编辑器(场景里会开、关标签,每次都按当时的活动标签找)。
fn active_webview(session: &Rc<Session>, window: &AppWindow) -> Option<Rc<webkit::WebView>> {
    let found = find_active_editor(window.gtk_window()).map(Rc::new);
    if found.is_none() {
        session.fail("窗口里找不到活动标签的编辑器");
    }
    found
}

/// 编辑器里的正文(等文档载入用)。
const TEXT: &str = "document.querySelector('.ProseMirror')?.textContent ?? ''";

/// 等活动标签的编辑器里出现 `needle`(文档载入完成,焦点也能落上去),再继续。
fn wait_text(session: &Rc<Session>, window: Rc<AppWindow>, needle: &'static str, attempts: u32, next: impl FnOnce(&Rc<Session>, Rc<AppWindow>) + 'static) {
    if attempts == 0 {
        session.fail(format!("活动标签里没有在限定时间内出现「{needle}」"));
        return;
    }
    let Some(webview) = active_webview(session, &window) else { return };
    js(session, webview, TEXT, move |session, value| {
        if value.as_str().is_some_and(|text| text.contains(needle)) {
            next(session, window);
        } else {
            step(session, 150, move |session| wait_text(session, window, needle, attempts - 1, next));
        }
    });
}

/// 点一条命令,稍等后断言活动标签的序号与标签数。
fn expect_tabs(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    what: &'static str,
    command: &'static str,
    index: usize,
    count: usize,
    next: impl FnOnce(&Rc<Session>, Rc<AppWindow>) + 'static,
) {
    activate_command(&window, command);
    step(session, 400, move |session| {
        let actual = (active_tab_index(&window), tab_count(&window));
        if actual == (Some(index), count) {
            next(session, window);
        } else {
            session.fail(format!("{what}:点「{command}」之后应在第 {index} 个标签、共 {count} 个,实际 {actual:?}"));
        }
    });
}

/// 第一步:三个标签,下一个 / 上一个绕回,Alt+N 与越界。
fn switching(session: &Rc<Session>, window: Rc<AppWindow>) {
    println!("[probe] 标签页:切换");
    // 连开三个文档之后活动的是最后一个(第 2 个)。先明确切到第 0 个,后面每一步的断言
    // 才有已知的起点。
    expect_tabs(session, window.clone(), "切到第一个", "switchToTab1", 0, 3, |session, window| {
        expect_tabs(session, window.clone(), "下一个", "tabNext", 1, 3, |session, window| {
            expect_tabs(session, window.clone(), "再到下一个", "tabNext", 2, 3, |session, window| {
                // 最后一个的下一个绕回第一个。
                expect_tabs(session, window.clone(), "绕回", "tabNext", 0, 3, |session, window| {
                    // 第一个的上一个是最后一个。
                    expect_tabs(session, window.clone(), "反向绕回", "tabPrevious", 2, 3, |session, window| {
                        expect_tabs(session, window.clone(), "上一个", "tabPrevious", 1, 3, |session, window| {
                            // Alt+3:第三个标签;Alt+1:第一个。
                            expect_tabs(session, window.clone(), "Alt+3", "switchToTab3", 2, 3, |session, window| {
                                expect_tabs(session, window.clone(), "Alt+1", "switchToTab1", 0, 3, |session, window| {
                                    // 没有第 9 个标签:不动。
                                    expect_tabs(session, window, "Alt+9 越界", "switchToTab9", 0, 3, closing_others);
                                });
                            });
                        });
                    });
                });
            });
        });
    });
}

/// 第二步:关闭其他标签,活动的留着,其余的关掉;之后只剩一个标签,切换类的命令不动。
fn closing_others(session: &Rc<Session>, window: Rc<AppWindow>) {
    println!("[probe] 标签页:关闭其他");
    // 先切到第二个标签,让它成为留下来的那个。
    expect_tabs(session, window.clone(), "切到第二个", "switchToTab2", 1, 3, |session, window| {
        activate_command(&window, "closeOtherTabs");
        step(session, 800, move |session| {
            let paths = window.tab_paths();
            expect!(session, tab_count(&window) == 1, "关闭其他之后应只剩一个标签,实际 {}:{}", tab_count(&window), paths.join(", "));
            expect!(session, paths.len() == 1 && paths[0].ends_with("doc2.md"), "留下的应是活动的第二个标签:{paths:?}");
            println!("[probe] 关闭其他之后只剩活动的标签:{}", paths[0]);
            // 只有一个标签:下一个 / 上一个不动,关闭其他也不动。
            expect_tabs(session, window.clone(), "单标签的下一个", "tabNext", 0, 1, |session, window| {
                expect_tabs(session, window.clone(), "单标签的上一个", "tabPrevious", 0, 1, |session, window| {
                    expect_tabs(session, window, "单标签的关闭其他", "closeOtherTabs", 0, 1, reopening);
                });
            });
        });
    });
}

/// 第三步:重新打开关闭的标签,刚才被关掉的两个能回来(后关的先开)。
fn reopening(session: &Rc<Session>, window: Rc<AppWindow>) {
    println!("[probe] 标签页:重新打开关闭的标签");
    // 关闭其他时两个标签被关:doc1 与 doc3。关掉的顺序是标签的顺序,记录是 doc1、doc3,
    // 重新打开从最后一条取起。
    expect_after_reopen(session, window.clone(), "doc3.md", 2, |session, window| {
        expect_after_reopen(session, window, "doc1.md", 3, cancelled_close);
    });
}

/// 重新打开一个标签,断言活动标签的路径以 `file_name` 结尾、标签数是 `count`。
fn expect_after_reopen(
    session: &Rc<Session>,
    window: Rc<AppWindow>,
    file_name: &'static str,
    count: usize,
    next: impl FnOnce(&Rc<Session>, Rc<AppWindow>) + 'static,
) {
    activate_command(&window, "restoreClosedTab");
    step(session, 800, move |session| {
        let paths = window.tab_paths();
        let active = active_tab_index(&window).and_then(|index| paths.get(index));
        if tab_count(&window) == count && active.is_some_and(|path| path.ends_with(file_name)) {
            println!("[probe] 重新打开了 {file_name},共 {count} 个标签");
            next(session, window);
        } else {
            session.fail(format!("重新打开的应是 {file_name}(共 {count} 个标签),实际 {paths:?}"));
        }
    });
}

/// 第四步:关闭被取消的标签不进「已关闭标签」。
/// 弄脏一个标签,发起关闭后点取消;再关掉另一个(没改过,不问)。之后重新打开的应是真关掉的那个,
/// 被取消的那个还开着、不该再开一份。
fn cancelled_close(session: &Rc<Session>, window: Rc<AppWindow>) {
    println!("[probe] 标签页:取消关闭的标签不进已关闭记录");
    // 现在三个标签:doc2(第 0 个)、doc3、doc1。活动的是 doc1。先把 doc3 关掉,腾出干净的场面
    // (它没改过,直接关)。
    expect_tabs(session, window.clone(), "切到 doc3", "switchToTab2", 1, 3, |session, window| {
        activate_command(&window, "closeCurrentTab");
        step(session, 800, move |session| {
            let paths = window.tab_paths();
            expect!(session, paths.len() == 2 && paths.iter().all(|path| !path.ends_with("doc3.md")), "关掉 doc3 之后应剩两个标签:{paths:?}");
            // 弄脏活动的标签 doc1:选中「第 1 个文档」加粗(选区要先等编辑器拿到焦点,
            // select 自己会做)。
            let Some(webview) = active_webview(session, &window) else { return };
            select(session, webview, "第 1 个文档", 0, 4, move |session| {
                activate_command(&window, "toggleBold");
                let recent = window.gtk_window().lookup_action("openRecent").unwrap();
                recent.activate(Some(&paths[1].to_variant()));
                step(session, 600, move |session| {
                    // “当前标签页”打开最近文件也要确认。取消后原标签和关闭历史不变。
                    let other = std::path::Path::new(&paths[1]).with_file_name("doc3.md");
                    recent.activate(Some(&other.to_string_lossy().as_ref().to_variant()));
                    step(session, 500, move |session| {
                        let Some(dialog) = open_message_dialog("是否保存对“doc1.md”的修改？") else {
                            session.fail(format!("弄脏的文档关闭时应弹确认框;开着的:{:?}", super::widgets::message_dialog_headings()));
                            return;
                        };
                        press_dialog_button(session, &dialog, "取消");
                        step(session, 800, move |session| {
                            let paths = window.tab_paths();
                            expect!(session, paths.len() == 2, "取消之后两个标签都应还在:{paths:?}");
                            expect!(session, paths.iter().any(|path| path.ends_with("doc1.md")), "取消的标签应还开着:{paths:?}");
                            // 关掉另一个没改过的标签 doc2(切过去再关)。
                            expect_tabs(session, window.clone(), "切到 doc2", "switchToTab1", 0, 2, |session, window| {
                                activate_command(&window, "closeCurrentTab");
                                step(session, 800, move |session| {
                                    // doc2 没改过,直接关掉;只剩被取消的 doc1。
                                    let paths = window.tab_paths();
                                    expect!(session, paths.len() == 1 && paths[0].ends_with("doc1.md"), "关掉 doc2 之后应只剩 doc1:{paths:?}");
                                    // 重新打开:记录里只有 doc2。要是被取消的 doc1 也进了记录,
                                    // 这里会再开一份 doc1。
                                    activate_command(&window, "restoreClosedTab");
                                    step(session, 800, move |session| {
                                        let paths = window.tab_paths();
                                        let doc1 = paths.iter().filter(|path| path.ends_with("doc1.md")).count();
                                        expect!(
                                            session,
                                            paths.len() == 2 && paths.iter().any(|path| path.ends_with("doc2.md")) && doc1 == 1,
                                            "重新打开的应是真关掉的 doc2,被取消的 doc1 不该再开一份:{paths:?}"
                                        );
                                        println!("[probe] 取消关闭的标签没有被记成已关闭");
                                        discard_and_finish(session, window);
                                    });
                                });
                            });
                        });
                    });
                });
            });
        });
    });
}

/// 收尾:把弄脏的标签按「不保存」关掉,窗口空了就结束(不留下未保存的修改)。
fn discard_and_finish(session: &Rc<Session>, window: Rc<AppWindow>) {
    // 重新打开后活动的是 doc2;切回 doc1 再关。
    expect_tabs(session, window.clone(), "切回 doc1", "switchToTab1", 0, 2, |session, window| {
        activate_command(&window, "closeCurrentTab");
        step(session, 500, move |session| {
            let Some(dialog) = open_message_dialog("是否保存对“doc1.md”的修改？") else {
                session.fail(format!("收尾时弄脏的文档应弹确认框;开着的:{:?}", super::widgets::message_dialog_headings()));
                return;
            };
            press_dialog_button(session, &dialog, "不保存");
            step(session, 800, move |session| {
                expect!(session, tab_count(&window) == 1, "不保存并关闭之后应剩一个标签:{:?}", window.tab_paths());
                activate_command(&window, "closeCurrentTab");
                step(session, 800, move |session| {
                    expect!(session, tab_count(&window) == 0, "最后一个标签也应关掉:{:?}", window.tab_paths());
                    println!("[probe] 标签页的切换、关闭与重新打开都按标签数行事");
                    reopen_untitled(session, window);
                });
            });
        });
    });
}

fn reopen_untitled(session: &Rc<Session>, window: Rc<AppWindow>) {
    window.open_document_recovered(None, "草稿正文".to_owned());
    wait_text(session, window, "草稿正文", 60, move |session, window| {
        let before = window.session_record().tabs[0].untitled_sequence;
        let Some(webview) = active_webview(session, &window) else { return };
        select(session, webview, "草稿正文", 0, 4, move |session| {
            activate_command(&window, "toggleBold");
            step(session, 400, move |session| {
                activate_command(&window, "closeCurrentTab");
                step(session, 400, move |session| {
                    let Some(dialog) = open_message_dialog("是否保存此文档？") else {
                        session.fail("未命名草稿应询问是否保存");
                        return;
                    };
                    press_dialog_button(session, &dialog, "删除");
                    step(session, 500, move |session| {
                        expect!(session, tab_count(&window) == 0, "草稿应已关闭");
                        expect!(session, window.session_record().closed_tabs.iter().all(|r| r.path.is_some()), "草稿不能写入清单");
                        activate_command(&window, "restoreClosedTab");
                        step(session, 500, move |session| {
                            wait_text(session, window, "草稿正文", 60, move |session, window| {
                                let record = window.session_record();
                                expect!(session, record.tabs[0].dirty && record.tabs[0].untitled_sequence == before, "应保留序号及未保存状态");
                                let Some(webview) = active_webview(session, &window) else { return };
                                js(session, webview, "document.querySelector('.ProseMirror strong')?.textContent", |session, text| {
                                    expect!(session, text == "草稿正文", "应恢复关闭前最后一次加粗:{text}");
                                    session.finish(Ok(()));
                                });
                            });
                        });
                    });
                });
            });
        });
    });
}

pub fn run(session: &Rc<Session>) {
    let _ = adw::init();
    markleaf::export::styles::init(&[markleaf::app::styles_root()]);
    // 界面语言定死,对话框标题才有确定的名字。
    markleaf::l10n::set_language("zh-Hans");
    let root = markleaf::app::editor_resources_root();
    if !root.join("index.html").is_file() {
        session.fail(format!("缺 {}/index.html", root.display()));
        return;
    }
    let scratch = Scratch::new("tabs");
    let docs: Vec<std::path::PathBuf> = (1..=3)
        .map(|index| {
            let path = scratch.path().join(format!("doc{index}.md"));
            // 每份文档的正文各不相同,等载入时好认。
            let tail = if index == 3 { "正文\n\n".repeat(60) + "## 末尾标题\n" } else { String::new() };
            let _ = std::fs::write(&path, format!("# 标题{index}\n\n第 {index} 个文档,正文只有一个段落。\n\n第二段是凑数的。\n\n{tail}"));
            path
        })
        .collect();
    if docs.iter().any(|path| !path.is_file()) {
        session.fail("写测试文档失败");
        return;
    }
    std::mem::forget(scratch);

    let context = build_context(&root);
    let app = adw::Application::builder()
        .application_id("com.markleaf.probe.tabs")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    if let Err(error) = app.register(None::<&gio::Cancellable>) {
        session.fail(format!("应用注册失败:{error}"));
        return;
    }
    let settings = Rc::new(RefCell::new(AppSettings {
        display_language: "zh-Hans".to_string(),
        // 这个场景验的是标签的关闭确认,不是切标签自动保存。
        save_on_document_switch: false,
        ..AppSettings::default()
    }));
    let windows = Rc::new(RefCell::new(Vec::new()));
    let window = AppWindow::new(&app, &context, settings.clone(), windows.clone());
    let recent = window.gtk_window().lookup_action("openRecent").unwrap();
    let folder = window.gtk_window().lookup_action("openRecentFolder").unwrap();
    let parent = docs[0].parent().unwrap();
    folder.activate(Some(&parent.to_string_lossy().as_ref().to_variant()));
    let stored = markleaf::data::settings::load_settings(&markleaf::app::settings_path());
    expect!(session, stored.recent_folders.first().is_some_and(|f| std::path::Path::new(&f.path) == parent),
        "打开最近文件夹后应立即持久化访问顺序");
    folder.activate(Some(&parent.join("missing").to_string_lossy().as_ref().to_variant()));
    expect!(session, window.workspace_path().as_deref() == Some(parent), "失效目录不应替换工作区");
    recent.activate(Some(&docs[0].to_string_lossy().as_ref().to_variant()));
    window.open_document_in_tab(&docs[0]);
    let alias = docs[0].with_file_name("链接 1.md");
    std::os::unix::fs::symlink(&docs[0], &alias).unwrap();
    window.open_document_in_tab(&alias);
    let hard_link = docs[0].with_file_name("硬链接.md");
    std::fs::hard_link(&docs[0], &hard_link).unwrap();
    recent.activate(Some(&hard_link.to_string_lossy().as_ref().to_variant()));
    window.open_document_in_tab(&docs[0].with_file_name("missing.md"));
    let pipe = docs[0].with_file_name("pipe.md");
    rustix::fs::mkfifoat(rustix::fs::CWD, &pipe, rustix::fs::Mode::RUSR).unwrap();
    window.open_document_in_tab(&pipe);
    for path in &docs[1..] {
        window.open_document_in_tab(path);
    }
    window.present();
    windows.borrow_mut().push(window.clone());
    let second = AppWindow::new(&app, &context, settings.clone(), windows.clone());
    windows.borrow_mut().push(second.clone());

    step(session, 1500, move |session| {
        expect!(session, tab_count(&window) == 3, "应打开三个标签:{:?}", window.tab_paths());
        expect!(session, window.tab_paths() == docs.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
            "并发请求、重复路径、链接与读取失败不得打乱标签顺序: {:?}", window.tab_paths());
        expect!(session, settings.borrow().recent_files.len() == 3, "打开失败与重复路径不应增加最近记录");
        let root = docs[0].parent().unwrap();
        let old = root.join("旧目录");
        let nested = old.join("子目录");
        std::fs::create_dir_all(&nested).unwrap();
        second.open_workspace(&nested);
        let renamed = root.join(markleaf::workspace::mutation::rename_entry(root, "旧目录", "新目录").unwrap());
        window.sync_workspace_change(&old, Some(&renamed));
        let moved = renamed.join("子目录");
        expect!(session, second.workspace_path().as_ref() == Some(&moved), "其他窗口的工作区应随祖先目录改名");
        expect!(session, second.session_record().workspace_path.as_deref() == moved.to_str(), "会话应记录新工作区路径");
        std::fs::remove_dir(&moved).unwrap();
        window.sync_workspace_change(&moved, None);
        expect!(session, second.workspace_path().is_none() && second.session_record().workspace_path.is_none(),
            "工作区根删除后不能继续监视或恢复旧目录");
        expect!(session, window.workspace_path().as_deref() == Some(root), "父工作区应保持打开");
        second.present();
        second.open_external_documents(&[alias]);
        step(session, 700, move |session| {
            expect!(session, second.tab_paths().is_empty() && active_tab_index(&window) == Some(0),
                "从外部打开链接应激活另一窗口的原标签");
            let extra = |name: &str| {
                let path = docs[0].with_file_name(name);
                std::fs::write(&path, name).unwrap();
                path
            };
            let a = extra("a.md");
            let b = extra("b.md");
            let c = extra("c.md");
            let d = extra("d.md");
            settings.borrow_mut().external_file_open_mode = ExternalFileOpenMode::NewTab;
            second.open_external_documents(&[a.clone(), b.clone()]);
            step(session, 900, move |session| {
                expect!(session, tab_count(&second) == 2 && windows.borrow().len() == 2, "新标签模式应复用窗口");
                second.select_tab(0);
                settings.borrow_mut().external_file_open_mode = ExternalFileOpenMode::CurrentWindow;
                second.open_external_documents(&[c.clone(), d.clone()]);
                step(session, 1100, move |session| {
                    let paths = second.tab_paths();
                    expect!(session, paths.len() == 2 && paths[0].ends_with("/c.md") && paths[1].ends_with("/b.md")
                        && active_tab_index(&second) == Some(0), "首个文件应原位替换:{paths:?}");
                    expect!(session, windows.borrow().len() == 3, "后续文件应另开窗口");
                    let third = windows.borrow()[2].clone();
                    expect!(session, third.tab_paths() == [d.to_string_lossy()], "新窗口应显示 d.md");
                    settings.borrow_mut().multi_tab_enabled = false;
                    third.apply_preferences_to_all();
                    activate_command(&third, "newPlainText");
                    step(session, 600, move |session| {
                        expect!(session, tab_count(&third) == 1 && third.tab_paths().is_empty(),
                            "单文档新建文本应替换原文档");
                        third.open_document_in_tab(&a);
                        step(session, 900, move |session| {
                            expect!(session, tab_count(&third) == 1 && third.tab_paths() == [a.to_string_lossy()],
                                "单文档打开应复用当前标签");
                            third.open_document_recovered(None, "# 恢复草稿".into());
                            expect!(session, windows.borrow().len() == 4 && tab_count(&third) == 1,
                                "单文档恢复应另开窗口并保留原文档");
                            settings.borrow_mut().multi_tab_enabled = true;
                            third.apply_preferences_to_all();
                            third.gtk_window().close();
                            second.gtk_window().close();
                            window.present();
                            window.open_document_in_tab(&docs[2]);
                            check_outline(session, window);
                        });
                    });
                });
            });
        });
    });
}

fn check_outline(session: &Rc<Session>, window: Rc<AppWindow>) {
    wait_text(session, window, "第 3 个文档", 40, |session, window| {
        // 连开三个标签之后焦点在标签栏上;交给编辑器,后面的选区操作才有着落。
        let Some(webview) = active_webview(session, &window) else { return };
        expect!(session, has_heading(&window), "第三个文档的大纲未加载");
        let Some(count) = super::widgets::find_all_of_type(window.gtk_window(), gtk::Button::static_type())
            .into_iter()
            .filter_map(|widget| widget.downcast::<gtk::Button>().ok()?.label())
            .find(|label| label.ends_with(" 字符") && label.as_str() != "0 字符")
        else {
            session.fail("未找到原文档字数");
            return;
        };
        expect_tabs(session, window, "新建空白文档", "new", 3, 4, move |session, window| {
            expect!(session, !has_heading(&window), "空白文档仍有原大纲");
            expect_tabs(session, window, "关闭空白文档", "closeCurrentTab", 2, 3, move |session, window| {
                expect!(session, has_heading(&window), "关闭空白文档后未恢复原大纲");
                expect!(session, super::widgets::find_button(window.gtk_window(), &count).is_some(), "原文档字数未恢复");
                activate_command(&window, "outlineTab");
                step(session, 600, move |session| click_outline(session, window, webview));
            });
        });
    });
}

#[allow(deprecated)]
fn has_heading(window: &AppWindow) -> bool {
    super::widgets::find_all_of_type(window.gtk_window(), gtk::TreeView::static_type())
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::TreeView>().ok()?.model())
        .any(|model| model.iter_first().is_some_and(|iter| model.get::<String>(&iter, 0) == "标题3"))
}

#[allow(deprecated)]
fn click_outline(session: &Rc<Session>, window: Rc<AppWindow>, webview: Rc<webkit::WebView>) {
    use super::x11::{Pointer, root_point};
    let Some(pointer) = Pointer::open(&webview.display()) else {
        focus_editor(session, webview, move |session| switching(session, window));
        return;
    };
    let tree = super::widgets::find_all_of_type(window.gtk_window(), gtk::TreeView::static_type())
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::TreeView>().ok())
        .find(|tree| tree.is_mapped() && tree.model().is_some_and(|m| m.iter_n_children(None) == 2))
        .expect("应显示两个标题");
    let row = tree.background_area(Some(&gtk::TreePath::from_indices(&[1])), None);
    let (x, y) = root_point(&pointer, tree.upcast_ref(), 50., f64::from(row.y() + row.height() / 2)).unwrap();
    pointer.move_to(x, y);
    pointer.main_button(true);
    pointer.main_button(false);
    step(session, 700, move |session| {
        js(session, webview.clone(), "document.querySelector('.ProseMirror h2').getBoundingClientRect().top < innerHeight", move |session, visible| {
            expect!(session, visible == true, "单击大纲后未跳转到末尾标题");
            focus_editor(session, webview, move |session| switching(session, window));
        });
    });
}
