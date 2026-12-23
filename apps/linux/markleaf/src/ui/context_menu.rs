// 编辑器的原生菜单:右键菜单与块句柄菜单。
// 结构是纯数据([`build`]),可以对着命令状态夹具单测;GTK 只负责把它画出来([`present`])。
// 条目的启用态以内核的 actions 表为准(菜单 id 经别名表对上动作名,见 command_state)。
use crate::bridge::command_state::{CommandState, SemanticContext};

/// 菜单里的一项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// `shortcut` 是条目右侧的快捷键提示;命令此刻没有绑定快捷键时为 None,条目只有标题。
    Item { label: String, command: String, enabled: bool, shortcut: Option<String> },
    Separator,
    Submenu { label: String, children: Vec<Entry> },
}

fn tr(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

/// 按光标所在的对象搭菜单。`read_only_extra` 是消息自带的只读标志(与命令状态里的取或)。
pub fn build(state: &CommandState, lang: &str, clipboard_has_content: bool, read_only_extra: bool) -> Vec<Entry> {
    let read_only = read_only_extra || state.read_only();
    let semantic = state.semantic_context();
    let math_block = state.math_block();
    let link_href = state.link_href().map(str::to_string);
    let footnote_label = state.footnote_reference_label().map(str::to_string);
    let mut menu = Menu::new(state, lang, clipboard_has_content);

    // ---- 语义分区(对齐 macOS buildEditorContextMenu) ----
    if read_only && semantic == SemanticContext::Math {
        menu.tr_item("查看公式源码", "viewMathSource");
        menu.tr_item("拷贝", "copy");
    } else if semantic == SemanticContext::FootnoteDefinition {
        menu.tr_item("转到引用", "goToFootnoteReference");
        menu.tr_item("更改脚注标识…", "resetFootnoteLabel");
        menu.tr_item("删除全部引用", "clearFootnoteReferences");
        menu.tr_item("删除脚注及全部引用", "deleteFootnote");
        menu.separator();
        menu.tr_item("剪切", "cut");
        menu.tr_item("拷贝", "copy");
        menu.tr_item("粘贴", "paste");
    } else if semantic == SemanticContext::FrontMatter {
        menu.tr_item("复制元数据", "copyCodeBlock");
        if !read_only {
            menu.separator();
            menu.tr_item("移到元数据之后", "exitCode");
        }
        menu.separator();
        menu.tr_item("剪切", "cut");
        menu.tr_item("拷贝", "copy");
        menu.tr_item("粘贴", "paste");
        menu.tr_item("全选", "selectAll");
    } else if semantic == SemanticContext::Table {
        menu.tr_item("编辑表格标题", "editTableCaption");
        menu.separator();
        menu.tr_item("在上方添加行", "addRowBefore");
        menu.tr_item("在下方添加行", "addRowAfter");
        menu.tr_item("删除当前行", "deleteRow");
        menu.separator();
        menu.tr_item("在左侧添加列", "addColumnBefore");
        menu.tr_item("在右侧添加列", "addColumnAfter");
        menu.tr_item("删除当前列", "deleteColumn");
        menu.separator();
        menu.tr_submenu("调整列宽", |list| {
            list.tr_item("根据内容调整列宽", "fitTableContents");
            list.tr_item("平均分配列宽", "distributeTableColumns");
            list.tr_item("恢复自动列宽", "resetTableWidths");
        });
        menu.tr_submenu("对齐", |list| {
            list.tr_item("左对齐", "alignTableLeft");
            list.tr_item("居中对齐", "alignTableCenter");
            list.tr_item("右对齐", "alignTableRight");
        });
        menu.separator();
        menu.tr_item("剪切", "cut");
        menu.tr_item("拷贝", "copy");
        menu.tr_item("粘贴", "paste");
        menu.separator();
        menu.tr_item("删除表格", "deleteTable");
    } else if semantic == SemanticContext::Mermaid {
        if read_only {
            menu.tr_item("查看图表源码", "viewMermaidSource");
            menu.tr_item("拷贝", "copy");
        } else {
            menu.tr_item("编辑 Mermaid 源码", "editMermaid");
            menu.tr_item("拷贝", "copy");
        }
        menu.tr_item("重新渲染 Mermaid 图表", "rerenderMermaid");
        menu.tr_item("将图表另存为图片", "saveMermaidAs");
        if !read_only {
            menu.separator();
            menu.tr_item("删除 Mermaid 图表", "deleteMermaid");
        }
    } else if semantic == SemanticContext::Image {
        // 顺序对齐 Windows ImageContextMenu:更换/标题/缩放/旋转/另存为 + 剪贴板。
        menu.tr_item("更换图片…", "changeImage");
        menu.tr_item("编辑图片标题", "editImageCaption");
        menu.tr_submenu("调整图片大小", |list| {
            list.raw("50%", "resizeImage50");
            list.raw("75%", "resizeImage75");
            list.raw("90%", "resizeImage90");
            list.raw("100%", "resizeImage100");
        });
        menu.tr_item("顺时针旋转图片", "rotateImage");
        menu.tr_item("将图片另存为…", "saveImageAs");
        menu.separator();
        menu.tr_item("剪切", "cut");
        menu.tr_item("拷贝", "copy");
        menu.tr_item("粘贴", "paste");
    } else if semantic == SemanticContext::Math {
        // 公式:编辑/编号(块级)/互转/删除。
        menu.tr_item("编辑公式源码", "editMath");
        if math_block {
            menu.tr_item("公式编号…", "setMathNumber");
        }
        menu.tr_item(if math_block { "转为行内公式" } else { "转为块级公式" }, "convertMath");
        menu.separator();
        menu.tr_item("删除公式", "deleteMath");
    } else if semantic == SemanticContext::CodeBlock {
        // 代码块:[撤销/重做] 声明代码语言 格式化 复制整段代码 | 转为正文 | 剪贴板/全选。
        if !read_only {
            menu.tr_item("撤销", "undo");
            menu.tr_item("重做", "redo");
            menu.separator();
        }
        menu.tr_item("声明代码语言…", "declareCodeLanguage");
        menu.tr_item(if menu.enabled("copy") { "格式化选中行" } else { "格式化代码块" }, "formatCodeBlock");
        menu.tr_item("复制整段代码", "copyCodeBlock");
        menu.separator();
        if !read_only {
            menu.tr_item("转为正文", "exitCode");
            menu.separator();
        }
        menu.tr_item("剪切", "cut");
        menu.tr_item("拷贝", "copy");
        menu.tr_item("粘贴", "paste");
        menu.tr_item("全选", "selectAll");
    } else if read_only {
        menu.tr_item("剪切", "cut");
        menu.tr_item("拷贝", "copy");
        menu.tr_item("粘贴", "paste");
    } else {
        // 普通段落(对齐 macOS 默认分支):整理行内代码/历史/剪贴板/插入/段落。
        if menu.enabled("normalizeInlineCode") {
            menu.tr_item("整理行内代码", "normalizeInlineCode");
            menu.separator();
        }
        menu.tr_item("撤销", "undo");
        menu.tr_item("重做", "redo");
        menu.separator();
        menu.tr_item("剪切", "cut");
        menu.tr_item("拷贝", "copy");
        menu.tr_item("粘贴", "paste");
        menu.tr_item("粘贴为纯文本", "pastePlainText");
        menu.separator();
        menu.tr_item("行内代码", "toggleCode");
        menu.tr_item("行内公式", "insertMathInline");
        menu.tr_item("插入超链接…", "insertLink");
        menu.tr_submenu("插入图片", |list| {
            list.tr_item("插入本地图片…", "insertImage");
            list.tr_item("插入来自互联网的图片…", "insertImageFromUrl");
        });
        menu.tr_submenu("段落", |list| {
            list.tr_item("正文", "setParagraph");
            list.tr_submenu("标题", |headings| {
                for level in 1..=6u8 {
                    let title = crate::l10n::heading_label(lang, level);
                    headings.raw(&title, &format!("setHeading{level}"));
                }
            });
            list.tr_item("引用", "toggleBlockquote");
            list.tr_item("块级公式", "insertMathBlock");
            list.tr_item("代码块", "toggleCodeBlock");
            list.tr_item("水平线", "insertHorizontalRule");
            list.tr_submenu("提示框", |list| {
                list.tr_item("备注", "insertAlertNote");
                list.tr_item("提示", "insertAlertTip");
                list.tr_item("重要", "insertAlertImportant");
                list.tr_item("警告", "insertAlertWarning");
                list.tr_item("注意", "insertAlertCaution");
            });
            list.tr_submenu("表格", |tables| {
                tables.tr_item("插入表格", "insertTable");
            });
            list.tr_submenu("列表", |lists| {
                lists.tr_item("无序列表", "toggleBulletList");
                lists.tr_item("有序列表", "toggleOrderedList");
                lists.tr_item("任务列表", "toggleTaskList");
                lists.separator();
                lists.tr_item("增加列表缩进", "indentListItem");
                lists.tr_item("减少列表缩进", "outdentListItem");
            });
            list.tr_item("插入脚注", "insertFootnote");
            list.separator();
            list.tr_item("段前插入行", "insertLineBefore");
            list.tr_item("段后插入行", "insertLineAfter");
            list.separator();
            list.tr_item("重复该段", "duplicateParagraph");
            list.tr_item("删除该段", "deleteParagraph");
        });
    }

    // ---- 尾区(对齐 macOS):链接/脚注引用/取消提示块 ----
    if link_href.is_some() {
        menu.separator();
        menu.tr_item("打开链接", "openLink");
        menu.tr_item("复制链接地址", "copyLinkAddress");
        if !read_only {
            menu.tr_item("编辑链接…", "insertLink");
            menu.tr_item("移除链接", "removeLink");
        }
    }
    if footnote_label.is_some() {
        menu.separator();
        menu.tr_item("转到脚注正文", "goToFootnoteDefinition");
        if !read_only {
            menu.tr_item("删除此引用", "deleteFootnoteReference");
        }
    }
    if menu.enabled("cancelAlert") {
        menu.separator();
        menu.tr_item("取消提示块", "cancelAlert");
    }
    menu.finish()
}

/// 搭菜单的累积器:条目按命令状态决定启用态。
struct Menu<'a> {
    state: &'a CommandState,
    lang: &'a str,
    clipboard_has_content: bool,
    entries: Vec<Entry>,
}

