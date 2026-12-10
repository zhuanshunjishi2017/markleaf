// 标签的右键菜单(对齐 macOS TabBarController 的标签右键菜单;取 Windows 的并集:条目旁显示快捷键)。
// 右键不切换标签:菜单作用于被右键的那个标签,活动的标签照旧。
//
// 菜单结构是纯数据([`build`]),可对着标签的现状单测。GTK 只做两件事——认出被右键的是哪个
// 标签([`tab_at`])、把结构画成浮层([`present`])。
use std::rc::Rc;

use adw::prelude::*;

use super::context_menu::Entry;
use super::dialogs::SelectionGuard;
use super::menu_policy::{self, MenuState};

/// 菜单里的命令,自上而下(与 macOS / Windows 同一次序)。
pub const COMMANDS: &[&str] = &[
    "save",
    "saveAs",
    "closeCurrentTab",
    "closeOtherTabs",
    "closeRightTabs",
    "restoreClosedTab",
    "revealActiveTabInWorkspace",
    "copyActiveTabPath",
    // 在文件管理器里显示。命令 id 沿用 macOS 的,那边的意思是「在 Finder 中显示」。
    "revealActiveTabInFinder",
];

/// 条目的标题(简体原文为键)。措辞跟 macOS 的标签右键菜单,不跟「文件」菜单——那边是
/// 「关闭当前标签页」「复制文件路径」,同一个命令在两处的说法不同。
fn title_key(command: &str) -> &'static str {
    match command {
        "save" => "保存",
        "saveAs" => "另存为…",
        "closeCurrentTab" => "关闭标签",
        "closeOtherTabs" => "关闭其他标签",
        "closeRightTabs" => "关闭右侧标签",
        "restoreClosedTab" => "重新打开关闭的标签",
        "revealActiveTabInWorkspace" => "在工作区中显示",
        "copyActiveTabPath" => "拷贝文件路径",
        "revealActiveTabInFinder" => "在文件管理器中显示",
        _ => "",
    }
}

