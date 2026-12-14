// 侧栏:工作区树(ListView)+ 搜索面板 + 大纲。
// 数据源:workspace::model 扫描 / outlineChanged 消息;单击打开文档。
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use gtk::glib;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use gtk::prelude::*;
use gtk::{Orientation, ScrolledWindow, SearchEntry, Stack};

use crate::data::settings::AppSettings;
use crate::workspace::model::{scan_until_cancelled, WorkspaceEntry, WorkspaceKind, WorkspaceSortOrder};
use crate::workspace::search::{search_until_cancelled, SearchMode, SearchHit};

/// 按界面语言查文案(缺键回退原文)。
fn tr(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

// TreeView/TreeStore 在 GTK4 已 deprecated(4.10 起)但仍完整可用;
// M5 打磨迁 ColumnView/ListView(台账已记,当前优先功能闭环)。
#[allow(deprecated)]
type OpenPathHandler = Box<dyn Fn(&PathBuf, Option<String>)>;
type ContextCommandHandler = Box<dyn Fn(&ContextTarget, &str, &str)>;
type ImportHandler = Box<dyn Fn(usize, Option<String>)>;
type MoveEntryHandler = Box<dyn Fn(&str, &str)>;

/// 右键目标类别:工作区背景 / 文件夹 / 文件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextTarget {
    Root,
    Folder(String),
    File(String),
}

/// 侧栏的两页(「视图 › 侧栏设置」的工作区 / 大纲)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SidebarPage {
    #[default]
    Workspace,
    Outline,
}

pub struct Sidebar {
    pub root: gtk::Box,
    /// 工作区/大纲两页切换。
    stack: Stack,
    displayed_list: std::cell::Cell<bool>,
    scan_cancel: RefCell<Option<Arc<AtomicBool>>>,
    rescan_requested: std::cell::Cell<bool>,
    pending_reveal: RefCell<Option<PathBuf>>,
    tree_view: gtk::TreeView,
    /// 搜索面板。
    search_entry: SearchEntry,
    tree_scroll: ScrolledWindow,
    empty_state: gtk::Box,
    search_store: gtk::TreeStore,
    search_view: gtk::TreeView,
    search_scroll: ScrolledWindow,
    search_status: gtk::Label,
    search_cancel: RefCell<Option<Arc<AtomicBool>>>,
    search_again: std::cell::Cell<bool>,
    /// 大纲列表(第 0 列显示文本,第 1 列 position 字符串,第 2 列标题文本)。
    outline_store: gtk::TreeStore,
    outline_view: gtk::TreeView,
    /// 大纲条目缓存(过滤重建数据源)。
    outline_cache: RefCell<Vec<(String, i64, String, i32)>>,
    /// 大纲过滤文本(小写;空 = 不过滤)。
    outline_filter: RefCell<String>,
    /// 大纲条目激活回调(窗口注入;参数 = position, 标题文本)。
    on_outline_activate: RefCell<Box<dyn Fn(i64, String)>>,
    /// 单击打开回调(窗口注入)。
    on_open_path: RefCell<OpenPathHandler>,
    /// 当前工作区根(扫描/搜索基准;None = 无工作区)。
    current_workspace_root: RefCell<Option<PathBuf>>,
    /// 实时搜索防抖定时器(输入停顿后触发文件名搜索)。
    search_debounce: RefCell<Option<glib::SourceId>>,
    /// 工作区条目缓存(树/列表切换与排序重建数据源)。
    cached_entries: RefCell<Vec<WorkspaceEntry>>,
    /// 视图模式:false = 树状(默认),true = 列表(卡片)。
    view_list_mode: std::cell::Cell<bool>,
    settings: Rc<RefCell<AppSettings>>,
    list_order: std::cell::Cell<WorkspaceSortOrder>,
    /// 树状视图独立保留名称排序。
    sort_ascending: std::cell::Cell<bool>,
    /// 右键命令回调(目标 + 动作 id + 上下文相对路径)。
    on_context_command: RefCell<ContextCommandHandler>,
    /// 树内拖拽移动回调(旧相对路径, 目标目录相对路径)。
    on_move_entry: RefCell<MoveEntryHandler>,
    on_import: RefCell<ImportHandler>,
    /// 当前打开的工作区右键 Popover(防手势重复触发叠加)。
    active_workspace_popover: RefCell<Option<gtk::Popover>>,
    /// 界面语言(创建时由窗口传入;右键菜单等延迟构建的文案用它)。
    lang: RefCell<String>,
    outline_page: gtk::Box,
    pub right_outline: gtk::Box,
    right_title: gtk::Label,
    outline_filter_entry: SearchEntry,
    empty_text: gtk::Label,
    open_folder: gtk::Button,
    workspace_new: gtk::Button,
}

use std::cell::RefCell;

#[allow(deprecated)]
impl Sidebar {
    fn new_store() -> gtk::TreeStore {
        // 列:0 显示名,1 相对路径,2 图标名,3 字重(选中/标题层级视觉,对齐桌面)。
        gtk::TreeStore::new(&[
            glib::Type::STRING,
            glib::Type::STRING,
            glib::Type::STRING,
            glib::Type::I32,
        ])
    }

    fn tree_store(&self) -> gtk::TreeStore {
        self.tree_view.model().unwrap().downcast().unwrap()
    }

