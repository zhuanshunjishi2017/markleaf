// 场景 menu-lifecycle:ui::context_menu::present 的生命周期约定。不涉及编辑器:菜单挂在一个
// 可聚焦的输入框上(真实用法里是 WebView)。
//   点条目:命令立刻交给宿主,菜单立刻隐藏,键盘焦点立刻回到父控件;摘掉浮层与关闭通知在
//          下一轮主循环才发生(菜单命令先于「结束右键会话」到达内核);
//   点子菜单里的条目:整个菜单一起收起(GTK 自己不会收);
//   弹新菜单顶掉旧菜单:旧的收到关闭通知,新的还在;
//   每个菜单只报告一次关闭。
use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;

use markleaf::ui::context_menu::{present, Entry, OpenMenu};

use super::widgets::{find_menu_item, popovers_under, step};
use super::Session;

/// 探针观察到的事件,按发生顺序。
#[derive(Debug, Clone, PartialEq)]
enum Event {
    /// 菜单条目把命令交给了宿主。
    Command(String),
    /// 编号为 n 的菜单报告关闭。
    Closed(usize),
}

impl Event {
    fn name(&self) -> String {
        match self {
            Event::Command(command) => format!("命令 {command}"),
            Event::Closed(id) => format!("菜单 {id} 关闭"),
        }
    }
}

type Events = Rc<RefCell<Vec<Event>>>;

fn log(events: &Events) -> String {
    events.borrow().iter().map(Event::name).collect::<Vec<_>>().join(" → ")
}

macro_rules! expect {
    ($session:expr, $condition:expr, $($arg:tt)+) => {
        if !($condition) {
            $session.fail(format!($($arg)+));
            return;
        }
    };
}

fn entries() -> Vec<Entry> {
    vec![
        Entry::Item { label: "甲".to_string(), command: "a".to_string(), enabled: true, shortcut: None },
        Entry::Submenu {
            label: "插入图片".to_string(),
            children: vec![Entry::Item { label: "图片".to_string(), command: "image".to_string(), enabled: true, shortcut: None }],
        },
        Entry::Submenu {
            label: "子".to_string(),
            children: vec![Entry::Item { label: "乙".to_string(), command: "b".to_string(), enabled: true, shortcut: None }],
        },
    ]
}

/// 场景共用的状态:窗口、菜单的父控件(输入框)、事件记录、打开过的菜单
/// (关闭通知带来菜单本身,凭 is_same 认编号)。
struct Harness {
    window: Rc<gtk::Window>,
    entry: Rc<gtk::Entry>,
    events: Events,
    known: Rc<RefCell<Vec<(usize, OpenMenu)>>>,
}

impl Harness {
    /// 弹一个编号为 `id` 的菜单,记下它的句柄。
    fn open_menu(&self, id: usize) -> OpenMenu {
        let on_command: Rc<dyn Fn(&str)> = {
            let events = self.events.clone();
            Rc::new(move |command: &str| events.borrow_mut().push(Event::Command(command.to_string())))
        };
        let on_closed: Rc<dyn Fn(&OpenMenu)> = {
            let events = self.events.clone();
            let known = self.known.clone();
            Rc::new(move |menu: &OpenMenu| {
                let id = known.borrow().iter().find(|(_, known)| known.is_same(menu)).map_or(0, |(id, _)| *id);
                events.borrow_mut().push(Event::Closed(id));
            })
        };
        let menu = present(self.entry.as_ref(), &entries(), Default::default(), &gdk::Rectangle::new(10, 10, 1, 1), on_command, on_closed);
        self.known.borrow_mut().push((id, menu.clone()));
        menu
    }

    fn events(&self) -> Vec<Event> {
        self.events.borrow().clone()
    }

    /// 输入框下面挂着的浮层里,显示着的个数。
    fn shown_menus(&self) -> usize {
        popovers_under(self.entry.as_ref()).iter().filter(|popover| popover.is_mapped()).count()
    }

    /// 键盘焦点是否回到了输入框或它内部的控件(菜单关闭时 GTK 把焦点交还给浮层的父控件)。
    fn focus_is_entry(&self) -> bool {
        let entry = self.entry.as_ptr() as *const ();
        let mut widget = RootExt::focus(self.window.as_ref());
        while let Some(current) = widget {
            if std::ptr::eq(current.as_ptr() as *const (), entry) {
                return true;
            }
            widget = current.parent();
        }
        false
    }

    fn focused_name(&self) -> String {
        RootExt::focus(self.window.as_ref()).map_or_else(|| "无".to_string(), |widget| widget.type_().to_string())
    }
}