fn tr(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

/// 右键一个标签时的菜单。`state` 是**那个标签**的现状——把被右键的标签当作活动标签采一份
/// [MenuState],可用性规则就与主菜单共用;`position` 是它在标签条里的序号。
/// `shortcut` 给出命令此刻的快捷键(没有绑定的命令返回 None),显示在条目右侧。
pub fn build(state: &MenuState, position: usize, lang: &str, shortcut: &dyn Fn(&str) -> Option<String>) -> Vec<Entry> {
    let mut entries = Vec::new();
    for command in COMMANDS {
        // 保存与另存为一组,关闭类的四个一组,定位类的三个一组。
        if matches!(*command, "closeCurrentTab" | "revealActiveTabInWorkspace") {
            entries.push(Entry::Separator);
        }
        entries.push(Entry::Item {
            label: tr(lang, title_key(command)),
            command: (*command).to_string(),
            enabled: enabled(command, state, position),
            shortcut: shortcut(command),
        });
    }
    entries
}

/// 某一项此刻可不可点(与 macOS showContextMenu 里的 isEnabled 同一组条件)。
/// 保存、另存为与路径类的命令用主菜单的同一条规则,规则里的「活动标签」在这里就是被右键的标签。
pub fn enabled(command: &str, state: &MenuState, position: usize) -> bool {
    match command {
        // 有修改、或者还没有文件,并且可写;只读的文档靠「另存为」。
        "save" => menu_policy::is_save_enabled(state),
        "saveAs" => menu_policy::is_save_as_enabled(state),
        "closeCurrentTab" => state.has_document,
        "closeOtherTabs" | "revealActiveTabInWorkspace" | "copyActiveTabPath" | "revealActiveTabInFinder" => {
            menu_policy::is_tab_command_enabled(command, state)
        }
        // 右边还有标签才有的关。
        "closeRightTabs" => menu_policy::has_tabs_to_the_right(position, state.tab_count),
        "restoreClosedTab" => state.has_closed_tabs,
        _ => false,
    }
}

// ---- GTK 侧 ----

/// `root` 底下每个标签的控件:带 `page` 属性、值的类型是 AdwTabPage 的那些。
fn tab_widgets(root: &gtk::Widget, out: &mut Vec<gtk::Widget>) {
    if root.find_property("page").is_some_and(|spec| spec.value_type() == adw::TabPage::static_type()) {
        out.push(root.clone());
    }
    let mut child = root.first_child();
    while let Some(node) = child {
        tab_widgets(&node, out);
        child = node.next_sibling();
    }
}

/// 标签条里每个标签在 AdwTabView 里的页,和它占的那一块(标签条的本地坐标),自左向右。
///
/// AdwTabBar 没有右键菜单的接口,也不能按位置查页。能这么做是因为它的每个标签在控件树里是
/// 一个带 `page` 属性(AdwTabPage)的控件,外面裹着一层管点击的壳——这是 libadwaita 的私有结构,
/// 所以按「有 AdwTabPage 类型的 page 属性的控件」去找,不认类型名。结构变了、一个都找不到时是空的。
///
/// 这里只说每个标签占哪儿,不管那一点上是不是被别的东西盖着——「右键落在哪个标签上」要用
/// [`tab_at`] 问 GTK,不能拿这些矩形去套坐标(见那边的说明)。
pub fn tab_rects(bar: &adw::TabBar) -> Vec<(adw::TabPage, gdk::Rectangle)> {
    let root = bar.upcast_ref::<gtk::Widget>();
    let mut tabs = Vec::new();
    tab_widgets(root, &mut tabs);
    tabs.into_iter()
        .filter_map(|tab| {
            let page = tab.property::<Option<adw::TabPage>>("page")?;
            // 壳比标签本体大一圈(标签四周的留白):菜单指向整个壳。
            let shell = tab.parent().unwrap_or_else(|| tab.clone());
            let bounds = shell.compute_bounds(root)?;
            Some((
                page,
                gdk::Rectangle::new(
                    bounds.x().round() as i32,
                    bounds.y().round() as i32,
                    bounds.width().round() as i32,
                    bounds.height().round() as i32,
                ),
            ))
        })
        .collect()
}

/// 样式类标记:宿主自己挂在标签条两端的按钮(「新建标签」「所有标签」),见 [`mark_tab_bar_button`]。
/// 用样式类而不是对象数据:公开、类型安全,探针也从控件上读得到。
pub const TAB_BAR_BUTTON_MARK: &str = "markleaf-tab-bar-button";

/// 把 `widget` 记成标签条两端的按钮。右键落在它上面不是右键标签(见 [`tab_at`])。
///
/// 只有宿主建的按钮带这个标记。标签里的东西(libadwaita 自己画的关闭按钮、新建标签加号)不带,
/// 右键它们算右键所在的标签。
pub fn mark_tab_bar_button(widget: &impl IsA<gtk::Widget>) {
    widget.upcast_ref::<gtk::Widget>().add_css_class(TAB_BAR_BUTTON_MARK);
}

/// 标签条里 (x, y) 处的标签(标签条自己的坐标系),连同它占的那一块(给菜单定位用)。
///
/// 问 GTK 那一点上画在最上面的是哪个控件,再沿控件树往上找到带页面的那一个:右键落在标签上,
/// 就是落在标签上,或落在它里面的东西上(标题、关闭按钮、libadwaita 画在标签里的新建标签加号)。
///
/// 拿标签的矩形去套坐标不行:只剩一个标签时 libadwaita 让它横向撑满整行,宿主挂在末端的
/// 「新建标签」按钮就摆在它上面,按矩形算右键那个按钮也算成右键了标签。沿控件树往上走时,
/// 带标记的按钮先于标签出现,所以认得出那不是右键标签。
///
/// 标签太多溢出时,被裁到可视区之外的标签 `pick` 不到,自然命不中。
pub fn tab_at(bar: &adw::TabBar, x: f64, y: f64) -> Option<(adw::TabPage, gdk::Rectangle)> {
    // pick 的坐标是控件自己的坐标系,和手势回调给的一致。
    let top = bar.pick(x, y, gtk::PickFlags::DEFAULT)?;
    let mut widget = Some(top);
    let page = loop {
        let current = widget?;
        // 这一点上是宿主挂在标签条两端的按钮:不是右键标签。
        if current.has_css_class(TAB_BAR_BUTTON_MARK) {
            return None;
        }
        if current.find_property("page").is_some_and(|spec| spec.value_type() == adw::TabPage::static_type()) {
            break current.property::<Option<adw::TabPage>>("page")?;
        }
        widget = current.parent();
    };
    let rect = tab_rects(bar).into_iter().find(|(found, _)| *found == page).map(|(_, rect)| rect)?;
    Some((page, rect))
}

/// 快捷键的显示文字:快捷键表里存的是 `<Control>s` 这样的写法,条目旁要显示的是 `Ctrl+S`。
/// 修饰键的次序与叫法由 GTK 定(与主菜单的提示同一个来源),这里不自己拼。
/// 认不出的写法原样显示。
pub fn shortcut_text(accel: &str) -> String {
    match gtk::accelerator_parse(accel) {
        Some((key, modifiers)) => gtk::accelerator_get_label(key, modifiers).to_string(),
        None => accel.to_string(),
    }
}

/// 给标签条挂上右键:右键落在某个标签上时,把那个标签(和它在标签条里占的那一块)交给
/// `on_right_click`。
///
/// 手势挂在标签条上、放在捕获阶段:标签自己的控件会认领这次按下,到了冒泡阶段标签条就收不到了。
/// 这里只看不动——不认领这次按下,libadwaita 对它的处理照常(右键不会切换标签)。
pub fn attach(bar: &adw::TabBar, on_right_click: impl Fn(adw::TabPage, gdk::Rectangle) + 'static) {
    let gesture = gtk::GestureClick::new();
    gesture.set_button(gtk::gdk::BUTTON_SECONDARY);
    gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
    gesture.connect_pressed(move |gesture, _n_press, x, y| {
        gesture.reset();
        let Some(bar) = gesture.widget().and_then(|widget| widget.downcast::<adw::TabBar>().ok()) else {
            return;
        };
        if let Some((page, rect)) = tab_at(&bar, x, y) {
            on_right_click(page, rect);
        }
    });
    bar.add_controller(gesture);
}

/// 把菜单画成浮层,指向标签条里的那一块(`pointing_to` 是标签条的本地坐标)。返回这个浮层,
/// 调用方记着它:下次弹出前先把它收掉。
///
/// 浮层会抢编辑器的键盘焦点:弹出前布防选区看护,关闭时收防,与主菜单同一个做法。标签条不在
/// 标题栏里(主菜单收起后靠「焦点停在标题栏上」认出该交还焦点,这里认不出),所以关闭后一律
/// 把焦点交还给活动标签的编辑器。
pub fn present(
    bar: &adw::TabBar,
    entries: &[Entry],
    pointing_to: &gdk::Rectangle,
    guard: &SelectionGuard,
    on_command: Rc<dyn Fn(&str)>,
) -> gtk::Popover {
    let popover = gtk::Popover::new();
    // 点了条目先收起菜单再执行命令(GTK 不会因为点了条目自己收起)。
    let click: Rc<dyn Fn(&str)> = {
        let popover = popover.clone();
        Rc::new(move |command: &str| {
            popover.popdown();
            on_command(command);
        })
    };
    popover.set_child(Some(&super::context_menu::menu_box(entries, &click)));
    popover.set_has_arrow(false);
    popover.set_pointing_to(Some(pointing_to));
    (guard.arm)();
    let release = guard.release.clone();
    let refocus = guard.refocus.clone();
    let watched = bar.clone();
    popover.connect_closed(move |popover| {
        release();
        // 摘下来放到下一轮主循环,否则每次右键都在标签条下留一个浮层。
        let weak = popover.downgrade();
        gtk::glib::idle_add_local_once(move || {
            if let Some(popover) = weak.upgrade() {
                popover.unparent();
            }
        });
        // 交还焦点等界面安定下来(关闭动画发生在关闭通知前后)。菜单开着的时候又右键了别的
        // 标签:旧的刚关、新的已经弹出(见 window 的 show_tab_menu),焦点要留给新的。
        let bar = watched.clone();
        let refocus = refocus.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(80), move || {
            if !menu_is_open(&bar) {
                refocus();
            }
        });
    });
    popover.set_parent(bar);
    popover.popup();
    popover
}