impl<'a> Menu<'a> {
    fn new(state: &'a CommandState, lang: &'a str, clipboard_has_content: bool) -> Self {
        Self { state, lang, clipboard_has_content, entries: Vec::new() }
    }

    fn enabled(&self, command: &str) -> bool {
        self.state.command_enabled(command, self.clipboard_has_content)
    }

    /// 文案经翻译的条目。名字带 tr:l10n 审计按调用处的名字认翻译助手,
    /// 把它登记为助手后,菜单文案是否各语言齐全也会被检查。
    fn tr_item(&mut self, key: &str, command: &str) {
        self.raw(&tr(self.lang, key), command);
    }

    /// 文案不经翻译的条目(百分比、已翻译好的标题级别)。
    fn raw(&mut self, label: &str, command: &str) {
        let enabled = self.enabled(command);
        self.entries.push(Entry::Item { label: label.to_string(), command: command.to_string(), enabled, shortcut: None });
    }

    fn separator(&mut self) {
        self.entries.push(Entry::Separator);
    }

    fn tr_submenu(&mut self, key: &str, fill: impl FnOnce(&mut Self)) {
        let mut sub = Menu::new(self.state, self.lang, self.clipboard_has_content);
        fill(&mut sub);
        self.entries.push(Entry::Submenu { label: tr(self.lang, key), children: sub.entries });
    }

