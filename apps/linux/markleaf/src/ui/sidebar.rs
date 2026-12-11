// 侧栏:工作区树(ListView)+ 搜索面板 + 大纲。
// 数据源:workspace::model 扫描 / outlineChanged 消息;双击打开文档。
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;
use gtk::{Orientation, ScrolledWindow, SearchEntry, Stack};

use crate::workspace::model::{scan_workspace, WorkspaceEntry, WorkspaceKind};
use crate::workspace::search::{search_workspace, SearchMode, SearchHit};

/// 按界面语言查文案(缺键回退原文)。
fn tr(lang: &str, key: &str) -> String {
    crate::l10n::lookup(lang, key).unwrap_or(key).to_string()
}

/// 栈页的页签标题(工作区 / 大纲);其余页没有页签。
fn stack_page_title(name: &str) -> Option<&'static str> {
    let title = match name {
        "workspace" => "工作区",
        "outline" => "大纲",
        _ => return None,
    };
    Some(title)
}

// TreeView/TreeStore 在 GTK4 已 deprecated(4.10 起)但仍完整可用;
// M5 打磨迁 ColumnView/ListView(台账已记,当前优先功能闭环)。
#[allow(deprecated)]
type OpenPathHandler = Box<dyn Fn(&PathBuf)>;
type ContextCommandHandler = Box<dyn Fn(&ContextTarget, &str, &str)>;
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
    /// 工作区树模型。
    tree_store: gtk::TreeStore,
    tree_view: gtk::TreeView,
    /// 搜索面板。
    search_entry: SearchEntry,
    search_store: gtk::TreeStore,
    search_view: gtk::TreeView,
    /// 大纲列表(第 0 列显示文本,第 1 列 position 字符串,第 2 列标题文本)。
    outline_store: gtk::TreeStore,
    outline_view: gtk::TreeView,
    /// 大纲条目缓存(过滤重建数据源)。
    outline_cache: RefCell<Vec<(String, i64, String, i32)>>,
    /// 大纲过滤文本(小写;空 = 不过滤)。
    outline_filter: RefCell<String>,
    /// 大纲条目激活回调(窗口注入;参数 = position, 标题文本)。
    on_outline_activate: RefCell<Box<dyn Fn(i64, String)>>,
    /// 双击打开回调(窗口注入)。
    on_open_path: RefCell<OpenPathHandler>,
    /// 当前工作区根(扫描/搜索基准;None = 无工作区)。
    current_workspace_root: RefCell<Option<PathBuf>>,
    /// 实时搜索防抖定时器(输入停顿后触发文件名搜索)。
    search_debounce: RefCell<Option<glib::SourceId>>,
    /// 工作区条目缓存(树/列表切换与排序重建数据源)。
    cached_entries: RefCell<Vec<WorkspaceEntry>>,
    /// 视图模式:false = 树状(默认),true = 列表(卡片)。
    view_list_mode: std::cell::Cell<bool>,
    /// 排序方向:true = 名称升序,false = 降序。
    sort_ascending: std::cell::Cell<bool>,
    /// 右键命令回调(目标 + 动作 id + 上下文相对路径)。
    on_context_command: RefCell<ContextCommandHandler>,
    /// 树内拖拽移动回调(旧相对路径, 目标目录相对路径)。
    on_move_entry: RefCell<MoveEntryHandler>,
    /// 当前打开的工作区右键 Popover(防手势重复触发叠加)。
    active_workspace_popover: RefCell<Option<gtk::Popover>>,
    /// 界面语言(创建时由窗口传入;右键菜单等延迟构建的文案用它)。
    lang: RefCell<String>,
    /// 语言切换时按原顺序重建的栈页(控件,页名,标题原文;None 表示只有页名、无页签)。
    stack_pages: Vec<(gtk::Widget, &'static str)>,
    outline_filter_entry: SearchEntry,
    empty_text: gtk::Label,
    open_folder: gtk::Button,
    workspace_new: gtk::Button,
}

use std::cell::RefCell;