pub fn run(session: &Rc<Session>) {
    let window = Rc::new(gtk::Window::builder().default_width(500).default_height(400).build());
    let entry = Rc::new(gtk::Entry::new());
    window.set_child(Some(entry.as_ref()));
    window.present();
    let harness = Rc::new(Harness {
        window,
        entry,
        events: Rc::new(RefCell::new(Vec::new())),
        known: Rc::new(RefCell::new(Vec::new())),
    });

    // 窗口映射稳定后再弹菜单(窗口还没映射时弹出的浮层会跟着首次布局一起收起)。
    step(session, 600, move |session| {
        harness.entry.grab_focus();
        harness.open_menu(1);
        let popovers = popovers_under(harness.entry.as_ref());
        expect!(session, popovers.len() == 1 && popovers[0].is_mapped(), "弹出后输入框下应有 1 个已映射的菜单,实际 {} 个", popovers.len());
        let popover = popovers[0].clone();
        let item = find_menu_item(harness.entry.as_ref(), "甲");
        expect!(session, item.is_some(), "菜单里找不到条目「甲」");
        item.expect("上面已断言").emit_by_name::<()>("clicked", &[]);

        // 点的瞬间:命令已分派、菜单已隐藏、焦点已回到输入框,关闭通知还没到。
        expect!(session, harness.events() == [Event::Command("a".to_string())], "点条目后应只有命令事件:{}", log(&harness.events));
        expect!(session, !popover.is_visible(), "点条目后菜单应立刻隐藏");
        expect!(session, harness.focus_is_entry(), "点条目后键盘焦点应立刻回到输入框,实际在 {}", harness.focused_name());

        let harness = harness.clone();
        step(session, 300, move |session| {
            expect!(
                session,
                harness.events() == [Event::Command("a".to_string()), Event::Closed(1)],
                "关闭通知应晚于命令、且只来一次:{}",
                log(&harness.events)
            );
            expect!(session, popover.parent().is_none(), "关闭通知到达时浮层应已从输入框上摘下");

            harness.open_menu(2);
            let submenu = find_menu_item(harness.entry.as_ref(), "子");
            expect!(session, submenu.is_some(), "菜单里找不到子菜单「子」");
            submenu.expect("上面已断言").emit_by_name::<()>("clicked", &[]);

            let harness = harness.clone();
            step(session, 300, move |session| {
                let item = find_menu_item(harness.entry.as_ref(), "乙");
                expect!(session, item.is_some(), "子菜单「子」里找不到条目「乙」");
                item.expect("上面已断言").emit_by_name::<()>("clicked", &[]);

                // 点的是子菜单里的条目:最外层的菜单也要收起,否则会一直留在屏幕上。
                expect!(session, harness.shown_menus() == 0, "点子菜单里的条目后整个菜单应收起");
                expect!(session, harness.focus_is_entry(), "点子菜单条目后键盘焦点应回到输入框");

                let harness = harness.clone();
                step(session, 300, move |session| {
                    expect!(
                        session,
                        harness.events()
                            == [
                                Event::Command("a".to_string()),
                                Event::Closed(1),
                                Event::Command("b".to_string()),
                                Event::Closed(2),
                            ],
                        "子菜单条目的命令与关闭通知:{}",
                        log(&harness.events)
                    );
                    expect!(session, popovers_under(harness.entry.as_ref()).is_empty(), "菜单收起后不应留在输入框下");

                    harness.open_menu(3);
                    let harness = harness.clone();
                    step(session, 300, move |session| {
                        // 窗口弹新菜单顶掉旧菜单的顺序:先关旧,再弹新。
                        harness.known.borrow()[2].1.close();
                        harness.open_menu(4);
                        expect!(session, harness.shown_menus() == 1, "顶替后应只剩新菜单显示着,实际 {} 个", harness.shown_menus());

                        let harness = harness.clone();
                        step(session, 300, move |session| {
                            let so_far = harness.events();
                            expect!(session, so_far.len() == 5 && so_far.last() == Some(&Event::Closed(3)), "被顶掉的旧菜单应报告一次关闭:{}", log(&harness.events));
                            expect!(session, popovers_under(harness.entry.as_ref()).len() == 1, "旧菜单关闭后应只剩新菜单挂在输入框下");
                            harness.known.borrow()[3].1.close();
                            expect!(session, harness.focus_is_entry(), "菜单收起后键盘焦点应回到输入框");

                            let harness = harness.clone();
                            step(session, 300, move |session| {
                                let so_far = harness.events();
                                expect!(session, so_far.len() == 6 && so_far.last() == Some(&Event::Closed(4)), "新菜单关闭后应报告一次关闭:{}", log(&harness.events));
                                expect!(session, popovers_under(harness.entry.as_ref()).is_empty(), "全部关闭后输入框下不应留菜单");
                                check_hover(session, harness);
                            });
                        });
                    });
                });
            });
        });
    });
}