/// 标签条上此刻有没有显示着的菜单浮层。
fn menu_is_open(bar: &adw::TabBar) -> bool {
    let mut child = bar.upcast_ref::<gtk::Widget>().first_child();
    while let Some(widget) = child {
        if widget.type_() == gtk::Popover::static_type() && widget.is_visible() {
            return true;
        }
        child = widget.next_sibling();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一个有文件、干净的标签,窗口里有三个标签。
    fn clean() -> MenuState {
        MenuState {
            has_document: true,
            tab_count: 3,
            active_path: Some("/ws/a.md".into()),
            workspace_root: Some("/ws".into()),
            ..MenuState::default()
        }
    }

    fn no_shortcuts(_: &str) -> Option<String> {
        None
    }

    /// 一个条目的 (标题, 可点, 快捷键提示)。
    fn item(entries: &[Entry], command: &str) -> (String, bool, Option<String>) {
        let found = entries.iter().find_map(|entry| match entry {
            Entry::Item { command: name, label, enabled, shortcut } if name == command => Some((label.clone(), *enabled, shortcut.clone())),
            _ => None,
        });
        found.unwrap_or_else(|| panic!("{command} 不在菜单里"))
    }

    /// 菜单的形状:条目标题与分隔线,自上而下。
    fn shape(entries: &[Entry]) -> Vec<String> {
        entries
            .iter()
            .map(|entry| match entry {
                Entry::Item { label, .. } => label.clone(),
                Entry::Separator => "—".to_string(),
                Entry::Submenu { label, .. } => format!("▸{label}"),
            })
            .collect()
    }

    #[test]
    fn the_menu_has_the_desktop_items_in_the_desktop_order() {
        let entries = build(&clean(), 0, "zh-Hans", &no_shortcuts);
        assert_eq!(
            shape(&entries),
            [
                "保存",
                "另存为…",
                "—",
                "关闭标签",
                "关闭其他标签",
                "关闭右侧标签",
                "重新打开关闭的标签",
                "—",
                "在工作区中显示",
                "拷贝文件路径",
                "在文件管理器中显示",
            ]
        );
        // 没有子菜单;标题按界面语言取。
        let english = build(&clean(), 0, "en-US", &no_shortcuts);
        assert_eq!(item(&english, "closeRightTabs").0, "Close Tabs to the Right");
        assert_eq!(item(&english, "closeCurrentTab").0, "Close Tab");
        assert_eq!(item(&english, "copyActiveTabPath").0, "Copy File Path");
    }

    #[test]
    fn every_item_is_a_command_the_host_handles() {
        // 都由宿主处理:这些 id 没有一个是内核命令,透传过去不会有反应。
        for command in COMMANDS {
            assert_eq!(crate::bridge::command_router::route(command), crate::bridge::command_router::CommandRoute::Host(command), "{command}");
        }
        // 没有重复的命令。
        let mut seen = std::collections::HashSet::new();
        for command in COMMANDS {
            assert!(seen.insert(*command), "{command} 出现两次");
        }
    }

    #[test]
    fn save_follows_the_save_rule_and_save_as_is_always_there() {
        // 干净的、有文件的文档:没什么可保存的。
        assert!(!enabled("save", &clean(), 0));
        assert!(enabled("saveAs", &clean(), 0));
        // 有未保存的修改。
        let dirty = MenuState { is_dirty: true, ..clean() };
        assert!(enabled("save", &dirty, 0));
        // 还没有文件的文档(刚新建、还没改):也该能存。
        let untitled = MenuState { active_path: None, ..clean() };
        assert!(enabled("save", &untitled, 0));
        // 只读的文档不能保存(有没有修改、有没有文件都一样),只能另存为。
        let read_only = MenuState { is_read_only: true, is_dirty: true, ..clean() };
        assert!(!enabled("save", &read_only, 0));
        assert!(enabled("saveAs", &read_only, 0));
    }

    #[test]
    fn closing_needs_something_to_close() {
        // 三个标签,右键第一个:右边还有两个,可关。
        assert!(enabled("closeCurrentTab", &clean(), 0));
        assert!(enabled("closeOtherTabs", &clean(), 0));
        assert!(enabled("closeRightTabs", &clean(), 0));
        // 右键最后一个:右边没有了。
        assert!(!enabled("closeRightTabs", &clean(), 2));
        // 右键中间那个。
        assert!(enabled("closeRightTabs", &clean(), 1));
        // 只有一个标签:没有「其他」,也没有「右侧」;它自己还能关。
        let alone = MenuState { tab_count: 1, ..clean() };
        assert!(enabled("closeCurrentTab", &alone, 0));
        assert!(!enabled("closeOtherTabs", &alone, 0));
        assert!(!enabled("closeRightTabs", &alone, 0));
    }

    #[test]
    fn reopening_and_locating_follow_the_records_and_the_path() {
        // 没有关闭过标签:无从重新打开。
        assert!(!enabled("restoreClosedTab", &clean(), 0));
        assert!(enabled("restoreClosedTab", &MenuState { has_closed_tabs: true, ..clean() }, 0));
        // 文档在工作区里才能在工作区中显示;没有工作区、或者文档在工作区之外就不行。
        assert!(enabled("revealActiveTabInWorkspace", &clean(), 0));
        assert!(!enabled("revealActiveTabInWorkspace", &MenuState { workspace_root: None, ..clean() }, 0));
        assert!(!enabled("revealActiveTabInWorkspace", &MenuState { active_path: Some("/elsewhere/b.md".into()), ..clean() }, 0));
        // 复制路径、在文件管理器中显示:有文件就行,与工作区无关。
        assert!(enabled("copyActiveTabPath", &clean(), 0));
        assert!(enabled("revealActiveTabInFinder", &clean(), 0));
        let untitled = MenuState { active_path: None, ..clean() };
        assert!(!enabled("copyActiveTabPath", &untitled, 0));
        assert!(!enabled("revealActiveTabInFinder", &untitled, 0));
        assert!(!enabled("revealActiveTabInWorkspace", &untitled, 0));
        // 不在菜单里的命令:不可点(免得哪天有人往 COMMANDS 里加了一个没定规则的)。
        assert!(!enabled("closeFolder", &clean(), 0));
    }

    #[test]
    fn every_title_has_a_text_in_every_language() {
        // 标题出自桌面表或 Linux 的补充表(简体原文为键)。「在文件管理器中显示」是 Linux 专有的说法。
        // 用 has_entry 而不是 lookup:lookup 缺键时会回退原文,对已知语言恒有值。
        for key in COMMANDS.iter().map(|command| title_key(command)) {
            assert!(!key.is_empty(), "有命令没有定标题");
            for language in ["zh-Hant", "en-US", "ja-JP"] {
                assert!(crate::l10n::has_entry(language, key), "missing {language} text for {key}");
            }
        }
        // 译文与原文相同不算缺译:「保存」的日文就是「保存」。
        assert_eq!(crate::l10n::lookup("ja-JP", "保存"), Some("保存"));
    }

    #[test]
    fn shortcut_hints_come_from_the_shortcut_table() {
        let entries = build(&clean(), 0, "zh-Hans", &|command| (command == "save").then(|| "Ctrl+S".to_string()));
        assert_eq!(item(&entries, "save").2.as_deref(), Some("Ctrl+S"));
        // 没有绑定的命令不显示提示。
        assert_eq!(item(&entries, "saveAs").2, None);
        assert_eq!(item(&entries, "closeRightTabs").2, None);
    }
    // [`shortcut_text`] 在探针 tab_menu 里验:gtk::accelerator_parse 要 GTK 初始化过,
    // 单测里没有显示环境。
}