#[allow(deprecated)]
impl Sidebar {
    pub fn new(lang: &str) -> Rc<Self> {
        let stack = Stack::new();

        // ---- 工作区页:搜索框 + 树 ----
        let search_entry = SearchEntry::new();
        // 列:0 显示名,1 相对路径,2 图标名,3 字重(选中/标题层级视觉,对齐桌面)。
        let tree_store = gtk::TreeStore::new(&[
            glib::Type::STRING,
            glib::Type::STRING,
            glib::Type::STRING,
            glib::Type::I32,
        ]);
        let tree_view = gtk::TreeView::with_model(&tree_store);
        tree_view.set_headers_visible(false);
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
        append_sidebar_column(&outline_view, 0, -1, 3);
        outline_view.add_css_class("markleaf-tree");
        install_sidebar_css();
        let outline_filter_entry = SearchEntry::new();
        outline_filter_entry.set_placeholder_text(Some(&tr(lang, "过滤标题")));
        let outline_scroll = ScrolledWindow::new();
        outline_scroll.set_vexpand(true);
        outline_scroll.set_child(Some(&outline_view));
        let outline_page = gtk::Box::new(Orientation::Vertical, 4);
        outline_page.append(&outline_filter_entry);
        outline_page.append(&outline_scroll);

        stack.add_titled(&workspace_page, Some("workspace"), &tr(lang, "工作区"));
        stack.add_titled(&outline_page, Some("outline"), &tr(lang, "大纲"));

        // 头部:StackSwitcher(工作区/大纲)+ 新建按钮,对齐 macOS 侧栏头部。
        let switcher = gtk::StackSwitcher::new();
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
        let search_store = gtk::TreeStore::new(&[glib::Type::STRING, glib::Type::STRING]);
        let search_view = gtk::TreeView::with_model(&search_store);
        search_view.set_headers_visible(false);
        append_sidebar_column(&search_view, 0, -1, 3);
        search_view.add_css_class("markleaf-tree");
        install_sidebar_css();
        let search_scroll = ScrolledWindow::new();
        search_scroll.set_vexpand(true);
        search_scroll.set_child(Some(&search_view));
        stack.add_named(&search_scroll, Some("search"));
        stack.add_named(&empty_state, Some("empty"));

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
            tree_store,
            tree_view,
            search_entry,
            search_store,
            search_view: search_view.clone(),
            outline_store,
            outline_view: outline_view.clone(),
            outline_cache: RefCell::new(Vec::new()),
            outline_filter: RefCell::new(String::new()),
            on_outline_activate: RefCell::new(Box::new(|_, _| {})),
            on_open_path: RefCell::new(Box::new(|_| {})),
            current_workspace_root: RefCell::new(None),
            search_debounce: RefCell::new(None),
            cached_entries: RefCell::new(Vec::new()),
            view_list_mode: std::cell::Cell::new(false),
            sort_ascending: std::cell::Cell::new(true),
            on_context_command: RefCell::new(Box::new(|_, _, _| {})),
            on_move_entry: RefCell::new(Box::new(|_, _| {})),
            active_workspace_popover: RefCell::new(None),
            lang: RefCell::new(lang.to_string()),
            stack_pages: vec![
                (workspace_page.clone().upcast::<gtk::Widget>(), "workspace"),
                (outline_page.clone().upcast::<gtk::Widget>(), "outline"),
                (search_scroll.clone().upcast::<gtk::Widget>(), "search"),
                (empty_state.clone().upcast::<gtk::Widget>(), "empty"),
            ],
            outline_filter_entry: outline_filter_entry.clone(),
            empty_text: empty_label.clone(),
            open_folder: open_folder_button.clone(),
            workspace_new: new_file_button.clone(),
        });

        this.wire_outline_filter(&outline_filter_entry);
        // 大纲双击 → 跳转(position + 标题文本交给窗口层;源码模式契约由窗口决定)。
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

        // 工作区树双击 → 打开。
        {
            let this = this.clone();
            let store_for_activate = this.tree_store.clone();
            let root_for_activate = this.current_workspace_root.clone();
            let open_for_activate = Rc::clone(&this);
            this.tree_view.connect_row_activated(move |_view, path, _column| {
                let store = store_for_activate.clone();
                if let Some(iter) = store.iter(path) {
                    let value = store.get_value(&iter, 1);
                    let relative = value.get::<String>().unwrap_or_default();
                    if let Some(root_dir) = root_for_activate.borrow().clone() {
                        (open_for_activate.on_open_path.borrow())(&root_dir.join(relative));
                    }
                }
            });
        }

        // 还没有工作区时侧栏停在大纲页:工作区页这会儿只有一棵空树。原先是大纲第一次刷新时
        // 跳过去,现在刷新不再切页,改在这里定下起始页。打开工作区时 set_workspace_root
        // 会切到工作区页。
        this.stack.set_visible_child_name("outline");

        // 空态「打开文件夹」按钮转发 win.openFolder。
        {
            let folder_for_click = open_folder_button.clone();
            open_folder_button.connect_clicked(move |_| {
                let _ = folder_for_click.activate_action("win.openFolder", None);
            });
        }

        // 搜索回车 → 内容搜索 → 结果页。
        {
            let root_for_search = this.current_workspace_root.clone();
            let sidebar_for_search = Rc::clone(&this);
            this.search_entry.connect_activate(move |entry| {
                let query = entry.text().to_string();
                let Some(root_dir) = root_for_search.borrow().clone() else {
                    return;
                };
                let hits = if query.is_empty() {
                    Vec::new()
                } else {
                    search_workspace(&root_dir, &query, SearchMode::Content)
                };
                sidebar_for_search.show_search_results(&hits, &root_dir);
            });
        }

        // 搜索实时化:输入停顿 400ms → 文件名搜索(轻量);清空即回工作区页。
        {
            let entry_for_debounce = this.search_entry.clone();
            let root_for_debounce = this.current_workspace_root.clone();
            let sidebar_for_debounce = Rc::clone(&this);
            this.search_entry.connect_search_changed(move |entry| {
                let query = entry.text().to_string();
                if let Some(old) = sidebar_for_debounce.search_debounce.borrow_mut().take() {
                    old.remove();
                }
                if query.is_empty() {
                    sidebar_for_debounce.search_store.clear();
                    let has_workspace = sidebar_for_debounce.current_workspace_root.borrow().is_some();
                    sidebar_for_debounce.stack.set_visible_child_name(if has_workspace {
                        "workspace"
                    } else {
                        "empty"
                    });
                    return;
                }
                let entry_for_task = entry_for_debounce.clone();
                let root_for_task = root_for_debounce.clone();
                let sidebar_for_task = sidebar_for_debounce.clone();
                let query_for_task = query.clone();
                let timeout = glib::timeout_add_local(
                    std::time::Duration::from_millis(400),
                    move || {
                        // 用户可能又输入了:以当前文本为准。
                        let query = entry_for_task.text().to_string();
                        if query.is_empty() {
                            return glib::ControlFlow::Break;
                        }
                        if let Some(root_dir) = root_for_task.borrow().clone() {
                            let hits = search_workspace(
                                &root_dir,
                                &query_for_task,
                                SearchMode::Name,
                            );
                            sidebar_for_task.show_search_results(&hits, &root_dir);
                        }
                        glib::ControlFlow::Break
                    },
                );
                *sidebar_for_debounce.search_debounce.borrow_mut() = Some(timeout);
            });
        }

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
                    let store = &this_for_menu.tree_store;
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
                    old.unparent();
                }
                let menu_box = this_for_menu.build_context_menu(&target);
                let popover = gtk::Popover::new();
                popover.set_has_arrow(false);
                popover.set_pointing_to(Some(&gdk::Rectangle::new(
                    x as i32,
                    y as i32,
                    1,
                    1,
                )));
                popover.set_child(Some(&menu_box));
                popover.set_parent(&view);
                *this_for_menu.active_workspace_popover.borrow_mut() = Some(popover.clone());
                let this_for_closed = this_for_menu.clone();
                popover.connect_closed(move |popover| {
                    popover.unparent();
                    this_for_closed.active_workspace_popover.take();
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
                    let store = &this_for_begin.tree_store;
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
            drag.connect_drag_end(move |gesture, _x_drag, _y_drag| {
                let Some((start_x, start_y, source_relative)) = start.borrow_mut().take() else {
                    return;
                };
                let (end_x, end_y) = gesture.offset().unwrap_or((start_x, start_y));
                let (end_x, end_y) = (start_x + end_x, start_y + end_y);
                let view = &this_for_end.tree_view;
                let (bin_x, bin_y) = view.convert_widget_to_bin_window_coords(end_x as i32, end_y as i32);
                let row_path = view.path_at_pos(bin_x, bin_y).and_then(|(path, _c, _x, _y)| path);
                // 落点:文件夹行 = 其下;文件行/背景 = 其所在目录(默认根)。
                let target_dir = row_path.and_then(|path| {
                    let store = &this_for_end.tree_store;
                    store.iter(&path).map(|iter| {
                        store.get_value(&iter, 1).get::<String>().unwrap_or_default()
                    })
                });
                let name = source_relative.rsplit('/').next().unwrap_or(&source_relative);
                let target_dir = match target_dir {
                    Some(hit) => {
                        let is_folder = this_for_end
                            .cached_entries
                            .borrow()
                            .iter()
                            .any(|entry| entry.relative == hit && entry.kind == WorkspaceKind::Folder);
                        if is_folder {
                            if source_relative == hit
                                || hit.starts_with(&format!("{source_relative}/"))
                            {
                                return; // 拖进自身或自身子目录:忽略。
                            }
                            if let Some(parent) = source_relative.rsplit_once('/') {
                                if parent.0 == hit {
                                    return; // 同目录:忽略。
                                }
                            }
                            hit
                        } else {
                            match hit.rsplit_once('/') {
                                Some((parent, _)) => parent.to_string(),
                                None => String::new(),
                            }
                        }
                    }
                    None => String::new(),
                };
                let same_dir = source_relative.rsplit_once('/').map(|(parent, _)| parent).unwrap_or("")
                    == target_dir;
                if same_dir || source_relative == target_dir {
                    return;
                }
                (this_for_end.on_move_entry.borrow())(&source_relative, &target_dir);
                let _ = name;
            });
            this_for_drag.tree_view.add_controller(drag);
        }

        // 外部文件拖入(DropTarget):.md/.txt 拷贝到工作区根。
        {
            let this_for_drop = this.clone();
            let this_for_drop_signal = this_for_drop.clone();
            let drop_target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
            drop_target.connect_drop(move |_drop_target, value, _x, _y| {
                let Ok(file_list) = value.get::<gdk::FileList>() else {
                    return false;
                };
                let Some(root_dir) = this_for_drop_signal.current_workspace_root.borrow().clone() else {
                    return false;
                };
                let mut copied = 0usize;
                for file in file_list.files() {
                    let Some(path) = file.path() else { continue };
                    let ext = path
                        .extension()
                        .map(|e| e.to_string_lossy().to_lowercase())
                        .unwrap_or_default();
                    if ext != "md" && ext != "markdown" && ext != "txt" {
                        continue;
                    }
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| format!("import.{ext}"));
                    let target = crate::workspace::mutation::unique_path(&root_dir.join(&name));
                    if std::fs::copy(&path, &target).is_ok() {
                        copied += 1;
                    }
                }
                if copied > 0 {
                    sidebar_refresh_signal(&this_for_drop_signal);
                    return true;
                }
                false
            });
            this_for_drop.tree_view.add_controller(drop_target);
        }

        // 搜索结果双击 → 打开命中文件。
        {
            let store_for_hit = this.search_store.clone();
            let open_for_hit = Rc::clone(&this);
            this.search_view.connect_row_activated(move |_view, path, _column| {
                let store = store_for_hit.clone();
                if let Some(iter) = store.iter(path) {
                    let value = store.get_value(&iter, 1);
                    let file = value.get::<String>().unwrap_or_default();
                    if !file.is_empty() {
                        (open_for_hit.on_open_path.borrow())(&PathBuf::from(&file));
                    }
                }
            });
        }

        this
    }

    /// 注入打开回调(窗口层)。
    pub fn set_open_handler(&self, handler: impl Fn(&PathBuf) + 'static) {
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
        let Some(root_dir) = root else {
            self.tree_store.clear();
            self.cached_entries.borrow_mut().clear();
            // 关掉工作区:不在大纲页的话改到大纲页——工作区的树空了,搜索结果也没有可搜的了。
            // 原先是大纲下一次刷新时跳过去。空态页留给用户自己点「工作区」的时候看(里面有
            // 「打开文件夹」)。
            if self.current_page() == SidebarPage::Workspace {
                self.stack.set_visible_child_name("outline");
            }
            return;
        };
        let mut entries = scan_workspace(&root_dir);
        self.apply_sort(&mut entries);
        if same_workspace && *self.cached_entries.borrow() == entries {
            return;
        }
        self.rebuild_store(&entries, same_workspace);
        *self.cached_entries.borrow_mut() = entries;
        if !same_workspace {
            self.stack.set_visible_child_name("workspace");
        }
    }

    /// 按排序方向翻转条目顺序(目录始终在前)。
    fn apply_sort(&self, entries: &mut [WorkspaceEntry]) {
        let ascending = self.sort_ascending.get();
        entries.sort_by(|a, b| {
            let folder_a = a.kind == WorkspaceKind::Folder;
            let folder_b = b.kind == WorkspaceKind::Folder;
            folder_b
                .cmp(&folder_a)
                .then_with(|| {
                    if ascending {
                        a.relative.cmp(&b.relative)
                    } else {
                        b.relative.cmp(&a.relative)
                    }
                })
        });
    }

    fn rebuild_store(&self, entries: &[WorkspaceEntry], preserve_view: bool) {
        if !preserve_view {
            self.populate_store(entries);
            return;
        }
        let relative_at = |path: &gtk::TreePath| {
            let iter = self.tree_store.iter(path)?;
            self.tree_store.get_value(&iter, 1).get::<String>().ok()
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

        self.populate_store(entries);

        let mut folders_to_expand = Vec::new();
        let mut selection_path = None;
        let mut anchor_path = None;
        self.tree_store.foreach(|model, path, iter| {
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
    fn populate_store(&self, entries: &[WorkspaceEntry]) {
        self.tree_store.clear();
        if self.view_list_mode.get() {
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
                let preview = entry.preview.clone();
                let markup = format!(
                    "<b>{}</b>\n<small>{directory} · {time_text}</small>\n<small>{preview}</small>",
                    entry.display_name()
                );
                let iter = self.tree_store.append(None);
                self.tree_store.set_value(&iter, 0, &markup.to_value());
                self.tree_store.set_value(&iter, 1, &entry.relative.to_value());
                self.tree_store.set_value(&iter, 3, &400.to_value());
            }
            return;
        }
        let mut parent_iters: Vec<(String, gtk::TreeIter)> = Vec::new();
        for entry in entries {
            let depth = entry.relative.matches('/').count();
            let parent = if depth == 0 {
                None
            } else {
                let prefix = entry
                    .relative
                    .rsplit_once('/')
                    .map(|(head, _)| head.to_string());
                prefix.and_then(|head| {
                    parent_iters.iter().find(|(path, _)| *path == head).map(|(_, iter)| *iter)
                })
            };
            let iter = self.tree_store.append(parent.as_ref());
            let escaped = glib::markup_escape_text(entry.display_name());
            self.tree_store.set_value(&iter, 0, &escaped.to_value());
            self.tree_store.set_value(&iter, 1, &entry.relative.to_value());
            self.tree_store.set_value(
                &iter,
                2,
                &sidebar_icon_name(entry.kind == WorkspaceKind::Folder).to_value(),
            );
            self.tree_store.set_value(&iter, 3, &400.to_value());
            if entry.kind == WorkspaceKind::Folder {
                parent_iters.push((entry.relative.clone(), iter));
            }
        }
    }

    /// 「视图 › 侧栏设置」:切到工作区或大纲。只管侧栏自己显示哪一页;侧栏收着的时候
    /// 由窗口负责展开(ui::window 的 show_sidebar_page)。
    /// 没有打开工作区时「工作区」落在空态页(那里有「打开文件夹」):工作区的树空着,
    /// 给用户看的是「打开文件夹」的入口,而不是一棵空树。
    pub fn show_page(&self, page: SidebarPage) {
        let name = match page {
            SidebarPage::Outline => "outline",
            // 有工作区才显示树;没有的话是空态页(与搜索清空时同一个取舍)。
            SidebarPage::Workspace if self.current_workspace_root.borrow().is_some() => "workspace",
            SidebarPage::Workspace => "empty",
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
        let Some(root) = self.current_workspace_root.borrow().clone() else {
            return;
        };
        let Ok(relative) = path.strip_prefix(&root) else {
            return;
        };
        let relative = relative.to_string_lossy();
        let mut found = None;
        self.tree_store.foreach(|store, tree_path, iter| {
            let row_relative = store
                .get_value(iter, 1)
                .get::<String>()
                .unwrap_or_default();
            if row_relative == relative.as_ref() {
                found = Some(tree_path.clone());
            }
            found.is_some()
        });
        let Some(tree_path) = found else {
            return;
        };
        self.tree_view.expand_to_path(&tree_path);
        let selection = self.tree_view.selection();
        selection.unselect_all();
        self.tree_view
            .scroll_to_cell(Some(&tree_path), None, false, 0.0, 0.0);
        selection.select_path(&tree_path);
        self.stack.set_visible_child_name("workspace");
    }


    /// 运行时切换界面语言:页签标题、过滤提示、空态与按钮都按新语言重写。
    /// 页签标题由 add_titled 保存,只有先摘掉再按原顺序加回去才换得掉字。
    pub fn apply_language(self: &Rc<Self>, language: &str) {
        *self.lang.borrow_mut() = language.to_string();
        let current = self.stack.visible_child_name();
        for (page, _) in &self.stack_pages {
            self.stack.remove(page);
        }
        for (page, name) in &self.stack_pages {
            match stack_page_title(name) {
                Some(title) => self.stack.add_titled(page, Some(name), &tr(language, title)),
                None => self.stack.add_named(page, Some(name)),
            };
        }
        if let Some(name) = current {
            self.stack.set_visible_child_name(&name);
        }
        self.outline_filter_entry.set_placeholder_text(Some(&tr(language, "过滤标题")));
        self.empty_text.set_text(&tr(language, "暂未打开工作区"));
        self.open_folder.set_label(&tr(language, "打开文件夹"));
        let new_label = tr(language, "新建 Markdown 文件");
        self.workspace_new.set_tooltip_text(Some(&new_label));
        self.workspace_new.update_property(&[gtk::accessible::Property::Label(&new_label)]);
    }

    /// 右键菜单(对齐桌面三类结构);视图/排序类命令 sidebar 自消化,
    /// 其余经 on_context_command 回调交窗口层(对话框/文件系统/剪贴板)。
    fn build_context_menu(self: &Rc<Self>, target: &ContextTarget) -> gtk::Box {
        let list = gtk::Box::new(Orientation::Vertical, 0);
        list.set_margin_top(6);
        list.set_margin_bottom(6);
        list.set_margin_start(4);
        list.set_margin_end(4);
        let root_dir = self.current_workspace_root.borrow().clone();
        let lang = self.lang.borrow().clone();

        let add_item = |menu_box: &gtk::Box, label: &str, action: &str, context_relative: &str| {
            let item = gtk::Button::builder().label(tr(&lang, label)).has_frame(false).build();
            item.set_halign(gtk::Align::Fill);
            let menu_box_weak = menu_box.downgrade();
            let sidebar = self.clone();
            let action = action.to_string();
            let context_relative = context_relative.to_string();
            let target = target.clone();
            item.connect_clicked(move |_| {
                if let Some(menu_box) = menu_box_weak.upgrade() {
                    if let Some(popover) = menu_box.parent().and_then(|parent| parent.downcast::<gtk::Popover>().ok()) {
                        popover.popdown();
                    }
                }
                // 视图/排序类:sidebar 自消化。
                match action.as_str() {
                    "switchTree" => {
                        sidebar.view_list_mode.set(false);
                        sidebar.refresh_entries();
                    }
                    "switchList" => {
                        sidebar.view_list_mode.set(true);
                        sidebar.refresh_entries();
                    }
                    "sortAsc" => {
                        sidebar.sort_ascending.set(true);
                        sidebar.refresh_entries();
                    }
                    "sortDesc" => {
                        sidebar.sort_ascending.set(false);
                        sidebar.refresh_entries();
                    }
                    _ => {
                        (sidebar.on_context_command.borrow())(&target, &action, &context_relative);
                    }
                }
            });
            menu_box.append(&item);
        };

        match target {
            ContextTarget::Folder(relative) => {
                add_item(&list, "新建 Markdown 文档", "newMarkdown", relative);
                add_item(&list, "新建纯文本文件", "newPlainText", relative);
                add_item(&list, "新建文件夹", "newFolder", relative);
                list.append(&gtk::Separator::new(Orientation::Horizontal));
                add_item(&list, "复制文件夹路径", "copyPath", relative);
                add_item(&list, "重命名", "rename", relative);
                add_item(&list, "删除", "delete", relative);
            }
            ContextTarget::File(relative) => {
                add_item(&list, "打开", "open", relative);
                add_item(&list, "复制文件路径", "copyPath", relative);
                add_item(&list, "复制文件内容", "copyContent", relative);
                list.append(&gtk::Separator::new(Orientation::Horizontal));
                add_item(&list, "重命名", "rename", relative);
                add_item(&list, "删除", "delete", relative);
            }
            ContextTarget::Root => {
                add_item(&list, "新建 Markdown 文档", "newMarkdown", "");
                add_item(&list, "新建纯文本文件", "newPlainText", "");
                add_item(&list, "新建文件夹…", "newFolder", "");
                list.append(&gtk::Separator::new(Orientation::Horizontal));
                add_item(&list, "树状视图", "switchTree", "");
                add_item(&list, "列表视图", "switchList", "");
                list.append(&gtk::Separator::new(Orientation::Horizontal));
                add_item(&list, "按名称升序", "sortAsc", "");
                add_item(&list, "按名称降序", "sortDesc", "");
                list.append(&gtk::Separator::new(Orientation::Horizontal));
                add_item(&list, "刷新工作区", "refresh", "");
                if root_dir.is_some() {
                    add_item(&list, "关闭工作区", "closeWorkspace", "");
                }
            }
        }
        list
    }

    /// 重扫当前工作区并按视图/排序重建(右键视图/排序/刷新命令的落点)。
    fn refresh_entries(self: &Rc<Self>) {
        let Some(root_dir) = self.current_workspace_root.borrow().clone() else {
            return;
        };
        let mut entries = scan_workspace(&root_dir);
        self.apply_sort(&mut entries);
        self.rebuild_store(&entries, true);
        *self.cached_entries.borrow_mut() = entries;
    }

    /// 侧栏最小宽度:内容实测值与保底 232 取大(供 Paned 拖拽钳制)。
    pub fn min_width(&self) -> i32 {
        let (min_w, _nat, _b1, _b2) =
            self.root.measure(gtk::Orientation::Horizontal, -1);
        min_w.max(232)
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

    fn show_search_results(&self, hits: &[SearchHit], root_dir: &std::path::Path) {
        self.search_store.clear();
        for hit in hits {
            let relative = hit
                .path
                .strip_prefix(root_dir)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| hit.path.to_string_lossy().into_owned());
            let iter = self.search_store.append(None);
            let label = format!("{relative}:{} · {}", hit.line, hit.excerpt);
            self.search_store.set_value(&iter, 0, &label.to_value());
            self.search_store.set_value(&iter, 1, &hit.path.to_string_lossy().to_value());
        }
        self.stack.set_visible_child_name("search");
    }
}

/// 侧栏列:可选图标 + 文本(行高 26 对齐桌面),文本字重随 weight 列。
/// 刷新信号:委托右键命令回调走窗口层 refresh(refresh 动作已在窗口实现)。
fn sidebar_refresh_signal(sidebar: &Rc<Sidebar>) {
    (sidebar.on_context_command.borrow())(
        &ContextTarget::Root,
        "refresh",
        "",
    );
}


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
    column.add_attribute(&text, "weight", weight_col);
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
        let css = "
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