fn check_hover(session: &Rc<Session>, harness: Rc<Harness>) {
    use super::x11::{root_center, Pointer};
    let Some(pointer) = Pointer::open(&gtk::prelude::WidgetExt::display(harness.entry.as_ref())) else {
        session.finish(Ok(()));
        return;
    };
    harness.open_menu(5);
    step(session, 300, move |session| {
        let Some(parent) = find_menu_item(harness.entry.as_ref(), "子") else { return session.fail("找不到子菜单入口") };
        let Some((px, py)) = root_center(&pointer, &parent) else { return session.fail("无法定位子菜单入口") };
        pointer.move_to(px, py);
        step(session, 600, move |session| {
            let Some(item) = find_menu_item(harness.entry.as_ref(), "乙") else { return session.fail("找不到子菜单条目") };
            expect!(session, item.is_mapped(), "悬停应展开子菜单");
            let Some((x, y)) = root_center(&pointer, &item) else { return session.fail("无法定位子菜单条目") };
            pointer.move_to(x, y);
            step(session, 450, move |session| {
                expect!(session, item.is_mapped(), "进入子菜单后不应误关");
                pointer.move_to(1, 1);
                step(session, 600, move |session| {
                    expect!(session, !item.is_mapped() && parent.is_mapped(), "移至空白处应只关闭子菜单");
                    pointer.move_to(px, py);
                    step(session, 600, move |session| {
                        expect!(session, item.is_mapped(), "再次悬停应重新展开");
                        check_return(session, harness, pointer, parent, item, 0);
                    });
                });
            });
        });
    });
}

fn check_return(session: &Rc<Session>, harness: Rc<Harness>, pointer: super::x11::Pointer,
                parent: gtk::Widget, item: gtk::Widget, round: usize) {
    use super::x11::root_center;
    let targets = ["甲", "插入图片", "甲", "插入图片"];
    let Some(label) = targets.get(round) else {
        check_dismiss(session, harness, pointer, 0);
        return;
    };
    let Some((x, y)) = find_menu_item(harness.entry.as_ref(), label).and_then(|w| root_center(&pointer, &w)) else {
        return session.fail("找不到相邻菜单项");
    };
    pointer.move_to(x, y);
    step(session, 600, move |session| {
        expect!(session, parent.is_mapped() && !item.is_mapped(), "第 {round} 轮移开应关闭子菜单");
        let image = find_menu_item(harness.entry.as_ref(), "图片");
        expect!(session, image.as_ref().is_some_and(|w| w.is_mapped()) == (round % 2 == 1), "第 {round} 轮图片菜单状态错误");
        let Some((x, y)) = root_center(&pointer, &parent) else { return session.fail("无法定位菜单入口") };
        pointer.move_to(x, y);
        step(session, 600, move |session| {
            expect!(session, item.is_mapped(), "第 {round} 轮返回应重新展开子菜单");
            expect!(session, !image.is_some_and(|w| w.is_mapped()), "相邻菜单不能同时展开");
            check_return(session, harness, pointer, parent, item, round + 1);
        });
    });
}

fn check_dismiss(session: &Rc<Session>, harness: Rc<Harness>, pointer: super::x11::Pointer, round: usize) {
    use super::x11::root_center;
    // 覆盖立即点击、子菜单 250ms 收起计时器两侧、完全收起后点击，以及 Esc。
    let delays = [0, 200, 245, 250, 255, 300, 600];
    let select = round == delays.len();
    let escape = round == delays.len() + 1;
    let Some((x, y)) = find_menu_item(harness.entry.as_ref(), "插入图片").and_then(|w| root_center(&pointer, &w)) else {
        return session.fail("无法定位插入图片");
    };
    pointer.move_to(x, y);
    step(session, 600, move |session| {
        expect!(session, find_menu_item(harness.entry.as_ref(), "图片").is_some_and(|w| w.is_mapped()), "插入图片应可再次打开");
        if select {
            let Some((x, y)) = find_menu_item(harness.entry.as_ref(), "图片").and_then(|w| root_center(&pointer, &w)) else {
                return session.fail("无法定位图片命令");
            };
            pointer.move_to(x, y);
        } else if !escape {
            pointer.move_to(400, 320);
        }
        let delay = delays.get(round).copied().unwrap_or(400);
        step(session, delay, move |session| {
            if escape {
                pointer.tap_key(0xff1b);
            } else {
                if delay == 600 {
                    expect!(session, harness.shown_menus() == 1, "单击前只应留下主菜单");
                }
                pointer.main_button(true);
                pointer.main_button(false);
            }
            step(session, 400, move |session| {
                expect!(session, popovers_under(harness.entry.as_ref()).is_empty(), "关闭后不应残留菜单，delay={delay} escape={escape}");
                expect!(session, harness.focus_is_entry(), "焦点应回到编辑区");
                expect!(session, harness.events().last() == Some(&Event::Closed(5 + round)), "应收到当前菜单关闭通知");
                if select {
                    expect!(session, harness.events().ends_with(&[Event::Command("image".into()), Event::Closed(5 + round)]), "应执行图片命令后关闭");
                }
                if escape {
                    session.finish(Ok(()));
                } else {
                    harness.open_menu(6 + round);
                    step(session, 300, move |session| check_dismiss(session, harness, pointer, round + 1));
                }
            });
        });
    });
}