    pub fn new(lang: &str, settings: Rc<RefCell<AppSettings>>) -> Rc<Self> {
        let prefs = settings.borrow();
        let stack = Stack::new();

        // ---- 工作区页:搜索框 + 树 ----
        let search_entry = SearchEntry::new();
        search_entry.set_placeholder_text(Some(&tr(lang, "搜索")));
        search_entry.set_widget_name("workspace-search");
        let tree_store = Self::new_store();
        let tree_view = gtk::TreeView::with_model(&tree_store);
        tree_view.set_headers_visible(false);
        tree_view.set_activate_on_single_click(true);
        append_sidebar_column(&tree_view, 0, 2, 3);
        tree_view.add_css_class("markleaf-tree");
        install_sidebar_css();

        let workspace_page = gtk::Box::new(Orientation::Vertical, 4);
        workspace_page.append(&search_entry);
        let tree_scroll = ScrolledWindow::new();
        tree_scroll.set_vexpand(true);
        tree_scroll.set_child(Some(&tree_view));
        workspace_page.append(&tree_scroll);

        // ---- 大纲页(列:显示文本 / position / 标题文本,后两者不渲染) ----
        // 列:0 显示文本,1 position,2 标题文本,3 字重(一二级标题加粗)。
        let outline_store = gtk::TreeStore::new(&[
            glib::Type::STRING,
            glib::Type::STRING,
            glib::Type::STRING,
            glib::Type::I32,
        ]);
        let outline_view = gtk::TreeView::with_model(&outline_store);
        outline_view.set_headers_visible(false);
        outline_view.set_activate_on_single_click(true);
        append_sidebar_column(&outline_view, 0, -1, 3);
        outline_view.add_css_class("markleaf-tree");
        install_sidebar_css();
        let outline_filter_entry = SearchEntry::new();
        outline_filter_entry.set_placeholder_text(Some(&tr(lang, "过滤标题")));
        let outline_scroll = ScrolledWindow::new();
        outline_scroll.set_vexpand(true);
        outline_scroll.set_child(Some(&outline_view));
        let right_outline = gtk::Box::new(Orientation::Vertical, 6);
        right_outline.set_widget_name("right-outline");
        right_outline.set_visible(false);
        right_outline.set_size_request(220, -1);
        right_outline.set_margin_start(6);
        right_outline.set_margin_end(6);
        right_outline.set_margin_top(6);
        let right_title = gtk::Label::new(Some(&tr(lang, "大纲")));
        right_title.add_css_class("heading");
        right_title.set_height_request(34);
        right_outline.append(&right_title);
        let outline_page = gtk::Box::new(Orientation::Vertical, 4);
        outline_page.append(&outline_filter_entry);
        outline_page.append(&outline_scroll);

        stack.add_titled(&workspace_page, Some("workspace"), &tr(lang, "工作区"));
        stack.add_titled(&outline_page, Some("outline"), &tr(lang, "大纲"));

        // 头部:StackSwitcher(工作区/大纲)+ 新建按钮,对齐 macOS 侧栏头部。
        let switcher = gtk::StackSwitcher::new();
        switcher.add_css_class("markleaf-sidebar-switcher");
        switcher.set_stack(Some(&stack));
        switcher.set_halign(gtk::Align::Fill);
        switcher.set_hexpand(true);

        let new_file_button = gtk::Button::from_icon_name("list-add-symbolic");
        let new_file_label = tr(lang, "新建 Markdown 文件");
        new_file_button.set_tooltip_text(Some(&new_file_label));
        new_file_button.update_property(&[gtk::accessible::Property::Label(&new_file_label)]);
        new_file_button.add_css_class("flat");
        new_file_button.set_action_name(Some("win.newWorkspaceMarkdown"));
        let weak_new_file_button = new_file_button.downgrade();
        stack.connect_visible_child_name_notify(move |stack| {
            if let Some(button) = weak_new_file_button.upgrade() {
                button.set_visible(stack.visible_child_name().as_deref() != Some("outline"));
            }
        });

        let header = gtk::Box::new(Orientation::Horizontal, 8);
        header.append(&switcher);
        header.append(&new_file_button);

        // 空态页:暂未打开工作区(含打开文件夹按钮)。
        let empty_state = gtk::Box::new(Orientation::Vertical, 10);
        empty_state.set_valign(gtk::Align::Center);
        empty_state.set_halign(gtk::Align::Center);
        let empty_label = gtk::Label::new(Some(&tr(lang, "暂未打开工作区")));
        let open_folder_button = gtk::Button::with_label(&tr(lang, "打开文件夹"));
        empty_state.append(&empty_label);
        empty_state.append(&open_folder_button);


        // ---- 搜索结果页(有结果时推到前台) ----
        let search_store = gtk::TreeStore::new(&[glib::Type::STRING, glib::Type::STRING, glib::Type::BOOL]);
        let search_view = gtk::TreeView::with_model(&search_store);
        search_view.set_widget_name("workspace-results");
        search_view.set_headers_visible(false);
        search_view.set_activate_on_single_click(true);
        append_sidebar_column(&search_view, 0, -1, -1);
        search_view.add_css_class("markleaf-tree");
        install_sidebar_css();
        let search_scroll = ScrolledWindow::new();
        search_scroll.set_vexpand(true);
        search_scroll.set_child(Some(&search_view));
        search_scroll.set_visible(false);
        let search_status = gtk::Label::new(None);
        search_status.add_css_class("dim-label");
        search_status.set_margin_top(12);
        search_status.set_visible(false);
        workspace_page.append(&search_status);
        workspace_page.append(&search_scroll);
        // 页签和菜单始终进入同一个工作区页，搜索框下方按根目录状态切换。
        empty_state.set_vexpand(true);
        empty_label.add_css_class("dim-label");
        workspace_page.append(&empty_state);
        tree_scroll.set_visible(false);
        search_entry.set_sensitive(false);

        let root = gtk::Box::new(Orientation::Vertical, 6);
        root.set_margin_top(6);
        root.set_margin_start(6);
        root.set_margin_end(6);
        // 固定侧栏宽度:不设的话页签组会把自然宽度撑到约 1/3 窗口(实机验收反馈)。
        // 最小 220:与窗口层 Paned 拖拽钳制值一致(避免分配<最小值时内容居中溢出)。
        root.set_size_request(220, -1);
        root.set_hexpand(false);
        root.append(&header);
        root.append(&stack);

        let this = Rc::new(Self {
            root,
            stack,
            displayed_list: std::cell::Cell::new(false),
            scan_cancel: RefCell::new(None),
            rescan_requested: std::cell::Cell::new(false),
            pending_reveal: RefCell::new(None),
            tree_view,
            search_entry,
            tree_scroll,
            empty_state,
            search_store,
            search_view: search_view.clone(),
            search_scroll,
            search_status,
            search_cancel: RefCell::new(None),
            search_again: std::cell::Cell::new(false),
            outline_store,
            outline_view: outline_view.clone(),
            outline_cache: RefCell::new(Vec::new()),
            outline_filter: RefCell::new(String::new()),
            on_outline_activate: RefCell::new(Box::new(|_, _| {})),
            on_open_path: RefCell::new(Box::new(|_, _| {})),
            current_workspace_root: RefCell::new(None),
            search_debounce: RefCell::new(None),
            cached_entries: RefCell::new(Vec::new()),
            view_list_mode: std::cell::Cell::new(prefs.workspace_list_mode),
            sort_ascending: std::cell::Cell::new(!prefs.workspace_tree_descending),
            list_order: std::cell::Cell::new(prefs.workspace_sort_order),
            settings: settings.clone(),
            on_context_command: RefCell::new(Box::new(|_, _, _| {})),
            on_move_entry: RefCell::new(Box::new(|_, _| {})),
            on_import: RefCell::new(Box::new(|_, _| {})),
            active_workspace_popover: RefCell::new(None),
            lang: RefCell::new(lang.to_string()),
            outline_page,
            right_outline,
            right_title,
            outline_filter_entry: outline_filter_entry.clone(),
            empty_text: empty_label.clone(),
            open_folder: open_folder_button.clone(),
            workspace_new: new_file_button.clone(),
        });

        this.wire_outline_filter(&outline_filter_entry);
        // 大纲单击或回车 → 跳转(position + 标题文本交给窗口层;源码模式契约由窗口决定)。
        {
            let this_for_outline = Rc::clone(&this);
            let store_for_outline = this.outline_store.clone();
            this.outline_view
                .connect_row_activated(move |_view, path, _column| {
                    let store = store_for_outline.clone();
                    if let Some(iter) = store.iter(path) {
                        let position = store
                            .get_value(&iter, 1)
                            .get::<String>()
                            .ok()
                            .and_then(|s| s.parse::<i64>().ok())
                            .unwrap_or(0);
                        let text = store
                            .get_value(&iter, 2)
                            .get::<String>()
                            .unwrap_or_default();
                        (this_for_outline.on_outline_activate.borrow())(position, text);
                    }
                });
        }

        // 激活时读取当前工作区。克隆 RefCell 会把构造时的空路径固定下来。
        let weak = Rc::downgrade(&this);
        this.tree_view.connect_row_activated(move |view, path, _| {
            let Some(sidebar) = weak.upgrade() else { return };
            let Some(iter) = sidebar.tree_store().iter(path) else { return };
            let Ok(relative) = sidebar.tree_store().get_value(&iter, 1).get::<String>() else { return };
            if sidebar.cached_entries.borrow().iter().any(|e| e.relative == relative && e.kind == WorkspaceKind::Folder) {
                if view.row_expanded(path) {
                    view.collapse_row(path);
                } else {
                    view.expand_row(path, false);
                }
                return;
            }
            let root = sidebar.current_workspace_root.borrow().clone();
            if let Some(root) = root {
                (sidebar.on_open_path.borrow())(&root.join(relative), None);
            }
        });

        // 还没有工作区时侧栏停在大纲页:工作区页这会儿只有一棵空树。原先是大纲第一次刷新时
        // 跳过去,现在刷新不再切页,改在这里定下起始页。打开工作区时 set_workspace_root
        // 会切到工作区页。
        this.stack.set_visible_child_name("outline");

        open_folder_button.set_action_name(Some("win.openFolder"));

        // 回车跳过防抖，输入时也同时匹配文件名和正文。
        let weak = Rc::downgrade(&this);
        this.search_entry.connect_activate(move |_| {
            if let Some(sidebar) = weak.upgrade() {
                sidebar.cancel_search();
                sidebar.start_search();
            }
        });
        let weak = Rc::downgrade(&this);
        this.search_entry.connect_changed(move |entry| {
            let Some(sidebar) = weak.upgrade() else { return };
            sidebar.cancel_search();
            sidebar.search_store.clear();
            let searching = !entry.text().trim().is_empty();
            sidebar.search_status.set_visible(searching);
            sidebar.search_status.set_text(&tr(&sidebar.lang.borrow(), "搜索中…"));
            sidebar.search_scroll.set_visible(searching);
            sidebar.tree_scroll.set_visible(!searching && sidebar.current_workspace_root.borrow().is_some());
            if !searching { return; }
            let weak = Rc::downgrade(&sidebar);
            let timeout = glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
                if let Some(sidebar) = weak.upgrade() {
                    sidebar.search_debounce.borrow_mut().take();
                    sidebar.start_search();
                }
            });
            *sidebar.search_debounce.borrow_mut() = Some(timeout);
        });

        // 工作区右键菜单(button 3):文件夹行/文件行/背景三类(对齐桌面)。
        {
            let this_for_menu = this.clone();
            let gesture = gtk::GestureClick::new();
            gesture.set_button(3);
            let view_for_controller = this_for_menu.tree_view.clone();
            let view_for_signal = view_for_controller.clone();
            gesture.connect_pressed(move |gesture, _n, x, y| {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                let view = view_for_signal.clone();
                let (bin_x, bin_y) = view.convert_widget_to_bin_window_coords(x as i32, y as i32);
                let path = view
                    .path_at_pos(bin_x, bin_y)
                    .and_then(|(path, _column, _cx, _cy)| path);
                let root = this_for_menu.current_workspace_root.borrow().clone();
                let Some(_root_dir) = root else { return };
                let target = match path.and_then(|p| {
                    let store = &this_for_menu.tree_store();
                    store
                        .iter(&p)
                        .map(|iter| store.get_value(&iter, 1).get::<String>().unwrap_or_default())
                }) {
                    Some(relative) if relative.is_empty() => ContextTarget::Root,
                    Some(relative) => {
                        let is_folder = this_for_menu
                            .cached_entries
                            .borrow()
                            .iter()
                            .any(|entry| entry.relative == relative && entry.kind == WorkspaceKind::Folder);
                        if is_folder {
                            ContextTarget::Folder(relative)
                        } else {
                            ContextTarget::File(relative)
                        }
                    }
                    None => ContextTarget::Root,
                };
                // 弹新前关闭旧工作区右键菜单(手势可能重复触发,防叠加)。
                let old_popover = this_for_menu
                    .active_workspace_popover
                    .borrow_mut()
                    .take();
                if let Some(old) = old_popover {
                    old.popdown();
                }
                // TreeView 内部维护独立的 CSS 节点；直接挂 Popover 会触发 GTK 断言。
                let parent = &this_for_menu.root;
                let Some(point) = view.compute_point(parent, &graphene::Point::new(x as f32, y as f32)) else {
                    return;
                };
                let popover = this_for_menu.build_context_menu(&target);
                popover.set_has_arrow(false);
                popover.set_pointing_to(Some(&gdk::Rectangle::new(
                    point.x().round() as i32,
                    point.y().round() as i32,
                    1,
                    1,
                )));
                popover.set_parent(parent);
                *this_for_menu.active_workspace_popover.borrow_mut() = Some(popover.clone());
                let this_for_closed = this_for_menu.clone();
                popover.connect_closed(move |popover| {
                    this_for_closed.active_workspace_popover.take();
                    let popover = popover.clone();
                    glib::idle_add_local_once(move || popover.unparent());
                });
                popover.popup();
            });
            view_for_controller.add_controller(gesture);
        }

        // 树内拖拽移动(左键按下拖到目标文件夹/背景松开)。
        {
            let this_for_drag = this.clone();
            let drag = gtk::GestureDrag::new();
            drag.set_button(1);
            let start: Rc<RefCell<Option<(f64, f64, String)>>> = Rc::new(RefCell::new(None));
            let this_for_begin = this_for_drag.clone();
            let start_for_begin = start.clone();
            let this_for_end = this_for_drag.clone();
            drag.connect_drag_begin(move |_gesture, x, y| {
                let view = &this_for_begin.tree_view;
                let (bin_x, bin_y) = view.convert_widget_to_bin_window_coords(x as i32, y as i32);
                let row_path = view.path_at_pos(bin_x, bin_y).and_then(|(path, _c, _x, _y)| path);
                let relative = row_path.and_then(|path| {
                    let store = &this_for_begin.tree_store();
                    store.iter(&path).map(|iter| {
                        store.get_value(&iter, 1).get::<String>().unwrap_or_default()
                    })
                });
                let mut start_cell = start_for_begin.borrow_mut();
                match relative {
                    Some(relative) if !relative.is_empty() => {
                        *start_cell = Some((x, y, relative));
                    }
                    _ => *start_cell = None,
                }
            });
            drag.connect_drag_end(move |_, dx, dy| {
                let Some((x, y, source_relative)) = start.borrow_mut().take() else { return };
                let view = &this_for_end.tree_view;
                let (end_x, end_y) = ((x + dx) as i32, (y + dy) as i32);
                if !view.drag_check_threshold(x as i32, y as i32, end_x, end_y)
                    || !(0..view.width()).contains(&end_x) || !(0..view.height()).contains(&end_y) {
                    return;
                }
                let target_dir = this_for_end.drop_directory(end_x, end_y);
                if source_relative.rsplit_once('/').map_or("", |(parent, _)| parent) == target_dir
                    || std::path::Path::new(&target_dir).starts_with(&source_relative) {
                    return;
                }
                (this_for_end.on_move_entry.borrow())(&source_relative, &target_dir);
            });
            this_for_drag.tree_view.add_controller(drag);
        }

        // 内部移动与外部导入遵循相同的落点规则。
        let weak = Rc::downgrade(&this);
        let drop_target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        drop_target.connect_drop(move |_, value, x, y| {
            let Some(sidebar) = weak.upgrade() else { return false };
            let Ok(files) = value.get::<gdk::FileList>() else { return false };
            let Some(root) = sidebar.current_workspace_root.borrow().clone() else { return false };
            let directory = sidebar.drop_directory(x as i32, y as i32);
            let mut copied = 0;
            let mut error = None;
            for path in files.files().iter().filter_map(|file| file.path()) {
                let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or("").to_ascii_lowercase();
                if !matches!(ext.as_str(), "md" | "markdown" | "txt") { continue; }
                match crate::workspace::mutation::import_file(&root, &directory, &path) {
                    Ok(_) => copied += 1,
                    Err(e) => error = Some(e.to_string()),
                }
            }
            if copied > 0 { sidebar.refresh_entries(); }
            (sidebar.on_import.borrow())(copied, error);
            copied > 0
        });
        this.tree_view.add_controller(drop_target);

        // 搜索结果单击 → 打开命中文件。
        {
            let store_for_hit = this.search_store.clone();
            let open_for_hit = Rc::clone(&this);
            this.search_view.connect_row_activated(move |_view, path, _column| {
                let store = store_for_hit.clone();
                if let Some(iter) = store.iter(path) {
                    let value = store.get_value(&iter, 1);
                    let file = value.get::<String>().unwrap_or_default();
                    if !file.is_empty() {
                        let query = store.get::<bool>(&iter, 2)
                            .then(|| open_for_hit.search_entry.text().trim().to_string());
                        let file = PathBuf::from(file);
                        open_for_hit.search_entry.set_text("");
                        open_for_hit.reveal_workspace_path(&file);
                        (open_for_hit.on_open_path.borrow())(&file, query);
                    }
                }
            });
        }

        this
    }

    /// 注入打开回调(窗口层)。
    pub fn set_open_handler(&self, handler: impl Fn(&PathBuf, Option<String>) + 'static) {
        *self.on_open_path.borrow_mut() = Box::new(handler);
    }

    /// 注入大纲激活回调(窗口层;参数 = ProseMirror position, 标题文本)。
    pub fn set_outline_handler(&self, handler: impl Fn(i64, String) + 'static) {
        *self.on_outline_activate.borrow_mut() = Box::new(handler);
    }

    /// 注入工作区根(设置后扫描;None = 无工作区)。
    pub fn set_workspace_root(self: &Rc<Self>, root: Option<PathBuf>) {
        let same_workspace = *self.current_workspace_root.borrow() == root;
        *self.current_workspace_root.borrow_mut() = root.clone();
        // 搜索框可用性联动(macOS syncSearchAvailability)。
        self.search_entry.set_sensitive(root.is_some());
        if !same_workspace {
            self.cancel_scan();
            self.tree_view.set_model(Some(&Self::new_store()));
            self.cached_entries.borrow_mut().clear();
            self.cancel_search();
            self.search_entry.set_text("");
        }
        self.tree_scroll.set_visible(root.is_some() && self.search_entry.text().trim().is_empty());
        self.empty_state.set_visible(root.is_none());
        if root.is_none() { return; }
        if !same_workspace {
            self.stack.set_visible_child_name("workspace");
        } else if !self.search_entry.text().trim().is_empty() {
            // 树模式只记录路径；即使树没变，正文命中也可能随外部编辑变化。
            if self.search_cancel.borrow().is_some() {
                self.search_again.set(true);
            } else if self.search_debounce.borrow().is_none() {
                self.start_search();
            }
        }
        self.refresh_entries();
    }

    pub(super) fn cancel_scan(&self) {
        if let Some(cancel) = self.scan_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.rescan_requested.set(false);
        self.pending_reveal.take();
    }

    pub fn list_mode(&self) -> bool {
        self.view_list_mode.get()
    }

    pub fn set_list_mode(self: &Rc<Self>, list: bool) {
        self.settings.borrow_mut().workspace_list_mode = list;
        if self.view_list_mode.replace(list) != list {
            self.cancel_scan();
            self.refresh_entries();
        }
    }

    fn refresh_entries(self: &Rc<Self>) {
        let Some(root) = self.current_workspace_root.borrow().clone() else { return };
        // 连续的监视事件合并为一次后续扫描，避免大工作区每次扫描都被下一次写入取消。
        if self.scan_cancel.borrow().is_some() {
            self.rescan_requested.set(true);
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.scan_cancel.replace(Some(cancel.clone()));
        let list = self.view_list_mode.get();
        let order = self.list_order.get();
        let ascending = self.sort_ascending.get();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let stop = cancel.clone();
            let result = gtk::gio::spawn_blocking(move || {
                let mut entries = scan_until_cancelled(&root, list, || stop.load(Ordering::Relaxed));
                if list {
                    order.sort_cards(&mut entries);
                } else if !ascending {
                    Self::sort_descending(&mut entries);
                }
                entries
            }).await;
            if cancel.load(Ordering::Relaxed) { return; }
            let Some(sidebar) = weak.upgrade() else { return };
            match result {
                Ok(entries) if *sidebar.cached_entries.borrow() != entries || sidebar.displayed_list.get() != list => {
                    // GTK 对象只在主线程创建。分批填充未挂载的模型，旧视图可继续交互。
                    let store = Self::new_store();
                    let mut parents = HashMap::new();
                    for (index, batch) in entries.chunks(128).enumerate() {
                        if index > 0 {
                            glib::timeout_future(std::time::Duration::from_millis(1)).await;
                            if cancel.load(Ordering::Relaxed) { return; }
                        }
                        Self::append_rows(&store, list, batch, &mut parents);
                    }
                    sidebar.rebuild_store(&store);
                    sidebar.displayed_list.set(list);
                    sidebar.cached_entries.replace(entries);
                }
                Err(_) => log::warn!("[workspace] 扫描任务失败"),
                _ => {}
            }
            sidebar.scan_cancel.take();
            if sidebar.rescan_requested.replace(false) {
                sidebar.refresh_entries();
            }
            if let Some(path) = sidebar.pending_reveal.take() {
                // 等待扫描时用户可能已经切到了大纲页。
                sidebar.select_workspace_path(&path);
            }
        });
    }

    /// 按排序方向翻转条目顺序(目录始终在前)。
    fn sort_descending(entries: &mut [WorkspaceEntry]) {
        entries.sort_by(|a, b| {
            let folder_a = a.kind == WorkspaceKind::Folder;
            let folder_b = b.kind == WorkspaceKind::Folder;
            // 文件夹总是先建立上层节点，降序也不能让子文件夹脱离父节点。
            folder_b
                .cmp(&folder_a)
                .then_with(|| if folder_a && folder_b {
                    a.relative.matches('/').count().cmp(&b.relative.matches('/').count())
                } else {
                    std::cmp::Ordering::Equal
                })
                .then_with(|| b.relative.cmp(&a.relative))
        });
    }

    fn rebuild_store(&self, store: &gtk::TreeStore) {
        let old = self.tree_store();
        if old.iter_n_children(None) == 0 {
            self.tree_view.set_model(Some(store));
            return;
        }
        let relative_at = |path: &gtk::TreePath| {
            let iter = old.iter(path)?;
            old.get_value(&iter, 1).get::<String>().ok()
        };
        let mut expanded = HashSet::new();
        self.tree_view.map_expanded_rows(|_, path| {
            if let Some(relative) = relative_at(path) {
                expanded.insert(relative);
            }
        });
        let selected = self.tree_view.selection().selected().and_then(|(model, iter)| {
            model.get_value(&iter, 1).get::<String>().ok()
        });
        let anchor = self.tree_view.visible_range().and_then(|(top, _)| {
            let bounds = self.tree_view.background_area(Some(&top), None);
            // A partially visible row at the top needs a negative offset.
            // Use the first full row so GTK can restore a positive alignment.
            let row = if bounds.y() < 0 {
                let next_y = (bounds.y() + bounds.height()).max(0) + 1;
                self.tree_view
                    .path_at_pos(0, next_y)
                    .and_then(|(path, _, _, _)| path)
                    .unwrap_or(top)
            } else {
                top
            };
            let bounds = self.tree_view.background_area(Some(&row), None);
            let room = (self.tree_view.visible_rect().height() - bounds.height()).max(1);
            let align = (bounds.y() as f32 / room as f32).clamp(0.0, 1.0);
            Some((relative_at(&row)?, align))
        });

        self.tree_view.set_model(Some(store));

        let mut folders_to_expand = Vec::new();
        let mut selection_path = None;
        let mut anchor_path = None;
        store.foreach(|model, path, iter| {
            let Ok(relative) = model.get_value(iter, 1).get::<String>() else {
                return false;
            };
            if expanded.contains(&relative) {
                folders_to_expand.push(path.clone());
            }
            if selected.as_ref() == Some(&relative) {
                selection_path = Some(path.clone());
            }
            if let Some((_, align)) = anchor.as_ref().filter(|(entry, _)| entry == &relative) {
                anchor_path = Some((path.clone(), *align));
            }
            false
        });
        for path in folders_to_expand {
            self.tree_view.expand_row(&path, false);
        }
        if let Some(path) = selection_path {
            self.tree_view.selection().select_path(&path);
        }
        if let Some((path, align)) = anchor_path {
            self.tree_view.scroll_to_cell(Some(&path), None, true, align, 0.0);
        }
    }

    /// 依当前视图模式填充树内容(树状 = 层级;列表 = 扁平卡片)。
    fn append_rows(store: &gtk::TreeStore, list: bool, entries: &[WorkspaceEntry], parent_iters: &mut HashMap<String, gtk::TreeIter>) {
        if list {
            for entry in entries {
                if entry.kind == WorkspaceKind::Folder {
                    continue;
                }
                let directory = entry
                    .relative
                    .rsplit_once('/')
                    .map(|(head, _)| head.to_string())
                    .unwrap_or_else(|| "·".into());
                let time_text = if entry.modified > 0 {
                    glib::DateTime::from_unix_local(entry.modified)
                        .map(|d| {
                            d.format("%Y-%m-%d %H:%M")
                                .map(|s| s.to_string())
                                .unwrap_or_default()
                        })
                        .unwrap_or_default()
                } else {
                    "—".into()
                };
                let directory = glib::markup_escape_text(&directory);
                let preview = glib::markup_escape_text(&entry.preview);
                let markup = format!(
                    "<b>{}</b>\n<small>{directory} · {time_text}</small>\n<small>{preview}</small>",
                    glib::markup_escape_text(entry.display_name())
                );
                let iter = store.append(None);
                store.set_value(&iter, 0, &markup.to_value());
                store.set_value(&iter, 1, &entry.relative.to_value());
                store.set_value(&iter, 3, &400.to_value());
            }
            return;
        }
        for entry in entries {
            let parent = entry.relative.rsplit_once('/').and_then(|(dir, _)| parent_iters.get(dir));
            let iter = store.append(parent);
            let escaped = glib::markup_escape_text(entry.display_name());
            store.set_value(&iter, 0, &escaped.to_value());
            store.set_value(&iter, 1, &entry.relative.to_value());
            store.set_value(
                &iter,
                2,
                &sidebar_icon_name(entry.kind == WorkspaceKind::Folder).to_value(),
            );
            store.set_value(&iter, 3, &400.to_value());
            if entry.kind == WorkspaceKind::Folder {
                parent_iters.insert(entry.relative.clone(), iter);
            }
        }
    }

    pub fn outline_detached(&self) -> bool {
        self.stack.child_by_name("outline").is_none()
    }

    pub fn focus_outline(&self) {
        self.outline_filter_entry.grab_focus();
    }

    // 移动同一个页面，保留过滤词、选中行及跳转回调。
    pub fn set_outline_detached(&self, detached: bool) {
        if detached == self.outline_detached() {
            return;
        }
        if detached {
            self.stack.set_visible_child_name("workspace");
            self.stack.remove(&self.outline_page);
            self.right_outline.append(&self.outline_page);
        } else {
            self.right_outline.remove(&self.outline_page);
            self.stack.add_titled(&self.outline_page, Some("outline"), &tr(&self.lang.borrow(), "大纲"));
            self.stack.set_visible_child_name("outline");
        }
    }

    /// 「视图 › 侧栏设置」:切到工作区或大纲。只管侧栏自己显示哪一页;侧栏收着的时候
    /// 由窗口负责展开(ui::window 的 show_sidebar_page)。
    /// 没有打开工作区时「工作区」落在空态页(那里有「打开文件夹」):工作区的树空着,
    /// 给用户看的是「打开文件夹」的入口,而不是一棵空树。
    pub fn show_page(&self, page: SidebarPage) {
        let name = match page {
            SidebarPage::Outline if self.outline_detached() => return,
            SidebarPage::Outline => "outline",
            // 有工作区才显示树;没有的话是空态页(与搜索清空时同一个取舍)。
            SidebarPage::Workspace => "workspace",
        };
        self.stack.set_visible_child_name(name);
    }

    /// 此刻显示的是哪一页:栈自己显示的那一页就是唯一的事实(搜索结果页、空态页都算在
    /// 工作区名下)。「工作区 / 大纲」的勾选取它。
    pub fn current_page(&self) -> SidebarPage {
        match self.stack.visible_child_name().as_deref() {
            Some("outline") => SidebarPage::Outline,
            _ => SidebarPage::Workspace,
        }
    }

    /// 大纲刷新(outlineChanged 消息驱动)。position/标题文本存隐藏列,
    /// 供激活回调发起跳转(可视化 scrollToPosition / 源码 scrollToSourceHeading)。
    pub fn set_outline(&self, items: &[serde_json::Value]) {
        let mut cache: Vec<(String, i64, String, i32)> = Vec::new();
        for item in items {
            let text = item.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let level = item.get("level").and_then(|v| v.as_i64()).unwrap_or(1);
            let position = item.get("position").and_then(|v| v.as_i64()).unwrap_or(0);
            let indent = "  ".repeat(level.saturating_sub(1) as usize);
            cache.push((
                format!("{indent}{}", glib::markup_escape_text(text)),
                position,
                text.to_string(),
                outline_weight(level),
            ));
        }
        *self.outline_cache.borrow_mut() = cache;
        self.rebuild_outline();
        // 只刷新数据,不切页:侧栏停在哪一页由用户决定(侧栏的切换按钮、「视图 › 侧栏设置」),
        // 与 macOS 的 outlineChanged 相同。要是每次刷新都跳到大纲,刚选的「工作区」一改文档
        // 就被拽回去。
    }

    /// 按过滤文本重建大纲(小写子串匹配标题)。
    fn rebuild_outline(&self) {
        let filter = self.outline_filter.borrow().to_lowercase();
        self.outline_store.clear();
        for (display, position, text, weight) in self.outline_cache.borrow().iter() {
            if !filter.is_empty() && !text.to_lowercase().contains(&filter) {
                continue;
            }
            let iter = self.outline_store.append(None);
            self.outline_store.set_value(&iter, 0, &display.to_value());
            self.outline_store.set_value(&iter, 1, &position.to_string().to_value());
            self.outline_store.set_value(&iter, 2, &text.to_value());
            self.outline_store.set_value(&iter, 3, &(*weight).to_value());
        }
    }

    /// 接线大纲过滤输入框(实时过滤)。
    pub fn wire_outline_filter(self: &Rc<Self>, entry: &SearchEntry) {
        let sidebar = Rc::clone(self);
        entry.connect_search_changed(move |entry| {
            *sidebar.outline_filter.borrow_mut() = entry.text().to_lowercase();
            sidebar.rebuild_outline();
        });
    }

    /// 大纲选中同步(outlineSelectionChanged 驱动):光标所在 position 向上
    /// 就近选中标题,并把该行滚动到可视区。
    pub fn highlight_outline_position(&self, position: i64) {
        let store = &self.outline_store;
        // 按行号遍历:iter_next 就地推进的是副本,用 while let 重新取首行会死循环
        // (大纲两行及以上时主线程卡死)。
        let positions: Vec<i64> = (0..store.iter_n_children(None))
            .filter_map(|index| store.iter_nth_child(None, index))
            .map(|iter| {
                store
                    .get_value(&iter, 1)
                    .get::<String>()
                    .ok()
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0)
            })
            .collect();
        if let Some(index) = nearest_outline_row(&positions, position) {
            let selection = self.outline_view.selection();
            selection.unselect_all();
            let path = gtk::TreePath::from_indices(&[index as i32]);
            self.outline_view
                .scroll_to_cell(Some(&path), None, false, 0.0, 0.0);
            selection.select_path(&path);
        }
    }

    /// 打开文档时在工作区树中定位并选中(对齐 macOS revealWorkspacePath)。
    pub fn reveal_workspace_path(&self, path: &std::path::Path) {
        if self.current_workspace_root.borrow().as_ref().is_some_and(|root| path.starts_with(root)) {
            self.stack.set_visible_child_name("workspace");
            self.select_workspace_path(path);
        }
    }

    pub(super) fn select_workspace_path(&self, path: &std::path::Path) {
        let Some(root) = self.current_workspace_root.borrow().clone() else {
            return;
        };
        let Ok(relative) = path.strip_prefix(&root) else {
            return;
        };
        let relative = relative.to_string_lossy();
        let mut found = None;
        self.tree_store().foreach(|store, tree_path, iter| {
            let row_relative = store
                .get_value(iter, 1)
                .get::<String>()
                .unwrap_or_default();
            if row_relative == relative.as_ref() {
                found = Some(tree_path.clone());
            }
            found.is_some()
        });
        self.pending_reveal.take();
        let Some(tree_path) = found else {
            if self.scan_cancel.borrow().is_some() {
                self.pending_reveal.replace(Some(path.to_path_buf()));
            }
            return;
        };
        self.tree_view.expand_to_path(&tree_path);
        let selection = self.tree_view.selection();
        selection.unselect_all();
        self.tree_view
            .scroll_to_cell(Some(&tree_path), None, false, 0.0, 0.0);
        selection.select_path(&tree_path);
    }


    /// 运行时切换界面语言:页签标题、过滤提示、空态与按钮都按新语言重写。
    pub fn apply_language(self: &Rc<Self>, language: &str) {
        *self.lang.borrow_mut() = language.to_string();
        for (name, label) in [("workspace", "工作区"), ("outline", "大纲")] {
            if let Some(page) = self.stack.child_by_name(name) {
                self.stack.page(&page).set_title(&tr(language, label));
            }
        }
        self.right_title.set_label(&tr(language, "大纲"));
        self.search_entry.set_placeholder_text(Some(&tr(language, "搜索")));
        self.outline_filter_entry.set_placeholder_text(Some(&tr(language, "过滤标题")));
        self.empty_text.set_text(&tr(language, "暂未打开工作区"));
        self.open_folder.set_label(&tr(language, "打开文件夹"));
        let new_label = tr(language, "新建 Markdown 文件");
        self.workspace_new.set_tooltip_text(Some(&new_label));
        self.workspace_new.update_property(&[gtk::accessible::Property::Label(&new_label)]);
    }

    /// 右键菜单(对齐桌面三类结构);视图/排序类命令 sidebar 自消化,
    /// 其余经 on_context_command 回调交窗口层(对话框/文件系统/剪贴板)。
    fn build_context_menu(self: &Rc<Self>, target: &ContextTarget) -> gtk::Popover {
        use super::context_menu::Entry;
        let mut list = Vec::new();
        let lang = self.lang.borrow().clone();
        let add_item = |list: &mut Vec<Entry>, label: &str, action: &str| {
            list.push(Entry::Item {
                label: tr(&lang, label),
                command: action.to_owned(),
                enabled: true,
                shortcut: None,
            });
        };
        let mut choices = Vec::new();
        add_item(&mut choices, "树结构", "switchTree");
        add_item(&mut choices, "文档列表", "switchList");
        choices.push(Entry::Separator);
        add_item(&mut choices, "按名称升序", "sortAsc");
        add_item(&mut choices, "按名称降序", "sortDesc");
        if self.view_list_mode.get() {
            add_item(&mut choices, "按修改时间升序", "oldestFirst");
            add_item(&mut choices, "按修改时间降序", "newestFirst");
        }
        let context_relative = match target {
            ContextTarget::Folder(path) | ContextTarget::File(path) => path.clone(),
            ContextTarget::Root => String::new(),
        };
        match target {
            ContextTarget::Folder(_) => {
                add_item(&mut list, "新建 Markdown 文档", "newMarkdown");
                add_item(&mut list, "新建纯文本文件", "newPlainText");
                add_item(&mut list, "新建文件夹", "newFolder");
                list.push(Entry::Separator);
                add_item(&mut list, "复制文件夹路径", "copyPath");
                add_item(&mut list, "重命名", "rename");
                add_item(&mut list, "删除", "delete");
            }
            ContextTarget::File(_) => {
                add_item(&mut list, "打开", "open");
                add_item(&mut list, "复制文件路径", "copyPath");
                add_item(&mut list, "复制文件内容", "copyContent");
                list.push(Entry::Separator);
                add_item(&mut list, "重命名", "rename");
                add_item(&mut list, "删除", "delete");
            }
            ContextTarget::Root => {
                add_item(&mut list, "新建 Markdown 文档", "newMarkdown");
                add_item(&mut list, "新建纯文本文件", "newPlainText");
                add_item(&mut list, "新建文件夹…", "newFolder");
                list.push(Entry::Separator);
                list.extend(choices.iter().cloned());
                list.push(Entry::Separator);
                add_item(&mut list, "刷新工作区", "refresh");
                if self.current_workspace_root.borrow().is_some() {
                    add_item(&mut list, "关闭工作区", "closeWorkspace");
                }
            }
        }
        // 列表占满整个侧栏时没有空白处可点，文件和目录菜单也需提供切换入口。
        if !matches!(target, ContextTarget::Root) {
            list.push(Entry::Separator);
            list.push(Entry::Submenu { label: tr(&lang, "工作区视图"), children: choices });
        }
        let sidebar = self.clone();
        let target = target.clone();
        let checked = if self.view_list_mode.get() {
            ["switchList", match self.list_order.get() {
                WorkspaceSortOrder::FileNameAscending => "sortAsc",
                WorkspaceSortOrder::FileNameDescending => "sortDesc",
                WorkspaceSortOrder::ModifiedTimeAscending => "oldestFirst",
                WorkspaceSortOrder::ModifiedTimeDescending => "newestFirst",
            }]
        } else {
            ["switchTree", if self.sort_ascending.get() { "sortAsc" } else { "sortDesc" }]
        };
        super::context_menu::native_menu_checked(&list, &checked, Rc::new(move |action| {
            match action {
                "switchTree" | "switchList" => {
                    sidebar.set_list_mode(action == "switchList");
                    return;
                }
                "sortAsc" | "sortDesc" if !sidebar.view_list_mode.get() => {
                    sidebar.sort_ascending.set(action == "sortAsc");
                    sidebar.settings.borrow_mut().workspace_tree_descending = action == "sortDesc";
                }
                "sortAsc" | "sortDesc" | "oldestFirst" | "newestFirst" => {
                    let order = match action {
                        "sortAsc" => WorkspaceSortOrder::FileNameAscending,
                        "sortDesc" => WorkspaceSortOrder::FileNameDescending,
                        "oldestFirst" => WorkspaceSortOrder::ModifiedTimeAscending,
                        _ => WorkspaceSortOrder::ModifiedTimeDescending,
                    };
                    sidebar.list_order.set(order);
                    sidebar.settings.borrow_mut().workspace_sort_order = order;
                }
                _ => {
                    (sidebar.on_context_command.borrow())(&target, action, &context_relative);
                    return;
                }
            }
            sidebar.cancel_scan();
            sidebar.refresh_entries();
        }))
    }

    /// 侧栏最小宽度:内容实测值与保底 232 取大(供 Paned 拖拽钳制)。
    pub fn min_width(&self) -> i32 {
        let (min_w, _nat, _b1, _b2) =
            self.root.measure(gtk::Orientation::Horizontal, -1);
        min_w.max(232)
    }

    fn drop_directory(&self, x: i32, y: i32) -> String {
        let (x, y) = self.tree_view.convert_widget_to_bin_window_coords(x, y);
        let hit = self.tree_view.path_at_pos(x, y)
            .and_then(|(path, _, _, _)| path)
            .and_then(|path| self.tree_store().iter(&path))
            .and_then(|iter| self.tree_store().get_value(&iter, 1).get::<String>().ok());
        let Some(relative) = hit else { return String::new() };
        if self.cached_entries.borrow().iter().any(|entry| entry.relative == relative && entry.kind == WorkspaceKind::Folder) {
            relative
        } else {
            relative.rsplit_once('/').map_or_else(String::new, |(dir, _)| dir.to_owned())
        }
    }

    pub fn set_import_handler(&self, handler: impl Fn(usize, Option<String>) + 'static) {
        *self.on_import.borrow_mut() = Box::new(handler);
    }

    /// 注入树内拖拽移动回调(窗口层执行文件系统移动与标签同步)。
    pub fn set_move_entry_handler(&self, handler: impl Fn(&str, &str) + 'static) {
        *self.on_move_entry.borrow_mut() = Box::new(handler);
    }

    /// 注入右键命令回调(窗口层)。
    pub fn set_context_command_handler(
        &self,
        handler: impl Fn(&ContextTarget, &str, &str) + 'static,
    ) {
        *self.on_context_command.borrow_mut() = Box::new(handler);
    }

    pub(super) fn cancel_search(&self) {
        self.search_again.set(false);
        if let Some(timer) = self.search_debounce.borrow_mut().take() {
            timer.remove();
        }
        if let Some(cancel) = self.search_cancel.borrow_mut().take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    fn start_search(self: &Rc<Self>) {
        let query = self.search_entry.text().trim().to_string();
        if query.is_empty() { return; }
        let Some(root) = self.current_workspace_root.borrow().clone() else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        *self.search_cancel.borrow_mut() = Some(cancel.clone());
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let stop = cancel.clone();
            let directory = root.clone();
            let result = gtk::gio::spawn_blocking(move || {
                search_until_cancelled(&directory, &query, SearchMode::Combined, || stop.load(Ordering::Relaxed))
            }).await;
            if cancel.load(Ordering::Relaxed) { return; }
            if let Some(sidebar) = weak.upgrade() {
                sidebar.search_cancel.take();
                match result {
                    Ok(hits) => sidebar.show_search_results(&hits, &root),
                    Err(_) => {
                        log::warn!("[workspace] 搜索任务失败");
                        sidebar.show_search_results(&[], &root);
                    }
                }
                if sidebar.search_again.replace(false) {
                    sidebar.start_search();
                }
            }
        });
    }

    fn show_search_results(&self, hits: &[SearchHit], root_dir: &std::path::Path) {
        self.search_store.clear();
        self.search_status.set_visible(hits.is_empty());
        self.search_status.set_text(&tr(&self.lang.borrow(), "无搜索结果"));
        for hit in hits {
            let relative = hit
                .path
                .strip_prefix(root_dir)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| hit.path.to_string_lossy().into_owned());
            let iter = self.search_store.append(None);
            let label = if hit.line == 0 { relative } else { format!("{relative}:{} · {}", hit.line, hit.excerpt) };
            self.search_store.set_value(&iter, 0, &glib::markup_escape_text(&label).to_value());
            self.search_store.set_value(&iter, 1, &hit.path.to_string_lossy().to_value());
            self.search_store.set_value(&iter, 2, &(hit.line != 0).to_value());
        }
    }
}