    fn finish(self) -> Vec<Entry> {
        self.entries
    }
}

// ---- GTK 侧:把结构画成 Popover ----
use std::cell::Cell;
use gtk::{gio, glib};

use adw::prelude::*;

/// 正在显示的菜单。窗口记着它:弹新菜单前先把旧的收掉;菜单关闭时凭 [`OpenMenu::is_same`]
/// 认出被关掉的是不是当前这个(被新菜单顶掉的旧菜单不算关闭了会话)。
#[derive(Clone)]
pub struct OpenMenu {
    popover: gtk::Popover,
}

impl OpenMenu {
    /// 收掉菜单。关闭后的摘除与通知由 `present` 的 closed 处理器统一完成。
    pub fn close(&self) {
        self.popover.popdown();
    }

    /// 两个句柄是否指向同一个菜单。
    pub fn is_same(&self, other: &OpenMenu) -> bool {
        self.popover.as_ptr() == other.popover.as_ptr()
    }
}

#[derive(Default)]
pub struct CommonActions {
    inline: bool,
    checked: Vec<&'static str>,
}

const FORMATS: &[(&str, &str, &str)] = &[
    ("加粗", "toggleBold", "<b>B</b>"),
    ("斜体", "toggleItalic", "<i>I</i>"),
    ("下划线", "toggleUnderline", "<u>U</u>"),
    ("删除线", "toggleStrike", "<s>S</s>"),
    ("高亮", "toggleHighlight", "color-select-symbolic"),
    ("格式刷", "formatPainter", "paint-roller"),
    ("清除格式", "clearFormat", "edit-clear-symbolic"),
];

pub fn prepend_formats(entries: &mut Vec<Entry>, state: &CommandState, lang: &str, read_only: bool, inline: bool) -> CommonActions {
    if read_only || state.read_only() || state.source_mode() || !state.action_enabled("toggleBold") {
        return CommonActions::default();
    }
    let mut formats = Menu::new(state, lang, false);
    let mut checked = Vec::new();
    for &(label, command, _) in FORMATS {
        formats.tr_item(label, command);
        if state.action(command).checked {
            checked.push(command);
        }
    }
    formats.separator();
    formats.entries.append(entries);
    *entries = formats.entries;
    CommonActions { inline, checked }
}