/// 侧栏列:可选图标 + 文本，文本字重随 weight 列。
#[allow(deprecated)]
fn append_sidebar_column(
    view: &gtk::TreeView,
    text_col: i32,
    icon_col: i32,
    weight_col: i32,
) {
    let column = gtk::TreeViewColumn::new();
    if icon_col >= 0 {
        let icon = gtk::CellRendererPixbuf::new();
        icon.set_padding(2, 0);
        icon.set_icon_name(Some("text-x-generic-symbolic"));
        column.pack_start(&icon, false);
        column.add_attribute(&icon, "icon-name", icon_col);
    }
    let text = gtk::CellRendererText::new();
    text.set_ypad(5);
    column.pack_start(&text, true);
    column.add_attribute(&text, "markup", text_col);
    if weight_col >= 0 {
        column.add_attribute(&text, "weight", weight_col);
    }
    view.append_column(&column);
}

/// 侧栏条目图标(文件夹/文档)。
fn sidebar_icon_name(is_folder: bool) -> &'static str {
    if is_folder {
        "folder-symbolic"
    } else {
        "text-x-generic-symbolic"
    }
}

/// 大纲标题字重:一二级 semibold,其余 regular(对齐桌面层级视觉)。
fn outline_weight(level: i64) -> i32 {
    if level <= 2 {
        600
    } else {
        400
    }
}

/// 侧栏视觉:透明背景(融入侧栏底色)、行文字 13px 对齐桌面行高与留白。
/// 幂等:provider 只挂一次。
fn install_sidebar_css() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // 让页签按文字宽度收缩，工作区的新增按钮不再撑宽分隔栏。
        let css = "
            .markleaf-sidebar-switcher button {
                min-width: 0;
                padding-left: 6px;
                padding-right: 6px;
            }
            .markleaf-tree { background: transparent; }
            .markleaf-tree treeview.view { background: transparent; }
            .markleaf-tree treeview.view:selected { font-weight: 700; }
        ";
        let provider = gtk::CssProvider::new();
        provider.load_from_data(css);
        gtk::style_context_add_provider_for_display(
            &gtk::gdk::Display::default().expect("display"),
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    });
}

/// 大纲各行的标题位置里,光标所在 position 向上就近的那一行(同位置取后者);
/// 光标在第一个标题之前时没有可选中的行,返回 None。
pub fn nearest_outline_row(positions: &[i64], position: i64) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut best_position = i64::MIN;
    for (index, row_position) in positions.iter().enumerate() {
        if *row_position <= position && *row_position >= best_position {
            best_position = *row_position;
            best = Some(index);
        }
    }
    best
}