/// 把 `entries` 画成 Popover,指向 `pointing_to`(`parent` 的本地坐标)。
///
/// `parent` 应当是菜单关闭后需要拿回键盘焦点的控件(编辑器 WebView):GTK 在浮层收起时
/// 把焦点交还给它的父控件;挂在窗口上的话,焦点会落到窗口里第一个可聚焦的控件上。
///
/// 菜单关闭(隐藏)是同步的;摘掉浮层与通知 `on_closed` 放在下一轮主循环,并带上菜单本身。
/// 延后一轮有两个原因:popdown 发完 closed 才把键盘焦点交还给父控件;菜单命令要先于
/// 「结束右键会话」到达内核(各桌面端一致的顺序),而 closed 是在 popdown 里同步触发的。
pub fn present(
    parent: &impl IsA<gtk::Widget>,
    entries: &[Entry],
    common: CommonActions,
    pointing_to: &gdk::Rectangle,
    on_command: std::rc::Rc<dyn Fn(&str)>,
    on_closed: std::rc::Rc<dyn Fn(&OpenMenu)>,
) -> OpenMenu {
    let popover = popup_menu(entries, &common.checked, on_command, common.inline);
    popover.set_has_arrow(false);
    popover.set_pointing_to(Some(pointing_to));
    {
        let notified = Cell::new(false);
        let weak = popover.downgrade();
        popover.connect_closed(move |_| {
            if notified.replace(true) {
                return;
            }
            let Some(popover) = weak.upgrade() else {
                return;
            };
            let on_closed = on_closed.clone();
            // 收尾放到下一轮主循环。popdown 发完 closed 才把键盘焦点交还给浮层的父控件,
            // 而它是靠父控件找到 WebView 的:在这里立刻摘掉,焦点就还不回编辑器了。
            gtk::glib::idle_add_local_once(move || {
                // 摘下来,否则每次右键都在 WebView 下留一个浮层。
                popover.unparent();
                on_closed(&OpenMenu { popover });
            });
        });
    }
    popover.set_parent(parent);
    popover.popup();
    OpenMenu { popover }
}

pub(crate) fn set_shortcuts(entries: &mut [Entry], accel: &dyn Fn(&str) -> Option<String>) {
    for entry in entries {
        match entry {
            Entry::Item { command, shortcut, .. } => *shortcut = accel(command),
            Entry::Submenu { children, .. } => set_shortcuts(children, accel),
            Entry::Separator => {}
        }
    }
}

/// 和主菜单使用相同的 GTK 分组、快捷键和级联子菜单。动作只在当前浮层有效。
pub(crate) fn native_menu(entries: &[Entry], on_command: std::rc::Rc<dyn Fn(&str)>) -> gtk::Popover {
    native_menu_checked(entries, &[], on_command)
}

pub(crate) fn native_menu_checked(
    entries: &[Entry],
    checked: &[&str],
    on_command: std::rc::Rc<dyn Fn(&str)>,
) -> gtk::Popover {
    popup_menu(entries, checked, on_command, false)
}

fn popup_menu(entries: &[Entry], checked: &[&str], on_command: std::rc::Rc<dyn Fn(&str)>, inline: bool) -> gtk::Popover {
    let actions = gio::SimpleActionGroup::new();
    // 子菜单不再自行抓取指针，执行命令时由根菜单统一收起整条菜单链。
    // 标签页等单层菜单无需创建嵌套弹窗，也不需要子菜单的焦点看护。
    let nested = entries.iter().any(|entry| matches!(entry, Entry::Submenu { .. }));
    let menu = if nested {
        gtk::PopoverMenu::builder().flags(gtk::PopoverMenuFlags::NESTED).build()
    } else {
        gtk::PopoverMenu::builder().build()
    };
    let weak = menu.downgrade();
    let dispatch: std::rc::Rc<dyn Fn(&str)> = std::rc::Rc::new(move |command| {
        // 先把焦点交还编辑器，避免新打开的对话框关闭后焦点落在工具栏。
        if let Some(menu) = weak.upgrade() {
            menu.popdown();
        }
        on_command(command);
    });
    let toolbar = inline.then(|| {
        gtk::Box::builder().orientation(gtk::Orientation::Horizontal)
            .spacing(2).margin_top(2).margin_bottom(2).hexpand(true).build()
    });
    let model = menu_model(entries, &actions, &dispatch, checked, &mut 0, toolbar.as_ref());
    menu.set_menu_model(Some(&model));
    menu.insert_action_group("popup", Some(&actions));
    if let Some(toolbar) = toolbar {
        menu.add_child(&toolbar, "common-formats");
    }
    if nested {
        watch_submenus(menu.upcast_ref());
    }
    menu.upcast()
}

// GTK 的嵌套浮层挂在对应菜单项下。给跨越两层之间的间隙留出时间，
// 只收起离开的分支，保留根菜单及编辑器的选区会话。
fn watch_submenus(parent: &gtk::Widget) {
    let mut child = parent.first_child();
    while let Some(widget) = child {
        child = widget.next_sibling();
        if let Some(submenu) = widget.downcast_ref::<gtk::PopoverMenu>() {
            // 仅根菜单抓取外部点击，避免子菜单收起时丢失这次点击。
            submenu.set_autohide(false);
            let pending = std::rc::Rc::new(Cell::new(None::<glib::SourceId>));
            for area in [parent, &widget] {
                let motion = gtk::EventControllerMotion::new();
                motion.set_propagation_phase(gtk::PropagationPhase::Capture);
                let weak = submenu.downgrade();
                let cancel = pending.clone();
                motion.connect_enter(move |_, _, _| {
                    if let Some(id) = cancel.take() {
                        id.remove();
                    }
                });
                let pending = pending.clone();
                motion.connect_leave(move |_| {
                    if let Some(id) = pending.take() {
                        id.remove();
                    }
                    let weak = weak.clone();
                    let timer = pending.clone();
                    pending.set(Some(glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
                        timer.take();
                        let Some(menu) = weak.upgrade().filter(|menu| menu.is_mapped() && menu.is_visible()) else { return };
                        let Some(row) = menu.parent() else { return };
                        if pointer_inside(&row) { return; }
                        row.grab_focus();
                        menu.popdown();
                    })));
                });
                area.add_controller(motion);
            }
        }
        watch_submenus(&widget);
    }
}

// 指针跨越菜单表面时也会触发 leave，按实际指针位置排除这种情况。
fn pointer_inside(row: &gtk::Widget) -> bool {
    let Some(device) = row.display().default_seat().and_then(|seat| seat.pointer()) else { return true };
    let (Some(surface), x, y) = device.surface_at_position() else { return false };
    let Some(native) = gtk::Native::for_surface(&surface) else { return false };
    let (dx, dy) = native.surface_transform();
    native.upcast_ref::<gtk::Widget>().pick(x + dx, y + dy, gtk::PickFlags::INSENSITIVE)
        .is_some_and(|hit| hit == *row || hit.is_ancestor(row))
}

// 系统富文本图标通常是字母 A。自绘滚刷，跟随按钮前景色和屏幕缩放。
fn paint_roller() -> gtk::DrawingArea {
    let icon = gtk::DrawingArea::builder().content_width(16).content_height(16)
        .halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    icon.set_draw_func(|area, cr, _, _| {
        let ink = area.color();
        cr.set_source_rgba(ink.red().into(), ink.green().into(), ink.blue().into(), ink.alpha().into());
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        cr.set_line_width(1.5);
        cr.move_to(11.0, 3.5);
        cr.line_to(14.5, 3.5);
        cr.line_to(14.5, 7.0);
        cr.line_to(7.0, 9.0);
        cr.line_to(7.0, 11.0);
        let _ = cr.stroke();
        cr.rectangle(1.0, 1.0, 11.0, 5.0);
        cr.rectangle(5.5, 10.0, 3.0, 5.0);
        let _ = cr.fill();
    });
    icon
}

fn menu_model(
    entries: &[Entry],
    actions: &gio::SimpleActionGroup,
    on_command: &std::rc::Rc<dyn Fn(&str)>,
    checked: &[&str],
    next: &mut usize,
    mut toolbar: Option<&gtk::Box>,
) -> gio::Menu {
    let model = gio::Menu::new();
    let mut section = gio::Menu::new();
    for entry in entries {
        match entry {
            Entry::Separator => {
                if toolbar.take().is_some() {
                    let row = gio::MenuItem::new(None, None);
                    row.set_attribute_value("custom", Some(&"common-formats".to_variant()));
                    model.append_item(&row);
                } else if section.n_items() > 0 {
                    model.append_section(None, &section);
                    section = gio::Menu::new();
                }
            }
            Entry::Item { label, command, enabled, shortcut } => {
                let name = format!("item{next}");
                *next += 1;
                let active = checked.contains(&command.as_str());
                let action = if active {
                    gio::SimpleAction::new_stateful(&name, None, &true.to_variant())
                } else {
                    gio::SimpleAction::new(&name, None)
                };
                action.set_enabled(*enabled);
                let target = command.clone();
                let dispatch = on_command.clone();
                action.connect_activate(move |_, _| dispatch(&target));
                actions.add_action(&action);
                if let Some(bar) = toolbar {
                    if command == "formatPainter" {
                        bar.append(&gtk::Separator::builder().orientation(gtk::Orientation::Vertical)
                            .margin_top(1).margin_bottom(1).margin_start(3).margin_end(3).build());
                    }
                    let button = gtk::Button::builder().hexpand(true).has_frame(active).action_name(format!("popup.{name}"))
                        .tooltip_text(label).build();
                    button.add_css_class("circular");
                    button.update_property(&[gtk::accessible::Property::Label(label)]);
                    if active {
                        button.add_css_class("suggested-action");
                    }
                    if let Some((_, _, symbol)) = FORMATS.iter().find(|(_, id, _)| *id == command.as_str()) {
                        if *symbol == "paint-roller" {
                            button.set_child(Some(&paint_roller()));
                        } else if symbol.starts_with('<') {
                            let glyph = gtk::Label::new(None);
                            glyph.set_markup(&format!("<span font_family='Sans' size='larger'>{symbol}</span>"));
                            button.set_child(Some(&glyph));
                        } else {
                            button.set_icon_name(symbol);
                        }
                    }
                    bar.append(&button);
                    continue;
                }
                let item = gio::MenuItem::new(Some(&label.replace('_', "__")), Some(&format!("popup.{name}")));
                if let Some(accel) = shortcut {
                    item.set_attribute_value("accel", Some(&accel.to_variant()));
                }
                section.append_item(&item);
            }
            Entry::Submenu { label, children } => {
                section.append_submenu(Some(&label.replace('_', "__")), &menu_model(children, actions, on_command, checked, next, None));
            }
        }
    }
    if section.n_items() > 0 {
        model.append_section(None, &section);
    }
    model
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 从运行中的内核取到的真实载荷(光标在普通段落里),按需改写几个键。
    fn state(fields: serde_json::Value, actions: serde_json::Value) -> CommandState {
        let mut payload: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/command_state/paragraph.json")).expect("夹具是合法 JSON");
        for (key, value) in fields.as_object().expect("字段是对象") {
            payload[key] = value.clone();
        }
        // 把测试关心的动作并进 actions 表(没有提到的保持夹具原样)。
        let table = payload["actions"].as_object_mut().expect("actions 是对象");
        for (name, entry) in actions.as_object().expect("动作是对象") {
            table.insert(name.clone(), entry.clone());
        }
        CommandState::new(Some(&payload))
    }

    #[test]
    fn common_formats_follow_preferences_and_editability() {
        for inline in [false, true] {
            for fields in [json!({}), json!({"sourceMode":true}), json!({"readOnly":true})] {
                let editable = fields == json!({});
                let state = state(fields, json!({"toggleBold":{"enabled":true,"checked":true}}));
                let mut entries = build(&state, "zh-Hans", false, false);
                let common = prepend_formats(&mut entries, &state, "zh-Hans", false, inline);
                assert_eq!(common.inline, editable && inline);
                assert_eq!(common.checked.contains(&"toggleBold"), editable);
                assert_eq!(find(&entries, "toggleBold").is_some(), editable);
            }
        }
    }

    /// 菜单里全部叶子条目的标签(按出现顺序,含子菜单里的)。
    fn labels(entries: &[Entry]) -> Vec<String> {
        fn walk(entries: &[Entry], out: &mut Vec<String>) {
            for entry in entries {
                match entry {
                    Entry::Item { label, .. } => out.push(label.clone()),
                    Entry::Separator => {}
                    Entry::Submenu { children, .. } => walk(children, out),
                }
            }
        }
        let mut out = Vec::new();
        walk(entries, &mut out);
        out
    }

    fn find<'a>(entries: &'a [Entry], command: &str) -> Option<&'a Entry> {
        fn walk<'a>(entries: &'a [Entry], command: &str) -> Option<&'a Entry> {
            for entry in entries {
                match entry {
                    item @ Entry::Item { command: name, .. } if name == command => return Some(item),
                    Entry::Submenu { children, .. } => {
                        if let Some(found) = walk(children, command) {
                            return Some(found);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        walk(entries, command)
    }

    fn enabled(entries: &[Entry], command: &str) -> Option<bool> {
        match find(entries, command)? {
            Entry::Item { enabled, .. } => Some(*enabled),
            _ => None,
        }
    }

    fn on() -> serde_json::Value {
        json!({ "enabled": true, "checked": false })
    }

    fn off() -> serde_json::Value {
        json!({ "enabled": false, "checked": false })
    }

    fn build_for(state: &CommandState) -> Vec<Entry> {
        build(state, "zh-Hans", false, false)
    }

    #[test]
    fn paragraph_shows_the_ordinary_layout() {
        let menu = build_for(&state(json!({}), json!({})));
        let shown = labels(&menu);
        // 历史与剪贴板在前,然后是行内格式、链接、图片、段落子菜单。
        assert_eq!(&shown[..8], ["撤销", "重做", "剪切", "拷贝", "粘贴", "粘贴为纯文本", "行内代码", "行内公式"]);
        assert!(shown.contains(&"插入超链接…".to_string()));
        assert!(shown.contains(&"插入本地图片…".to_string()));
        // 段落子菜单里有六种标题级别,与 macOS 的 levelName 一致。
        for level in ["一级标题", "二级标题", "三级标题", "四级标题", "五级标题", "六级标题"] {
            assert!(shown.iter().any(|label| label == level), "{level}");
        }
        assert!(shown.contains(&"插入脚注".to_string()) && shown.contains(&"删除该段".to_string()));
        // 对象专属的条目不在普通段落的菜单里。
        for absent in ["changeImage", "editTableCaption", "editMath", "declareCodeLanguage", "setMathNumber"] {
            assert!(find(&menu, absent).is_none(), "{absent} 不该出现在段落菜单里");
        }
    }

    #[test]
    fn each_object_gets_its_own_entries() {
        let cases: [(&str, serde_json::Value, serde_json::Value, &[&str]); 7] = [
            ("图片", json!({ "semanticContext": "image", "imageSelected": true }), json!({ "changeImage": on(), "setImageCaption": on(), "rotateImageClockwise": on(), "saveImageAs": on() }), &["changeImage", "editImageCaption", "resizeImage50", "resizeImage100", "rotateImage", "saveImageAs"]),
            ("表格", json!({ "semanticContext": "table", "inTable": true }), json!({ "setTableCaption": on(), "deleteTable": on() }), &["editTableCaption", "addRowBefore", "deleteRow", "addColumnAfter", "deleteColumn", "fitTableContents", "alignTableLeft", "deleteTable"]),
            ("代码块", json!({ "semanticContext": "codeBlock", "codeBlock": true }), json!({ "setCodeBlockLanguage": on(), "copyCodeBlock": on(), "exitCode": on() }), &["undo", "redo", "declareCodeLanguage", "formatCodeBlock", "copyCodeBlock", "exitCode"]),
            ("公式", json!({ "semanticContext": "math", "mathInline": true }), json!({ "editMath": on() }), &["editMath", "convertMath", "deleteMath"]),
            ("脚注定义", json!({ "semanticContext": "footnoteDefinition", "footnoteDefinitionLabel": "1" }), json!({ "resetFootnoteLabel": on() }), &["goToFootnoteReference", "resetFootnoteLabel", "clearFootnoteReferences", "deleteFootnote"]),
            ("元数据", json!({ "semanticContext": "frontMatter", "frontMatter": true }), json!({ "copyCodeBlock": on(), "exitCode": on() }), &["copyCodeBlock", "exitCode", "selectAll"]),
            ("图表", json!({ "semanticContext": "mermaid", "mermaidSelected": true }), json!({ "editMermaid": on(), "rerenderMermaid": on(), "saveMermaidAs": on(), "deleteMermaid": on() }), &["editMermaid", "rerenderMermaid", "saveMermaidAs", "deleteMermaid"]),
        ];
        for (name, fields, actions, expected) in cases {
            let menu = build_for(&state(fields, actions));
            for command in expected {
                assert!(find(&menu, command).is_some(), "{name} 菜单缺 {command}");
            }
        }
        // 块级公式才有「公式编号」;行内公式没有。
        let block = build_for(&state(json!({ "semanticContext": "math", "mathBlock": true }), json!({ "setMathNumber": on() })));
        assert!(find(&block, "setMathNumber").is_some());
        let inline = build_for(&state(json!({ "semanticContext": "math", "mathInline": true }), json!({})));
        assert!(find(&inline, "setMathNumber").is_none());
        // 「转为行内公式」/「转为块级公式」随公式类型变化。
        assert!(labels(&block).contains(&"转为行内公式".to_string()));
        assert!(labels(&inline).contains(&"转为块级公式".to_string()));
    }

    #[test]
    fn entries_follow_the_kernel_action_table() {
        // 夹具里写的是内核动作名:菜单 id 经别名表与它对上(editImageCaption → setImageCaption)。
        let menu = build_for(&state(json!({ "semanticContext": "image", "imageSelected": true }), json!({
            "changeImage": on(), "setImageCaption": on(), "rotateImageClockwise": on(),
            "saveImageAs": off(), "cut": off(), "copy": on(),
        })));
        assert_eq!(enabled(&menu, "changeImage"), Some(true));
        // 菜单 id 经别名表对上动作名。
        assert_eq!(enabled(&menu, "editImageCaption"), Some(true));
        assert_eq!(enabled(&menu, "rotateImage"), Some(true));
        assert_eq!(enabled(&menu, "saveImageAs"), Some(false));
        // 剪贴板条目同样看启用态:没有选区时「剪切」灰着。
        assert_eq!(enabled(&menu, "cut"), Some(false));
        assert_eq!(enabled(&menu, "copy"), Some(true));
        // 「整理行内代码」只在可用时才出现(不可用时根本不加,而不是加一个灰着的)。
        let bare = build_for(&state(json!({}), json!({})));
        assert!(find(&bare, "normalizeInlineCode").is_none());
        let with = build_for(&state(json!({}), json!({ "normalizeInlineCode": on() })));
        assert_eq!(enabled(&with, "normalizeInlineCode"), Some(true));
    }

    #[test]
    fn read_only_hides_editing_entries() {
        // 只读标志可以来自消息本身,也可以来自命令状态。
        let from_message = build(&state(json!({}), json!({})), "zh-Hans", false, true);
        let from_state = build_for(&state(json!({ "readOnly": true }), json!({})));
        for menu in [&from_message, &from_state] {
            let shown = labels(menu);
            assert_eq!(&shown[..3], ["剪切", "拷贝", "粘贴"], "只读的普通段落只剩剪贴板三项");
            assert!(!shown.iter().any(|label| label.contains("插入")), "只读时不出现插入类条目");
        }
        // 只读的公式:只保留「查看公式源码」与拷贝,不出现编辑与删除。
        let math = build(&state(json!({ "semanticContext": "math", "mathBlock": true }), json!({})), "zh-Hans", false, true);
        let shown = labels(&math);
        assert_eq!(&shown[..2], ["查看公式源码", "拷贝"]);
        assert!(find(&math, "deleteMath").is_none());
        // 只读的图表:没有「删除 Mermaid 图表」。
        let mermaid = build(&state(json!({ "semanticContext": "mermaid", "mermaidSelected": true }), json!({})), "zh-Hans", false, true);
        assert!(find(&mermaid, "viewMermaidSource").is_some());
        assert!(find(&mermaid, "deleteMermaid").is_none());
    }

    #[test]
    fn link_and_footnote_references_append_a_tail() {
        let link = build_for(&state(json!({ "linkHref": "https://example.com" }), json!({})));
        let shown = labels(&link);
        assert_eq!(&shown[shown.len() - 4..], ["打开链接", "复制链接地址", "编辑链接…", "移除链接"]);
        // 链接的地址不在尾区里出现两次:段落菜单本身没有这些条目。
        let plain = build_for(&state(json!({}), json!({})));
        assert!(find(&plain, "openLink").is_none());

        let footnote = build_for(&state(json!({ "footnoteReferenceLabel": "1" }), json!({})));
        let shown = labels(&footnote);
        assert_eq!(&shown[shown.len() - 2..], ["转到脚注正文", "删除此引用"]);
        // 只读时不出现「移除链接」「删除此引用」。
        let read_only = build(&state(json!({ "linkHref": "https://example.com", "footnoteReferenceLabel": "1" }), json!({})), "zh-Hans", false, true);
        assert!(find(&read_only, "removeLink").is_none());
        assert!(find(&read_only, "deleteFootnoteReference").is_none());
        assert!(find(&read_only, "goToFootnoteDefinition").is_some());
    }

    #[test]
    fn format_label_follows_the_selection() {
        // 有选区(拷贝可用)时格式化的是「选中行」。
        let with_selection = build_for(&state(json!({ "semanticContext": "codeBlock", "codeBlock": true }), json!({ "copy": on() })));
        assert!(labels(&with_selection).contains(&"格式化选中行".to_string()));
        let without = build_for(&state(json!({ "semanticContext": "codeBlock", "codeBlock": true }), json!({ "copy": off() })));
        assert!(labels(&without).contains(&"格式化代码块".to_string()));
    }

    #[test]
    fn pasting_follows_the_clipboard() {
        let state = state(json!({}), json!({}));
        let empty_clipboard = build(&state, "zh-Hans", false, false);
        let full_clipboard = build(&state, "zh-Hans", true, false);
        assert_eq!(enabled(&empty_clipboard, "paste"), Some(false));
        assert_eq!(enabled(&full_clipboard, "paste"), Some(true));
        assert_eq!(enabled(&empty_clipboard, "pastePlainText"), Some(false));
    }

    #[test]
    fn submenus_keep_their_own_structure() {
        let menu = build_for(&state(json!({}), json!({})));
        let lists = menu
            .iter()
            .find_map(|entry| match entry {
                Entry::Submenu { label, children } if label == "段落" => Some(children),
                _ => None,
            })
            .expect("有段落子菜单");
        let headings = lists
            .iter()
            .find_map(|entry| match entry {
                Entry::Submenu { label, children } if label == "标题" => Some(children),
                _ => None,
            })
            .expect("段落里有标题子菜单");
        assert_eq!(labels(headings), ["一级标题", "二级标题", "三级标题", "四级标题", "五级标题", "六级标题"]);
        assert!(matches!(&headings[0], Entry::Item { command, .. } if command == "setHeading1"));
        // 列表子菜单里有分隔线。
        let list_menu = lists.iter().find(|entry| matches!(entry, Entry::Submenu { label, .. } if label == "列表")).expect("有列表子菜单");
        assert!(matches!(list_menu, Entry::Submenu { children, .. } if children.iter().any(|child| matches!(child, Entry::Separator))));
    }

    #[test]
    fn labels_are_translated() {
        let state = state(json!({}), json!({}));
        let english = build(&state, "en-US", false, false);
        let shown = labels(&english);
        assert_eq!(&shown[..2], ["Undo", "Redo"]);
        assert!(shown.contains(&"Heading 1".to_string()), "{shown:?}");
    }
}
